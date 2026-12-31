//! Read-only `$UsnJrnl:$J` history. Names are evidence, not host paths.
use rainy_recover::{ntfs, partition::Window};
use crate::source::BlockSource;
use std::io::{self, Read, Seek, SeekFrom, Write};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid or missing NTFS USN journal")
}
fn u16at(b: &[u8], i: usize) -> u16 { u16::from_le_bytes([b[i], b[i + 1]]) }
fn u32at(b: &[u8], i: usize) -> u64 { u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as u64 }
fn u64at(b: &[u8], i: usize) -> u64 { u64::from_le_bytes(b[i..i + 8].try_into().unwrap()) }
fn read_at(f: &mut (impl Read + Seek), off: u64, b: &mut [u8]) -> io::Result<()> {
    f.seek(SeekFrom::Start(off))?;
    f.read_exact(b)
}

fn mapping(record: &[u8], clusters: u64, g: &ntfs::Geometry) -> Option<(Vec<ntfs::Run>, u64)> {
    if u16at(record, 22) & 1 == 0 || u64at(record, 32) != 0 { return None; }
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
        let bytes = u64at(a, 48);
        if runs.first()?.lcn?.checked_mul(g.cluster)? != g.mft ||
            end != u64at(a, 24).checked_add(1)? || bytes > end.checked_mul(g.cluster)? ||
            bytes < 6 * g.record || bytes % g.record != 0 || u64at(a, 56) != bytes ||
            runs.iter().any(|r| r.lcn.is_none()) { return None; }
        result = Some((runs, bytes));
    }
    None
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

fn record_names(rec: &[u8]) -> Vec<String> {
    ntfs::file_names(rec).unwrap_or_default()
        .into_iter()
        .map(|(n, _)| n)
        .collect()
}

fn load_stream(vol: &mut (impl Read + Seek), data: &ntfs::DataAttr, cluster: u64, image_len: u64) -> io::Result<Vec<u8>> {
    if data.size > 32 << 20 { return Err(invalid()); }
    let mut out = Vec::new();
    ntfs::copy_data(vol, &mut out, data, cluster, image_len)?;
    Ok(out)
}

pub fn list(file: BlockSource, origin: u64, volume_len: u64, out: &mut impl Write) -> io::Result<()> {
    let mut vol = Window::new(file, origin, volume_len)?;
    let mut boot = [0u8; 512];
    read_at(&mut vol, 0, &mut boot)?;
    let g = crate::fs_recover::ntfs_geometry(&mut vol, &boot, volume_len).ok_or_else(invalid)?;
    let clusters = u64at(&boot, 40) * g.sector / g.cluster;
    let mut raw = vec![0; g.record as usize];
    read_at(&mut vol, g.mft, &mut raw)?;
    let first = ntfs::fixup(&raw, g.sector as usize).ok_or_else(invalid)?;
    let (runs, bytes) = mapping(&first, clusters, &g).ok_or_else(invalid)?;
    if bytes > 512 << 20 { return Err(invalid()); }
    let mut journal = None;
    for id in 0..bytes / g.record {
        let Ok(rec) = read_record(&mut vol, &runs, &g, id) else { continue; };
        if record_names(&rec).iter().any(|n| n == "$UsnJrnl") {
            journal = Some(rec);
            break;
        }
    }
    let rec = journal.ok_or_else(invalid)?;
    let data = ntfs::named_data(&rec, "$J", clusters).ok_or_else(invalid)?;
    let stream = if let Some(v) = data.resident.clone() { v } else { load_stream(&mut vol, &data, g.cluster, volume_len)? };
    writeln!(out, "usn\ttimestamp\treason\tmft\tparent\tname")?;
    let mut pos = 0usize;
    let mut rows = 0usize;
    while pos + 60 <= stream.len() {
        if stream[pos..].iter().all(|&b| b == 0) { break; }
        let Some((rec, n)) = ntfs::usn_record(&stream[pos..]) else {
            pos += 8;
            continue;
        };
        if rec.reason & (0x0000_0200 | 0x0000_1000 | 0x0000_2000 | 0x0000_0100) != 0 {
            writeln!(out, "{}\t{}\t{}\t{}\t{}\t{}",
                rec.usn, rec.timestamp, ntfs::usn_reason_label(rec.reason),
                rec.file_ref & 0xffff_ffff_ffff, rec.parent_ref & 0xffff_ffff_ffff, rec.name)?;
            rows += 1;
            if rows >= 100000 { break; }
        }
        pos += n.max(8);
    }
    out.flush()
}
