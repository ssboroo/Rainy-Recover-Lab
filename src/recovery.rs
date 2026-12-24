//! Stream primitive only. Caller must establish destination physical isolation before opening output.
use std::io::{self,Read,Seek,SeekFrom,Write};
pub fn copy_extent(source:&mut(impl Read+Seek),destination:&mut impl Write,image_len:u64,offset:u64,length:u64)->io::Result<u64>{
 if length==0 || offset.checked_add(length).map_or(true,|end|end>image_len){return Err(io::Error::new(io::ErrorKind::InvalidInput,"invalid recovery extent"));}
 source.seek(SeekFrom::Start(offset))?;
 let mut buf=vec![0u8;64*1024];let mut remaining=length;
 while remaining>0{
  let n=remaining.min(buf.len() as u64) as usize;
  source.read_exact(&mut buf[..n])?;
  destination.write_all(&buf[..n])?;
  remaining-=n as u64;
 }
 destination.flush()?;Ok(length)
}
#[cfg(test)]mod tests{
 use super::*;use std::io::Cursor;
 #[test]fn exact(){let mut r=Cursor::new(b"prefixDATAend");let mut w=Vec::new();assert_eq!(copy_extent(&mut r,&mut w,13,6,4).unwrap(),4);assert_eq!(w,b"DATA");}
 #[test]fn invalid(){let mut r=Cursor::new(b"abc");let mut w=Vec::new();assert!(copy_extent(&mut r,&mut w,3,u64::MAX,2).is_err());assert!(copy_extent(&mut r,&mut w,3,2,2).is_err());assert!(w.is_empty());}
 #[test]fn truncated(){let mut r=Cursor::new(b"a");let mut w=Vec::new();assert!(copy_extent(&mut r,&mut w,2,0,2).is_err());}
 #[test]fn multichunk(){let b=vec![42;131073];let mut r=Cursor::new(&b);let mut w=Vec::new();assert_eq!(copy_extent(&mut r,&mut w,b.len() as u64,0,b.len() as u64).unwrap(),b.len() as u64);assert_eq!(w,b);}
 struct Broken;
 impl Write for Broken{fn write(&mut self,_:&[u8])->io::Result<usize>{Err(io::Error::new(io::ErrorKind::WriteZero,"failure"))}fn flush(&mut self)->io::Result<()>{Ok(())}}
 #[test]fn write_failure(){assert!(copy_extent(&mut Cursor::new(b"a"),&mut Broken,1,0,1).is_err());}
}
