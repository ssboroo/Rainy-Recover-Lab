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

#[derive(Debug,PartialEq,Eq)]
pub struct DeletedRecord{pub names:Vec<(String,u64)>,pub resident:Option<Vec<u8>>}
/// Accepts a private, fixup-validated MFT record. No attribute-list traversal.
pub fn deleted_record(b:&[u8])->Option<DeletedRecord>{
 parse_base_record(b, 0)
}

/// Names of a live base directory, after update-sequence fixup.
pub fn directory_names(b:&[u8])->Option<Vec<(String,u64)>>{
 Some(parse_base_record(b, 3)?.names)
}

fn parse_base_record(b:&[u8], expected_flags:usize)->Option<DeletedRecord>{
 if b.len()<48||b.len()>65536||!b.starts_with(b"FILE"){return None;}
 let u16at=|i:usize|u16::from_le_bytes(b[i..i+2].try_into().unwrap()) as usize;
 let flags=u16at(22);
 if flags&3!=expected_flags||b[32..40].iter().any(|&v|v!=0){return None;}
 let used=u32::from_le_bytes(b[24..28].try_into().ok()?) as usize;
 let mut p=u16at(20);
 if used>b.len()||p<48||p%8!=0||p>=used{return None;}
 let mut out=DeletedRecord{names:Vec::new(),resident:None};
 let mut data_seen=false;
 while p+4<=used{
 let kind=u32::from_le_bytes(b[p..p+4].try_into().ok()?);
 if kind==0xffffffff{return Some(out);}
 if p+16>used{return None;}
 let len=u32::from_le_bytes(b[p+4..p+8].try_into().ok()?) as usize;
 if len<24||len%8!=0||p+len>used{return None;}
 let a=&b[p..p+len];p+=len;
 if a[8]>1{return None;}
 if kind==0x20{return None;}
 if kind==0x80&&a[9]==0{if data_seen{return None;}data_seen=true;}
 if a[8]!=0{continue;}
 let n=u32::from_le_bytes(a[16..20].try_into().ok()?) as usize;
 let off=u16::from_le_bytes(a[20..22].try_into().ok()?) as usize;
 if off<24{return None;}
 let v=a.get(off..off.checked_add(n)?)?;
 if kind==0x30{
 if v.len()<66{return None;}
 let units=v[64] as usize;let name=v.get(66..66+units*2)?;
 let chars:Vec<u16>=name.chunks_exact(2).map(|x|u16::from_le_bytes([x[0],x[1]])).collect();
 let name=String::from_utf16(&chars).ok()?;
 let parent=u64::from_le_bytes(v[..8].try_into().ok()?);
 out.names.push((name,parent));
 }else if kind==0x80&&a[9]==0&&a[12..14]==[0,0]{out.resident=Some(v.to_vec());}
 }
 None
}
#[cfg(test)]mod deleted_tests{
 use super::*;
 fn record()->Vec<u8>{let mut b=vec![0;1024];b[..4].copy_from_slice(b"FILE");b[20]=48;b[24]=84;b[48]=0x80;b[52]=32;b[64]=3;b[68]=24;b[72..75].copy_from_slice(b"abc");b[80..84].fill(255);b}
 #[test]fn resident(){assert_eq!(deleted_record(&record()).unwrap().resident,Some(b"abc".to_vec()));}
 #[test]fn active(){let mut b=record();b[22]=1;assert!(deleted_record(&b).is_none());}
 #[test]fn corrupt(){let mut b=record();b[52]=0;assert!(deleted_record(&b).is_none());}
}

#[derive(Debug,PartialEq,Eq)]
pub struct Run{pub vcn:u64,pub lcn:Option<u64>,pub clusters:u64}
/// Decode mapping pairs from a validated nonresident attribute.
/// Sparse runs are represented explicitly; no allocation ownership is inferred.
pub fn runs(b:&[u8],start_vcn:u64,volume_clusters:u64,limit:usize)->Option<Vec<Run>>{
 let mut p=0usize;let mut vcn=start_vcn;let mut lcn=0i128;let mut out=Vec::new();
 while p<b.len(){
 let h=b[p];p+=1;if h==0{return Some(out);}
 if out.len()>=limit.min(65536){return None;}
 let n=(h&15) as usize;let m=(h>>4) as usize;
 if n==0||n>8||m>8||p+n+m>b.len(){return None;}
 let mut len=[0u8;8];len[..n].copy_from_slice(&b[p..p+n]);p+=n;
 let clusters=u64::from_le_bytes(len);if clusters==0{return None;}
 let physical=if m==0{None}else{
 let mut delta=[if b[p+m-1]&128!=0{255}else{0};8];delta[..m].copy_from_slice(&b[p..p+m]);p+=m;
 lcn=lcn.checked_add(i64::from_le_bytes(delta) as i128)?;
 let x=u64::try_from(lcn).ok()?;
 if x.checked_add(clusters)?>volume_clusters{return None;}Some(x)
 };
 out.push(Run{vcn,lcn:physical,clusters});vcn=vcn.checked_add(clusters)?;
 }
 None
}
#[cfg(test)]mod run_tests{
 use super::*;
 #[test]fn fragmented(){assert_eq!(runs(&[0x11,3,10,0x11,2,0xfd,0],0,100,8),Some(vec![Run{vcn:0,lcn:Some(10),clusters:3},Run{vcn:3,lcn:Some(7),clusters:2}]));}
 #[test]fn sparse(){assert_eq!(runs(&[1,4,0],0,100,8).unwrap()[0].lcn,None);}
 #[test]fn invalid(){for b in [&[0x11,1,255,0][..],&[0x11,2,99,0],&[0x11,1,2],&[0x11,0,2,0]]{assert!(runs(b,0,100,8).is_none());}}
 #[test]fn limit(){assert!(runs(&[0x11,1,2,0],0,100,0).is_none());}
}

#[derive(Debug,PartialEq,Eq)]
pub enum Allocation{Free,Allocated,Unknown}
/// Assess supplied runs against a verified volume bitmap. Free does not prove original data survives.
pub fn assess_runs(bitmap:&[u8],runs:&[Run],volume_clusters:u64)->Allocation{
 let mut budget=1048576u64;
 let mut expected=0u64;
 let mut unknown=false;
 if runs.is_empty(){return Allocation::Unknown;}
 for run in runs{
 if run.vcn!=expected||run.clusters==0{return Allocation::Unknown;}
 let Some(next)=expected.checked_add(run.clusters) else{return Allocation::Unknown;};expected=next;
 let Some(start)=run.lcn else{continue;};
 let Some(end)=start.checked_add(run.clusters) else{return Allocation::Unknown;};
 if end>volume_clusters||run.clusters>budget{return Allocation::Unknown;}
 budget-=run.clusters;
 for n in start..end{
 match usize::try_from(n/8).ok().and_then(|i|bitmap.get(i)){
 Some(v) if v&(1u8<<(n%8))!=0=>return Allocation::Allocated,
 Some(_)=>{},
 None=>unknown=true
 }
 }
 }
 if unknown{Allocation::Unknown}else{Allocation::Free}
}
#[cfg(test)]mod allocation_tests{
 use super::*;
 fn run()->Run{Run{vcn:0,lcn:Some(3),clusters:2}}
 #[test]fn free(){assert_eq!(assess_runs(&[0],&[run()],8),Allocation::Free);}
 #[test]fn reused(){assert_eq!(assess_runs(&[16],&[run()],8),Allocation::Allocated);}
 #[test]fn missing(){assert_eq!(assess_runs(&[],&[run()],8),Allocation::Unknown);}
 #[test]fn outside(){assert_eq!(assess_runs(&[0],&[run()],4),Allocation::Unknown);}
 #[test]fn discontinuous(){let mut r=run();r.vcn=1;assert_eq!(assess_runs(&[0],&[r],8),Allocation::Unknown);}
}

 /// Extract an uncompressed, unencrypted candidate from an immutable volume image.
 /// Caller verifies attribute flags, bitmap provenance and destination isolation.
 pub fn extract(r:&mut(impl std::io::Read+std::io::Seek),w:&mut impl std::io::Write,runs:&[Run],bitmap:&[u8],cluster:u64,size:u64,image_len:u64)->std::io::Result<()>{
 use std::io::{Error,ErrorKind,SeekFrom};
 let bad=||Error::new(ErrorKind::InvalidData,"unsafe candidate extent");
 if cluster==0||!cluster.is_power_of_two()||runs.len()>65536||assess_runs(bitmap,runs,image_len/cluster)!=Allocation::Free{return Err(bad());}
 let needed=size/cluster+u64::from(size%cluster!=0);
 let mut total=0u64;let mut physical=Vec::new();
 for run in runs{
 total=total.checked_add(run.clusters).ok_or_else(bad)?;
 if let Some(n)=run.lcn{physical.push((n,n.checked_add(run.clusters).ok_or_else(bad)?));}
 }
 physical.sort_unstable();
 if total!=needed||physical.windows(2).any(|v|v[0].1>v[1].0){return Err(bad());}
 let mut buf=[0u8;8192];let mut left=size;
 for run in runs{
 let mut remaining=left.min(run.clusters.checked_mul(cluster).ok_or_else(bad)?);left-=remaining;
 if let Some(n)=run.lcn{r.seek(SeekFrom::Start(n.checked_mul(cluster).ok_or_else(bad)?))?;}
 while remaining>0{
 let count=remaining.min(buf.len() as u64) as usize;
 if run.lcn.is_some(){r.read_exact(&mut buf[..count])?;}else{buf[..count].fill(0);}
 w.write_all(&buf[..count])?;remaining-=count as u64;
 }
 }
 w.flush()
 }
 #[cfg(test)]mod extraction_tests{
 use super::*;use std::io::Cursor;
 #[test]fn fragmented_sparse(){let mut out=Vec::new();let runs=[Run{vcn:0,lcn:Some(2),clusters:1},Run{vcn:1,lcn:None,clusters:1},Run{vcn:2,lcn:Some(0),clusters:1}];extract(&mut Cursor::new(vec![1,2,3,4,5,6]),&mut out,&runs,&[0],2,5,6).unwrap();assert_eq!(out,vec![5,6,0,0,1]);}
 #[test]fn allocated(){let mut out=Vec::new();assert!(extract(&mut Cursor::new(vec![0;8]),&mut out,&[Run{vcn:0,lcn:Some(1),clusters:1}],&[2],2,2,8).is_err());assert!(out.is_empty());}
 #[test]fn overlap(){let mut out=Vec::new();let runs=[Run{vcn:0,lcn:Some(1),clusters:1},Run{vcn:1,lcn:Some(1),clusters:1}];assert!(extract(&mut Cursor::new(vec![0;8]),&mut out,&runs,&[0],2,4,8).is_err());assert!(out.is_empty());}
 }

 /// Decode LZNT1 chunks with a caller-specified output limit (maximum 16 MiB).
 /// NTFS compression-unit assembly is a separate responsibility.
 pub fn lznt1(input:&[u8],limit:usize)->Option<Vec<u8>>{
 let limit=limit.min(16*1024*1024);let mut out=Vec::new();let mut p=0;
 while p<input.len(){
 let h=u16::from_le_bytes(input.get(p..p+2)?.try_into().ok()?);p+=2;
 if h==0{return if input[p..].iter().all(|&v|v==0){Some(out)}else{None};}
 if h&0x7000!=0x3000{return None;}
 let n=(h as usize&0xfff)+1;let b=input.get(p..p+n)?;p+=n;
 let base=out.len();
 if h&0x8000==0{if out.len().checked_add(n)?>limit{return None;}out.extend_from_slice(b);continue;}
 let mut i=0;
 while i<b.len(){
 let flags=b[i];i+=1;
 if i==b.len(){return None;}
 for bit in 0..8{
 if i==b.len(){break;}
 if flags&(1<<bit)==0{
 if out.len()-base>=4096||out.len()>=limit{return None;}out.push(b[i]);i+=1;
 }else{
 let token=u16::from_le_bytes(b.get(i..i+2)?.try_into().ok()?) as usize;i+=2;
 let pos=out.len()-base;if pos==0{return None;}
 let mut mask=0xfff;let mut shift=12;let mut q=pos-1;
 while q>=16{mask>>=1;shift-=1;q>>=1;}
 let count=(token&mask)+3;let distance=(token>>shift)+1;
 if distance>pos||pos+count>4096||out.len().checked_add(count)?>limit{return None;}
 for _ in 0..count{let v=out[out.len()-distance];out.push(v);}
 }
 }
 }
 }
 Some(out)
 }
 #[cfg(test)]mod lznt1_tests{
 use super::*;
 #[test]fn raw(){assert_eq!(lznt1(&[2,0x30,1,2,3],3),Some(vec![1,2,3]));}
 #[test]fn compressed(){assert_eq!(lznt1(&[3,0xb0,2,b'A',0,0],4),Some(b"AAAA".to_vec()));}
 #[test]fn limit(){assert!(lznt1(&[3,0xb0,2,b'A',0,0],3).is_none());}
 #[test]fn bad_reference(){assert!(lznt1(&[2,0xb0,1,0,0],4096).is_none());}
 #[test]fn truncated(){assert!(lznt1(&[2,0x30,1],4096).is_none());}
 }

pub fn mirror_offset(boot:&[u8],length:u64)->Option<u64>{
 let g=parse(boot,length)?;
 let total=u64::from_le_bytes(boot[40..48].try_into().ok()?).checked_mul(g.sector)?;
 let offset=u64::from_le_bytes(boot[56..64].try_into().ok()?).checked_mul(g.cluster)?;
 if offset==g.mft||offset.checked_add(g.record)?>total{return None;}
 Some(offset)
}
#[derive(Debug,PartialEq,Eq)]
pub enum MirrorEvidence{Matching,PrimaryOnly,MirrorOnly,Conflict,Neither}
/// Compare corresponding raw records supplied by the caller.
/// Fixup validity is not proof of freshness or semantic correctness.
pub fn compare_mirror(primary:&[u8],mirror:&[u8],sector:usize)->MirrorEvidence{
 match (fixup(primary,sector),fixup(mirror,sector)){
 (Some(a),Some(b)) if a==b=>MirrorEvidence::Matching,
 (Some(_),Some(_))=>MirrorEvidence::Conflict,
 (Some(_),None)=>MirrorEvidence::PrimaryOnly,
 (None,Some(_))=>MirrorEvidence::MirrorOnly,
 (None,None)=>MirrorEvidence::Neither
 }
}
#[cfg(test)]mod mirror_tests{
 use super::*;
 fn rec()->Vec<u8>{let mut b=vec![0;1024];b[..4].copy_from_slice(b"FILE");b[4]=48;b[6]=3;b[48..54].copy_from_slice(&[1,2,3,4,5,6]);b[510..512].copy_from_slice(&[1,2]);b[1022..].copy_from_slice(&[1,2]);b}
 #[test]fn matching(){let b=rec();assert_eq!(compare_mirror(&b,&b,512),MirrorEvidence::Matching);}
 #[test]fn fallback(){let b=rec();assert_eq!(compare_mirror(&[],&b,512),MirrorEvidence::MirrorOnly);}
 #[test]fn conflict(){let b=rec();let mut c=b.clone();c[100]=1;assert_eq!(compare_mirror(&b,&c,512),MirrorEvidence::Conflict);}
 #[test]fn neither(){assert_eq!(compare_mirror(&[],&[],512),MirrorEvidence::Neither);}
}
