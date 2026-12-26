//! ISO BMFF / MP4 / MOV top-level box-tree extent validation.
use std::io::{self, Read, Seek, SeekFrom};

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid ISOBMFF or budget exceeded")
}

#[derive(Clone, Debug)]
pub struct BoxInfo {
    pub offset: u64,
    pub kind: [u8; 4],
    pub size: u64,
    pub header: u64,
}

fn kind_ok(kind: &[u8; 4]) -> bool {
    kind.iter().all(|&b| b.is_ascii_alphanumeric() || b == b' ')
}

pub fn boxes(r: &mut (impl Read + Seek), base: u64, limit: u64) -> io::Result<Vec<BoxInfo>> {
    let mut pos = 0u64;
    let mut out = Vec::new();
    while pos + 8 <= limit {
        if out.len() >= 65536 {
            return Err(bad());
        }
        r.seek(SeekFrom::Start(base.checked_add(pos).ok_or_else(bad)?))?;
        let mut h = [0u8; 8];
        r.read_exact(&mut h)?;
        let short = u32::from_be_bytes(h[..4].try_into().unwrap());
        let kind: [u8; 4] = h[4..].try_into().unwrap();
        if !kind_ok(&kind) {
            break;
        }
        let (size, header) = match short {
            0 => (limit - pos, 8),
            1 => {
                if pos + 16 > limit {
                    return Err(bad());
                }
                let mut b = [0u8; 8];
                r.read_exact(&mut b)?;
                (u64::from_be_bytes(b), 16)
            }
            n if n >= 8 => (n as u64, 8),
            _ => return Err(bad()),
        };
        let header = header + if &kind == b"uuid" { 16 } else { 0 };
        if size < header {
            return Err(bad());
        }
        let end = pos.checked_add(size).ok_or_else(bad)?;
        if end > limit {
            break;
        }
        out.push(BoxInfo {
            offset: pos,
            kind,
            size,
            header,
        });
        pos = end;
        if short == 0 {
            break;
        }
    }
    Ok(out)
}

pub fn extent(r: &mut (impl Read + Seek), base: u64, limit: u64) -> io::Result<u64> {
    if limit < 16 {
        return Err(bad());
    }
    let list = boxes(r, base, limit)?;
    if list.is_empty() {
        return Err(bad());
    }
    let mut ftyp = false;
    let mut moov = false;
    let mut mdat = false;
    let mut moof = false;
    for (i, b) in list.iter().enumerate() {
        if &b.kind == b"ftyp" {
            if b.size < 16 {
                return Err(bad());
            }
            ftyp = true;
        }
        if &b.kind == b"moov" {
            moov = true;
        }
        if &b.kind == b"moof" {
            moof = true;
        }
        if &b.kind == b"mdat" && b.size > b.header {
            mdat = true;
        }
        if i == 0 && !matches!(&b.kind, b"ftyp" | b"free" | b"skip" | b"wide" | b"pnot") {
            return Err(bad());
        }
    }
    if !ftyp || !mdat || !(moov || moof) {
        return Err(bad());
    }
    let last = list.last().unwrap();
    Ok(last.offset + last.size)
}

pub fn prefix_ok(data: &[u8]) -> bool {
    if data.len() < 8 {
        return true;
    }
    let mut pos = 0usize;
    let mut saw_ftyp = false;
    while pos + 8 <= data.len() {
        let size = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        let kind = &data[pos + 4..pos + 8];
        if !kind.iter().all(|&b| b.is_ascii_alphanumeric() || b == b' ') {
            return false;
        }
        if kind == b"ftyp" {
            saw_ftyp = true;
        }
        if size == 1 {
            if pos + 16 > data.len() {
                return saw_ftyp || pos == 0;
            }
            let big = u64::from_be_bytes(data[pos + 8..pos + 16].try_into().unwrap()) as usize;
            if big < 16 {
                return false;
            }
            if pos + big > data.len() {
                return true;
            }
            pos += big;
            continue;
        }
        if size == 0 {
            return true;
        }
        if size < 8 {
            return false;
        }
        if pos + size > data.len() {
            return true;
        }
        pos += size;
    }
    saw_ftyp || data.len() < 8
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn fixture() -> Vec<u8> {
        let mut b = Vec::new();
        fn atom(b: &mut Vec<u8>, kind: &[u8; 4], payload: &[u8]) {
            b.extend_from_slice(&(8 + payload.len() as u32).to_be_bytes());
            b.extend_from_slice(kind);
            b.extend_from_slice(payload);
        }
        atom(&mut b, b"ftyp", b"isom\0\0\0\0isom");
        atom(&mut b, b"mdat", b"payload!");
        atom(&mut b, b"moov", b"mvhdxxxx");
        b
    }
    #[test]
    fn requires_ftyp_mdat_moov() {
        let mut b = fixture();
        let n = b.len() as u64;
        b.extend_from_slice(b"xxxx");
        assert_eq!(extent(&mut Cursor::new(&b), 0, b.len() as u64).unwrap(), n);
        assert!(extent(&mut Cursor::new(&b[..24]), 0, 24).is_err());
    }
}
