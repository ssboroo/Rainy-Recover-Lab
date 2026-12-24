//! MP4/MOV structural diagnostics, not media decoding or repair.
use std::io::{self,Read,Seek,SeekFrom};
#[derive(Debug,PartialEq,Eq)]
pub struct Atom{pub offset:u64,pub kind:[u8;4],pub size:u64,pub complete:bool}
pub fn inspect(r:&mut(impl Read+Seek),length:u64,max_atoms:usize)->io::Result<Vec<Atom>>{
 let mut pos=0u64;let mut out=Vec::new();
 let invalid=||io::Error::new(io::ErrorKind::InvalidData,"invalid box or diagnostic limit");
 while pos<length{
 if out.len()>=max_atoms.min(65536){return Err(invalid());}
 if length-pos<8{return Err(io::Error::new(io::ErrorKind::UnexpectedEof,"partial box header"));}
 r.seek(SeekFrom::Start(pos))?;let mut h=[0;8];r.read_exact(&mut h)?;
 let short=u32::from_be_bytes(h[..4].try_into().unwrap());let kind=h[4..].try_into().unwrap();
 let (size,header)=match short{0=>(length-pos,8),1=>{if length-pos<16{return Err(invalid());}let mut b=[0;8];r.read_exact(&mut b)?;(u64::from_be_bytes(b),16)},n=>(n as u64,8)};
 let header=header+if &kind==b"uuid"{16}else{0};
 if size<header{return Err(invalid());}
 let end=pos.checked_add(size).ok_or_else(invalid)?;
 out.push(Atom{offset:pos,kind,size,complete:end<=length});
 if end>length{break;}pos=end;
 }
 Ok(out)
}
#[cfg(test)]mod tests{
 use super::*;use std::io::Cursor;
 #[test]fn missing_index(){let b=b"\0\0\0\x08ftyp\0\0\0\x0cmdatdata";let a=inspect(&mut Cursor::new(b),b.len() as u64,4).unwrap();assert_eq!(a.len(),2);assert_eq!(&a[1].kind,b"mdat");assert!(a[1].complete);assert!(!a.iter().any(|x|&x.kind==b"moov"));}
 #[test]fn truncated(){let b=b"\0\0\0\x20mdatdata";assert!(!inspect(&mut Cursor::new(b),b.len() as u64,4).unwrap()[0].complete);}
 #[test]fn extended(){let b=b"\0\0\0\x01free\0\0\0\0\0\0\0\x10";assert_eq!(inspect(&mut Cursor::new(b),16,1).unwrap()[0].size,16);}
 #[test]fn invalid_size(){let b=b"\0\0\0\x04free";assert!(inspect(&mut Cursor::new(b),8,1).is_err());}
}
