//! Read-only preview of an image range. No execution or rendering of active content.
use std::io::{self,Read,Seek,SeekFrom};
pub const MAX_PREVIEW:usize=64*1024;
#[derive(Debug,PartialEq,Eq)]
pub struct Preview {pub bytes:Vec<u8>,pub truncated:bool}
pub fn read_range(r:&mut(impl Read+Seek),image_len:u64,offset:u64,length:u64,requested:usize)->io::Result<Preview>{
 let end=offset.checked_add(length).ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"range overflow"))?;
 if end>image_len{return Err(io::Error::new(io::ErrorKind::InvalidInput,"range outside image"));}
 let n=length.min(requested.min(MAX_PREVIEW) as u64) as usize;
 r.seek(SeekFrom::Start(offset))?;
 let mut bytes=vec![0;n];r.read_exact(&mut bytes)?;
 Ok(Preview{bytes,truncated:(n as u64)<length})
}
pub fn safe_text(p:&Preview)->String{
 String::from_utf8_lossy(&p.bytes).chars().map(|c|if c.is_control()&&c!='\n'&&c!='\t'{'\u{fffd}'}else{c}).collect()
}
#[cfg(test)]mod tests{
 use super::*;use std::io::Cursor;
 #[test]fn range(){let mut r=Cursor::new(b"abcdef");let p=read_range(&mut r,6,1,4,2).unwrap();assert_eq!(p.bytes,b"bc");assert!(p.truncated);}
 #[test]fn overflow(){let mut r=Cursor::new(b"");assert!(read_range(&mut r,0,u64::MAX,2,1).is_err());}
 #[test]fn outside(){let mut r=Cursor::new(b"abc");assert!(read_range(&mut r,3,2,2,2).is_err());}
 #[test]fn cap(){let mut r=Cursor::new(vec![0;MAX_PREVIEW+1]);let p=read_range(&mut r,(MAX_PREVIEW+1)as u64,0,(MAX_PREVIEW+1)as u64,usize::MAX).unwrap();assert_eq!(p.bytes.len(),MAX_PREVIEW);assert!(p.truncated);}
 #[test]fn short_source(){let mut r=Cursor::new(b"a");assert!(read_range(&mut r,2,0,2,2).is_err());}
 #[test]fn controls(){assert_eq!(safe_text(&Preview{bytes:vec![65,27,10],truncated:false}),"A\u{fffd}\n");}
}
