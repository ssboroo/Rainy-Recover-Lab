//! Read-only ext4 deleted-file listing. Display names are evidence, not host paths.
use rainy_recover::ext4::{self, Geometry, GroupDesc, Inode};
use std::{
    collections::{HashMap, HashSet},
    io::{self, Read, Seek, SeekFrom, Write},
};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid or unsupported ext4 metadata")
}
fn limit() -> io::Error {
    io::Error::other("ext4 scan limit reached; results incomplete")
}
fn read_at(f: &mut (impl Read + Seek), off: u64, b: &mut [u8]) -> io::Result<()> {
    f.seek(SeekFrom::Start(off))?;
    f.read_exact(b)
}

struct Volume<'a, R> {
    file: &'a mut R,
    size: u64,
    g: Geometry,
    groups: Vec<GroupDesc>,
    bitmaps: Vec<Vec<u8>>,
}

impl<'a, R: Read + Seek> Volume<'a, R> {
    fn open(file: &'a mut R, size: u64) -> io::Result<Self> {
        let mut sb = [0u8; 1024];
        read_at(file, 1024, &mut sb)?;
        let g = ext4::parse(&sb, size).ok_or_else(invalid)?;
        if g.inodes_per_group == 0 || g.groups == 0 || g.groups > 65536 { return Err(invalid()); }
        let gd_off = ext4::group_desc_offset(&g).ok_or_else(invalid)?;
        let desc_bytes = g.groups.checked_mul(g.desc_size).ok_or_else(invalid)?;
        if desc_bytes > 16 << 20 { return Err(limit()); }
        let mut raw = vec![0u8; desc_bytes as usize];
        read_at(file, gd_off, &mut raw)?;
        let mut groups = Vec::new();
        for i in 0..g.groups as usize {
            let start = i * g.desc_size as usize;
            let desc = ext4::parse_group_desc(&raw[start..start + g.desc_size as usize], g.desc_size, g.incompat)
                .ok_or_else(invalid)?;
            groups.push(desc);
        }
        let mut vol = Self { file, size, g, groups, bitmaps: Vec::new() };
        vol.load_bitmaps()?;
        Ok(vol)
    }

    fn load_bitmaps(&mut self) -> io::Result<()> {
        for desc in &self.groups {
            if desc.block_bitmap == 0 || desc.block_bitmap >= self.g.blocks {
                self.bitmaps.push(Vec::new());
                continue;
            }
            let mut buf = vec![0u8; self.g.block_size as usize];
            let off = desc.block_bitmap.checked_mul(self.g.block_size).ok_or_else(invalid)?;
            if off.checked_add(self.g.block_size).filter(|end| *end <= self.size).is_none() {
                self.bitmaps.push(Vec::new());
                continue;
            }
            if read_at(self.file, off, &mut buf).is_err() {
                self.bitmaps.push(Vec::new());
            } else {
                self.bitmaps.push(buf);
            }
        }
        Ok(())
    }

    fn allocated(&self, block: u64) -> Option<bool> {
        if block >= self.g.blocks { return None; }
        let rel = block.saturating_sub(self.g.first_data_block);
        let group = rel / self.g.blocks_per_group;
        let index = rel % self.g.blocks_per_group;
        let bitmap = self.bitmaps.get(group as usize)?;
        let byte = usize::try_from(index / 8).ok()?;
        let bit = (index % 8) as u8;
        bitmap.get(byte).map(|v| v & (1 << bit) != 0)
    }

    fn read_block(&mut self, block: u64) -> Option<Vec<u8>> {
        if block >= self.g.blocks { return None; }
        let off = block.checked_mul(self.g.block_size)?;
        if off.checked_add(self.g.block_size)? > self.size { return None; }
        let mut buf = vec![0u8; self.g.block_size as usize];
        read_at(self.file, off, &mut buf).ok()?;
        Some(buf)
    }

    fn read_inode(&mut self, inode: u64) -> Option<Inode> {
        let off = ext4::inode_offset(&self.g, &self.groups, inode)?;
        let mut buf = vec![0u8; self.g.inode_size as usize];
        if off.checked_add(self.g.inode_size)? > self.size { return None; }
        read_at(self.file, off, &mut buf).ok()?;
        ext4::parse_inode(&buf)
    }
}

fn inode_blocks<R: Read + Seek>(vol: &mut Volume<R>, inode: &Inode) -> Option<Vec<ext4::MappedBlock>> {
    let volume = vol.g.blocks;
    let block_size = vol.g.block_size as usize;
    ext4::map_inode(inode, volume, block_size, |n| vol.read_block(n))
}

fn clean(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.chars().any(|c|
        c.is_control() || matches!(c, '/' | '\\' | ':' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}

fn allocation_of<R: Read + Seek>(vol: &Volume<R>, inode: &Inode, mapped: &[ext4::MappedBlock]) -> &'static str {
    let mut free = 0u64;
    let mut used = 0u64;
    let mut unknown = 0u64;
    if mapped.is_empty() && inode.size > 0 { unknown = 1; }
    for b in mapped {
        match b.physical {
            None => free += 1,
            Some(phys) => match vol.allocated(phys) {
                Some(true) => used += 1,
                Some(false) => free += 1,
                None => unknown += 1,
            },
        }
    }
    ext4::allocation_status(free, used, unknown)
}

fn scan_dir_blocks<R: Read + Seek>(
    vol: &mut Volume<R>, inode: &Inode, parent: &str,
    names: &mut HashMap<u32, (String, String)>, pending: &mut Vec<(u64, String, usize)>, depth: usize,
) {
    let Some(mapped) = inode_blocks(vol, inode) else { return; };
    for block in mapped {
        let Some(phys) = block.physical else { continue; };
        let Some(data) = vol.read_block(phys) else { continue; };
        for entry in ext4::directory_entries(&data) {
            if !clean(&entry.name) { continue; }
            names.entry(entry.inode).or_insert((parent.to_owned(), entry.name.clone()));
            let child_is_dir = entry.file_type == 2 || vol.read_inode(entry.inode as u64)
                .map(|i| i.mode & 0xf000 == ext4::MODE_DIR).unwrap_or(false);
            if child_is_dir {
                pending.push((entry.inode as u64, format!("{parent}{}/", entry.name), depth + 1));
            }
        }
    }
}

fn collect_names<R: Read + Seek>(vol: &mut Volume<R>) -> io::Result<HashMap<u32, (String, String)>> {
    let mut names = HashMap::new();
    let mut pending = vec![(2u64, String::from("/"), 0usize)];
    let mut seen = HashSet::new();
    let mut dirs = 0usize;
    while let Some((ino, path, depth)) = pending.pop() {
        if !seen.insert(ino) { continue; }
        dirs += 1;
        if dirs > 8192 || depth > 32 { return Err(limit()); }
        let Some(inode) = vol.read_inode(ino) else { continue; };
        if inode.mode & 0xf000 != ext4::MODE_DIR { continue; }
        scan_dir_blocks(vol, &inode, &path, &mut names, &mut pending, depth);
    }
    for ino in 1..=vol.g.inodes.min(1_000_000) {
        let Some(inode) = vol.read_inode(ino) else { continue; };
        if inode.mode & 0xf000 != ext4::MODE_DIR || inode.links != 0 || inode.deletion_time == 0 { continue; }
        if seen.contains(&ino) { continue; }
        let parent = names.get(&(ino as u32))
            .map(|(p, n)| format!("{p}{n}/"))
            .unwrap_or_else(|| format!("orphan/{ino}/"));
        scan_dir_blocks(vol, &inode, &parent, &mut names, &mut pending, 1);
        while let Some((child, path, depth)) = pending.pop() {
            if !seen.insert(child) { continue; }
            dirs += 1;
            if dirs > 8192 || depth > 32 { return Err(limit()); }
            let Some(dir) = vol.read_inode(child) else { continue; };
            if dir.mode & 0xf000 != ext4::MODE_DIR { continue; }
            scan_dir_blocks(vol, &dir, &path, &mut names, &mut pending, depth);
        }
    }
    Ok(names)
}

pub fn list(file: &mut (impl Read + Seek), size: u64, filter: Option<&str>, out: &mut impl Write) -> io::Result<()> {
    let mut vol = Volume::open(file, size)?;
    let names = collect_names(&mut vol)?;
    writeln!(out, "inode\tsize\tdtime\tallocation\tpath\tname")?;
    let mut count = 0usize;
    for ino in 1..=vol.g.inodes.min(1_000_000) {
        let Some(inode) = vol.read_inode(ino) else { continue; };
        if !ext4::deleted_file_inode(&inode) { continue; }
        let mapped = inode_blocks(&mut vol, &inode).unwrap_or_default();
        let allocation = allocation_of(&vol, &inode, &mapped);
        let (path, name) = names.get(&(ino as u32)).cloned().unwrap_or_else(|| ("?".into(), format!("inode-{ino}")));
        let ext = name.rsplit_once('.').map_or("", |(_, s)| s);
        if filter.is_some_and(|s| !ext.eq_ignore_ascii_case(s)) { continue; }
        count += 1;
        if count > 100000 { return Err(limit()); }
        writeln!(out, "{ino}\t{}\t{}\t{allocation}\t{path}\t{name}", inode.size, inode.deletion_time)?;
    }
    out.flush()
}

pub fn load_deleted(
    file: &mut (impl Read + Seek), size: u64, inode_no: u64,
) -> io::Result<(Geometry, Inode, Vec<ext4::MappedBlock>, String, &'static str)> {
    let mut vol = Volume::open(file, size)?;
    let inode = vol.read_inode(inode_no).ok_or_else(invalid)?;
    if !ext4::deleted_file_inode(&inode) { return Err(invalid()); }
    let mapped = inode_blocks(&mut vol, &inode).ok_or_else(invalid)?;
    let names = collect_names(&mut vol)?;
    let name = names.get(&(inode_no as u32)).map(|(_, n)| n.clone()).unwrap_or_else(|| format!("inode-{inode_no}"));
    let allocation = allocation_of(&vol, &inode, &mapped);
    Ok((vol.g, inode, mapped, name, allocation))
}
