//! Non-destructive diagnostics, not a pixel repair decoder.
use std::io::{self,Read};
#[derive(Debug,PartialEq,Eq)]
pub struct Chunk {pub offset:u64,pub kind:[u8;4],pub length:u32,pub crc_ok:bool}
fn crc(mut c:u32,b:&[u8])->u32{for &v in b{c^=v as u32;for _ in 0..8{c=(c>>1)^(0xedb88320 & 0u32.wrapping_sub(c&1));}}c}
pub fn diagnose(mut r:impl Read,budget:u64,max_chunks:usize)->io::Result<Vec<Chunk>>{
 let invalid=||io::Error::new(io::ErrorKind::InvalidData,"invalid PNG or diagnostic limit");
 if budget<8{return Err(invalid());}
 let mut magic=[0;8];r.read_exact(&mut magic)?;if &magic!=b"\x89PNG\r\n\x1a\n"{return Err(invalid());}
 let mut offset=8u64;let mut result=Vec::new();let mut buf=[0;8192];
 loop{
 if result.len()>=max_chunks.min(65536)||budget-offset<12{return Err(invalid());}
 let mut h=[0;8];r.read_exact(&mut h)?;
 let length=u32::from_be_bytes(h[..4].try_into().unwrap());let kind:[u8;4]=h[4..].try_into().unwrap();
 if !kind.iter().all(u8::is_ascii_alphabetic)||length>0x7fffffff{return Err(invalid());}
 let end=offset.checked_add(12+length as u64).filter(|&n|n<=budget).ok_or_else(invalid)?;
 let mut c=crc(!0,&kind);let mut left=length as usize;
 while left>0{let n=left.min(buf.len());r.read_exact(&mut buf[..n])?;c=crc(c,&buf[..n]);left-=n;}
 let mut stored=[0;4];r.read_exact(&mut stored)?;
 result.push(Chunk{offset,kind,length,crc_ok:!c==u32::from_be_bytes(stored)});
 if &kind==b"IEND"{return Ok(result);}
 offset=end;
 }
}
#[cfg(test)]mod tests{
 use super::*;
 fn fixture()->Vec<u8>{let mut b=b"\x89PNG\r\n\x1a\n".to_vec();b.extend_from_slice(&[0,0,0,0,73,69,78,68,174,66,96,130]);b}
 #[test]fn valid_crc(){let b=fixture();assert!(diagnose(&b[..],20,1).unwrap()[0].crc_ok);}
 #[test]fn damaged_crc(){let mut b=fixture();b[19]^=1;assert!(!diagnose(&b[..],20,1).unwrap()[0].crc_ok);}
 #[test]fn limits(){let b=fixture();assert!(diagnose(&b[..],19,1).is_err());assert!(diagnose(&b[..],20,0).is_err());}
 #[test]fn truncated(){let b=fixture();assert!(diagnose(&b[..19],20,1).is_err());}
}
