//! SQLite header, page size and declared page-count extent.
use std::io::{self, Read, Seek, SeekFrom};

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid SQLite or budget exceeded")
}

pub fn page_size(h: &[u8]) -> Option<u32> {
    if h.len() < 100 || &h[..16] != b"SQLite format 3\0" {
        return None;
    }
    let raw = u16::from_be_bytes([h[16], h[17]]);
    let page_size = if raw == 1 { 65536 } else { raw as u32 };
    if !(512..=65536).contains(&page_size) || !page_size.is_power_of_two() || page_size - (h[20] as u32) < 480 {
        return None;
    }
    if !matches!(h[18], 1 | 2) || !matches!(h[19], 1 | 2) || h[21..24] != [64, 32, 32] {
        return None;
    }
    Some(page_size)
}

pub fn extent(r: &mut (impl Read + Seek), base: u64, limit: u64) -> io::Result<u64> {
    if limit < 100 {
        return Err(bad());
    }
    r.seek(SeekFrom::Start(base))?;
    let mut h = [0u8; 100];
    r.read_exact(&mut h)?;
    let page = page_size(&h).ok_or_else(bad)? as u64;
    let declared = u32::from_be_bytes(h[28..32].try_into().unwrap()) as u64;
    let pages = if declared > 0 { declared } else { limit / page };
    if pages == 0 {
        return Err(bad());
    }
    let size = pages.checked_mul(page).ok_or_else(bad)?;
    if size > limit || size < page {
        return Err(bad());
    }
    // Page 1 btree header sits immediately after the 100-byte file header.
    r.seek(SeekFrom::Start(base + 100))?;
    let mut kind = [0u8; 1];
    r.read_exact(&mut kind)?;
    if !matches!(kind[0], 0x02 | 0x05 | 0x0a | 0x0d | 0x00) {
        return Err(bad());
    }
    r.seek(SeekFrom::Start(base + size - 1))?;
    r.read_exact(&mut [0])?;
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn fixture(pages: u32) -> Vec<u8> {
        let mut b = vec![0u8; 4096 * pages as usize];
        b[..16].copy_from_slice(b"SQLite format 3\0");
        b[16] = 16; // 4096
        b[18] = 1;
        b[19] = 1;
        b[21..24].copy_from_slice(&[64, 32, 32]);
        b[28..32].copy_from_slice(&pages.to_be_bytes());
        b[100] = 0x0d;
        b
    }
    #[test]
    fn declared_pages() {
        let mut b = fixture(2);
        b.extend_from_slice(&[9; 10]);
        assert_eq!(extent(&mut Cursor::new(&b), 0, b.len() as u64).unwrap(), 8192);
        b[16] = 3;
        assert!(extent(&mut Cursor::new(&b), 0, b.len() as u64).is_err());
    }
}
