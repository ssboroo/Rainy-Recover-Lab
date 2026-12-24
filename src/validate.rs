use std::io::{self, Read};

#[derive(Debug, PartialEq, Eq)]
pub enum Evidence { HeaderOnly, Plausible, Invalid, Truncated }
impl Evidence {
    pub fn label(&self) -> &'static str {
        match self { Self::HeaderOnly => "header-only", Self::Plausible => "plausible-header", Self::Invalid => "invalid-header", Self::Truncated => "truncated-header" }
    }
}
pub fn inspect(mut r: impl Read, kind: &str) -> io::Result<Evidence> {
    let mut b = [0u8; 33];
    let mut n = 0;
    while n < b.len() {
        match r.read(&mut b[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    let b = &b[..n];
    let valid = match kind {
        "PNG" => {
            if n < 33 { return Ok(Evidence::Truncated); }
            let depth=b[24]; let color=b[25];
            b.starts_with(b"\x89PNG\r\n\x1a\n") && b[8..16]==*b"\0\0\0\rIHDR"
                && b[16..20]!=[0;4] && b[20..24]!=[0;4]
                && b[16]<128 && b[20]<128
                && match color {0=>matches!(depth,1|2|4|8|16),2|4|6=>matches!(depth,8|16),3=>matches!(depth,1|2|4|8),_=>false}
                && b[26]==0 && b[27]==0 && b[28]<=1
        }
        "PDF" => {
            if n < 8 { return Ok(Evidence::Truncated); }
            b.starts_with(b"%PDF-") && matches!(b[5],b'1'|b'2') && b[6]==b'.' && b[7].is_ascii_digit()
        }
        "GIF87a" | "GIF89a" => {
            if n < 13 { return Ok(Evidence::Truncated); }
            (b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a")) && b[6..8]!=[0;2] && b[8..10]!=[0;2]
        }
        _ => return Ok(Evidence::HeaderOnly),
    };
    Ok(if valid { Evidence::Plausible } else { Evidence::Invalid })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn pdf() {
        assert_eq!(inspect(&b"%PDF-1.7"[..],"PDF").unwrap(),Evidence::Plausible);
        assert_eq!(inspect(&b"%PDF-x.y"[..],"PDF").unwrap(),Evidence::Invalid);
        assert_eq!(inspect(&b"%PDF-"[..],"PDF").unwrap(),Evidence::Truncated);
    }
    #[test] fn gif() {
        assert_eq!(inspect(&b"GIF89a\x01\0\x01\0\0\0\0"[..],"GIF89a").unwrap(),Evidence::Plausible);
        assert_eq!(inspect(&b"GIF89a\0\0\x01\0\0\0\0"[..],"GIF89a").unwrap(),Evidence::Invalid);
    }
    #[test] fn png() {
        let mut b=[0u8;33]; b[..16].copy_from_slice(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"); b[19]=1;b[23]=1;b[24]=8;b[25]=2;
        assert_eq!(inspect(&b[..],"PNG").unwrap(),Evidence::Plausible);
        b[24]=1; assert_eq!(inspect(&b[..],"PNG").unwrap(),Evidence::Invalid);
    }
    #[test] fn unknown() { assert_eq!(inspect(&b"PK\x03\x04"[..],"ZIP").unwrap(),Evidence::HeaderOnly); }
}
