//! GIF structural extent: header, color tables, image/extension blocks, trailer.
use std::io::{self, Read};

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid GIF or budget exceeded")
}

struct Input<R> {
    r: R,
    n: u64,
    limit: u64,
}
impl<R: Read> Input<R> {
    fn byte(&mut self) -> io::Result<u8> {
        if self.n >= self.limit {
            return Err(bad());
        }
        let mut b = [0];
        self.r.read_exact(&mut b)?;
        self.n += 1;
        Ok(b[0])
    }
    fn skip(&mut self, mut n: u64) -> io::Result<()> {
        if n > self.limit - self.n {
            return Err(bad());
        }
        let mut buf = [0u8; 4096];
        while n > 0 {
            let k = n.min(buf.len() as u64) as usize;
            self.r.read_exact(&mut buf[..k])?;
            self.n += k as u64;
            n -= k as u64;
        }
        Ok(())
    }
    fn table(&mut self, packed: u8) -> io::Result<()> {
        if packed & 0x80 != 0 {
            self.skip(3 * (1u64 << ((packed & 7) + 1)))?;
        }
        Ok(())
    }
    fn subblocks(&mut self) -> io::Result<()> {
        loop {
            let n = self.byte()? as u64;
            if n == 0 {
                return Ok(());
            }
            self.skip(n)?;
        }
    }
}

pub fn extent(r: impl Read, limit: u64) -> io::Result<u64> {
    let mut s = Input { r, n: 0, limit };
    let mut mag = [0u8; 6];
    for b in &mut mag {
        *b = s.byte()?;
    }
    if &mag != b"GIF87a" && &mag != b"GIF89a" {
        return Err(bad());
    }
    let mut lsd = [0u8; 7];
    for b in &mut lsd {
        *b = s.byte()?;
    }
    let width = u16::from_le_bytes([lsd[0], lsd[1]]);
    let height = u16::from_le_bytes([lsd[2], lsd[3]]);
    if width == 0 || height == 0 {
        return Err(bad());
    }
    s.table(lsd[4])?;
    let mut images = 0u32;
    loop {
        match s.byte()? {
            0x3b => {
                return if images > 0 { Ok(s.n) } else { Err(bad()) };
            }
            0x2c => {
                let mut d = [0u8; 9];
                for b in &mut d {
                    *b = s.byte()?;
                }
                let iw = u16::from_le_bytes([d[4], d[5]]);
                let ih = u16::from_le_bytes([d[6], d[7]]);
                if iw == 0 || ih == 0 {
                    return Err(bad());
                }
                s.table(d[8])?;
                let min = s.byte()?;
                if !(2..=8).contains(&min) {
                    return Err(bad());
                }
                s.subblocks()?;
                images += 1;
            }
            0x21 => {
                let _label = s.byte()?;
                s.subblocks()?;
            }
            _ => return Err(bad()),
        }
        if images > 65535 {
            return Err(bad());
        }
    }
}

pub fn prefix_ok(data: &[u8]) -> bool {
    if data.len() < 13 {
        return data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") || b"GIF87a".starts_with(data) || b"GIF89a".starts_with(data);
    }
    extent(data, data.len() as u64).is_ok() || incomplete_ok(data)
}

fn incomplete_ok(data: &[u8]) -> bool {
    if !(data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a")) {
        return false;
    }
    // Accept a truncated but structurally consistent prefix.
    let mut i = 13usize;
    if data.len() < 13 {
        return true;
    }
    if data[10] & 0x80 != 0 {
        i += 3 * (1usize << ((data[10] & 7) + 1));
    }
    while i < data.len() {
        match data[i] {
            0x3b => return i + 1 == data.len() || data[i + 1..].iter().all(|&b| b == 0),
            0x2c => {
                if data.len() - i < 10 {
                    return true;
                }
                let packed = data[i + 9];
                i += 10;
                if packed & 0x80 != 0 {
                    i += 3 * (1usize << ((packed & 7) + 1));
                }
                if i >= data.len() {
                    return true;
                }
                i += 1;
                while i < data.len() {
                    let n = data[i] as usize;
                    i += 1;
                    if n == 0 {
                        break;
                    }
                    if i + n > data.len() {
                        return true;
                    }
                    i += n;
                }
            }
            0x21 => {
                if data.len() - i < 2 {
                    return true;
                }
                i += 2;
                while i < data.len() {
                    let n = data[i] as usize;
                    i += 1;
                    if n == 0 {
                        break;
                    }
                    if i + n > data.len() {
                        return true;
                    }
                    i += n;
                }
            }
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Vec<u8> {
        // 1x1 GIF89a, global table, one image, trailer.
        let mut b = b"GIF89a".to_vec();
        b.extend_from_slice(&[1, 0, 1, 0, 0x80, 0, 0]);
        b.extend_from_slice(&[0, 0, 0, 255, 255, 255]);
        b.extend_from_slice(&[0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
        b.push(2);
        b.extend_from_slice(&[2, 0x4c, 0x01, 0]);
        b.push(0x3b);
        b
    }
    #[test]
    fn exact_and_trailer() {
        let mut b = fixture();
        let n = b.len() as u64;
        b.extend_from_slice(b"tail");
        assert_eq!(extent(&b[..], n).unwrap(), n);
        assert!(extent(&b"GIF89a"[..], 64).is_err());
    }
    #[test]
    fn rejects_empty_screen() {
        let mut b = fixture();
        b[6] = 0;
        assert!(extent(&b[..], 128).is_err());
    }
}
