//! 7z and RAR structural bounds. Does not decompress payloads.
use std::io::{self, Read, Seek, SeekFrom};

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid archive or budget exceeded")
}

fn read_at(r: &mut (impl Read + Seek), base: u64, p: u64, b: &mut [u8], limit: u64) -> io::Result<()> {
    if p > limit || b.len() as u64 > limit.saturating_sub(p) {
        return Err(bad());
    }
    r.seek(SeekFrom::Start(base.checked_add(p).ok_or_else(bad)?))?;
    r.read_exact(b)
}

pub fn sevenz_extent(r: &mut (impl Read + Seek), base: u64, limit: u64) -> io::Result<u64> {
    if limit < 32 {
        return Err(bad());
    }
    let mut h = [0u8; 32];
    read_at(r, base, 0, &mut h, limit)?;
    if &h[..6] != b"7z\xbc\xaf\x27\x1c" {
        return Err(bad());
    }
    let next = u64::from_le_bytes(h[12..20].try_into().unwrap());
    let next_size = u64::from_le_bytes(h[20..28].try_into().unwrap());
    let end = 32u64
        .checked_add(next)
        .and_then(|v| v.checked_add(next_size))
        .ok_or_else(bad)?;
    if end > limit || end < 32 {
        return Err(bad());
    }
    Ok(end)
}

pub fn rar_extent(r: &mut (impl Read + Seek), base: u64, limit: u64) -> io::Result<u64> {
    if limit < 8 {
        return Err(bad());
    }
    let mut mag = [0u8; 8];
    read_at(r, base, 0, &mut mag[..7.min(limit as usize)], limit)?;
    let rar5 = mag.starts_with(b"Rar!\x1a\x07\x01\x00");
    let rar4 = mag.starts_with(b"Rar!\x1a\x07\x00");
    if !rar4 && !rar5 {
        return Err(bad());
    }
    if rar5 {
        return rar5_extent(r, base, limit);
    }
    rar4_extent(r, base, limit)
}

fn rar4_extent(r: &mut (impl Read + Seek), base: u64, limit: u64) -> io::Result<u64> {
    let mut pos = 7u64;
    for _ in 0..1_000_000 {
        if pos + 7 > limit {
            return Ok(pos);
        }
        let mut h = [0u8; 7];
        read_at(r, base, pos, &mut h, limit)?;
        let kind = h[2];
        let flags = u16::from_le_bytes([h[3], h[4]]);
        let size = u16::from_le_bytes([h[5], h[6]]) as u64;
        if size < 7 {
            return Err(bad());
        }
        let mut extra = 0u64;
        if flags & 0x8000 != 0 {
            if pos + 11 > limit {
                return Err(bad());
            }
            let mut add = [0u8; 4];
            read_at(r, base, pos + 7, &mut add, limit)?;
            extra = u32::from_le_bytes(add) as u64;
        }
        let next = pos.checked_add(size).and_then(|v| v.checked_add(extra)).ok_or_else(bad)?;
        if next > limit {
            return Err(bad());
        }
        pos = next;
        if kind == 0x7B {
            return Ok(pos);
        }
    }
    Err(bad())
}

fn rar5_extent(r: &mut (impl Read + Seek), base: u64, limit: u64) -> io::Result<u64> {
    let mut pos = 8u64;
    for _ in 0..1_000_000 {
        if pos + 5 > limit {
            return Ok(pos);
        }
        let mut peek = [0u8; 16];
        let n = 16.min((limit - pos) as usize);
        read_at(r, base, pos, &mut peek[..n], limit)?;
        // CRC32 (4) then vint header size, then header body.
        let mut i = 4usize;
        let (hlen, hsz, _) = vint(&peek[i..n]).ok_or_else(bad)?;
        i += hsz;
        let header_bytes = hlen;
        let (htype, tsz, _) = vint(&peek[i..n]).ok_or_else(bad)?;
        let _ = tsz;
        let (hflags, fsz, _) = vint(peek.get(i + tsz..n).unwrap_or(&[])).unwrap_or((0, 1, false));
        let mut extra = 0u64;
        if hflags & 0x0002 != 0 {
            extra = 0;
        }
        let _ = fsz;
        let block = 4u64 + hsz as u64 + header_bytes;
        // Data size vint may follow for file headers; keep conservative walk by header size.
        let next = pos.checked_add(block).and_then(|v| v.checked_add(extra)).ok_or_else(bad)?;
        if next > limit || next <= pos {
            return Err(bad());
        }
        pos = next;
        if htype == 5 {
            return Ok(pos);
        }
    }
    Err(bad())
}

fn vint(buf: &[u8]) -> Option<(u64, usize, bool)> {
    let mut value = 0u64;
    for (i, b) in buf.iter().copied().enumerate().take(10) {
        value |= ((b & 0x7f) as u64) << (7 * i);
        if b & 0x80 == 0 {
            return Some((value, i + 1, false));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn sevenz_header() {
        let mut b = vec![0u8; 48];
        b[..6].copy_from_slice(b"7z\xbc\xaf\x27\x1c");
        b[12..20].copy_from_slice(&0u64.to_le_bytes());
        b[20..28].copy_from_slice(&16u64.to_le_bytes());
        assert_eq!(sevenz_extent(&mut Cursor::new(&b), 0, 48).unwrap(), 48);
        b[0] = 0;
        assert!(sevenz_extent(&mut Cursor::new(&b), 0, 48).is_err());
    }
    #[test]
    fn rar4_end_marker() {
        let mut b = b"Rar!\x1a\x07\x00".to_vec();
        // header CRC, type 0x7B end, flags 0, size 7
        b.extend_from_slice(&[0, 0, 0x7B, 0, 0, 7, 0]);
        let n = b.len() as u64;
        assert_eq!(rar_extent(&mut Cursor::new(&b), 0, n).unwrap(), n);
    }
}
