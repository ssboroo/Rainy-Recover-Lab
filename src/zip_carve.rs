//! Classic contiguous ZIP candidate verification. No decompression or CRC verification.
use std::io::{self,Read,Seek,SeekFrom};
fn bad()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"unsupported or invalid ZIP")}
fn u16le(b:&[u8])->u64{u16::from_le_bytes([b[0],b[1]]) as u64}
fn u32le(b:&[u8])->u64{u32::from_le_bytes([b[0],b[1],b[2],b[3]]) as u64}
fn read_at(r:&mut(impl Read+Seek),base:u64,p:u64,b:&mut[u8],limit:u64)->io::Result<()>{
 if p>limit || b.len() as u64>limit-p{return Err(bad());}
 r.seek(SeekFrom::Start(base.checked_add(p).ok_or_else(bad)?))?;r.read_exact(b)
}
/// Supports classic single-disk ZIP with explicit local sizes, not ZIP64 or descriptors.
pub fn extent(r:&mut(impl Read+Seek),base:u64,limit:u64)->io::Result<u64>{
 let mut p=0u64;let mut locals=Vec::new();
 loop{
  let mut sig=[0;4];read_at(r,base,p,&mut sig,limit)?;
  if &sig==b"PK\x01\x02"{break;}
  if &sig!=b"PK\x03\x04"||locals.len()>=65534{return Err(bad());}
  let mut h=[0;30];read_at(r,base,p,&mut h,limit)?;
  if u16le(&h[6..])&9!=0{return Err(bad());}
  let size=u32le(&h[18..]);if size==0xffffffff||u32le(&h[22..])==0xffffffff{return Err(bad());}
  locals.push((p,size,u32le(&h[22..]),u32le(&h[14..]),u16le(&h[8..])));
  p=p.checked_add(30+u16le(&h[26..])+u16le(&h[28..])+size).ok_or_else(bad)?;
 }
 let start=p;let mut seen=vec![false;locals.len()];
 for _ in 0..locals.len(){
  let mut h=[0;46];read_at(r,base,p,&mut h,limit)?;
  if &h[..4]!=b"PK\x01\x02"||u16le(&h[34..])!=0||u16le(&h[8..])&9!=0{return Err(bad());}
  let off=u32le(&h[42..]);let i=locals.binary_search_by_key(&off,|x|x.0).map_err(|_|bad())?;
  if seen[i]||locals[i]!=(off,u32le(&h[20..]),u32le(&h[24..]),u32le(&h[16..]),u16le(&h[10..])){return Err(bad());}
  seen[i]=true;p=p.checked_add(46+u16le(&h[28..])+u16le(&h[30..])+u16le(&h[32..])).ok_or_else(bad)?;
 }
 let mut e=[0;22];read_at(r,base,p,&mut e,limit)?;
 if &e[..4]!=b"PK\x05\x06"||u16le(&e[4..])!=0||u16le(&e[6..])!=0||u16le(&e[8..])!=locals.len() as u64||u16le(&e[10..])!=locals.len() as u64||u32le(&e[12..])!=p-start||u32le(&e[16..])!=start{return Err(bad());}
 let end=p.checked_add(22+u16le(&e[20..])).ok_or_else(bad)?;
 let mut last=[0];read_at(r,base,end-1,&mut last,limit)?;Ok(end)
}
#[cfg(test)]mod tests{
 use super::*;use std::io::Cursor;
 fn fixture()->Vec<u8>{let mut b=vec![0;30];b[..4].copy_from_slice(b"PK\x03\x04");b[26]=1;b.push(b'a');let mut c=[0;46];c[..4].copy_from_slice(b"PK\x01\x02");c[28]=1;b.extend(c);b.push(b'a');let mut e=[0;22];e[..4].copy_from_slice(b"PK\x05\x06");e[8]=1;e[10]=1;e[12]=47;e[16]=31;b.extend(e);b}
 #[test]fn exact(){let mut b=fixture();let n=b.len() as u64;b.extend(b"tail");assert_eq!(extent(&mut Cursor::new(b),0,1024).unwrap(),n);}
 #[test]fn truncated(){let b=fixture();for n in 0..b.len(){assert!(extent(&mut Cursor::new(&b[..n]),0,1024).is_err());}}
 #[test]fn bad_offset(){let mut b=fixture();b[31+42]=1;assert!(extent(&mut Cursor::new(b),0,1024).is_err());}
 #[test]fn budget(){let b=fixture();let n=b.len() as u64;assert!(extent(&mut Cursor::new(b),0,n-1).is_err());}
}
