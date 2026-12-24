//! Read-only FAT32 volume geometry. Offsets relative to volume start.
#[derive(Debug,PartialEq,Eq)]
pub struct Geometry{pub sector:u64,pub cluster_sectors:u64,pub fat_start:u64,pub data_start:u64,pub clusters:u64,pub root:u64}
pub fn parse(b:&[u8],volume_bytes:u64)->Option<Geometry>{
 if b.len()<512||b[510..512]!=[0x55,0xaa]{return None;}
 let u16at=|i:usize|u16::from_le_bytes(b[i..i+2].try_into().unwrap()) as u64;
 let u32at=|i:usize|u32::from_le_bytes(b[i..i+4].try_into().unwrap()) as u64;
 let sector=u16at(11);let cluster_sectors=b[13] as u64;let reserved=u16at(14);let fats=b[16] as u64;let fat=u32at(36);let total=u32at(32);let root=u32at(44);
 if !matches!(sector,512|1024|2048|4096)||!cluster_sectors.is_power_of_two()||cluster_sectors>128||reserved==0||!matches!(fats,1|2)||fat==0||u16at(17)!=0||u16at(19)!=0||u16at(22)!=0||u16at(42)!=0{return None;}
 let data=reserved+fats*fat;
 if total<=data||total.checked_mul(sector)?>volume_bytes{return None;}
 let clusters=(total-data)/cluster_sectors;
 if !(65525..=0x0ffffff5).contains(&clusters)||fat*sector/4<clusters+2||root<2||root>=clusters+2{return None;}
 Some(Geometry{sector,cluster_sectors,fat_start:reserved*sector,data_start:data*sector,clusters,root})
}
impl Geometry{pub fn cluster_offset(&self,n:u64)->Option<u64>{if n<2||n>=self.clusters+2{return None;}self.data_start.checked_add((n-2).checked_mul(self.cluster_sectors)?.checked_mul(self.sector)?)}}
#[cfg(test)]mod tests{
 use super::*;
 fn boot()->[u8;512]{let mut b=[0;512];b[11..13].copy_from_slice(&512u16.to_le_bytes());b[13]=1;b[14]=32;b[16]=2;b[32..36].copy_from_slice(&70000u32.to_le_bytes());b[36..40].copy_from_slice(&600u32.to_le_bytes());b[44]=2;b[510]=0x55;b[511]=0xaa;b}
 #[test]fn geometry(){let g=parse(&boot(),70000*512).unwrap();assert_eq!(g.cluster_offset(2),Some(1232*512));assert_eq!(g.cluster_offset(1),None);}
 #[test]fn truncated_volume(){assert!(parse(&boot(),512).is_none());}
 #[test]fn invalid_cluster(){let mut b=boot();b[13]=3;assert!(parse(&b,70000*512).is_none());}
}
