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

#[derive(Debug,PartialEq,Eq)]
pub struct DeletedEntry{pub short_name:[u8;11],pub first_cluster:u64,pub size:u64}
/// Parse one directory block; deleted first name byte is unknown.
/// Cluster location is evidence only, not proof of contiguous allocation.
pub fn deleted_entries(block:&[u8],g:&Geometry)->Vec<DeletedEntry>{
 let mut out=Vec::new();
 for e in block.chunks_exact(32).take(65536){
  if e[0]==0{break;}
  if e[0]!=0xe5||e[11]&0x18!=0||e[11]&0xc0!=0{continue;}
  let high=u16::from_le_bytes([e[20],e[21]]) as u64;
  let low=u16::from_le_bytes([e[26],e[27]]) as u64;
  let first_cluster=((high<<16)|low)&0x0fffffff;
  let size=u32::from_le_bytes(e[28..32].try_into().unwrap()) as u64;
  if size>0&&g.cluster_offset(first_cluster).is_none(){continue;}
  if size>g.clusters*g.cluster_sectors*g.sector{continue;}
  let mut short_name:[u8;11]=e[..11].try_into().unwrap();short_name[0]=b'?';
  out.push(DeletedEntry{short_name,first_cluster,size});
 }
 out
}
#[cfg(test)]mod directory_tests{
 use super::*;
 fn geometry()->Geometry{Geometry{sector:512,cluster_sectors:1,fat_start:512,data_start:4096,clusters:70000,root:2}}
 fn entry()->[u8;32]{let mut e=[0;32];e[..11].copy_from_slice(b"\xe5HOTO   JPG");e[11]=32;e[26]=5;e[28..32].copy_from_slice(&100u32.to_le_bytes());e}
 #[test]fn deleted(){let e=deleted_entries(&entry(),&geometry());assert_eq!(e.len(),1);assert_eq!(&e[0].short_name,b"?HOTO   JPG");assert_eq!(e[0].first_cluster,5);assert_eq!(e[0].size,100);}
 #[test]fn ignores_lfn_and_invalid(){let mut e=entry();e[11]=15;assert!(deleted_entries(&e,&geometry()).is_empty());e[11]=32;e[26]=1;assert!(deleted_entries(&e,&geometry()).is_empty());}
 #[test]fn stops_at_end(){let mut b=vec![0;32];b.extend_from_slice(&entry());assert!(deleted_entries(&b,&geometry()).is_empty());}
}

#[derive(Debug,PartialEq,Eq)]
pub enum ChainEnd{End,Free,Bad,Invalid,Loop,Limit}
/// Follow a supplied FAT table without assuming deleted clusters are contiguous.
pub fn chain(fat:&[u8],g:&Geometry,start:u64,limit:usize)->(Vec<u64>,ChainEnd){
 let mut seen=std::collections::BTreeSet::new();
 let mut out=Vec::new();let mut n=start;
 loop{
 if g.cluster_offset(n).is_none(){return(out,ChainEnd::Invalid);}
 if seen.contains(&n){return(out,ChainEnd::Loop);}
 if out.len()>=limit.min(65536){return(out,ChainEnd::Limit);}
 let Some(i)=n.checked_mul(4).and_then(|x|usize::try_from(x).ok()) else{return(out,ChainEnd::Invalid);};
 let Some(v)=i.checked_add(4).and_then(|end|fat.get(i..end)) else{return(out,ChainEnd::Invalid);};
 let next=(u32::from_le_bytes(v.try_into().unwrap())&0x0fffffff) as u64;
 seen.insert(n);out.push(n);
 match next{0=>return(out,ChainEnd::Free),0x0ffffff7=>return(out,ChainEnd::Bad),0x0ffffff8..=0x0fffffff=>return(out,ChainEnd::End),1|0x0ffffff0..=0x0ffffff6=>return(out,ChainEnd::Invalid),_=>n=next}
 }
}
#[cfg(test)]mod chain_tests{
 use super::*;
 fn g()->Geometry{Geometry{sector:512,cluster_sectors:1,fat_start:512,data_start:4096,clusters:70000,root:2}}
 fn table(v:u32)->Vec<u8>{let mut b=vec![0;24];b[8..12].copy_from_slice(&5u32.to_le_bytes());b[20..24].copy_from_slice(&v.to_le_bytes());b}
 #[test]fn fragmented(){assert_eq!(chain(&table(0x0fffffff),&g(),2,8),(vec![2,5],ChainEnd::End));}
 #[test]fn cycle(){assert_eq!(chain(&table(2),&g(),2,8),(vec![2,5],ChainEnd::Loop));}
 #[test]fn free(){assert_eq!(chain(&table(0),&g(),2,8),(vec![2,5],ChainEnd::Free));}
 #[test]fn bounded(){assert_eq!(chain(&table(5),&g(),2,1),(vec![2],ChainEnd::Limit));}
 #[test]fn bad(){assert_eq!(chain(&table(0x0ffffff7),&g(),2,8),(vec![2,5],ChainEnd::Bad));}
}

 /// Copy a complete supplied chain from a volume image to a caller-owned sink.
 /// Caller must independently verify ownership and destination isolation.
 pub fn copy_chain(r:&mut(impl std::io::Read+std::io::Seek),w:&mut impl std::io::Write,g:&Geometry,nodes:&[u64],end:ChainEnd,size:u64,image_len:u64)->std::io::Result<()>{
 use std::io::{Error,ErrorKind,SeekFrom};
 let bad=||Error::new(ErrorKind::InvalidData,"invalid or incomplete cluster chain");
 let unit=g.sector.checked_mul(g.cluster_sectors).filter(|v|*v>0).ok_or_else(bad)?;
 let needed=size/unit+u64::from(size%unit!=0);
 if end!=ChainEnd::End||needed!=nodes.len() as u64||nodes.len()>65536{return Err(bad());}
 let mut seen=std::collections::BTreeSet::new();
 let mut left=size;
 for &n in nodes{
 let offset=g.cluster_offset(n).ok_or_else(bad)?;
 if !seen.insert(n)||offset.checked_add(left.min(unit)).filter(|v|*v<=image_len).is_none(){return Err(bad());}
 left-=left.min(unit);
 }
 let mut buf=[0u8;8192];left=size;
 for &n in nodes{
 r.seek(SeekFrom::Start(g.cluster_offset(n).ok_or_else(bad)?))?;
 let mut remaining=left.min(unit);left-=remaining;
 while remaining>0{let count=remaining.min(buf.len() as u64) as usize;r.read_exact(&mut buf[..count])?;w.write_all(&buf[..count])?;remaining-=count as u64;}
 }
 w.flush()
 }
 #[cfg(test)]mod copy_tests{
 use super::*;use std::io::Cursor;
 fn g()->Geometry{Geometry{sector:512,cluster_sectors:1,fat_start:0,data_start:0,clusters:10,root:2}}
 #[test]fn fragmented_copy(){let mut b=vec![0;2048];b[..512].fill(1);b[1536..].fill(2);let mut out=Vec::new();copy_chain(&mut Cursor::new(b),&mut out,&g(),&[2,5],ChainEnd::End,520,2048).unwrap();assert_eq!(out.len(),520);assert_eq!(&out[512..],&[2;8]);}
 #[test]fn rejects_incomplete(){let mut out=Vec::new();assert!(copy_chain(&mut Cursor::new(vec![0;512]),&mut out,&g(),&[2],ChainEnd::Free,100,512).is_err());assert!(out.is_empty());}
 #[test]fn rejects_duplicate(){let mut out=Vec::new();assert!(copy_chain(&mut Cursor::new(vec![0;1024]),&mut out,&g(),&[2,2],ChainEnd::End,600,1024).is_err());assert!(out.is_empty());}
 }
