//! BMP header and declared-size extent validation.
use std::io::{self, Read, Seek, SeekFrom};

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid BMP or budget exceeded")
}

pub fn header_plausible(b: &[u8]) -> bool {
    if b.len() < 26 || !b.starts_with(b"BM") {
        return false;
    }
    let size = u32::from_le_bytes(b[2..6].try_into().unwrap());
    let off = u32::from_le_bytes(b[10..14].try_into().unwrap());
    let dib = u32::from_le_bytes(b[14..18].try_into().unwrap());
    size >= 26 && off >= 26 && off <= size && matches!(dib, 12 | 40 | 52 | 56 | 64 | 108 | 124)
}

pub fn extent(r: &mut (impl Read + Seek), base: u64, limit: u64) -> io::Result<u64> {
    if limit < 26 {
        return Err(bad());
    }
    r.seek(SeekFrom::Start(base))?;
    let mut h = [0u8; 54];
    let want = 54.min(limit as usize);
    r.read_exact(&mut h[..want])?;
    if !h.starts_with(b"BM") {
        return Err(bad());
    }
    let size = u32::from_le_bytes(h[2..6].try_into().unwrap()) as u64;
    let reserved = u32::from_le_bytes(h[6..10].try_into().unwrap());
    let off = u32::from_le_bytes(h[10..14].try_into().unwrap()) as u64;
    if reserved != 0 || size < 26 || size > limit || off < 26 || off > size {
        return Err(bad());
    }
    let dib = u32::from_le_bytes(h[14..18].try_into().unwrap());
    if !matches!(dib, 12 | 40 | 52 | 56 | 64 | 108 | 124) || 14 + dib as u64 > size {
        return Err(bad());
    }
    if dib == 12 {
        if want < 26 {
            return Err(bad());
        }
        let w = u16::from_le_bytes(h[18..20].try_into().unwrap());
        let ht = u16::from_le_bytes(h[20..22].try_into().unwrap());
        let planes = u16::from_le_bytes(h[22..24].try_into().unwrap());
        let bpp = u16::from_le_bytes(h[24..26].try_into().unwrap());
        if w == 0 || ht == 0 || planes != 1 || !matches!(bpp, 1 | 4 | 8 | 24) {
            return Err(bad());
        }
    } else {
        if want < 34 {
            return Err(bad());
        }
        let w = i32::from_le_bytes(h[18..22].try_into().unwrap());
        let ht = i32::from_le_bytes(h[22..26].try_into().unwrap());
        let planes = u16::from_le_bytes(h[26..28].try_into().unwrap());
        let bpp = u16::from_le_bytes(h[28..30].try_into().unwrap());
        if w <= 0 || ht == 0 || ht == i32::MIN || planes != 1 || !matches!(bpp, 1 | 4 | 8 | 16 | 24 | 32) {
            return Err(bad());
        }
    }
    r.seek(SeekFrom::Start(base + size - 1))?;
    r.read_exact(&mut [0])?;
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn fixture() -> Vec<u8> {
        let mut b = vec![0u8; 58];
        b[..2].copy_from_slice(b"BM");
        b[2..6].copy_from_slice(&58u32.to_le_bytes());
        b[10] = 54;
        b[14] = 40;
        b[18] = 1;
        b[22] = 1;
        b[26] = 1;
        b[28] = 24;
        b[34..38].copy_from_slice(&4u32.to_le_bytes());
        b
    }
    #[test]
    fn declared_size() {
        let mut b = fixture();
        b.extend_from_slice(b"tail");
        assert_eq!(extent(&mut Cursor::new(&b), 0, 80).unwrap(), 58);
        b[18] = 0;
        assert!(extent(&mut Cursor::new(&b), 0, 80).is_err());
    }
}
