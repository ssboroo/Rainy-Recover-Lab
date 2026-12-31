//! Recover deleted NTFS, exFAT and ext4 file bytes from a volume-relative image.
use rainy_recover::{exfat, ntfs, partition::Window};
use crate::source::BlockSource;
use std::{
    io::{self, Read, Seek, SeekFrom, Write},
};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "deleted file is not recoverable from surviving metadata")
}
fn u16at(b: &[u8], i: usize) -> u16 { u16::from_le_bytes([b[i], b[i + 1]]) }
fn u32at(b: &[u8], i: usize) -> u64 { u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as u64 }
fn u64at(b: &[u8], i: usize) -> u64 { u64::from_le_bytes(b[i..i + 8].try_into().unwrap()) }
fn read_at(f: &mut (impl Read + Seek), off: u64, b: &mut [u8]) -> io::Result<()> {
    f.seek(SeekFrom::Start(off))?;
    f.read_exact(b)
}

pub struct Recovered<R> {
    pub fs: &'static str,
    pub name: String,
    pub size: u64,
    pub integrity: &'static str,
    pub complete: bool,
    pub payload: crate::payload::Payload<R>,
}

fn mapping(record: &[u8], clusters: u64, g: &ntfs::Geometry) -> Option<(Vec<ntfs::Run>, u64)> {
    if u16at(record, 22) & 3 != 1 || u64at(record, 32) != 0 { return None; }
    let used = u32at(record, 24) as usize;
    let mut p = u16at(record, 20) as usize;
    if p < 48 || p % 8 != 0 || used > record.len() { return None; }
    let mut result = None;
    while p + 4 <= used {
        let kind = u32at(record, p);
        if kind == 0xffff_ffff { return result; }
        if p + 16 > used { return None; }
        let len = u32at(record, p + 4) as usize;
        if len < 24 || len % 8 != 0 || p + len > used { return None; }
        let a = &record[p..p + len];
        p += len;
        if kind != 0x80 || a[9] != 0 { continue; }
        if result.is_some() || len < 64 || a[8] != 1 || u16at(a, 12) != 0 || u64at(a, 16) != 0 { return None; }
        let offset = u16at(a, 32) as usize;
        if offset < 64 { return None; }
        let runs = ntfs::runs(a.get(offset..)?, 0, clusters, 4096)?;
        let end = runs.last()?.vcn.checked_add(runs.last()?.clusters)?;
        let size = u64at(a, 48);
        let bytes = u64at(a, 56);
        if runs.first()?.lcn?.checked_mul(g.cluster)? != g.mft ||
            end != u64at(a, 24).checked_add(1)? || size > end.checked_mul(g.cluster)? ||
            bytes < 6 * g.record || bytes % g.record != 0 || bytes > size ||
            size > clusters.checked_mul(g.cluster)? ||
            runs.iter().any(|r| r.lcn.is_none()) { return None; }
        result = Some((runs, bytes));
    }
    None
}

// Some data volumes have an empty boot trailer. Never trust a volume
// label alone: require a fixup-validated system record and its MFT run map.
pub(crate) fn ntfs_geometry(f: &mut (impl Read + Seek), boot: &[u8], size: u64) -> Option<ntfs::Geometry> {
    if let Some(g) = ntfs::parse(boot, size) { return Some(g); }
    if boot.get(510..512)? != [0, 0] { return None; }
    let g = ntfs::parameters(boot, size)?;
    if g.mft == 0 { return None; }
    mft_map(f, boot, &g).ok()?;
    Some(g)
}

// Both listing and recovery must use the same validated MFT. Only consult
// the mirrored system record if the primary cannot be read or fixed up.
pub(crate) fn mft_map(
    f: &mut (impl Read + Seek), boot: &[u8], g: &ntfs::Geometry,
) -> io::Result<(Vec<ntfs::Run>, u64)> {
    let volume = u64at(boot, 40).checked_mul(g.sector).ok_or_else(invalid)?;
    let mut raw = vec![0; g.record as usize];
    let mut load = |at| {
        read_at(f, at, &mut raw)?;
        ntfs::fixup(&raw, g.sector as usize).ok_or_else(invalid)
    };
    let first = match load(g.mft) {
        Ok(record) => record,
        Err(primary) => {
            let mirror = ntfs::mirror_offset(boot, volume).filter(|&v| v > 0).ok_or(primary)?;
            let record = load(mirror)?;
            eprintln!("Using NTFS mirror after unreadable MFT header");
            record
        }
    };
    mapping(&first, volume / g.cluster, g).ok_or_else(invalid)
}

fn read_record(f: &mut (impl Read + Seek), runs: &[ntfs::Run], g: &ntfs::Geometry, id: u64) -> io::Result<Vec<u8>> {
    let mut raw = vec![0; g.record as usize];
    let mut pos = id.checked_mul(g.record).ok_or_else(invalid)?;
    let mut filled = 0;
    let mut run = 0;
    while filled < raw.len() {
        let r = runs.get(run).ok_or_else(invalid)?;
        let end = (r.vcn + r.clusters) * g.cluster;
        if pos >= end { run += 1; continue; }
        let off = r.lcn.ok_or_else(invalid)? * g.cluster + (pos - r.vcn * g.cluster);
        let n = (end - pos).min((raw.len() - filled) as u64) as usize;
        read_at(f, off, &mut raw[filled..filled + n])?;
        pos += n as u64;
        filled += n;
    }
    ntfs::fixup(&raw, g.sector as usize).ok_or_else(invalid)
}

fn copy_runs(f: &mut (impl Read + Seek), runs: &[ntfs::Run], cluster: u64, size: u64, image_len: u64) -> io::Result<Vec<u8>> {
    if size > 16 << 20 { return Err(invalid()); }
    let mut out = Vec::new();
    let data = ntfs::DataAttr { resident: None, runs: runs.to_vec(), size, initialized: size, start_vcn: 0, flags: 0 };
    ntfs::copy_data(f, &mut out, &data, cluster, image_len)?;
    Ok(out)
}

// A large volume can have a multi-hundred-MiB $Bitmap. Cache only a
// referenced logical page, including at the end of a fragmented bitmap.
fn assess_pages(bitmap: &mut (impl Read + Seek), size: u64, runs: &[ntfs::Run], clusters: u64) -> ntfs::Allocation {
    const PAGE: u64 = 4096;
    let mut page = [0; PAGE as usize];
    let mut cached = None;
    let mut valid = false;
    let mut budget = 4096usize;
    ntfs::assess_runs_with(runs, clusters, |byte| {
        if byte >= size { return None; }
        let base = byte - byte % PAGE;
        if cached != Some(base) {
            budget = budget.checked_sub(1)?;
            cached = Some(base);
            let n = (size - base).min(PAGE) as usize;
            valid = read_at(bitmap, base, &mut page[..n]).is_ok();
        }
        valid.then_some(page[(byte - base) as usize])
    })
}

fn ntfs_allocation(f: &mut (impl Read + Seek), mft: &[ntfs::Run], g: &ntfs::Geometry,
                   clusters: u64, image_len: u64, runs: &[ntfs::Run]) -> io::Result<ntfs::Allocation> {
    let rec = read_record(f, mft, g, 6)?;
    if u16at(&rec, 22) & 3 != 1 || u64at(&rec, 32) != 0 { return Err(invalid()); }
    let data = recover_ntfs_data(f, &rec, mft, g, clusters, image_len, 6)?;
    if data.flags != 0 || data.initialized != data.size || data.start_vcn != 0 ||
       data.runs.iter().any(|run| run.lcn.is_none()) {
        return Err(invalid());
    }
    if let Some(bitmap) = data.resident {
        return Ok(ntfs::assess_runs(&bitmap, runs, clusters));
    }
    let parts = ntfs_parts(0, &data, g.cluster, image_len)?;
    let mut bitmap = extents_payload(f, parts)?;
    Ok(assess_pages(&mut bitmap, data.size, runs, clusters))
}

fn extents_payload<R>(input: R, parts: Vec<(Option<u64>, u64)>) -> io::Result<crate::payload::Payload<R>> {
    crate::payload::Payload::extents(input, parts)
}

fn ntfs_parts(origin: u64, data: &ntfs::DataAttr, cluster: u64, image_len: u64) -> io::Result<Vec<(Option<u64>, u64)>> {
    if data.flags & 0x4001 != 0 { return Err(invalid()); }
    let mut parts = Vec::new();
    if data.initialized > data.size { return Err(invalid()); }
    let mut left = data.initialized;
    let mut expected_vcn = 0u64;
    for run in &data.runs {
        if left == 0 { break; }
        if run.vcn != expected_vcn { return Err(invalid()); }
        expected_vcn = expected_vcn.checked_add(run.clusters).ok_or_else(invalid)?;
        let bytes = run.clusters.checked_mul(cluster).ok_or_else(invalid)?;
        let take = left.min(bytes);
        let start = match run.lcn {
            Some(n) => {
                let vol = n.checked_mul(cluster).ok_or_else(invalid)?;
                if vol.checked_add(take).filter(|end| *end <= image_len).is_none() { return Err(invalid()); }
                Some(origin.checked_add(vol).ok_or_else(invalid)?)
            }
            None => None,
        };
        parts.push((start, take));
        left -= take;
    }
    if left > 0 { return Err(invalid()); }
    // Never expose stale physical bytes past the NTFS valid data length.
    if data.size > data.initialized {
        parts.push((None, data.size - data.initialized));
    }
    Ok(parts)
}

fn recover_ntfs_data(
    vol: &mut (impl Read + Seek), rec: &[u8], runs: &[ntfs::Run], g: &ntfs::Geometry,
    clusters: u64, image_len: u64, base: u64,
) -> io::Result<ntfs::DataAttr> {
    let (data, list_res, list_runs) = ntfs::record_data(rec, clusters).ok_or_else(invalid)?;
    let list = if let Some(v) = list_res {
        Some(v)
    } else if let Some((lr, size)) = list_runs {
        Some(copy_runs(vol, &lr, g.cluster, size, image_len)?)
    } else { None };
    if let Some(list) = list {
        let entries = ntfs::attribute_list(&list).ok_or_else(invalid)?;
        let mut parts = Vec::new();
        for e in entries {
            if e.kind != 0x80 || e.name_len != 0 { continue; }
            let host = if e.record == base { rec.to_vec() } else { read_record(vol, runs, g, e.record)? };
            let attr = if e.record == base {
                ntfs::record_data(&host, clusters).and_then(|v| v.0)
            } else {
                ntfs::extension_data(&host, base, clusters)
            }.ok_or_else(invalid)?;
            if attr.start_vcn != e.start_vcn && attr.resident.is_none() { return Err(invalid()); }
            parts.push(attr);
        }
        return ntfs::merge_data(&mut parts).ok_or_else(invalid);
    }
    data.ok_or_else(invalid)
}

pub fn ntfs(file: BlockSource, origin: u64, volume_len: u64, record: u64) -> io::Result<Recovered<BlockSource>> {
    let mut vol = Window::new(file.try_clone()?, origin, volume_len)?;
    let mut boot = [0u8; 512];
    read_at(&mut vol, 0, &mut boot)?;
    let g = ntfs_geometry(&mut vol, &boot, volume_len).ok_or_else(invalid)?;
    let clusters = u64at(&boot, 40) * g.sector / g.cluster;
    let (runs, bytes) = mft_map(&mut vol, &boot, &g)?;
    if record >= bytes / g.record { return Err(invalid()); }
    let rec = read_record(&mut vol, &runs, &g, record)?;
    let deleted = ntfs::deleted_record(&rec).ok_or_else(invalid)?;
    let name = deleted.names.first().map(|n| n.0.clone()).unwrap_or_else(|| format!("mft-{record}"));
    let data = recover_ntfs_data(&mut vol, &rec, &runs, &g, clusters, volume_len, record)?;

    let integrity = if data.resident.is_some() {
        "resident"
    } else {
        let allocation = ntfs_allocation(&mut vol, &runs, &g, clusters, volume_len, &data.runs)
            .unwrap_or(ntfs::Allocation::Unknown);
        ntfs::allocation_status(&allocation)
    };
    let payload = if let Some(v) = data.resident.clone() {
        crate::payload::Payload::resident(v)
    } else {
        extents_payload(file, ntfs_parts(origin, &data, g.cluster, volume_len)?)?
    };
    Ok(Recovered { fs: "NTFS", name, size: data.size, integrity, complete: payload.len() == data.size, payload })
}

fn load_fat(vol: &mut (impl Read + Seek), boot: &[u8], g: &exfat::Geometry) -> io::Result<Vec<u8>> {
    let active = (boot[106] & 1) as u64;
    if active >= boot[110] as u64 { return Err(invalid()); }
    let fat = (u32at(boot, 80) + active * u32at(boot, 84)) * g.sector;
    let bytes = u32at(boot, 84) * g.sector;
    if bytes > 64 << 20 { return Err(invalid()); }
    let mut table = vec![0; bytes as usize];
    read_at(vol, fat, &mut table)?;
    Ok(table)
}

fn load_exfat_bitmap(vol: &mut (impl Read + Seek), g: &exfat::Geometry, fat: &[u8]) -> Vec<u8> {
    let mut cluster = g.root;
    let mut dir = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    loop {
        if !seen.insert(cluster) || seen.len() > 1024 { return Vec::new(); }
        let Some(off) = g.offset(cluster) else { return Vec::new(); };
        let start = dir.len();
        dir.resize(start + g.cluster_bytes as usize, 0);
        if read_at(vol, off, &mut dir[start..]).is_err() { return Vec::new(); }
        if dir[start..].chunks_exact(32).any(|e| e[0] == 0) { break; }
        let i = (cluster as usize).saturating_mul(4);
        if i + 4 > fat.len() { break; }
        cluster = u32::from_le_bytes(fat[i..i + 4].try_into().unwrap()) as u64;
        if cluster >= 0xffff_fff8 { break; }
    }
    for e in dir.chunks_exact(32) {
        if e[0] == 0 { break; }
        if e[0] != 0x81 { continue; }
        let first = u32::from_le_bytes(e[20..24].try_into().unwrap()) as u64;
        let size = u64::from_le_bytes(e[24..32].try_into().unwrap());
        if size == 0 || size > 16 << 20 { return Vec::new(); }
        let mut left = size;
        let mut c = first;
        let mut out = Vec::new();
        let mut guard = 0;
        while left > 0 && guard < 65536 {
            let Some(off) = g.offset(c) else { return Vec::new(); };
            let take = left.min(g.cluster_bytes) as usize;
            let mut buf = vec![0; take];
            if read_at(vol, off, &mut buf).is_err() { return Vec::new(); }
            out.extend_from_slice(&buf);
            left -= take as u64;
            if e[1] & 2 != 0 { c += 1; } else {
                let i = (c as usize).saturating_mul(4);
                if i + 4 > fat.len() { return Vec::new(); }
                c = u32::from_le_bytes(fat[i..i + 4].try_into().unwrap()) as u64;
            }
            guard += 1;
        }
        return out;
    }
    Vec::new()
}

fn find_exfat(vol: &mut (impl Read + Seek), g: &exfat::Geometry, fat: &[u8], cluster: u64) -> io::Result<exfat::DeletedFile> {
    let mut pending = vec![(g.root, 0usize, false, None::<u64>, false)];
    let mut seen = std::collections::HashSet::new();
    let mut found = None;
    while let Some((mut cluster_at, depth, linear, mut remaining, unreachable)) = pending.pop() {
        let mut dir = Vec::new();
        loop {
            if !seen.insert(cluster_at) { return Err(invalid()); }
            let off = g.offset(cluster_at).ok_or_else(invalid)?;
            let count = remaining.unwrap_or(g.cluster_bytes).min(g.cluster_bytes);
            let start = dir.len();
            dir.resize(start + count as usize, 0);
            read_at(vol, off, &mut dir[start..])?;
            if dir[start..].chunks_exact(32).any(|e| e[0] == 0) { break; }
            if let Some(left) = remaining.as_mut() {
                *left -= count;
                if *left == 0 { break; }
            }
            if linear { cluster_at += 1; } else {
                let i = (cluster_at as usize) * 4;
                if i + 4 > fat.len() { return Err(invalid()); }
                cluster_at = u32::from_le_bytes(fat[i..i + 4].try_into().unwrap()) as u64;
                if cluster_at >= 0xffff_fff8 { break; }
            }
        }
        let mut pos = 0;
        while pos + 32 <= dir.len() {
            let start = pos;
            pos += 32;
            let live = dir[start] == 0x85;
            if !live && dir[start] != 5 { continue; }
            let n = dir[start + 1] as usize;
            if !(2..=18).contains(&n) || pos + n * 32 > dir.len() { continue; }
            let directory = dir[start + 4] & 16 != 0;
            let mut set = dir[start..pos + n * 32].to_vec();
            if set.chunks_exact(32).any(|e| (e[0] & 128 != 0) != live) { continue; }
            for entry in set.chunks_exact_mut(32) { entry[0] &= 127; }
            let Some(file) = exfat::deleted_files(&set, g).pop() else { continue; };
            pos += n * 32;
            if directory {
                if pending.len() >= 8192 || depth >= 32 { return Err(invalid()); }
                pending.push((file.first_cluster, depth + 1, file.contiguous_hint, Some(file.valid_size.max(file.size)), unreachable || !live));
            } else if (!live || unreachable) && file.first_cluster == cluster {
                if found.is_some() { return Err(invalid()); }
                found = Some(file);
            }
        }
    }
    found.ok_or_else(invalid)
}

pub fn exfat(file: BlockSource, origin: u64, volume_len: u64, first_cluster: u64) -> io::Result<Recovered<BlockSource>> {
    let mut vol = Window::new(file.try_clone()?, origin, volume_len)?;
    let mut boot = [0u8; 512];
    read_at(&mut vol, 0, &mut boot)?;
    let g = exfat::parse(&boot, volume_len).ok_or_else(invalid)?;
    let fat = load_fat(&mut vol, &boot, &g)?;
    let deleted = find_exfat(&mut vol, &g, &fat, first_cluster)?;
    let (nodes, end) = exfat::chain(&fat, &g, &deleted, 65536);
    let complete = end == exfat::ChainEnd::End && (deleted.size == 0 || !nodes.is_empty());
    let bitmap = load_exfat_bitmap(&mut vol, &g, &fat);
    let integrity = if !complete { "partial" } else { exfat::allocation_status(exfat::assess_chain(&bitmap, &g, &nodes)) };
    let mut parts = Vec::new();
    let mut left = deleted.valid_size;
    for n in &nodes {
        if left == 0 { break; }
        let off = origin + g.offset(*n).ok_or_else(invalid)?;
        let take = left.min(g.cluster_bytes);
        parts.push((Some(off), take));
        left -= take;
    }
    if left != 0 { return Err(invalid()); }
    if deleted.valid_size < deleted.size {
        parts.push((None, deleted.size - deleted.valid_size));
    }
    if deleted.size == 0 {
        return Ok(Recovered {
            fs: "exFAT", name: deleted.name, size: 0, integrity, complete: true,
            payload: crate::payload::Payload::resident(Vec::new()),
        });
    }
    if !complete { return Err(invalid()); }
    let payload = extents_payload(file, parts)?;
    Ok(Recovered { fs: "exFAT", name: deleted.name, size: deleted.size, integrity, complete, payload })
}

pub fn ext4(file: BlockSource, origin: u64, volume_len: u64, inode: u64) -> io::Result<Recovered<BlockSource>> {
    let mut vol = Window::new(file.try_clone()?, origin, volume_len)?;
    let (g, info, mapped, name, integrity) = crate::ext4_index::load_deleted(&mut vol, volume_len, inode)?;
    if info.size == 0 {
        return Ok(Recovered {
            fs: "ext4", name, size: 0, integrity, complete: true,
            payload: crate::payload::Payload::resident(Vec::new()),
        });
    }
    let mut parts = Vec::new();
    let mut left = info.size;
    let mut logical = 0u64;
    for block in &mapped {
        if left == 0 { break; }
        if block.logical != logical { return Err(invalid()); }
        let take = left.min(g.block_size);
        let start = if block.unwritten {
            None
        } else if let Some(phys) = block.physical {
            let vol_off = phys.checked_mul(g.block_size).ok_or_else(invalid)?;
            if vol_off.checked_add(take).filter(|end| *end <= volume_len).is_none() { return Err(invalid()); }
            Some(origin.checked_add(vol_off).ok_or_else(invalid)?)
        } else {
            None
        };
        parts.push((start, take));
        left -= take;
        logical += 1;
    }
    if left > 0 { return Err(invalid()); }
    let payload = extents_payload(file, parts)?;
    Ok(Recovered { fs: "ext4", name, size: info.size, integrity, complete: payload.len() == info.size, payload })
}

pub fn check(mut recovered: Recovered<BlockSource>, out: &mut impl Write) -> io::Result<()> {
    let mut sink = io::sink();
    let n = io::copy(&mut recovered.payload, &mut sink)?;
    if n != recovered.size { return Err(invalid()); }
    writeln!(out, "recovered\t{}\t{}\t{}\tintegrity={}\t{}",
        recovered.fs, recovered.name, recovered.size, recovered.integrity,
        if recovered.complete { "complete" } else { "partial" })?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn checks_allocation_at_far_end_of_eight_tib_volume() {
        // 2^31 4-KiB clusters. A small backing reader maps the final four
        // bitmap bytes, so a mistaken read of the prefix would fail.
        const CLUSTERS: u64 = 1 << 31;
        const SIZE: u64 = CLUSTERS / 8;
        let runs = [ntfs::Run { vcn: 0, lcn: Some(CLUSTERS - 9), clusters: 9 }];
        for (bytes, want) in [
            ([0,0,64,0], ntfs::Allocation::Free),
            ([0,0,128,0], ntfs::Allocation::Allocated),
            ([0,0,0,128], ntfs::Allocation::Allocated),
        ] {
            let mut bitmap = extents_payload(Cursor::new(bytes), vec![
                (Some(90_000), SIZE - 4096), (None, 4092), (Some(0), 4)
            ]).unwrap();
            assert_eq!(assess_pages(&mut bitmap, SIZE, &runs, CLUSTERS), want);
        }
        let mut truncated = Cursor::new([0; 32]);
        assert_eq!(assess_pages(&mut truncated, SIZE, &runs, CLUSTERS), ntfs::Allocation::Unknown);
    }

    #[test]
    fn initialized_length_masks_stale_disk_bytes_and_rejects_gaps() {
        let mut attr = ntfs::DataAttr { resident: None, size: 8, initialized: 3,
            start_vcn: 0, flags: 0, runs: vec![ntfs::Run { vcn: 0, lcn: Some(1), clusters: 2 }] };
        let parts = ntfs_parts(0, &attr, 4, 12).unwrap();
        let mut p = extents_payload(Cursor::new(b"----abcSTALE"), parts).unwrap();
        let mut bytes = Vec::new();
        p.read_to_end(&mut bytes).unwrap();
        assert_eq!(&bytes, b"abc\0\0\0\0\0");
        attr.runs[0].vcn = 1;
        assert!(ntfs_parts(0, &attr, 4, 12).is_err());
    }

    #[test]
    fn payload_reads_resident() {
        let mut p = crate::payload::Payload::<Cursor<Vec<u8>>>::resident(b"hello".to_vec());
        let mut out = Vec::new();
        p.read_to_end(&mut out).unwrap();
        assert_eq!(out, b"hello");
    }
}
