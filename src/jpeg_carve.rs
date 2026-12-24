//! Contiguous JPEG marker extent parser; does not establish pixel decodability.
use std::io::{self, Read};
fn invalid()->io::Error {io::Error::new(io::ErrorKind::InvalidData,"invalid JPEG or budget exceeded")}
struct Input<R>{r:R,n:u64,limit:u64}
impl<R:Read> Input<R>{
 fn byte(&mut self)->io::Result<u8>{if self.n>=self.limit{return Err(invalid());}let mut b=[0];self.r.read_exact(&mut b)?;self.n+=1;Ok(b[0])}
 fn skip(&mut self,mut n:u64)->io::Result<()> {if n>self.limit-self.n{return Err(invalid());}let mut b=[0;4096];while n>0{let k=n.min(b.len() as u64) as usize;self.r.read_exact(&mut b[..k])?;self.n+=k as u64;n-=k as u64;}Ok(())}
}
pub fn extent(r:impl Read,limit:u64)->io::Result<u64>{
 let mut s=Input{r,n:0,limit};if s.byte()?!=255||s.byte()?!=216{return Err(invalid());}
 let(mut entropy,mut frame,mut scan)=(false,false,false);
 loop{
  if entropy {while s.byte()?!=255{}} else if s.byte()?!=255{return Err(invalid());}
  let mut m=s.byte()?;while m==255{m=s.byte()?;}
  if entropy&&(m==0||(208..=215).contains(&m)){continue;}
  entropy=false;
  match m {
   217=>return if frame&&scan{Ok(s.n)}else{Err(invalid())},
   0|216|208..=215=>return Err(invalid()),
   1=>continue,
   _=>{}
  }
  let len=u16::from_be_bytes([s.byte()?,s.byte()?]) as u64;if len<2{return Err(invalid());}
  if matches!(m,192..=195|197..=199|201..=203|205..=207){
   if len<11{return Err(invalid());}frame=true;
  }
  if m==218{if !frame||len<8{return Err(invalid());}scan=true;entropy=true;}
  s.skip(len-2)?;
 }
}
#[cfg(test)] mod tests{
 use super::*;
 fn fixture()->Vec<u8>{vec![255,216,255,192,0,11,8,0,1,0,1,1,1,17,0,255,218,0,8,1,1,0,0,63,0,42,255,0,255,208,7,255,217]}
 #[test]fn marker_extent(){let mut b=fixture();let n=b.len() as u64;b.extend_from_slice(b"tail");assert_eq!(extent(&b[..],1024).unwrap(),n);}
 #[test]fn truncated(){let b=fixture();for n in 0..b.len(){assert!(extent(&b[..n],1024).is_err());}}
 #[test]fn budget(){let b=fixture();assert!(extent(&b[..],b.len() as u64-1).is_err());}
 #[test]fn false_header(){assert!(extent(&[255,216,255,217][..],1024).is_err());}
}

/// Append a missing EOI only when the resulting marker stream ends exactly at it.
/// This is a repair candidate, not proof that entropy data or pixels are complete.
pub fn salvage_eoi(input:&[u8])->io::Result<Vec<u8>>{
 if input.len()<4||input.len()>32*1024*1024{return Err(invalid());}
 if extent(input,input.len() as u64).is_ok(){return Err(invalid());}
 let mut out=input.to_vec();
 if out.last()==Some(&255){out.push(217);}else{out.extend_from_slice(&[255,217]);}
 if extent(&out[..],out.len() as u64)?!=out.len() as u64{return Err(invalid());}
 Ok(out)
}
#[cfg(test)]mod repair_tests{
 use super::*;
 fn fixture()->Vec<u8>{vec![255,216,255,192,0,11,8,0,1,0,1,1,1,17,0,255,218,0,8,1,1,0,0,63,0,42,255,217]}
 #[test]fn missing_eoi(){let b=fixture();assert_eq!(salvage_eoi(&b[..b.len()-2]).unwrap(),b);}
 #[test]fn partial_eoi(){let b=fixture();assert_eq!(salvage_eoi(&b[..b.len()-1]).unwrap(),b);}
 #[test]fn reject_complete_or_header(){let b=fixture();assert!(salvage_eoi(&b).is_err());assert!(salvage_eoi(&b[..10]).is_err());}
}
