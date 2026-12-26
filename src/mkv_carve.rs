//! EBML / Matroska / WebM extent. Walks top-level elements; does not decode frames.
use std::io::{self, Read, Seek, SeekFrom};

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid EBML or budget exceeded")
}

fn read_at(r: &mut (impl Read + Seek), base: u64, p: u64, b: &mut [u8], limit: u64) -> io::Result<()> {
    if p > limit || b.len() as u64 > limit.saturating_sub(p) {
        return Err(bad());
    }
    r.seek(SeekFrom::Start(base.checked_add(p).ok_or_else(bad)?))?;
    r.read_exact(b)
}

fn vint(buf: &[u8]) -> Option<(u64, usize, bool)> {
    let first = *buf.first()?;
    if first == 0 {
        return None;
    }
    let len = first.leading_zeros() as usize + 1;
    if len == 0 || len > 8 || buf.len() < len {
        return None;
    }
    let mut value = (first as u64) & ((1u64 << (8 - len)) - 1);
    for i in 1..len {
        value = (value << 8) | buf[i] as u64;
    }
    let unknown = value == (1u64 << (7 * len)) - 1;
    Some((value, len, unknown))
}

pub fn doctype(r: &mut (impl Read + Seek), base: u64, limit: u64) -> io::Result<&'static str> {
    if limit < 8 {
        return Err(bad());
    }
    let mut head = [0u8; 4];
    read_at(r, base, 0, &mut head, limit)?;
    if head != [0x1A, 0x45, 0xDF, 0xA3] {
        return Err(bad());
    }
    let scan = limit.min(4096);
    let mut buf = vec![0u8; scan as usize];
    read_at(r, base, 0, &mut buf, scan)?;
    if buf.windows(4).any(|w| w == b"webm") {
        Ok("WEBM")
    } else {
        Ok("MKV")
    }
}

pub fn extent(r: &mut (impl Read + Seek), base: u64, limit: u64) -> io::Result<u64> {
    let _ = doctype(r, base, limit)?;
    let mut pos = 0u64;
    let mut end = 0u64;
    let mut saw_segment = false;
    for _ in 0..65536 {
        if pos + 2 > limit {
            break;
        }
        let mut hdr = [0u8; 16];
        let n = 16.min((limit - pos) as usize);
        read_at(r, base, pos, &mut hdr[..n], limit)?;
        let id_len = {
            let first = hdr[0];
            if first == 0 {
                break;
            }
            first.leading_zeros() as usize + 1
        };
        if id_len == 0 || id_len > 4 || pos + id_len as u64 >= limit {
            break;
        }
        let (size, size_len, unknown) = vint(&hdr[id_len..n]).ok_or_else(bad)?;
        let header = (id_len + size_len) as u64;
        let mut id = 0u32;
        for i in 0..id_len {
            id = (id << 8) | hdr[i] as u32;
        }
        if id == 0x18538067 {
            saw_segment = true;
        }
        if unknown {
            end = limit;
            break;
        }
        let next = pos.checked_add(header).and_then(|v| v.checked_add(size)).ok_or_else(bad)?;
        if next > limit {
            if saw_segment {
                return Ok(limit);
            }
            return Err(bad());
        }
        end = next;
        pos = next;
        if pos == 0 {
            break;
        }
    }
    if !saw_segment || end < 8 {
        return Err(bad());
    }
    Ok(end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn fixture(webm: bool) -> Vec<u8> {
        let mut b = vec![0x1A, 0x45, 0xDF, 0xA3, 0x87];
        b.extend_from_slice(&[0x42, 0x82, 0x84]);
        b.extend_from_slice(if webm { b"webm" } else { b"matt" });
        // Segment of size 8 with dummy payload
        b.extend_from_slice(&[0x18, 0x53, 0x80, 0x67, 0x88]);
        b.extend_from_slice(&[0, 1, 2, 3, 4, 5, 6, 7]);
        b
    }
    #[test]
    fn mkv_and_webm() {
        let mkv = fixture(false);
        let n = mkv.len() as u64;
        assert_eq!(doctype(&mut Cursor::new(&mkv), 0, n).unwrap(), "MKV");
        assert_eq!(extent(&mut Cursor::new(&mkv), 0, n).unwrap(), n);
        let webm = fixture(true);
        let n = webm.len() as u64;
        assert_eq!(doctype(&mut Cursor::new(&webm), 0, n).unwrap(), "WEBM");
        assert_eq!(extent(&mut Cursor::new(&webm), 0, n).unwrap(), n);
    }
    #[test]
    fn rejects_short() {
        assert!(extent(&mut Cursor::new([0x1A, 0x45, 0xDF, 0xA3]), 0, 4).is_err());
    }
}
