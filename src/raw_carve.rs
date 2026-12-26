//! Camera RAW structural classification. TIFF walk plus vendor markers. No pixel decode.
use crate::tiff_carve;
use std::io::{self, Read, Seek, SeekFrom};

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid RAW or budget exceeded")
}

fn read_at(r: &mut (impl Read + Seek), base: u64, p: u64, b: &mut [u8], limit: u64) -> io::Result<()> {
    if p > limit || b.len() as u64 > limit.saturating_sub(p) {
        return Err(bad());
    }
    r.seek(SeekFrom::Start(base.checked_add(p).ok_or_else(bad)?))?;
    r.read_exact(b)
}

fn u16e(b: &[u8], le: bool) -> u16 {
    if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) }
}
fn u32e(b: &[u8], le: bool) -> u32 {
    if le { u32::from_le_bytes(b[..4].try_into().unwrap()) } else { u32::from_be_bytes(b[..4].try_into().unwrap()) }
}

pub fn raf_extent(data: &[u8], limit: u64) -> io::Result<u64> {
    if data.len() < 16 || !data.starts_with(b"FUJIFILMCCD-RAW") {
        return Err(bad());
    }
    let n = (data.len() as u64).min(limit);
    if n < 16 {
        return Err(bad());
    }
    Ok(n)
}

pub fn cr3_ok(data: &[u8]) -> bool {
    data.len() >= 12 && &data[4..8] == b"ftyp" && &data[8..12] == b"crx "
}

pub fn classify_tiff(r: &mut (impl Read + Seek), base: u64, limit: u64) -> io::Result<&'static str> {
    if limit < 16 {
        return Err(bad());
    }
    let mut h = [0u8; 16];
    let n = 16.min(limit) as usize;
    read_at(r, base, 0, &mut h[..n], limit)?;
    if n >= 12 && &h[..4] == b"II*\0" && &h[8..12] == b"CR\x02\x00" {
        let _ = tiff_carve::extent(r, base, limit)?;
        return Ok("CR2");
    }
    let le = match &h[..4] {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return Err(bad()),
    };
    let mut ifd = u32e(&h[4..8], le) as u64;
    if ifd < 8 {
        return Err(bad());
    }
    let mut make = String::new();
    let mut dng = false;
    let mut nikon = false;
    let mut seen = 0u32;
    while ifd != 0 && seen < 8 {
        seen += 1;
        let mut c = [0u8; 2];
        read_at(r, base, ifd, &mut c, limit)?;
        let count = u16e(&c, le) as u64;
        if count == 0 || count > 4096 {
            break;
        }
        for i in 0..count {
            let mut e = [0u8; 12];
            if read_at(r, base, ifd + 2 + i * 12, &mut e, limit).is_err() {
                break;
            }
            let tag = u16e(&e, le);
            let typ = u16e(&e[2..], le);
            let n = u32e(&e[4..], le) as u64;
            if tag == 0xC612 {
                dng = true;
            }
            if tag == 0x014A || tag == 0x002E {
                nikon = true;
            }
            if tag == 0x010F && typ == 2 && n > 1 && n <= 64 {
                let off = if n <= 4 { ifd + 2 + i * 12 + 8 } else { u32e(&e[8..], le) as u64 };
                let mut buf = vec![0u8; n as usize];
                if read_at(r, base, off, &mut buf, limit).is_ok() {
                    make = String::from_utf8_lossy(&buf).trim_matches('\0').to_ascii_uppercase();
                }
            }
        }
        let mut next = [0u8; 4];
        if read_at(r, base, ifd + 2 + count * 12, &mut next, limit).is_err() {
            break;
        }
        ifd = u32e(&next, le) as u64;
        if ifd != 0 && ifd < 8 {
            break;
        }
    }
    if dng {
        return Ok("DNG");
    }
    if make.contains("CANON") {
        return Ok("CR2");
    }
    if make.contains("NIKON") || nikon {
        return Ok("NEF");
    }
    if make.contains("SONY") {
        return Ok("ARW");
    }
    Ok("TIFF")
}

pub fn extent(r: &mut (impl Read + Seek), kind: &str, base: u64, limit: u64) -> io::Result<u64> {
    match kind {
        "RAF" => {
            let n = limit.min(64 * 1024) as usize;
            let mut buf = vec![0u8; n];
            r.seek(SeekFrom::Start(base))?;
            r.read_exact(&mut buf)?;
            raf_extent(&buf, limit)?;
            tiff_like_raf_end(r, base, limit)
        }
        "CR3" => crate::isobmff::extent(r, base, limit),
        "CR2" | "NEF" | "ARW" | "DNG" | "TIFF" | "TIFF-LE" | "TIFF-BE" => tiff_carve::extent(r, base, limit),
        _ => Err(bad()),
    }
}

fn tiff_like_raf_end(r: &mut (impl Read + Seek), base: u64, limit: u64) -> io::Result<u64> {
    // RAF stores a JPEG preview then CFA data; use declared container size when present.
    if limit < 0x6c {
        return Ok(limit.min(16));
    }
    let mut b = [0u8; 4];
    if read_at(r, base, 0x58, &mut b, limit).is_ok() {
        let off = u32::from_be_bytes(b) as u64;
        if read_at(r, base, 0x5c, &mut b, limit).is_ok() {
            let len = u32::from_be_bytes(b) as u64;
            if let Some(end) = off.checked_add(len) {
                if end > 16 && end <= limit {
                    return Ok(end);
                }
            }
        }
    }
    Ok(limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn tiff_with_make(make: &[u8], extra_cr2: bool, dng: bool) -> Vec<u8> {
        let mut b = b"II*\0".to_vec();
        let ifd_at = if extra_cr2 { 16u32 } else { 8u32 };
        b.extend_from_slice(&ifd_at.to_le_bytes());
        if extra_cr2 {
            b.extend_from_slice(b"CR\x02\x00");
            b.extend_from_slice(&[0, 0, 0, 0]);
        }
        let entries: u16 = if dng { 6 } else { 5 };
        let make_off = b.len() as u32 + 2 + entries as u32 * 12 + 4;
        b.extend_from_slice(&entries.to_le_bytes());
        fn entry(b: &mut Vec<u8>, tag: u16, typ: u16, n: u32, val: u32) {
            b.extend_from_slice(&tag.to_le_bytes());
            b.extend_from_slice(&typ.to_le_bytes());
            b.extend_from_slice(&n.to_le_bytes());
            b.extend_from_slice(&val.to_le_bytes());
        }
        entry(&mut b, 256, 3, 1, 1);
        entry(&mut b, 257, 3, 1, 1);
        entry(&mut b, 273, 4, 1, make_off + make.len() as u32);
        entry(&mut b, 279, 4, 1, 4);
        entry(&mut b, 0x010F, 2, make.len() as u32, make_off);
        if dng {
            entry(&mut b, 0xC612, 1, 4, 0x00000104);
        }
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(make);
        b.extend_from_slice(&[1, 2, 3, 4]);
        b
    }

    #[test]
    fn cr2_magic() {
        let b = tiff_with_make(b"Canon\0", true, false);
        let n = b.len() as u64;
        assert_eq!(classify_tiff(&mut Cursor::new(&b), 0, n).unwrap(), "CR2");
    }
    #[test]
    fn nef_make() {
        let b = tiff_with_make(b"NIKON CORPORATION\0", false, false);
        let n = b.len() as u64;
        assert_eq!(classify_tiff(&mut Cursor::new(&b), 0, n).unwrap(), "NEF");
    }
    #[test]
    fn arw_make() {
        let b = tiff_with_make(b"SONY\0", false, false);
        let n = b.len() as u64;
        assert_eq!(classify_tiff(&mut Cursor::new(&b), 0, n).unwrap(), "ARW");
    }
    #[test]
    fn dng_tag() {
        let b = tiff_with_make(b"Adobe\0", false, true);
        let n = b.len() as u64;
        assert_eq!(classify_tiff(&mut Cursor::new(&b), 0, n).unwrap(), "DNG");
    }
    #[test]
    fn raf_header() {
        let mut b = b"FUJIFILMCCD-RAW".to_vec();
        b.extend_from_slice(&[0u8; 32]);
        assert!(raf_extent(&b, b.len() as u64).is_ok());
        assert!(raf_extent(b"XXXX", 4).is_err());
    }
    #[test]
    fn cr3_brand() {
        assert!(cr3_ok(b"\0\0\0\x18ftypcrx "));
        assert!(!cr3_ok(b"\0\0\0\x18ftypisom"));
    }
}
