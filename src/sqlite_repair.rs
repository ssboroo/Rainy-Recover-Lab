//! Read-only SQLite geometry diagnostics; not a database integrity checker.
use std::io::{self,Read};
#[derive(Debug,PartialEq,Eq)]
pub struct Report{pub page_size:u32,pub complete_pages:u64,pub trailing_bytes:u64,pub declared_pages:u32,pub declared_count_current:bool}
pub fn inspect(mut r:impl Read,length:u64)->io::Result<Report>{
 let bad=||io::Error::new(io::ErrorKind::InvalidData,"invalid SQLite header");
 if length<100{return Err(bad());}
 let mut h=[0u8;100];r.read_exact(&mut h)?;
 if &h[..16]!=b"SQLite format 3\0"{return Err(bad());}
 let raw=u16::from_be_bytes([h[16],h[17]]);
 let page_size=if raw==1{65536}else{raw as u32};
 if !(512..=65536).contains(&page_size)||!page_size.is_power_of_two()||page_size-(h[20] as u32)<480{return Err(bad());}
 if !matches!(h[18],1|2)||!matches!(h[19],1|2)||h[21..24]!=[64,32,32]{return Err(bad());}
 let field=|i:usize|u32::from_be_bytes(h[i..i+4].try_into().unwrap());
 let declared_pages=field(28);
 Ok(Report{page_size,complete_pages:length/page_size as u64,trailing_bytes:length%page_size as u64,declared_pages,declared_count_current:declared_pages!=0&&field(24)==field(92)})
}
#[cfg(test)]mod tests{
 use super::*;
 fn header()->[u8;100]{let mut h=[0;100];h[..16].copy_from_slice(b"SQLite format 3\0");h[16]=16;h[18]=1;h[19]=1;h[21..24].copy_from_slice(&[64,32,32]);h[31]=2;h}
 #[test]fn geometry(){let h=header();let r=inspect(&h[..],8193).unwrap();assert_eq!((r.page_size,r.complete_pages,r.trailing_bytes),(4096,2,1));assert!(r.declared_count_current);}
 #[test]fn invalid(){let mut h=header();h[16]=3;assert!(inspect(&h[..],4096).is_err());}
 #[test]fn large_page(){let mut h=header();h[16]=0;h[17]=1;assert_eq!(inspect(&h[..],65536).unwrap().page_size,65536);}
 #[test]fn short(){assert!(inspect(&header()[..50],4096).is_err());}
}
