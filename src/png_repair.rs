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

 /// Remove only corrupt optional text/time metadata; preserve all other chunks.
 /// Output is a structural candidate, not a decoded/validated image.
 pub fn salvage_metadata(input:&[u8])->io::Result<(Vec<u8>,usize)>{
  let bad=||io::Error::new(io::ErrorKind::InvalidData,"unsafe PNG repair");
  if input.len()>32*1024*1024{return Err(bad());}
  let chunks=diagnose(input,input.len() as u64,65536)?;
  if chunks.first().map(|c|(&c.kind,c.length))!=Some((b"IHDR",13)) || !chunks.iter().any(|c|&c.kind==b"IDAT"){return Err(bad());}
  let mut output=input[..8].to_vec();let mut removed=0;
  for c in chunks{
   if !c.crc_ok {
    if matches!(&c.kind,b"tEXt"|b"zTXt"|b"iTXt"|b"tIME"){removed+=1;continue;}
    return Err(bad());
   }
   let start=c.offset as usize;let end=start+12+c.length as usize;
   if &c.kind==b"IEND"&&(c.length!=0||end!=input.len()){return Err(bad());}
   output.extend_from_slice(&input[start..end]);
  }
  Ok((output,removed))
 }
 #[cfg(test)]mod salvage_tests{
 use super::*;
 fn chunk(b:&mut Vec<u8>,kind:&[u8;4],data:&[u8],damage:bool){
 b.extend_from_slice(&(data.len() as u32).to_be_bytes());b.extend_from_slice(kind);b.extend_from_slice(data);
 let value=!crc(crc(!0,kind),data);b.extend_from_slice(&(value^u32::from(damage)).to_be_bytes());
 }
 fn fixture(kind:&[u8;4])->Vec<u8>{let mut b=b"\x89PNG\r\n\x1a\n".to_vec();chunk(&mut b,b"IHDR",&[0;13],false);chunk(&mut b,kind,b"x",true);chunk(&mut b,b"IDAT",b"x",false);chunk(&mut b,b"IEND",b"",false);b}
 #[test]fn removes_text(){let b=fixture(b"tEXt");let (out,n)=salvage_metadata(&b).unwrap();assert_eq!(n,1);assert_eq!(out.len(),b.len()-13);assert!(diagnose(&out[..],out.len() as u64,4).unwrap().iter().all(|c|c.crc_ok));}
 #[test]fn refuses_corrupt_image_data(){assert!(salvage_metadata(&fixture(b"IDAT")).is_err());}
 }
