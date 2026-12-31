//! Read-only volume-relative metadata. Never turn recovered strings into host paths.
use rainy_recover::{exfat, ntfs};
use std::{
    collections::{HashMap, HashSet},
    io::{self, Read, Seek, SeekFrom, Write},
};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid or unsupported volume metadata")
}
fn limit() -> io::Error {
    io::Error::other("metadata scan limit reached; results incomplete")
}
fn u16at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i+1]])
}
fn u32at(b: &[u8], i: usize) -> u64 {
    u32::from_le_bytes(b[i..i+4].try_into().unwrap()) as u64
}
fn u64at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i+8].try_into().unwrap())
}
fn read_at(f: &mut (impl Read + Seek), off: u64, b: &mut [u8]) -> io::Result<()> {
    f.seek(SeekFrom::Start(off))?;
    f.read_exact(b)
}
fn clean(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.chars().any(|c|
        c.is_control() || matches!(c, '/' | '\\' | ':' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}
struct Rows<'a, W> {
    out: &'a mut W,
    ext: Option<&'a str>,
    budget: usize,
}
impl<W: Write> Rows<'_, W> {
    fn emit(&mut self, fs: &str, parent: &str, name: &str, id: u64) -> io::Result<()> {
        let ext = name.rsplit_once('.').map_or("", |(_, s)| s);
        if self.ext.is_some_and(|s| !ext.eq_ignore_ascii_case(s)) { return Ok(()); }
        self.budget = self.budget.checked_sub(parent.len()+name.len()+ext.len()+48).ok_or_else(limit)?;
        writeln!(self.out, "{fs}\t{ext}\t{parent}\t{name}\t{id}")
    }
}

pub fn list(f: &mut (impl Read + Seek), size: u64, filter: Option<&str>, out: &mut impl Write) -> io::Result<()> {
    let mut boot = [0; 512];
    read_at(f, 0, &mut boot)?;
    let mut rows = Rows { out, ext: filter, budget: 32 << 20 };
    writeln!(rows.out, "filesystem\textension\tparent_path\tdeleted_name\trecord_or_cluster")?;
    if let Some(g) = crate::fs_recover::ntfs_geometry(f, &boot, size) {
        scan_ntfs(f, &boot, g, &mut rows)?;
    } else if let Some(g) = exfat::parse(&boot, size) {
        scan_exfat(f, &boot, g, &mut rows)?;
    } else { return Err(invalid()); }
    rows.out.flush()
}

struct DirEnt { name: String, parent: u64, seq: u64 }
type Dirs = HashMap<u64, DirEnt>;
fn parent_path(mut reference: u64, root: Option<u64>, dirs: &Dirs) -> String {
    let mut parts = Vec::new();
    let mut orphan = false;
    for _ in 0..=32 {
        let rec = reference & 0xffff_ffff_ffff;
        if rec == 5 || Some(reference) == root {
            parts.reverse();
            let path = if parts.is_empty() { "/".to_owned() } else { format!("/{}/", parts.join("/")) };
            return if orphan { format!("orphan/{rec}{path}") } else { path };
        }
        let Some(dir) = dirs.get(&rec) else {
            parts.reverse();
            return if parts.is_empty() {
                format!("orphan/{rec}/")
            } else {
                format!("orphan/{rec}/{}/", parts.join("/"))
            };
        };
        if dir.seq != 0 && (reference >> 48) != 0 && dir.seq != (reference >> 48) {
            orphan = true;
        }
        parts.push(dir.name.as_str());
        reference = dir.parent;
    }
    "orphan/cycle/".to_owned()
}

fn scan_ntfs(f: &mut (impl Read + Seek), b: &[u8], g: ntfs::Geometry, rows: &mut Rows<impl Write>) -> io::Result<()> {
    let (runs, bytes) = crate::fs_recover::mft_map(f, b, &g)?;
    if crate::progress::requested() { crate::progress::enable("ntfs-mft", bytes); }
    let mut dirs = Dirs::new();
    let mut files: Vec<(u64, String, u64)> = Vec::new();
    let mut root = None;
    let mut skipped = 0;
    let mut dir_bytes = 0usize;
    let mut omitted_dirs = 0usize;
    let mut file_bytes = 0usize;
    // Read runs in bounded batches. Do not load the MFT as one allocation,
    // discard results on large volumes, or seek for each individual record.
    let mut buf = vec![0; 128 * 1024];
    let mut run = 0;
    let mut cursor = 0u64;
    let record = g.record as usize;
    let batch = buf.len() / record * record;
    let mut holes = vec![false; batch / record];
    let mut unreadable = 0usize;
    let mut consecutive = 0usize;
    let mut stopped = false;
    while cursor < bytes {
        holes.fill(false);
        let mut used = (bytes - cursor).min(batch as u64) as usize;
        let mut filled = 0;
        while filled < used {
            let pos = cursor + filled as u64;
            let r = runs.get(run).ok_or_else(invalid)?;
            let end = (r.vcn + r.clusters).checked_mul(g.cluster).ok_or_else(invalid)?;
            if pos >= end { run += 1; continue; }
            let off = r.lcn.ok_or_else(invalid)? * g.cluster + (pos - r.vcn * g.cluster);
            let n = (end-pos).min((used-filled) as u64) as usize;
            match read_at(f, off, &mut buf[filled..filled+n]) {
                Ok(()) => consecutive = 0,
                Err(e) if crate::media::media_error(&e) => {
                    // Disregard the entire failed read, including any partial data.
                    // Isolate unreadable records, even across run boundaries.
                    let mut slot = filled;
                    while slot < filled+n {
                        let index = slot / record;
                        let end = ((index+1)*record).min(filled+n);
                        let at = off + (slot-filled) as u64;
                        if !holes[index] {
                            match read_at(f, at, &mut buf[slot..end]) {
                                Ok(()) => consecutive = 0,
                                Err(err) if crate::media::media_error(&err) => {
                                    holes[index] = true;
                                    unreadable += 1;
                                    consecutive += 1;
                                    eprintln!("Unreadable MFT record {} at volume byte {at}", cursor/g.record+index as u64);
                                    if consecutive >= 16 || unreadable >= 4096 {
                                        used = index * record;
                                        stopped = true;
                                        break;
                                    }
                                }
                                Err(err) => return Err(err),
                            }
                        }
                        slot = end;
                    }
                    if stopped { break; }
                }
                Err(e) => return Err(e),
            }
            filled += n;
        }
        let first = cursor / g.record;
        cursor += used as u64;
        if crate::progress::requested() { crate::progress::set_bytes(cursor); }
        for (index, raw) in buf[..used].chunks_exact(g.record as usize).enumerate() {
            if holes[index] { continue; }
            let id = first + index as u64;
            if !raw.starts_with(b"FILE") { continue; }
            let Some(rec) = ntfs::fixup(raw, g.sector as usize) else { skipped += 1; continue; };
            let seq = u16at(&rec,16) as u64;
            let reference = id | (seq << 48);
            if id == 5 {
                if seq != 0 && u16at(&rec,22)&3 == 3 && u64at(&rec,32)==0 { root = Some(reference); }
                continue;
            }
            if let Some(mut names) = ntfs::directory_names(&rec).or_else(|| ntfs::deleted_directory_names(&rec)) {
                if names.is_empty() { continue; }
                let (name,parent) = names.pop().unwrap();
                if clean(&name) {
                    if dir_bytes + name.len() + 96 <= 48 << 20 {
                        dir_bytes += name.len() + 96;
                        dirs.insert(id, DirEnt { name, parent, seq });
                    } else { omitted_dirs += 1; }
                }
            } else if let Some(deleted) = ntfs::deleted_record(&rec) {
                for (name,parent) in deleted.names {
                    if !clean(&name) { continue; }
                    if rows.ext.is_some_and(|ext| !name.rsplit_once('.').is_some_and(|(_, s)| s.eq_ignore_ascii_case(ext))) {
                        continue;
                    }
                    // Emit older entries instead of discarding every result if
                    // the pending-name budget is reached. Unknown paths stay explicit.
                    if file_bytes + name.len() + 64 > 8 << 20 {
                        for (record, pending, reference) in files.drain(..) {
                            rows.emit("NTFS", &parent_path(reference, root, &dirs), &pending, record)?;
                        }
                        file_bytes = 0;
                    }
                    file_bytes += name.len() + 64;
                    files.push((id, name, parent));
                }
            }
        }
        if stopped { break; }
    }
    for (id,name,parent) in files {
        let path = parent_path(parent,root,&dirs);
        rows.emit("NTFS",&path,&name,id)?;
    }
    if omitted_dirs > 0 { eprintln!("Unresolved NTFS directories: {omitted_dirs}"); }
    if skipped > 0 { eprintln!("Skipped {skipped} invalid FILE records"); }
    if unreadable != 0 {
        rows.out.flush()?;
        return Err(io::Error::other(format!("NTFS scan incomplete: {unreadable} unreadable MFT records")));
    }
    Ok(())
}

fn scan_exfat(f: &mut (impl Read + Seek), b: &[u8], g: exfat::Geometry, rows: &mut Rows<impl Write>) -> io::Result<()> {
    let active = (b[106] & 1) as u64;
    if active >= b[110] as u64 { return Err(invalid()); }
    let fat = (u32at(b,80)+active*u32at(b,84))*g.sector;
    let mut pending = vec![(g.root, String::from("/"), 0, false, None::<u64>, false)];
    let mut seen = HashSet::new();
    let mut budget = 64u64 << 20;
    let mut path_budget = 8usize << 20;
    while let Some((mut cluster,path,depth,linear,mut remaining,unreachable)) = pending.pop() {
        let mut dir = Vec::new();
        loop {
            if !seen.insert(cluster) { return Err(invalid()); }
            let off = g.offset(cluster).ok_or_else(invalid)?;
            let count = remaining.unwrap_or(g.cluster_bytes).min(g.cluster_bytes);
            if count == 0 || count%32 != 0 { return Err(invalid()); }
            budget = budget.checked_sub(count).ok_or_else(limit)?;
            let start = dir.len();
            if start + count as usize > 32 << 20 || seen.len() > 65536 { return Err(limit()); }
            dir.resize(start+count as usize,0);
            read_at(f,off,&mut dir[start..])?;
            if let Some(i) = dir[start..].chunks_exact(32).position(|e| e[0]==0) {
                dir.truncate(start+i*32);
                break;
            }
            if let Some(left) = remaining.as_mut() {
                *left -= count;
                if *left == 0 { break; }
            }
            if linear { cluster += 1; } else {
                let mut link = [0;4];
                read_at(f,fat+4*cluster,&mut link)?;
                cluster = u32at(&link,0);
                if cluster == 0xffff_ffff {
                    if remaining.is_some() { return Err(invalid()); }
                    break;
                }
            }
        }
        let mut pos = 0;
        while pos+32 <= dir.len() {
            let start = pos;
            pos += 32;
            let live = dir[start] == 0x85;
            if !live && dir[start] != 5 { continue; }
            let n = dir[start+1] as usize;
            if !(2..=18).contains(&n) || pos+n*32 > dir.len() { continue; }
            let directory = dir[start+4]&16 != 0;
            let mut set = dir[start..pos+n*32].to_vec();
            if set.chunks_exact(32).any(|e| (e[0]&128 != 0) != live) { continue; }
            // The deleted-set parser verifies the checksum with all in-use bits restored.
            for entry in set.chunks_exact_mut(32) { entry[0] &= 127; }
            let Some(file) = exfat::deleted_files(&set,&g).pop() else { continue; };
            pos += n*32;
            if !clean(&file.name) { continue; }
            if directory {
                if live && (file.valid_size == 0 || file.valid_size != file.size) { return Err(invalid()); }
                if file.valid_size == 0 && file.size == 0 { continue; }
                if pending.len() >= 8192 || depth >= 32 { return Err(limit()); }
                path_budget = path_budget.checked_sub(path.len()+file.name.len()+1).ok_or_else(limit)?;
                pending.push((file.first_cluster, format!("{path}{}/", file.name), depth+1,
                    file.contiguous_hint, Some(file.valid_size.max(file.size)), unreachable || !live));
            } else if !live || unreachable {
                rows.emit("exFAT",&path,&file.name,file.first_cluster)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn scan(image: &[u8], ext: Option<&str>) -> io::Result<String> {
        let mut out = Vec::new();
        list(&mut Cursor::new(image), image.len() as u64, ext, &mut out)?;
        Ok(String::from_utf8(out).unwrap())
    }

    fn ex_entry(b: &mut [u8], folder: bool, name: &str, cluster: u8) {
        let live = if folder { 128 } else { 0 };
        b[0] = 5|live;
        b[1] = 2;
        b[4] = if folder { 16 } else { 32 };
        b[32] = 64|live;
        b[33] = 3;
        b[35] = name.encode_utf16().count() as u8;
        b[41] = 2;
        b[52] = cluster;
        b[57] = 2;
        b[64] = 65|live;
        for (i,c) in name.encode_utf16().enumerate() {
            b[66+2*i..68+2*i].copy_from_slice(&c.to_le_bytes());
        }
        let mut sum = 0u16;
        for (j,&v) in b[..96].iter().enumerate() {
            if j!=2 && j!=3 {
                sum = sum.rotate_right(1).wrapping_add((if j%32==0 {v|128} else {v}) as u16);
            }
        }
        b[2..4].copy_from_slice(&sum.to_le_bytes());
    }

    #[test]
    fn exfat_unicode_nested_filter_and_checksum() {
        let mut img = vec![0;40*512];
        img[3..11].copy_from_slice(b"EXFAT   ");
        img[72]=40; img[80]=24; img[84]=1; img[88]=25; img[92]=15; img[96]=2;
        img[108]=9; img[110]=1; img[510]=85; img[511]=170;
        ex_entry(&mut img[25*512..],true,"Зураг",3);
        ex_entry(&mut img[26*512..],false,"Өвөл.JPG",4);
        assert!(scan(&img,Some("jpg")).unwrap().contains("exFAT\tJPG\t/Зураг/\tӨвөл.JPG\t4"));
        assert_eq!(scan(&img,Some("pdf")).unwrap().lines().count(),1);
        img[26*512+66] ^= 1;
        assert_eq!(scan(&img,None).unwrap().lines().count(),1);
        ex_entry(&mut img[25*512..],true,"Зураг",2);
        assert!(scan(&img,None).is_err());
    }

    fn record(b: &mut [u8], flags: u8, name: &str, parent: u8) {
        b[..4].copy_from_slice(b"FILE");
        b[4]=48; b[6]=2; b[16]=1; b[20]=56; b[22]=flags;
        b[48]=42; b[510]=42;
        let a = &mut b[56..];
        let used = if flags==1 {
            a[0]=128; a[4]=80; a[8]=1; a[24]=7; a[32]=64;
            a[41]=16; a[49]=16; a[57]=16;
            // Two runs of four clusters at LCN 2 and LCN 9.
            a[64..71].copy_from_slice(&[0x11,4,2,0x11,4,7,0]);
            80
        } else {
            a[0]=48; a[4]=128; a[16]=66+2*name.len() as u8; a[20]=24;
            a[24]=parent; a[30]=1; a[88]=name.len() as u8;
            for (i,v) in name.bytes().enumerate() { a[90+i*2]=v; }
            128
        };
        a[used..used+4].fill(255);
        b[24]=(60+used) as u8;
    }

    #[test]
    fn empty_boot_trailer_needs_verified_mft() {
        let mut img = vec![0u8;16*512];
        img[3..11].copy_from_slice(b"NTFS    ");
        img[12]=2; img[13]=1; img[40]=16; img[48]=2; img[64]=1;
        assert!(scan(&img,None).is_err());
        record(&mut img[2*512..],1,"",0);
        record(&mut img[12*512..],0,"photo.png",5);
        assert!(ntfs::parse(&img, img.len() as u64).is_none());
        assert!(scan(&img,None).unwrap().contains("photo.png"));
        img[2*512+510]=0;
        assert!(scan(&img,None).is_err());
    }

    #[test]
    fn torn_primary_header_uses_only_a_valid_mft_mirror() {
        let mut img = vec![0u8; 16*512];
        img[3..11].copy_from_slice(b"NTFS    ");
        img[12]=2; img[13]=1; img[40]=16; img[48]=2; img[56]=14; img[64]=1;
        img[510]=85; img[511]=170;
        record(&mut img[14*512..],1,"",0);
        record(&mut img[12*512..],0,"saved.txt",5);
        assert!(scan(&img,None).unwrap().contains("saved.txt"));
        img[14*512 + 510] = 0;
        assert!(scan(&img,None).is_err());
    }

    #[test]
    fn bad_sector_skips_only_affected_records_and_reports_partial_result() {
        struct Damaged(std::io::Cursor<Vec<u8>>, usize);
        impl Seek for Damaged {
            fn seek(&mut self, p: SeekFrom) -> io::Result<u64> { self.0.seek(p) }
        }
        impl Read for Damaged {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                let p = self.0.position();
                let n = self.0.read(buf)?;
                // Even a fully valid-looking buffer must not be trusted on failure.
                if p < 5*512 && p + n as u64 > 4*512 {
                    self.1 += 1;
                    return Err(io::Error::from_raw_os_error(if cfg!(windows) { 23 } else { 5 }));
                }
                Ok(n)
            }
        }
        let mut img = vec![0u8; 16*512];
        img[3..11].copy_from_slice(b"NTFS    ");
        img[12]=2; img[13]=1; img[40]=16; img[48]=2; img[64]=1;
        img[510]=85; img[511]=170;
        record(&mut img[2*512..],1,"",0);
        record(&mut img[3*512..],0,"first.txt",5);
        record(&mut img[4*512..],0,"bad.txt",5);
        record(&mut img[5*512..],0,"next.txt",5);
        record(&mut img[12*512..],0,"last.txt",5);
        let mut disk = Damaged(std::io::Cursor::new(img),0);
        let mut out = Vec::new();
        let error = list(&mut disk,16*512,None,&mut out).unwrap_err();
        let s = String::from_utf8(out).unwrap();
        assert!(error.to_string().contains("1 unreadable"));
        assert_eq!(disk.1, 2);
        assert!(s.contains("first.txt") && s.contains("next.txt") && s.contains("last.txt"));
        assert!(!s.contains("bad.txt"));
    }

    #[test]
    fn large_mft_last_record_is_visible_with_bounded_reads() {
        // A virtual MFT just over 512 MiB. Only the first and last records
        // occupy memory. Ensure the number of seeks scales with batches.
        const COUNT: u64 = 1_048_577;
        struct Sparse {
            pos: u64,
            reads: usize,
            head: Vec<u8>,
            tail: Vec<u8>,
        }
        impl Seek for Sparse {
            fn seek(&mut self, where_: SeekFrom) -> io::Result<u64> {
                let SeekFrom::Start(n) = where_ else { return Err(invalid()); };
                self.pos = n;
                Ok(n)
            }
        }
        impl Read for Sparse {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                assert!(buf.len() <= 128 * 1024);
                self.reads += 1;
                buf.fill(0);
                if self.pos == 1024 { buf[..512].copy_from_slice(&self.head); }
                if self.pos == (COUNT + 1) * 512 { buf.copy_from_slice(&self.tail); }
                self.pos += buf.len() as u64;
                Ok(buf.len())
            }
        }
        let mut head = vec![0; 512];
        let mut tail = vec![0; 512];
        record(&mut head, 1, "", 0);
        let a = &mut head[56..];
        a[24..32].copy_from_slice(&(COUNT - 1).to_le_bytes());
        for pos in [40, 48, 56] {
            a[pos..pos+8].copy_from_slice(&(COUNT * 512).to_le_bytes());
        }
        a[64..71].copy_from_slice(&[0x13, 1, 0, 16, 2, 0, 0]);
        record(&mut tail, 0, "final.txt", 5);
        let mut disk = Sparse { pos: 0, reads: 0, head, tail };
        let mut boot = [0; 512];
        boot[40..48].copy_from_slice(&(COUNT+2).to_le_bytes());
        let g = ntfs::Geometry { sector: 512, cluster: 512, mft: 1024, record: 512 };
        let mut output = Vec::new();
        let mut rows = Rows { out: &mut output, ext: None, budget: 2048 };
        scan_ntfs(&mut disk, &boot, g, &mut rows).unwrap();
        assert!(String::from_utf8(output).unwrap().contains("final.txt\t1048576"));
        assert!(disk.reads <= 4098);
    }

    #[test]
    fn fragmented_mft_reused_parent_and_fixup() {
        let mut img = vec![0u8;16*512];
        img[3..11].copy_from_slice(b"NTFS    ");
        img[12]=2; img[13]=1; img[40]=16; img[48]=2; img[64]=1;
        img[510]=85; img[511]=170;
        record(&mut img[2*512..],1,"",0);
        record(&mut img[10*512..],3,".",5);
        record(&mut img[11*512..],3,"Docs",5);
        record(&mut img[12*512..],0,"note.TXT",6);
        assert!(scan(&img,Some("txt")).unwrap().contains("NTFS\tTXT\t/Docs/\tnote.TXT\t7"));
        img[11*512+16]=2;
        assert!(scan(&img,None).unwrap().contains("note.TXT"));
        img[12*512+510]=0;
        assert_eq!(scan(&img,None).unwrap().lines().count(),1);
        img[2*512+56+66]=100;
        assert!(scan(&img,None).is_err());
    }
}
