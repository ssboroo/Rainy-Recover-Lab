//! Directory evidence only. Never use these display strings as output paths.
use rainy_recover::fat32::{self, Geometry};
use std::{collections::HashSet, io::{self, Read, Seek, SeekFrom, Write}};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid or ambiguous FAT32 directory chain")
}

// Retain unknown OEM bytes as escaped evidence, not guessed Unicode.
fn display(bytes: &[u8]) -> String {
    let mut name = String::new();
    for &b in bytes {
        match b {
            b' '..=b'~' if !matches!(b, b'/' | b'\\' | b'.' | b'%') => name.push(b as char),
            _ => name.push_str(&format!("%{b:02X}")),
        }
    }
    name.trim_end().to_owned()
}

fn short(raw: &[u8]) -> String {
    let mut name = display(&raw[..8]);
    let ext = display(&raw[8..11]);
    if !ext.is_empty() {
        name.push('.');
        name.push_str(&ext);
    }
    name
}

fn read_fat_link(file: &mut (impl Read + Seek), fat: u64, cluster: u64) -> io::Result<u64> {
    let mut link = [0; 4];
    file.seek(SeekFrom::Start(fat + cluster * 4))?;
    file.read_exact(&mut link)?;
    Ok(u64::from(u32::from_le_bytes(link) & 0x0fff_ffff))
}

fn read_directory(
    file: &mut (impl Read + Seek), g: &Geometry, fat: u64, start: u64, deleted: bool,
    seen: &mut HashSet<u64>, bytes: &mut usize,
) -> io::Result<Vec<(u64, [u8; 32])>> {
    let mut cluster = start;
    let mut dir = Vec::new();
    let unit = (g.sector * g.cluster_sectors) as usize;
    loop {
        *bytes += unit;
        if *bytes > 64 * 1024 * 1024 || seen.len() >= 65536 {
            return Err(io::Error::other("directory read budget exceeded"));
        }
        if !seen.insert(cluster) { return Err(invalid()); }
        let off = g.cluster_offset(cluster).ok_or_else(invalid)?;
        let mut buf = vec![0u8; unit];
        file.seek(SeekFrom::Start(off))?;
        file.read_exact(&mut buf)?;
        let mut ended = false;
        for (i, e) in buf.chunks_exact(32).enumerate() {
            if e[0] == 0 { ended = true; break; }
            dir.push((off + i as u64 * 32, e.try_into().unwrap()));
        }
        if ended { break; }
        let next = read_fat_link(file, fat, cluster)?;
        if next >= 0x0fff_fff8 { break; }
        if next == 0 {
            if deleted { break; }
            break;
        }
        if next >= 0x0fff_fff0 {
            if deleted { break; }
            return Err(invalid());
        }
        cluster = next;
    }
    Ok(dir)
}

fn looks_like_dir(entries: &[(u64, [u8; 32])]) -> bool {
    if entries.len() < 2 { return false; }
    let a = &entries[0].1;
    let b = &entries[1].1;
    (a[0] == b'.' || a[0] == 0xe5) && a[11] & 0x10 != 0
        && (b[0] == b'.' || b[0] == 0xe5) && b[1] == b'.' && b[11] & 0x10 != 0
}

fn display_name(short_raw: &[u8], long: Option<String>) -> String {
    long.filter(|s| !s.is_empty()).unwrap_or_else(|| short(short_raw))
}

fn cluster_of(e: &[u8; 32]) -> u64 {
    let high = u16::from_le_bytes([e[20], e[21]]) as u64;
    let low = u16::from_le_bytes([e[26], e[27]]) as u64;
    ((high << 16) | low) & 0x0fff_ffff
}

struct Scan<'a, W> {
    g: &'a Geometry,
    filter: Option<&'a str>,
    pending: &'a mut Vec<(u64, String, usize, bool)>,
    dirs: &'a mut usize,
    count: &'a mut usize,
    out: &'a mut W,
}

fn emit_directory<W: Write>(
    entries: &[(u64, [u8; 32])], parent: &str, depth: usize, unreachable: bool, scan: &mut Scan<W>,
) -> io::Result<()> {
    let mut lfn: Vec<[u8; 32]> = Vec::new();
    for (offset, e) in entries {
        if e[11] == 0x0f {
            if lfn.len() < 20 { lfn.push(*e); }
            continue;
        }
        if e[11] & 0xc8 != 0 { lfn.clear(); continue; }
        let deleted = e[0] == 0xe5;
        let mut short_raw = [0u8; 11];
        short_raw.copy_from_slice(&e[..11]);
        if deleted { short_raw[0] = b'?'; }
        let refs: Vec<&[u8]> = lfn.iter().map(|x| x.as_slice()).collect();
        let long = fat32::recover_lfn(&refs, &short_raw, deleted);
        lfn.clear();
        let name = display_name(&short_raw, long);
        if e[11] & 0x10 != 0 && e[0] != b'.' {
            let child = cluster_of(e);
            if scan.g.cluster_offset(child).is_none() {
                if deleted || unreachable { continue; }
                return Err(invalid());
            }
            if *scan.dirs >= 8192 || depth >= 32 {
                return Err(io::Error::other("directory limit exceeded"));
            }
            *scan.dirs += 1;
            scan.pending.push((child, format!("{parent}{name}/"), depth + 1, deleted || unreachable));
            continue;
        }
        if !(deleted || unreachable) { continue; }
        let d = if deleted {
            fat32::deleted_entries(e, scan.g).into_iter().next()
        } else {
            fat32::live_entry(e, scan.g)
        };
        let Some(d) = d else { continue; };
        let ext = name.rsplit_once('.').map(|(_, s)| s.to_owned()).unwrap_or_else(|| display(&d.short_name[8..]));
        if scan.filter.is_some_and(|s| !ext.eq_ignore_ascii_case(s)) { continue; }
        *scan.count += 1;
        if *scan.count > 100000 { return Err(io::Error::other("result limit exceeded")); }
        writeln!(scan.out, "{}\t{}\t{}\t{}\t{}\t{}", ext, parent, name, d.size, offset, d.first_cluster)?;
    }
    Ok(())
}

pub fn list(
    file: &mut (impl Read + Seek), size: u64, filter: Option<&str>, out: &mut impl Write,
) -> io::Result<()> {
    let mut boot = [0; 512];
    file.read_exact(&mut boot)?;
    let g = fat32::parse(&boot, size).ok_or_else(invalid)?;
    let flags = u16::from_le_bytes([boot[40], boot[41]]);
    let active = if flags & 0x80 != 0 { (flags & 15) as u64 } else { 0 };
    if active >= boot[16] as u64 { return Err(invalid()); }
    let fat_size = u32::from_le_bytes(boot[36..40].try_into().unwrap()) as u64 * g.sector;
    let fat = g.fat_start + active * fat_size;
    let mut pending = vec![(g.root, String::from("/"), 0usize, false)];
    let mut seen = HashSet::new();
    let mut dirs = 1;
    let mut count = 0;
    let mut bytes = 0;
    writeln!(out, "extension\tparent_short_path\tdeleted_short_name\tsize\tentry_offset\tfirst_cluster")?;
    while let Some((cluster, parent, depth, unreachable)) = pending.pop() {
        let entries = match read_directory(file, &g, fat, cluster, unreachable, &mut seen, &mut bytes) {
            Ok(d) => d,
            Err(_) if unreachable => continue,
            Err(e) => return Err(e),
        };
        let mut scan = Scan { g: &g, filter, pending: &mut pending, dirs: &mut dirs, count: &mut count, out };
        emit_directory(&entries, &parent, depth, unreachable, &mut scan)?;
    }
    let unit = (g.sector * g.cluster_sectors) as usize;
    for cluster in 2..g.clusters + 2 {
        if seen.contains(&cluster) { continue; }
        let Some(off) = g.cluster_offset(cluster) else { continue; };
        if bytes > 64 * 1024 * 1024 || dirs >= 8192 { break; }
        let mut buf = vec![0u8; unit];
        if file.seek(SeekFrom::Start(off)).is_err() || file.read_exact(&mut buf).is_err() { continue; }
        bytes += buf.len();
        let mut preview = Vec::new();
        for (i, e) in buf.chunks_exact(32).enumerate() {
            if e[0] == 0 { break; }
            preview.push((off + i as u64 * 32, e.try_into().unwrap()));
        }
        if !looks_like_dir(&preview) { continue; }
        dirs += 1;
        let entries = match read_directory(file, &g, fat, cluster, true, &mut seen, &mut bytes) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let parent = format!("orphan/{cluster}/");
        let mut scan = Scan { g: &g, filter, pending: &mut pending, dirs: &mut dirs, count: &mut count, out };
        emit_directory(&entries, &parent, 1, true, &mut scan)?;
        while let Some((child, path, depth, _)) = pending.pop() {
            let nested = match read_directory(file, &g, fat, child, true, &mut seen, &mut bytes) {
                Ok(d) => d,
                Err(_) => continue,
            };
            let mut scan = Scan { g: &g, filter, pending: &mut pending, dirs: &mut dirs, count: &mut count, out };
            emit_directory(&nested, &path, depth, true, &mut scan)?;
        }
    }
    out.flush()
}

// A deleted entry is only a hint. Require an intact, bounded chain with
// exact end-of-chain and agreement between all active mirrored tables.
pub fn chain(file:&mut (impl Read+Seek),size:u64,entry:u64)->io::Result<(&'static str,String)> {
    let mut boot=[0;512];
    file.rewind()?;
    file.read_exact(&mut boot)?;
    let g=fat32::parse(&boot,size).ok_or_else(invalid)?;
    if entry<g.data_start || entry%32!=0 || entry>=g.data_start+g.clusters*g.sector*g.cluster_sectors {
        return Err(invalid());
    }
    let mut raw=[0;32];
    file.seek(SeekFrom::Start(entry))?;
    file.read_exact(&mut raw)?;
    let d=fat32::deleted_entries(&raw,&g).pop().ok_or_else(invalid)?;
    let kind=match display(&d.short_name[8..]).to_ascii_uppercase().as_str(){
        "JPG"|"JPE"=>"JPEG","PNG"=>"PNG","ZIP"=>"ZIP","WAV"=>"WAV","AVI"=>"AVI",
        "PDF"=>"PDF","BMP"=>"BMP","GIF"=>"GIF","MP4"=>"MP4","MOV"=>"MOV",
        _=>return Err(invalid())
    };
    let flags=u16::from_le_bytes([boot[40],boot[41]]);
    let first=if flags&128!=0 {u64::from(flags&15)} else {0};
    let copies=u64::from(boot[16]);
    if first>=copies{return Err(invalid());}
    let last=if flags&128!=0 {first+1} else {copies};
    let table=u32::from_le_bytes(boot[36..40].try_into().unwrap()) as u64*g.sector;
    let block=g.sector*g.cluster_sectors;
    let mut inferred = false;
    let mut remaining=d.size;
    let mut at=d.first_cluster;
    let mut seen=HashSet::new();
    let mut parts=Vec::new();
    while remaining>0 {
        if parts.len()>=1024 || at==g.root || at>=0x0fff_fff0 || !seen.insert(at){return Err(invalid());}
        let start=g.cluster_offset(at).ok_or_else(invalid)?;
        if (start..start+block).contains(&entry){return Err(invalid());}
        let n=remaining.min(block);
        parts.push(format!("{start}:{n}"));
        remaining-=n;
        let mut link=None;
        for i in first..last {
            file.seek(SeekFrom::Start(g.fat_start+i*table+at*4))?;
            let mut b=[0;4];file.read_exact(&mut b)?;
            let next=u64::from(u32::from_le_bytes(b)&0x0fff_ffff);
            if link.replace(next).is_some_and(|prev|prev!=next){return Err(invalid());}
        }
        let next = link.ok_or_else(invalid)?;
        // Only infer adjacent, free clusters for PNG. The caller verifies
        // the CRC of every chunk and the exact directory-entry length.
        if parts.len() == 1 && next == 0 && remaining > 0 && kind == "PNG" {
            inferred = true;
        }
        if inferred && next != 0 { return Err(invalid()); }
        at = if inferred && remaining > 0 { at.checked_add(1).ok_or_else(invalid)? } else { next };
    }
    if parts.is_empty() || (at < 0x0fff_fff8 && !((parts.len() == 1 || inferred) && at == 0)) {
        return Err(invalid());
    }
    Ok((kind,parts.join(",")))
}
