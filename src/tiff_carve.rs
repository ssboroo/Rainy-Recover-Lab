//! TIFF IFD walk and referenced-range extent. Does not decode pixels.
use std::io::{self, Read, Seek, SeekFrom};

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid TIFF or budget exceeded")
}

fn read_at(r: &mut (impl Read + Seek), base: u64, p: u64, b: &mut [u8], limit: u64) -> io::Result<()> {
    if p > limit || b.len() as u64 > limit - p {
        return Err(bad());
    }
    r.seek(SeekFrom::Start(base.checked_add(p).ok_or_else(bad)?))?;
    r.read_exact(b)
}

fn u16e(b: &[u8], le: bool) -> u16 {
    if le {
        u16::from_le_bytes([b[0], b[1]])
    } else {
        u16::from_be_bytes([b[0], b[1]])
    }
}
fn u32e(b: &[u8], le: bool) -> u32 {
    if le {
        u32::from_le_bytes(b[..4].try_into().unwrap())
    } else {
        u32::from_be_bytes(b[..4].try_into().unwrap())
    }
}

fn type_size(t: u16) -> Option<u64> {
    Some(match t {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 => 4,
        5 | 10 | 12 => 8,
        _ => return None,
    })
}

pub fn extent(r: &mut (impl Read + Seek), base: u64, limit: u64) -> io::Result<u64> {
    if limit < 8 {
        return Err(bad());
    }
    let mut h = [0u8; 8];
    read_at(r, base, 0, &mut h, limit)?;
    let le = match &h[..4] {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return Err(bad()),
    };
    let mut ifd = u32e(&h[4..], le) as u64;
    if ifd < 8 {
        return Err(bad());
    }
    let mut end = 8u64;
    let mut seen = 0u32;
    let mut width = false;
    while ifd != 0 {
        if seen >= 64 {
            return Err(bad());
        }
        seen += 1;
        let mut c = [0u8; 2];
        read_at(r, base, ifd, &mut c, limit)?;
        let count = u16e(&c, le) as u64;
        if count == 0 || count > 4096 {
            return Err(bad());
        }
        let table = ifd + 2 + count * 12 + 4;
        if table > limit {
            return Err(bad());
        }
        end = end.max(table);
        let mut strip_off = None;
        let mut strip_len = 0u64;
        for i in 0..count {
            let mut e = [0u8; 12];
            read_at(r, base, ifd + 2 + i * 12, &mut e, limit)?;
            let tag = u16e(&e, le);
            let typ = u16e(&e[2..], le);
            let n = u32e(&e[4..], le) as u64;
            let unit = type_size(typ).ok_or_else(bad)?;
            let bytes = n.checked_mul(unit).ok_or_else(bad)?;
            if tag == 256 || tag == 257 {
                width = true;
            }
            let inline = if typ == 3 { u16e(&e[8..], le) as u64 } else { u32e(&e[8..], le) as u64 };
            if tag == 279 || tag == 325 {
                strip_len = strip_len.max(inline);
            }
            if matches!(tag, 273 | 324 | 513) && bytes <= 4 {
                strip_off = Some(inline);
            }
            if bytes > 4 {
                let off = u32e(&e[8..], le) as u64;
                let stop = off.checked_add(bytes).ok_or_else(bad)?;
                if stop > limit {
                    return Err(bad());
                }
                end = end.max(stop);
            }
        }
        if let Some(off) = strip_off {
            let stop = off.checked_add(strip_len.max(1)).ok_or_else(bad)?;
            if stop > limit {
                return Err(bad());
            }
            end = end.max(stop);
        }
        let mut next = [0u8; 4];
        read_at(r, base, ifd + 2 + count * 12, &mut next, limit)?;
        ifd = u32e(&next, le) as u64;
        if ifd != 0 && ifd < 8 {
            return Err(bad());
        }
    }
    if !width || end < 8 {
        return Err(bad());
    }
    Ok(end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn fixture() -> Vec<u8> {
        // Little-endian TIFF, one IFD, ImageWidth/Length, strip offset/count.
        let mut b = b"II*\0".to_vec();
        b.extend_from_slice(&8u32.to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        fn entry(b: &mut Vec<u8>, tag: u16, typ: u16, n: u32, val: u32) {
            b.extend_from_slice(&tag.to_le_bytes());
            b.extend_from_slice(&typ.to_le_bytes());
            b.extend_from_slice(&n.to_le_bytes());
            b.extend_from_slice(&val.to_le_bytes());
        }
        entry(&mut b, 256, 3, 1, 1);
        entry(&mut b, 257, 3, 1, 1);
        let data_at = 62u32;
        entry(&mut b, 273, 4, 1, data_at);
        entry(&mut b, 279, 4, 1, 4);
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&[1, 2, 3, 4]);
        b
    }
    #[test]
    fn ifd_extent() {
        let mut b = fixture();
        let n = b.len() as u64;
        b.extend_from_slice(b"zz");
        assert_eq!(extent(&mut Cursor::new(b), 0, 80).unwrap(), n);
    }
    #[test]
    fn bad_magic() {
        assert!(extent(&mut Cursor::new(b"II*\0xxxx"), 0, 8).is_err());
    }
}
