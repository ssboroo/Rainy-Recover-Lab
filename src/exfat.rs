//! Read-only exFAT boot geometry, not boot checksum validation.
#[derive(Debug,PartialEq,Eq)]
pub struct Geometry{pub sector:u64,pub cluster_bytes:u64,pub heap:u64,pub clusters:u64,pub root:u64}
pub fn parse(b:&[u8],image_len:u64)->Option<Geometry>{
 if b.len()<512||&b[3..11]!=b"EXFAT   "||b[510..512]!=[0x55,0xaa]||b[11..64].iter().any(|&x|x!=0){return None;}
 let u32at=|i:usize|u32::from_le_bytes(b[i..i+4].try_into().unwrap()) as u64;
 let total=u64::from_le_bytes(b[72..80].try_into().unwrap());
 let (fat,flen,heap,clusters,root)=(u32at(80),u32at(84),u32at(88),u32at(92),u32at(96));
 let s=b[108];let c=b[109];let fats=b[110] as u64;
 if !(9..=12).contains(&s)||c>25-s||!matches!(fats,1|2)||fat<24||flen==0||clusters==0||clusters>0xfffffff5||root<2||root>=clusters+2{return None;}
 let sector=1u64<<s;let spc=1u64<<c;
 if total.checked_mul(sector)?>image_len||fat+flen*fats>heap||heap.checked_add(clusters.checked_mul(spc)?)?>total||flen*sector/4<clusters+2{return None;}
 Some(Geometry{sector,cluster_bytes:sector*spc,heap:heap*sector,clusters,root})
}
impl Geometry{pub fn offset(&self,n:u64)->Option<u64>{if n<2||n>=self.clusters+2{return None;}self.heap.checked_add((n-2).checked_mul(self.cluster_bytes)?)}}
#[cfg(test)]mod tests{
 use super::*;
 fn boot()->[u8;512]{let mut b=[0;512];b[3..11].copy_from_slice(b"EXFAT   ");b[72..80].copy_from_slice(&1000u64.to_le_bytes());for (i,v) in [(80,24u32),(84,8),(88,32),(92,100),(96,2)]{b[i..i+4].copy_from_slice(&v.to_le_bytes());}b[108]=9;b[109]=3;b[110]=1;b[510]=0x55;b[511]=0xaa;b}
 #[test]fn geometry(){let g=parse(&boot(),512000).unwrap();assert_eq!(g.offset(3),Some(32*512+4096));assert_eq!(g.offset(102),None);}
 #[test]fn truncated(){assert!(parse(&boot(),512).is_none());}
 #[test]fn invalid_shift(){let mut b=boot();b[109]=255;assert!(parse(&b,512000).is_none());}
}
