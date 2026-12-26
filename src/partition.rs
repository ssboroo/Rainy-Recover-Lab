//! Read-only MBR and GPT partition tables. Offsets are bytes from the image start.
use std::io::{self, Read, Seek, SeekFrom};

const MAX_PARTITIONS: usize = 128;
const MAX_EBR: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partition {
    pub index: u32,
    pub scheme: &'static str,
    pub kind: String,
    pub name: String,
    pub start_lba: u64,
    pub sectors: u64,
    pub start_bytes: u64,
    pub length_bytes: u64,
    pub bootable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub scheme: &'static str,
    pub sector: u64,
    pub partitions: Vec<Partition>,
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid or unsupported partition table")
}

fn u32at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
fn u64at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}

/// IEEE CRC-32 used by GPT headers and partition arrays.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn read_at(file: &mut (impl Read + Seek), offset: u64, buf: &mut [u8]) -> io::Result<()> {
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(buf)
}

fn mbr_signature(sector: &[u8]) -> bool {
    sector.len() >= 512 && sector[510] == 0x55 && sector[511] == 0xaa
}

fn looks_like_volume(boot: &[u8]) -> bool {
    boot.len() >= 512 && (
        &boot[3..11] == b"NTFS    " || &boot[3..11] == b"EXFAT   " || &boot[3..11] == b"MSDOS5.0"
            || (boot[510] == 0x55 && boot[511] == 0xaa && boot[82..90] == *b"FAT32   ")
    )
}

fn guid(bytes: &[u8]) -> String {
    format!(
        "{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        bytes[3], bytes[2], bytes[1], bytes[0], bytes[5], bytes[4], bytes[7], bytes[6],
        bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

fn utf16_name(raw: &[u8]) -> String {
    let units: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    String::from_utf16(&units).unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn push_part(out: &mut Vec<Partition>, scheme: &'static str, kind: String, name: String,
             start_lba: u64, sectors: u64, sector: u64, bootable: bool, image_len: u64) -> io::Result<()> {
    if sectors == 0 { return Ok(()); }
    let start = start_lba.checked_mul(sector).ok_or_else(invalid)?;
    let length = sectors.checked_mul(sector).ok_or_else(invalid)?;
    if start.checked_add(length).filter(|end| *end <= image_len).is_none() { return Err(invalid()); }
    if out.len() >= MAX_PARTITIONS { return Err(invalid()); }
    out.push(Partition {
        index: (out.len() as u32) + 1,
        scheme, kind, name, start_lba, sectors, start_bytes: start, length_bytes: length, bootable,
    });
    Ok(())
}

fn parse_mbr_entries(sector: &[u8]) -> Option<[(u8, u8, u32, u32); 4]> {
    if !mbr_signature(sector) { return None; }
    let mut entries = [(0u8, 0u8, 0u32, 0u32); 4];
    for (i, slot) in entries.iter_mut().enumerate() {
        let p = 446 + i * 16;
        *slot = (sector[p], sector[p + 4], u32at(sector, p + 8), u32at(sector, p + 12));
    }
    Some(entries)
}

fn protective(entries: &[(u8, u8, u32, u32); 4]) -> bool {
    entries.iter().any(|e| e.1 == 0xee && e.3 != 0)
}

fn extended(kind: u8) -> bool {
    matches!(kind, 0x05 | 0x0f | 0x85)
}

fn walk_ebr(
    file: &mut (impl Read + Seek), image_len: u64, sector: u64, ext_lba: u64, out: &mut Vec<Partition>,
) -> io::Result<()> {
    let mut current = ext_lba;
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..MAX_EBR {
        if !seen.insert(current) { return Err(invalid()); }
        let off = current.checked_mul(sector).ok_or_else(invalid)?;
        if off.checked_add(512).filter(|end| *end <= image_len).is_none() { return Err(invalid()); }
        let mut ebr = [0u8; 512];
        read_at(file, off, &mut ebr)?;
        let Some(entries) = parse_mbr_entries(&ebr) else { return Err(invalid()); };
        let logical = entries[0];
        if logical.1 != 0 && logical.3 != 0 && !extended(logical.1) {
            let start = current.checked_add(u64::from(logical.2)).ok_or_else(invalid)?;
            push_part(out, "EBR", format!("{:02X}", logical.1), String::new(),
                      start, u64::from(logical.3), sector, logical.0 == 0x80, image_len)?;
        }
        let next = entries[1];
        if next.1 == 0 || next.3 == 0 { return Ok(()); }
        if !extended(next.1) { return Err(invalid()); }
        current = ext_lba.checked_add(u64::from(next.2)).ok_or_else(invalid)?;
    }
    Err(invalid())
}

fn parse_mbr(file: &mut (impl Read + Seek), image_len: u64, sector: u64, boot: &[u8]) -> io::Result<Table> {
    let Some(entries) = parse_mbr_entries(boot) else { return Err(invalid()); };
    let mut partitions = Vec::new();
    for &(status, kind, start, count) in &entries {
        if kind == 0 || count == 0 { continue; }
        if extended(kind) {
            walk_ebr(file, image_len, sector, u64::from(start), &mut partitions)?;
            continue;
        }
        if kind == 0xee { continue; }
        push_part(&mut partitions, "MBR", format!("{kind:02X}"), String::new(),
                  u64::from(start), u64::from(count), sector, status == 0x80, image_len)?;
    }
    if partitions.is_empty() && !protective(&entries) { return Err(invalid()); }
    Ok(Table { scheme: "MBR", sector, partitions })
}

struct GptHeader {
    current: u64,
    backup: u64,
    entries_lba: u64,
    entries: u32,
    entry_size: u32,
    entries_crc: u32,
}

fn parse_gpt_header(raw: &[u8], expect_lba: u64, sector: u64, image_len: u64) -> Option<GptHeader> {
    if raw.len() < 92 || &raw[..8] != b"EFI PART" { return None; }
    let header_size = u32at(raw, 12) as usize;
    if !(92..=sector as usize).contains(&header_size) || header_size > raw.len() { return None; }
    let stored = u32at(raw, 16);
    let mut copy = raw[..header_size].to_vec();
    copy[16..20].fill(0);
    if crc32(&copy) != stored { return None; }
    let current = u64at(raw, 24);
    let backup = u64at(raw, 32);
    let first = u64at(raw, 40);
    let last = u64at(raw, 48);
    let entries_lba = u64at(raw, 72);
    let entries = u32at(raw, 80);
    let entry_size = u32at(raw, 84);
    let entries_crc = u32at(raw, 88);
    if current != expect_lba || first > last { return None; }
    if entries == 0 || entries > 128 || !(128..=1024).contains(&entry_size) || entry_size % 8 != 0 {
        return None;
    }
    let last_lba = image_len / sector;
    if last_lba == 0 || current >= last_lba || backup >= last_lba { return None; }
    Some(GptHeader { current, backup, entries_lba, entries, entry_size, entries_crc })
}

fn read_gpt_entries(
    file: &mut (impl Read + Seek), image_len: u64, sector: u64, header: &GptHeader,
) -> io::Result<Vec<u8>> {
    let bytes = u64::from(header.entries).checked_mul(u64::from(header.entry_size)).ok_or_else(invalid)?;
    if bytes > 128 * 1024 { return Err(invalid()); }
    let off = header.entries_lba.checked_mul(sector).ok_or_else(invalid)?;
    if off.checked_add(bytes).filter(|end| *end <= image_len).is_none() { return Err(invalid()); }
    let mut buf = vec![0u8; bytes as usize];
    read_at(file, off, &mut buf)?;
    if crc32(&buf) != header.entries_crc { return Err(invalid()); }
    Ok(buf)
}

fn gpt_partitions(entries: &[u8], header: &GptHeader, sector: u64, image_len: u64) -> io::Result<Vec<Partition>> {
    let mut out = Vec::new();
    let size = header.entry_size as usize;
    for i in 0..header.entries as usize {
        let e = &entries[i * size..(i + 1) * size];
        if e[..16].iter().all(|&b| b == 0) { continue; }
        let first = u64at(e, 32);
        let last = u64at(e, 40);
        if last < first { return Err(invalid()); }
        let sectors = last - first + 1;
        let name = if e.len() >= 72 { utf16_name(&e[56..e.len().min(128)]) } else { String::new() };
        push_part(&mut out, "GPT", guid(&e[..16]), name, first, sectors, sector, false, image_len)?;
    }
    Ok(out)
}

fn try_gpt(file: &mut (impl Read + Seek), image_len: u64, sector: u64) -> io::Result<Option<Table>> {
    if image_len < sector.saturating_mul(2) { return Ok(None); }
    let mut primary_raw = vec![0u8; sector as usize];
    if read_at(file, sector, &mut primary_raw).is_err() { return Ok(None); }
    let last_lba = image_len / sector - 1;
    let primary = parse_gpt_header(&primary_raw, 1, sector, image_len);
    let mut backup_raw = vec![0u8; sector as usize];
    let backup = if read_at(file, last_lba.saturating_mul(sector), &mut backup_raw).is_ok() {
        parse_gpt_header(&backup_raw, last_lba, sector, image_len)
    } else { None };
    let (header, source) = match (primary, backup) {
        (Some(p), Some(b)) if p.backup == b.current && b.backup == p.current => (p, "primary"),
        (Some(p), _) => (p, "primary"),
        (None, Some(b)) => (b, "backup"),
        (None, None) => return Ok(None),
    };
    let entries = match read_gpt_entries(file, image_len, sector, &header) {
        Ok(e) => e,
        Err(_) if source == "primary" => {
            let Some(b) = parse_gpt_header(&backup_raw, last_lba, sector, image_len) else { return Err(invalid()); };
            read_gpt_entries(file, image_len, sector, &b)?
        }
        Err(e) => return Err(e),
    };
    let partitions = gpt_partitions(&entries, &header, sector, image_len)?;
    Ok(Some(Table { scheme: "GPT", sector, partitions }))
}

fn detect_sector(file: &mut (impl Read + Seek), image_len: u64) -> io::Result<u64> {
    let mut boot = [0u8; 512];
    if image_len < 512 { return Err(invalid()); }
    read_at(file, 0, &mut boot)?;
    if !mbr_signature(&boot) { return Err(invalid()); }
    if image_len >= 4096 * 2 {
        let mut gpt = [0u8; 8];
        if read_at(file, 4096, &mut gpt).is_ok() && &gpt == b"EFI PART" {
            return Ok(4096);
        }
    }
    Ok(512)
}

/// Parse MBR (including extended) or GPT from a whole-disk image.
/// Volume images that start with a filesystem boot sector return an error.
pub fn scan(file: &mut (impl Read + Seek), image_len: u64) -> io::Result<Table> {
    let mut boot = [0u8; 512];
    if image_len < 512 { return Err(invalid()); }
    read_at(file, 0, &mut boot)?;
    if looks_like_volume(&boot) && parse_mbr_entries(&boot).is_none_or(|e| e.iter().all(|p| p.1 == 0)) {
        return Err(invalid());
    }
    let sector = detect_sector(file, image_len).or_else(|_| {
        if mbr_signature(&boot) { Ok(512) } else { Err(invalid()) }
    })?;
    if let Some(table) = try_gpt(file, image_len, sector)? {
        return Ok(table);
    }
    if sector != 512 {
        if let Some(table) = try_gpt(file, image_len, 512)? {
            return Ok(table);
        }
    }
    if parse_mbr_entries(&boot).is_some_and(|e| protective(&e)) {
        return Err(invalid());
    }
    parse_mbr(file, image_len, 512, &boot)
}

pub fn select(table: &Table, index: u32) -> io::Result<&Partition> {
    table.partitions.iter().find(|p| p.index == index).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "partition index not found")
    })
}

pub fn list(file: &mut (impl Read + Seek), image_len: u64, out: &mut impl io::Write) -> io::Result<()> {
    let table = scan(file, image_len)?;
    writeln!(out, "index\tscheme\ttype\tname\tstart_lba\tsectors\tstart_bytes\tlength_bytes")?;
    for p in &table.partitions {
        writeln!(out, "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            p.index, p.scheme, p.kind, p.name, p.start_lba, p.sectors, p.start_bytes, p.length_bytes)?;
    }
    out.flush()
}

/// Byte window over a whole-disk image so volume parsers can keep using offset 0.
pub struct Window<R> {
    inner: R,
    start: u64,
    len: u64,
    pos: u64,
}

impl<R> Window<R> {
    pub fn new(inner: R, start: u64, len: u64) -> io::Result<Self> {
        if len == 0 { return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty volume window")); }
        start.checked_add(len).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "volume window overflow"))?;
        Ok(Self { inner, start, len, pos: 0 })
    }
    pub fn len(&self) -> u64 { self.len }
    pub fn is_empty(&self) -> bool { self.len == 0 }
    pub fn origin(&self) -> u64 { self.start }
}

impl<R: Read + Seek> Read for Window<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.pos >= self.len { return Ok(0); }
        self.inner.seek(SeekFrom::Start(self.start + self.pos))?;
        let n = (self.len - self.pos).min(buf.len() as u64) as usize;
        let got = self.inner.read(&mut buf[..n])?;
        self.pos += got as u64;
        Ok(got)
    }
}

impl<R: Seek> Seek for Window<R> {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let next = match from {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::Current(n) => self.pos as i128 + n as i128,
            SeekFrom::End(n) => self.len as i128 + n as i128,
        };
        if next < 0 { return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek before window")); }
        self.pos = next as u64;
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn mbr_disk() -> Vec<u8> {
        let mut img = vec![0u8; 64 * 512];
        img[510] = 0x55; img[511] = 0xaa;
        img[446] = 0x80; img[450] = 0x0c;
        img[454..458].copy_from_slice(&8u32.to_le_bytes());
        img[458..462].copy_from_slice(&16u32.to_le_bytes());
        img
    }

    #[test]
    fn crc32_known() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn mbr_primary() {
        let img = mbr_disk();
        let table = scan(&mut Cursor::new(&img), img.len() as u64).unwrap();
        assert_eq!(table.scheme, "MBR");
        assert_eq!(table.partitions.len(), 1);
        assert_eq!(table.partitions[0].start_bytes, 8 * 512);
        assert_eq!(table.partitions[0].length_bytes, 16 * 512);
        assert!(table.partitions[0].bootable);
    }

    #[test]
    fn mbr_extended() {
        let mut img = vec![0u8; 80 * 512];
        img[510] = 0x55; img[511] = 0xaa;
        img[450] = 0x0f;
        img[454..458].copy_from_slice(&16u32.to_le_bytes());
        img[458..462].copy_from_slice(&48u32.to_le_bytes());
        let ebr = 16 * 512;
        img[ebr + 450] = 0x0b;
        img[ebr + 454..ebr + 458].copy_from_slice(&2u32.to_le_bytes());
        img[ebr + 458..ebr + 462].copy_from_slice(&10u32.to_le_bytes());
        img[ebr + 510] = 0x55; img[ebr + 511] = 0xaa;
        let table = scan(&mut Cursor::new(&img), img.len() as u64).unwrap();
        assert_eq!(table.partitions[0].scheme, "EBR");
        assert_eq!(table.partitions[0].start_lba, 18);
        assert_eq!(table.partitions[0].sectors, 10);
    }

    fn write_gpt(img: &mut [u8], sector: usize) {
        img[510] = 0x55; img[511] = 0xaa;
        img[450] = 0xee;
        img[454..458].copy_from_slice(&1u32.to_le_bytes());
        let last = (img.len() / sector - 1) as u32;
        img[458..462].copy_from_slice(&(last).to_le_bytes());
        let entries_lba = 2u64;
        let backup_entries = (img.len() / sector - 33) as u64;
        let mut entries = vec![0u8; 128 * 128];
        entries[0] = 0xa2; entries[1] = 0xa0; entries[2] = 0xd0; entries[3] = 0xeb;
        entries[4] = 0xe5; entries[5] = 0xb9; entries[6] = 0x33; entries[7] = 0x44;
        entries[8] = 0x87; entries[9] = 0xc0; entries[10] = 0x68; entries[11] = 0xb6;
        entries[12] = 0xb7; entries[13] = 0x26; entries[14] = 0x99; entries[15] = 0xc7;
        entries[32..40].copy_from_slice(&8u64.to_le_bytes());
        entries[40..48].copy_from_slice(&15u64.to_le_bytes());
        for (i, c) in "DATA".encode_utf16().enumerate() {
            entries[56 + i * 2..58 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        let array_crc = crc32(&entries);
        img[entries_lba as usize * sector..entries_lba as usize * sector + entries.len()].copy_from_slice(&entries);
        img[backup_entries as usize * sector..backup_entries as usize * sector + entries.len()].copy_from_slice(&entries);
        let mut header = vec![0u8; 92];
        header[..8].copy_from_slice(b"EFI PART");
        header[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes());
        header[12..16].copy_from_slice(&92u32.to_le_bytes());
        header[24..32].copy_from_slice(&1u64.to_le_bytes());
        header[32..40].copy_from_slice(&(last as u64).to_le_bytes());
        header[40..48].copy_from_slice(&8u64.to_le_bytes());
        header[48..56].copy_from_slice(&((img.len() / sector - 3) as u64).to_le_bytes());
        header[72..80].copy_from_slice(&entries_lba.to_le_bytes());
        header[80..84].copy_from_slice(&128u32.to_le_bytes());
        header[84..88].copy_from_slice(&128u32.to_le_bytes());
        header[88..92].copy_from_slice(&array_crc.to_le_bytes());
        let crc = crc32(&header);
        header[16..20].copy_from_slice(&crc.to_le_bytes());
        img[sector..sector + 92].copy_from_slice(&header);
        header[24..32].copy_from_slice(&(last as u64).to_le_bytes());
        header[32..40].copy_from_slice(&1u64.to_le_bytes());
        header[72..80].copy_from_slice(&backup_entries.to_le_bytes());
        header[16..20].fill(0);
        let crc = crc32(&header);
        header[16..20].copy_from_slice(&crc.to_le_bytes());
        let backup_off = last as usize * sector;
        img[backup_off..backup_off + 92].copy_from_slice(&header);
    }

    #[test]
    fn gpt_primary_and_crc() {
        let mut img = vec![0u8; 128 * 512];
        write_gpt(&mut img, 512);
        let table = scan(&mut Cursor::new(&img), img.len() as u64).unwrap();
        assert_eq!(table.scheme, "GPT");
        assert_eq!(table.partitions[0].name, "DATA");
        assert_eq!(table.partitions[0].start_bytes, 8 * 512);
        assert_eq!(table.partitions[0].length_bytes, 8 * 512);
        img[512 + 16] ^= 1;
        assert!(scan(&mut Cursor::new(&img), img.len() as u64).is_ok());
        img[127 * 512 + 16] ^= 1;
        img[2 * 512] ^= 1;
        assert!(scan(&mut Cursor::new(&img), img.len() as u64).is_err());
    }

    #[test]
    fn window_reads_relative() {
        let data = b"xxxxHELLOyyyy";
        let mut w = Window::new(Cursor::new(&data[..]), 4, 5).unwrap();
        let mut buf = [0u8; 5];
        w.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"HELLO");
        w.seek(SeekFrom::Start(1)).unwrap();
        let mut one = [0u8; 1];
        w.read_exact(&mut one).unwrap();
        assert_eq!(one[0], b'E');
    }
}
