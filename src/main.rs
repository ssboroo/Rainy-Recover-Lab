use std::{env,fs::File,io::{self,Read},path::Path};
const SIGS: &[(&str,&[u8])] = &[("JPEG",b"\xff\xd8\xff"),("PNG",b"\x89PNG\r\n\x1a\n"),("PDF",b"%PDF-"),("ZIP",b"PK\x03\x04")];
fn scan<R:Read>(mut reader:R,mut emit:impl FnMut(u64,&str))->io::Result<()> {
 let mut buf=vec![0u8;1024*1024+7]; let mut carry=0; let mut base=0u64;
 loop { let n=reader.read(&mut buf[carry..])?; let end=carry+n;
 if n==0 {break}
 for i in 0..end { for &(name,sig) in SIGS { if i+sig.len()<=end && i+sig.len()>carry && buf[i..].starts_with(sig) {emit(base+i as u64,name);} } }
 let keep=end.min(7); buf.copy_within(end-keep..end,0); base=base.checked_add((end-keep) as u64).ok_or_else(||io::Error::new(io::ErrorKind::InvalidData,"offset overflow"))?; carry=keep;
 } Ok(())
}
fn main()->io::Result<()> {
 let path=env::args_os().nth(1).ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"usage: rainy-recover IMAGE"))?;
 let p=Path::new(&path);
 if !p.is_file(){return Err(io::Error::new(io::ErrorKind::InvalidInput,"regular image file required"));}
 let f=File::open(p)?; if !f.metadata()?.is_file(){return Err(io::Error::new(io::ErrorKind::InvalidInput,"not a regular file"));}
 eprintln!("Signature candidates only; not validated or recovered files.");
 scan(f,|offset,kind|println!("{offset}\t{kind}"))
}
#[cfg(test)] mod tests {use super::*; #[test] fn signatures(){let mut hits=vec![];scan(&b"abc%PDF-123PK\x03\x04"[..],|o,k|hits.push((o,k.to_string()))).unwrap();assert_eq!(hits,vec![(3,"PDF".into()),(11,"ZIP".into())]);} #[test] fn boundary(){let mut data=vec![0;1024*1024-2];data.extend_from_slice(b"%PDF-");let mut hits=vec![];scan(&data[..],|o,k|hits.push((o,k.to_string()))).unwrap();assert_eq!(hits,vec![(1024*1024-2,"PDF".into())]);}}
