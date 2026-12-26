//! Assemble recovered bytes from resident data or ordered extents, including sparse zeros.
use std::io::{self, Read, Seek, SeekFrom};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "invalid recovered payload")
}

pub enum Payload<R> {
    Bytes { data: Vec<u8>, pos: u64 },
    Extents { input: R, parts: Vec<(u64, Option<u64>, u64)>, len: u64, pos: u64 },
}

impl<R> Payload<R> {
    pub fn resident(data: Vec<u8>) -> Self {
        Self::Bytes { data, pos: 0 }
    }
    pub fn extents(input: R, parts: Vec<(Option<u64>, u64)>) -> io::Result<Self> {
        let mut logical = 0u64;
        let mut out = Vec::new();
        for (start, n) in parts {
            if n == 0 || out.len() >= 65536 { return Err(invalid()); }
            if let Some(off) = start {
                off.checked_add(n).ok_or_else(invalid)?;
            }
            out.push((logical, start, n));
            logical = logical.checked_add(n).filter(|v| *v <= 1u64 << 32).ok_or_else(invalid)?;
        }
        if logical == 0 { return Ok(Self::Bytes { data: Vec::new(), pos: 0 }); }
        Ok(Self::Extents { input, parts: out, len: logical, pos: 0 })
    }
    pub fn len(&self) -> u64 {
        match self {
            Self::Bytes { data, .. } => data.len() as u64,
            Self::Extents { len, .. } => *len,
        }
    }
}

impl<R> Seek for Payload<R> {
    fn seek(&mut self, s: SeekFrom) -> io::Result<u64> {
        let (pos, len) = match self {
            Self::Bytes { data, pos } => (pos, data.len() as u64),
            Self::Extents { pos, len, .. } => (pos, *len),
        };
        let next = match s {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => pos.checked_add_signed(n),
            SeekFrom::End(n) => len.checked_add_signed(n),
        }.ok_or_else(invalid)?;
        match self {
            Self::Bytes { pos, .. } | Self::Extents { pos, .. } => *pos = next,
        }
        Ok(next)
    }
}

impl<R: Read + Seek> Read for Payload<R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if b.is_empty() { return Ok(0); }
        match self {
            Self::Bytes { data, pos } => {
                if *pos >= data.len() as u64 { return Ok(0); }
                let start = *pos as usize;
                let n = (data.len() - start).min(b.len());
                b[..n].copy_from_slice(&data[start..start + n]);
                *pos += n as u64;
                Ok(n)
            }
            Self::Extents { input, parts, len, pos } => {
                if *pos >= *len { return Ok(0); }
                let i = parts.partition_point(|p| p.0 <= *pos) - 1;
                let (logical, start, n) = parts[i];
                let at = *pos - logical;
                let take = (n - at).min(b.len() as u64) as usize;
                if let Some(off) = start {
                    input.seek(SeekFrom::Start(off + at))?;
                    let got = input.read(&mut b[..take])?;
                    if got == 0 { return Err(io::ErrorKind::UnexpectedEof.into()); }
                    *pos += got as u64;
                    Ok(got)
                } else {
                    b[..take].fill(0);
                    *pos += take as u64;
                    Ok(take)
                }
            }
        }
    }
}

#[cfg_attr(not(any(test, all(windows, target_pointer_width = "64"))), allow(dead_code))]
pub fn safe_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| {
        if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }
    }).collect();
    let trimmed = cleaned.trim_matches([' ', '.']);
    if trimmed.is_empty() { "recovered.bin".into() } else { trimmed.chars().take(120).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn sparse_and_resident() {
        let mut p = Payload::extents(Cursor::new(b"abcdXXXX"), vec![(Some(0), 4), (None, 2), (Some(4), 2)]).unwrap();
        let mut out = Vec::new();
        p.read_to_end(&mut out).unwrap();
        assert_eq!(out, b"abcd\0\0XX");
        let mut r = Payload::<Cursor<Vec<u8>>>::resident(b"hi".to_vec());
        let mut v = Vec::new();
        r.read_to_end(&mut v).unwrap();
        assert_eq!(v, b"hi");
    }
    #[test]
    fn sanitizes_name() {
        assert_eq!(safe_name("a/b:c.TXT"), "a_b_c.TXT");
    }
}
