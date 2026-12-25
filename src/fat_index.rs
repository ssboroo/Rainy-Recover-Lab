//! Directory evidence only. Never use these display strings as output paths.
use rainy_recover::fat32;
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
    let mut buf = vec![0; (g.sector * g.cluster_sectors) as usize];
    let mut pending = vec![(g.root, String::from("/"), 0usize)];
    let mut seen = HashSet::new();
    let mut dirs = 1;
    let mut count = 0;
    let mut bytes = 0;
    writeln!(out, "extension\tparent_short_path\tdeleted_short_name\tsize\tentry_offset\tfirst_cluster")?;
    while let Some((mut cluster, parent, depth)) = pending.pop() {
        'chain: loop {
            bytes += buf.len();
            if bytes > 64 * 1024 * 1024 || seen.len() >= 65536 {
                return Err(io::Error::other("directory read budget exceeded"));
            }
            if !seen.insert(cluster) { return Err(invalid()); }
            let start = g.cluster_offset(cluster).ok_or_else(invalid)?;
            file.seek(SeekFrom::Start(start))?;
            file.read_exact(&mut buf)?;
            for (i, e) in buf.chunks_exact(32).enumerate() {
                if e[0] == 0 { break 'chain; }
                if e[11] & 0xc8 != 0 { continue; } // volume, LFN or reserved
                if e[0] == 0xe5 {
                    if let Some(d) = fat32::deleted_entries(e, &g).first() {
                        let ext = display(&d.short_name[8..]);
                        if filter.is_some_and(|s| !ext.eq_ignore_ascii_case(s)) { continue; }
                        count += 1;
                        if count > 100000 { return Err(io::Error::other("result limit exceeded")); }
                        writeln!(out, "{}\t{}\t{}\t{}\t{}\t{}", ext, parent,
                            short(&d.short_name), d.size, start + i as u64 * 32, d.first_cluster)?;
                    }
                } else if e[11] & 0x10 != 0 && e[0] != b'.' {
                    if dirs >= 8192 || depth >= 32 {
                        return Err(io::Error::other("directory limit exceeded"));
                    }
                    let high = u16::from_le_bytes([e[20], e[21]]) as u64;
                    let low = u16::from_le_bytes([e[26], e[27]]) as u64;
                    let child = ((high << 16) | low) & 0x0fff_ffff;
                    let name = short(e);
                    if name.is_empty() || g.cluster_offset(child).is_none() { return Err(invalid()); }
                    dirs += 1;
                    pending.push((child, format!("{parent}{name}/"), depth + 1));
                }
            }
            let mut link = [0; 4];
            file.seek(SeekFrom::Start(fat + cluster * 4))?;
            file.read_exact(&mut link)?;
            cluster = u64::from(u32::from_le_bytes(link) & 0x0fff_ffff);
            if cluster >= 0x0fff_fff8 { break; }
            if cluster >= 0x0fff_fff0 { return Err(invalid()); }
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
        _=>return Err(invalid())
    };
    let flags=u16::from_le_bytes([boot[40],boot[41]]);
    let first=if flags&128!=0 {u64::from(flags&15)} else {0};
    let copies=u64::from(boot[16]);
    if first>=copies{return Err(invalid());}
    let last=if flags&128!=0 {first+1} else {copies};
    let table=u32::from_le_bytes(boot[36..40].try_into().unwrap()) as u64*g.sector;
    let block=g.sector*g.cluster_sectors;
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
        at=link.ok_or_else(invalid)?;
    }
    if parts.len()<2 || at<0x0fff_fff8 {return Err(invalid());}
    Ok((kind,parts.join(",")))
}
