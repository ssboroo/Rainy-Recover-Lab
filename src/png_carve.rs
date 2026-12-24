//! Experimental contiguous PNG extent verifier. Does not write source or output.
use std::io::{self, Read};

const MAGIC: &[u8;8] = b"\x89PNG\r\n\x1a\n";
fn crc(mut c:u32, bytes:&[u8])->u32 {
    for &b in bytes { c ^= b as u32; for _ in 0..8 { c = (c>>1) ^ (0xedb88320 & 0u32.wrapping_sub(c&1)); } }
    c
}
fn invalid(msg:&str)->io::Error { io::Error::new(io::ErrorKind::InvalidData,msg) }
/// Returns the contiguous CRC-checked extent, not proof of decodable pixels.
pub fn extent(mut r:impl Read, limit:u64)->io::Result<u64> {
    if limit<8 {return Err(invalid("budget"));}
    let mut magic=[0;8]; r.read_exact(&mut magic)?;
    if &magic!=MAGIC {return Err(invalid("signature"));}
    let mut total=8u64; let mut first=true; let mut idat=false;
    let mut buf=[0u8;8192];
    loop {
        if limit-total<12 {return Err(invalid("budget"));}
        let mut h=[0;8];r.read_exact(&mut h)?;
        let len=u32::from_be_bytes(h[..4].try_into().unwrap()) as u64;
        let kind=&h[4..];
        if len>0x7fffffff || len>limit-total-12 {return Err(invalid("chunk size"));}
        if !kind.iter().all(u8::is_ascii_alphabetic) || !kind[2].is_ascii_uppercase() {return Err(invalid("chunk type"));}
        if first && (kind!=b"IHDR" || len!=13) {return Err(invalid("IHDR"));}
        if !first && kind==b"IHDR" {return Err(invalid("duplicate IHDR"));}
        if kind==b"IEND" && (len!=0 || !idat) {return Err(invalid("IEND"));}
        let mut c=crc(!0,kind);let mut left=len;
        while left>0 {let n=left.min(buf.len() as u64) as usize;r.read_exact(&mut buf[..n])?;c=crc(c,&buf[..n]);left-=n as u64;}
        let mut expected=[0;4];r.read_exact(&mut expected)?;
        if !c!=u32::from_be_bytes(expected) {return Err(invalid("CRC mismatch"));}
        total+=12+len;first=false;
        if kind==b"IDAT" {idat=true;}
        if kind==b"IEND" {return Ok(total);}
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn chunk(out:&mut Vec<u8>,kind:&[u8;4],data:&[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());out.extend_from_slice(kind);out.extend_from_slice(data);
        out.extend_from_slice(&(!crc(crc(!0,kind),data)).to_be_bytes());
    }
    fn fixture()->Vec<u8> {
        let mut b=MAGIC.to_vec();chunk(&mut b,b"IHDR",&[0,0,0,1,0,0,0,1,8,2,0,0,0]);chunk(&mut b,b"IDAT",&[1,2,3]);chunk(&mut b,b"IEND",&[]);b
    }
    #[test] fn crc_reference(){assert_eq!(!crc(!0,b"123456789"),0xcbf43926);}
    #[test] fn exact_extent(){let mut b=fixture();let n=b.len() as u64;b.extend_from_slice(b"tail");assert_eq!(extent(&b[..],n).unwrap(),n);}
    #[test] fn corruption(){let mut b=fixture();b[16]^=1;assert!(extent(&b[..],1024).is_err());}
    #[test] fn truncation_and_budget(){let b=fixture();for n in 0..b.len(){assert!(extent(&b[..n],1024).is_err());}assert!(extent(&b[..],b.len() as u64-1).is_err());}
}
