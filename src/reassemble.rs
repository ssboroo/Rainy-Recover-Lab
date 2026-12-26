//! Structural fragment reconstruction without a user-supplied map.
use crate::carve;
use std::io::{self, Read, Seek, SeekFrom};

const MAX_FRAGMENTS: usize = 32;
const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_CANDIDATES: usize = 8192;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fragment {
    pub offset: u64,
    pub length: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reassembly {
    pub kind: String,
    pub fragments: Vec<Fragment>,
    pub length: u64,
    pub confidence: u8,
    pub integrity: &'static str,
    pub map: String,
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

fn map_of(parts: &[Fragment]) -> String {
    parts
        .iter()
        .map(|p| format!("{}:{}", p.offset, p.length))
        .collect::<Vec<_>>()
        .join(",")
}

fn read_at(r: &mut (impl Read + Seek), offset: u64, length: u64) -> io::Result<Vec<u8>> {
    r.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; length as usize];
    r.read_exact(&mut buf)?;
    Ok(buf)
}

pub fn png_prefix(data: &[u8]) -> bool {
    const MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";
    if data.len() < 8 {
        return MAGIC.starts_with(data);
    }
    if !data.starts_with(MAGIC) {
        return false;
    }
    let mut i = 8usize;
    let mut first = true;
    let mut idat = false;
    while i + 8 <= data.len() {
        let len = u32::from_be_bytes(data[i..i + 4].try_into().unwrap()) as usize;
        let kind = &data[i + 4..i + 8];
        if len > 0x7fffffff || !kind.iter().all(u8::is_ascii_alphabetic) || !kind[2].is_ascii_uppercase() {
            return false;
        }
        if first && (kind != b"IHDR" || len != 13) {
            return false;
        }
        if i + 12 + len > data.len() {
            return true;
        }
        let mut c = crc32(!0, kind);
        c = crc32(c, &data[i + 8..i + 8 + len]);
        let stored = u32::from_be_bytes(data[i + 8 + len..i + 12 + len].try_into().unwrap());
        if !c != stored {
            return false;
        }
        if kind == b"IDAT" {
            idat = true;
        }
        if kind == b"IEND" {
            return len == 0 && idat && i + 12 == data.len();
        }
        i += 12 + len;
        first = false;
    }
    true
}

fn crc32(mut c: u32, bytes: &[u8]) -> u32 {
    for &b in bytes {
        c ^= b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(c & 1));
        }
    }
    c
}

pub fn jpeg_prefix(data: &[u8]) -> bool {
    if data.is_empty() {
        return true;
    }
    if data[0] != 0xff {
        return false;
    }
    if data.len() == 1 {
        return true;
    }
    if data[1] != 0xd8 {
        return false;
    }
    let mut i = 2usize;
    let mut entropy = false;
    let mut frame = false;
    let mut scan = false;
    while i < data.len() {
        if entropy {
            while i < data.len() && data[i] != 0xff {
                i += 1;
            }
            if i >= data.len() {
                return true;
            }
        } else if data[i] != 0xff {
            return false;
        }
        while i < data.len() && data[i] == 0xff {
            i += 1;
        }
        if i >= data.len() {
            return true;
        }
        let m = data[i];
        i += 1;
        if entropy && (m == 0 || (208..=215).contains(&m)) {
            continue;
        }
        entropy = false;
        match m {
            0xd9 => return frame && scan && i == data.len(),
            0x00 | 0xd8 | 0xd0..=0xd7 => return false,
            0x01 => continue,
            _ => {}
        }
        if i + 2 > data.len() {
            return true;
        }
        let len = u16::from_be_bytes([data[i], data[i + 1]]) as usize;
        if len < 2 {
            return false;
        }
        if matches!(m, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            if len < 11 {
                return false;
            }
            frame = true;
        }
        if m == 0xda {
            if !frame || len < 8 {
                return false;
            }
            scan = true;
            entropy = true;
        }
        if i + len > data.len() {
            return true;
        }
        i += len;
    }
    frame || data.len() < 4
}

pub fn zip_prefix(data: &[u8]) -> bool {
    if data.len() < 4 {
        return b"PK\x03\x04".starts_with(data);
    }
    let mut p = 0usize;
    let mut locals = 0usize;
    while p + 4 <= data.len() {
        let sig = &data[p..p + 4];
        if sig == b"PK\x01\x02" || sig == b"PK\x05\x06" {
            return locals > 0;
        }
        if sig != b"PK\x03\x04" {
            return false;
        }
        if p + 30 > data.len() {
            return true;
        }
        let flags = u16::from_le_bytes([data[p + 6], data[p + 7]]);
        if flags & 9 != 0 {
            return false;
        }
        let size = u32::from_le_bytes(data[p + 18..p + 22].try_into().unwrap()) as usize;
        let n = u16::from_le_bytes([data[p + 26], data[p + 27]]) as usize;
        let extra = u16::from_le_bytes([data[p + 28], data[p + 29]]) as usize;
        let next = match (p + 30 + n + extra).checked_add(size) {
            Some(v) => v,
            None => return false,
        };
        if next > data.len() {
            return true;
        }
        locals += 1;
        p = next;
        if locals > 65534 {
            return false;
        }
    }
    locals > 0 || data.starts_with(b"PK\x03\x04")
}

fn complete(kind: &str, data: &[u8]) -> bool {
    carve::extent_bytes(kind, data)
        .ok()
        .is_some_and(|n| n > 0 && n <= data.len() as u64)
}

fn overlaps(parts: &[Fragment], offset: u64, length: u64) -> bool {
    parts
        .iter()
        .any(|p| p.offset < offset + length && offset < p.offset + p.length)
}

pub fn reassemble(
    r: &mut (impl Read + Seek),
    image_size: u64,
    kind: &str,
    start: u64,
    cluster: u64,
) -> io::Result<Reassembly> {
    if !matches!(cluster, 512 | 4096) || start >= image_size {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid reassembly parameters"));
    }
    let kind_c = carve::canonical(kind).to_string();
    if !matches!(
        kind_c.as_str(),
        "PNG" | "JPEG" | "ZIP" | "DOCX" | "XLSX" | "PPTX" | "PDF" | "MP4" | "MOV"
    ) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "smart reassembly supports PNG, JPEG, ZIP/OOXML, PDF and MP4/MOV",
        ));
    }
    let limit = (image_size - start).min(MAX_BYTES);
    if let Ok(n) = carve::extent(r, &kind_c, start, limit) {
        if n > 0 {
            let fragments = vec![Fragment {
                offset: start,
                length: n,
            }];
            return Ok(Reassembly {
                kind: kind_c,
                map: map_of(&fragments),
                fragments,
                length: n,
                confidence: 100,
                integrity: "contiguous",
            });
        }
    }

    let first = (cluster - (start % cluster)).min(image_size - start).min(MAX_BYTES);
    let mut assembled = read_at(r, start, first)?;
    let mut fragments = vec![Fragment {
        offset: start,
        length: first,
    }];
    let mut visits = 0usize;
    if dfs(
        r,
        image_size,
        &kind_c,
        cluster,
        &mut assembled,
        &mut fragments,
        &mut visits,
    )? {
        let n = carve::extent_bytes(&kind_c, &assembled)?;
        assembled.truncate(n as usize);
        let prefix: u64 = fragments[..fragments.len() - 1].iter().map(|p| p.length).sum();
        if let Some(last) = fragments.last_mut() {
            last.length = assembled.len() as u64 - prefix;
        }
        let length = assembled.len() as u64;
        let confidence = if fragments.len() == 1 {
            95
        } else {
            80u8.saturating_sub(fragments.len() as u8)
        };
        return Ok(Reassembly {
            kind: kind_c,
            map: map_of(&fragments),
            fragments,
            length,
            confidence: confidence.max(50),
            integrity: "reassembled",
        });
    }
    Err(bad("no structurally valid continuation cluster"))
}

fn nearby_clusters(cursor: u64, cluster: u64, size: u64) -> Vec<(u64, u64)> {
    let mut candidates = Vec::with_capacity(MAX_CANDIDATES);
    let mut right = (cursor < size).then_some(cursor);
    let mut left = cursor.checked_sub(1).map(|n| n - n % cluster);
    while candidates.len() < MAX_CANDIDATES && (right.is_some() || left.is_some()) {
        // Prefer sequential reads, then walk out in both directions.
        if let Some(offset) = right {
            candidates.push((offset, cluster.min(size - offset)));
            right = offset.checked_add(cluster).filter(|&next| next < size);
        }
        if let Some(offset) = left {
            if candidates.len() == MAX_CANDIDATES { break; }
            candidates.push((offset, cluster.min(size - offset)));
            left = offset.checked_sub(cluster);
        }
    }
    candidates
}

fn dfs(
    r: &mut (impl Read + Seek),
    image_size: u64,
    kind: &str,
    cluster: u64,
    assembled: &mut Vec<u8>,
    fragments: &mut Vec<Fragment>,
    visits: &mut usize,
) -> io::Result<bool> {
    if complete(kind, assembled) {
        return Ok(true);
    }
    if fragments.len() >= MAX_FRAGMENTS || assembled.len() as u64 >= MAX_BYTES || *visits >= MAX_CANDIDATES * 4 {
        return Ok(false);
    }
    let cursor = fragments
        .last()
        .map(|p| p.offset + p.length)
        .unwrap_or(0);
    // Look near the end of this fragment. Sampling the start of the disk
    // misses even close neighbours once a file lies beyond the first few MiB.
    let candidates = nearby_clusters(cursor, cluster, image_size);
    let mut pending = Vec::new();
    for (off, take) in candidates {
        if *visits >= MAX_CANDIDATES * 4 { break; }
        if take == 0 || overlaps(fragments, off, take) || assembled.len() as u64 + take > MAX_BYTES {
            continue;
        }
        *visits += 1;
        let piece = read_at(r, off, take)?;
        let previous = assembled.len();
        assembled.extend_from_slice(&piece);
        if complete(kind, assembled) {
            fragments.push(Fragment {
                offset: off,
                length: take,
            });
            return Ok(true);
        }
        let plausible = carve::prefix_plausible(kind, assembled);
        assembled.truncate(previous);
        if plausible {
            // Avoid retaining up to 8192 full clusters at each recursion level.
            pending.push((off, take));
        }
    }
    for (off, take) in pending {
        if *visits >= MAX_CANDIDATES * 4 { break; }
        let piece = read_at(r, off, take)?;
        let old = assembled.len();
        assembled.extend_from_slice(&piece);
        fragments.push(Fragment {
            offset: off,
            length: take,
        });
        if dfs(r, image_size, kind, cluster, assembled, fragments, visits)? {
            return Ok(true);
        }
        fragments.pop();
        assembled.truncate(old);
    }
    Ok(false)
}

pub fn assemble_bytes(r: &mut (impl Read + Seek), parts: &[Fragment]) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    for p in parts {
        out.extend(read_at(r, p.offset, p.length)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn bounded_neighbours_near_8tb_and_eof() {
        let limit = 8_000_000_000_000u64;
        for unit in [512, 4096] {
            let origin = limit - 16 * unit;
            let offsets = nearby_clusters(origin, unit, limit);
            assert_eq!(offsets.len(), MAX_CANDIDATES);
            assert_eq!(&offsets[..3], &[(origin, unit), (origin - unit, unit), (origin + unit, unit)]);
            assert!(offsets.iter().all(|&(off, n)| n > 0 && off + n <= limit));
            let tail = nearby_clusters(limit + 17, unit, limit + 17);
            assert_eq!(tail[0], (limit, 17));
            assert_eq!(nearby_clusters(0, unit, 8), vec![(0, 8)]);
        }
    }

    fn png_fixture() -> Vec<u8> {
        fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            let mut c = crc32(!0, kind);
            c = crc32(c, data);
            out.extend_from_slice(&(!c).to_be_bytes());
        }
        let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
        chunk(&mut b, b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
        chunk(&mut b, b"IDAT", &[1, 2, 3, 4, 5, 6, 7, 8]);
        chunk(&mut b, b"IEND", &[]);
        b
    }

    #[test]
    fn png_two_fragments() {
        let mut png = png_fixture();
        png.splice(33..33, std::iter::repeat(7u8).take(600));
        // Rebuild a valid PNG with a large IDAT so the file crosses a cluster boundary.
        png = {
            fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
                out.extend_from_slice(&(data.len() as u32).to_be_bytes());
                out.extend_from_slice(kind);
                out.extend_from_slice(data);
                let mut c = crc32(!0, kind);
                c = crc32(c, data);
                out.extend_from_slice(&(!c).to_be_bytes());
            }
            let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
            chunk(&mut b, b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
            chunk(&mut b, b"IDAT", &vec![9u8; 600]);
            chunk(&mut b, b"IEND", &[]);
            b
        };
        let mut image = vec![0xA5u8; 512 * 6];
        image[512..512 + 512].copy_from_slice(&png[..512]);
        image[512 * 3..512 * 3 + (png.len() - 512)].copy_from_slice(&png[512..]);
        image[512 * 2..512 * 2 + 16].copy_from_slice(b"NOISE-NOISE-NOIS");
        let mut cur = Cursor::new(image);
        let got = reassemble(&mut cur, 512 * 6, "PNG", 512, 512).unwrap();
        let bytes = assemble_bytes(&mut cur, &got.fragments).unwrap();
        assert_eq!(&bytes[..png.len()], png.as_slice());
        assert_eq!(crate::sha256::sha256(&bytes[..png.len()]), crate::sha256::sha256(&png));
        assert!(got.fragments.len() >= 2);
    }
}
