//! Read-only NTFS record validation. No physical device access.
#[derive(Debug,PartialEq,Eq)]
pub struct Geometry{pub sector:u64,pub cluster:u64,pub mft:u64,pub record:u64}
pub fn parse(b:&[u8],length:u64)->Option<Geometry>{
 if b.len()<512||&b[3..11]!=b"NTFS    "||b[510..512]!=[0x55,0xaa]{return None;}
 let sector=u16::from_le_bytes([b[11],b[12]]) as u64;
 let spc=b[13] as u64;
 if !matches!(sector,512|1024|2048|4096)||!spc.is_power_of_two()||spc>128{return None;}
 let cluster=sector*spc;
 let total=u64::from_le_bytes(b[40..48].try_into().ok()?).checked_mul(sector)?;
 let mft=u64::from_le_bytes(b[48..56].try_into().ok()?).checked_mul(cluster)?;
 let code=b[64] as i8;
 let record=if code<0{1u64.checked_shl(-(code as i32) as u32)?}else{cluster.checked_mul(code as u64)?};
 if total>length||record<sector||record>65536||record%sector!=0||mft.checked_add(record)?>total{return None;}
 Some(Geometry{sector,cluster,mft,record})
}
/// Restore update sequence fixups on a private record copy, rejecting torn records.
pub fn fixup(raw:&[u8],sector:usize)->Option<Vec<u8>>{
 if !matches!(sector,512|1024|2048|4096)||raw.len()<sector||raw.len()>65536||raw.len()%sector!=0||!raw.starts_with(b"FILE"){return None;}
 let off=u16::from_le_bytes([raw[4],raw[5]]) as usize;
 let count=u16::from_le_bytes([raw[6],raw[7]]) as usize;
 if count!=raw.len()/sector+1||off<8||off%2!=0||off.checked_add(count*2)?>sector-2{return None;}
 let usa=raw.get(off..off+count*2)?;
 let mut out=raw.to_vec();
 for i in 1..count{let p=i*sector-2;if raw[p..p+2]!=usa[..2]{return None;}out[p..p+2].copy_from_slice(&usa[i*2..i*2+2]);}
 Some(out)
}
#[cfg(test)]mod tests{
 use super::*;
 fn boot()->[u8;512]{let mut b=[0;512];b[3..11].copy_from_slice(b"NTFS    ");b[12]=2;b[13]=8;b[40..48].copy_from_slice(&1000u64.to_le_bytes());b[48]=4;b[64]=246;b[510]=85;b[511]=170;b}
 #[test]fn geometry(){assert_eq!(parse(&boot(),512000),Some(Geometry{sector:512,cluster:4096,mft:16384,record:1024}));}
 #[test]fn truncated(){assert!(parse(&boot(),512).is_none());}
 fn rec()->Vec<u8>{let mut b=vec![0;1024];b[..4].copy_from_slice(b"FILE");b[4]=48;b[6]=3;b[48..54].copy_from_slice(&[1,2,3,4,5,6]);b[510..512].copy_from_slice(&[1,2]);b[1022..].copy_from_slice(&[1,2]);b}
 #[test]fn restores(){let b=fixup(&rec(),512).unwrap();assert_eq!(&b[510..512],&[3,4]);assert_eq!(&b[1022..],&[5,6]);}
 #[test]fn torn(){let mut b=rec();b[510]=0;assert!(fixup(&b,512).is_none());}
}
