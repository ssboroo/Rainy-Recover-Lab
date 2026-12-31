//! Read-only NTFS record validation. No physical device access.
#[derive(Debug,PartialEq,Eq)]
pub struct Geometry{pub sector:u64,pub cluster:u64,pub mft:u64,pub record:u64}
pub fn parse(b:&[u8],length:u64)->Option<Geometry>{
 if b.len()<512||b[510..512]!=[0x55,0xaa]{return None;}
 parameters(b,length)
}
/// Geometry only. When there is no boot signature, the caller also has
/// to validate the on-disk MFT before treating this as an NTFS volume.
pub fn parameters(b:&[u8],length:u64)->Option<Geometry>{
 if b.len()<512||&b[3..11]!=b"NTFS    "{return None;}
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

/// Names of a deleted base directory, after update-sequence fixup.
pub fn deleted_directory_names(b:&[u8])->Option<Vec<(String,u64)>>{
 Some(parse_base_record(b, 2)?.names)
}

/// `$FILE_NAME` values from any base record, including live files.
pub fn file_names(b:&[u8])->Option<Vec<(String,u64)>>{
 if b.len()<48||!b.starts_with(b"FILE"){return None;}
 let flags=u16::from_le_bytes(b[22..24].try_into().ok()?) as usize;
 parse_base_record(b, flags&3).map(|r|r.names)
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
 if kind==0x80&&a[9]==0{if data_seen{return None;}data_seen=true;}
 if a[8]!=0{continue;}
 if kind==0x20{continue;}
 if a[9]!=0{continue;}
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

#[derive(Debug,Clone,PartialEq,Eq)]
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
pub fn allocation_status(a:&Allocation)->&'static str{
 match a{Allocation::Free=>"free",Allocation::Allocated=>"allocated",Allocation::Unknown=>"unknown"}
}
/// Assess supplied runs against a verified volume bitmap. Free does not prove original data survives.
pub fn assess_runs(bitmap:&[u8],runs:&[Run],volume_clusters:u64)->Allocation{
 assess_runs_with(runs, volume_clusters, |byte| usize::try_from(byte).ok().and_then(|i|bitmap.get(i)).copied())
}

/// Fetch allocation bytes on demand. Absence of a byte is never evidence of free space.
pub fn assess_runs_with(runs:&[Run],volume_clusters:u64,mut get:impl FnMut(u64)->Option<u8>)->Allocation{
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
 match get(n/8){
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

#[derive(Debug,PartialEq,Eq)]
pub struct AttrRef{pub kind:u32,pub start_vcn:u64,pub record:u64,pub name_len:u8}
#[derive(Debug,PartialEq,Eq)]
pub struct DataAttr{
 pub resident:Option<Vec<u8>>,
 pub runs:Vec<Run>,
 pub size:u64,
 pub initialized:u64,
 pub start_vcn:u64,
 pub flags:u16,
}

fn u16le(b:&[u8],i:usize)->u16{u16::from_le_bytes([b[i],b[i+1]])}
fn u32le(b:&[u8],i:usize)->u32{u32::from_le_bytes(b[i..i+4].try_into().unwrap())}
fn u64le(b:&[u8],i:usize)->u64{u64::from_le_bytes(b[i..i+8].try_into().unwrap())}

fn walk_attrs(b:&[u8])->Option<Vec<&[u8]>>{
 if b.len()<48||!b.starts_with(b"FILE"){return None;}
 let used=u32le(b,24) as usize;
 let mut p=u16le(b,20) as usize;
 if used>b.len()||p<48||p%8!=0||p>=used{return None;}
 let mut out=Vec::new();
 while p+4<=used{
  let kind=u32le(b,p);
  if kind==0xffffffff{return Some(out);}
  if p+16>used{return None;}
  let len=u32le(b,p+4) as usize;
  if len<24||len%8!=0||p+len>used{return None;}
  out.push(&b[p..p+len]);
  p+=len;
 }
 None
}

/// Attribute-list entries from a resident or already-assembled list buffer.
pub fn attribute_list(b:&[u8])->Option<Vec<AttrRef>>{
 let mut p=0usize;let mut out=Vec::new();
 while p+26<=b.len(){
  let kind=u32le(b,p);
  if kind==0||kind==0xffffffff{break;}
  let len=u16le(b,p+4) as usize;
  if len<26||p+len>b.len()||out.len()>=1024{return None;}
  out.push(AttrRef{kind,start_vcn:u64le(b,p+8),record:u64le(b,p+16)&0xffff_ffff_ffff,name_len:b[p+6]});
  p+=len;
 }
 if out.is_empty(){None}else{Some(out)}
}

fn resident_value(a:&[u8])->Option<&[u8]>{
 if a[8]!=0||a.len()<24{return None;}
 let n=u32le(a,16) as usize;
 let off=u16le(a,20) as usize;
 a.get(off..off.checked_add(n)?)
}

fn nonresident_runs(a:&[u8],volume_clusters:u64)->Option<(Vec<Run>,u64,u64,u64,u16)>{
 if a[8]!=1||a.len()<64{return None;}
 let start=u64le(a,16);
 let flags=u16le(a,12);
 let size=u64le(a,48);
 let initialized=u64le(a,56);
 let off=u16le(a,32) as usize;
 if off<64||initialized>size{return None;}
 let runs=runs(a.get(off..)?,start,volume_clusters,65536)?;
 Some((runs,size,initialized,start,flags))
}

/// Unnamed $DATA and optional $ATTRIBUTE_LIST from a fixup-validated record.
#[allow(clippy::type_complexity)]
pub fn record_data(b:&[u8],volume_clusters:u64)->Option<(Option<DataAttr>,Option<Vec<u8>>,Option<(Vec<Run>,u64)>)>{
 let mut data=None;let mut list_res=None;let mut list_runs=None;
 for a in walk_attrs(b)?{
  let kind=u32le(a,0);
  if a[9]!=0{continue;}
  if kind==0x20{
   if a[8]==0{list_res=Some(resident_value(a)?.to_vec());}
   else{let (runs,size,initialized,_,_)=nonresident_runs(a,volume_clusters)?;if initialized!=size{return None;}list_runs=Some((runs,size));}
  }else if kind==0x80{
   if a[8]==0{
    let v=resident_value(a)?;
    data=Some(DataAttr{resident:Some(v.to_vec()),runs:Vec::new(),size:v.len() as u64,initialized:v.len() as u64,start_vcn:0,flags:u16le(a,12)});
   }else{
    let (runs,size,initialized,start,flags)=nonresident_runs(a,volume_clusters)?;
    data=Some(DataAttr{resident:None,runs,size,initialized,start_vcn:start,flags});
   }
  }
 }
 Some((data,list_res,list_runs))
}

/// Parse an extension MFT record that belongs to `base_record`.
pub fn extension_data(b:&[u8],base_record:u64,volume_clusters:u64)->Option<DataAttr>{
 if b.len()<48||u64le(b,32)&0xffff_ffff_ffff!=base_record{return None;}
 record_data(b,volume_clusters)?.0
}

pub fn merge_data(parts:&mut [DataAttr])->Option<DataAttr>{
 if parts.is_empty(){return None;}
 parts.sort_by_key(|p|p.start_vcn);
 if parts[0].resident.is_some(){
  return if parts.len()==1{Some(parts[0].clone())}else{None};
 }
 let size=parts.iter().map(|p|p.size).max()?;
 let initialized=parts.iter().map(|p|p.initialized).max()?;
 let flags=parts[0].flags;
 let mut runs=Vec::new();
 for part in parts.iter(){
  if part.resident.is_some()||part.flags!=flags{return None;}
  runs.extend(part.runs.iter().cloned());
 }
 Some(DataAttr{resident:None,runs,size,initialized,start_vcn:0,flags})
}

impl Clone for DataAttr{
 fn clone(&self)->Self{Self{resident:self.resident.clone(),runs:self.runs.clone(),size:self.size,initialized:self.initialized,start_vcn:self.start_vcn,flags:self.flags}}
}
/// Copy unnamed $DATA bytes. Sparse runs become zeros. Compressed or encrypted streams are rejected.
pub fn copy_data(r:&mut(impl std::io::Read+std::io::Seek),w:&mut impl std::io::Write,data:&DataAttr,cluster:u64,image_len:u64)->std::io::Result<u64>{
 use std::io::{Error,ErrorKind,SeekFrom};
 let bad=||Error::new(ErrorKind::InvalidData,"unsupported or incomplete NTFS data stream");
 if data.flags&0x4001!=0||data.size>1u64<<32{return Err(bad());}
 if let Some(v)=&data.resident{
  if v.len() as u64!=data.size{return Err(bad());}
  w.write_all(v)?;w.flush()?;return Ok(data.size);
 }
 if cluster==0||!cluster.is_power_of_two(){return Err(bad());}
 let mut buf=[0u8;8192];let mut left=data.size;let mut written=0u64;
 let init=data.initialized.min(data.size);
 for run in &data.runs{
  if left==0{break;}
  let mut remaining=left.min(run.clusters.checked_mul(cluster).ok_or_else(bad)?);
  left-=remaining;
  if let Some(n)=run.lcn{
   let off=n.checked_mul(cluster).ok_or_else(bad)?;
   if off.checked_add(remaining).filter(|end|*end<=image_len).is_none(){return Err(bad());}
   r.seek(SeekFrom::Start(off))?;
  }
  while remaining>0{
   let count=remaining.min(buf.len() as u64) as usize;
   if written>=init{
    buf[..count].fill(0);
   }else if run.lcn.is_some(){
    let take=count.min((init-written) as usize);
    r.read_exact(&mut buf[..take])?;
    if take<count{buf[take..count].fill(0);}
   }else{buf[..count].fill(0);}
   w.write_all(&buf[..count])?;
   remaining-=count as u64;written+=count as u64;
  }
 }
 if written<data.size{
  while written<data.size{
   let count=((data.size-written) as usize).min(buf.len());
   buf[..count].fill(0);w.write_all(&buf[..count])?;written+=count as u64;
  }
 }
 w.flush()?;Ok(data.size)
}

#[cfg(test)]mod content_tests{
 use super::*;
 #[test]fn resident_copy(){
  let data=DataAttr{resident:Some(b"xyz".to_vec()),runs:vec![],size:3,initialized:3,start_vcn:0,flags:0};
  let mut out=Vec::new();
  assert_eq!(copy_data(&mut std::io::Cursor::new([]),&mut out,&data,512,0).unwrap(),3);
  assert_eq!(out,b"xyz");
 }
 #[test]fn list_entry(){
  let mut b=vec![0u8;32];
  b[0]=0x80;b[4]=32;b[16]=7;
  assert_eq!(attribute_list(&b).unwrap()[0].record,7);
 }
}

fn attr_name(a:&[u8])->Option<String>{
 if a.len()<24{return None;}
 let n=a[9] as usize;
 if n==0{return Some(String::new());}
 let off=u16le(a,10) as usize;
 let raw=a.get(off..off.checked_add(n*2)?)?;
 let units:Vec<u16>=raw.chunks_exact(2).map(|x|u16::from_le_bytes([x[0],x[1]])).collect();
 String::from_utf16(&units).ok()
}

/// Named `$DATA` stream such as `$J`, resident or non-resident.
pub fn named_data(b:&[u8],name:&str,volume_clusters:u64)->Option<DataAttr>{
 for a in walk_attrs(b)?{
  if u32le(a,0)!=0x80{continue;}
  if attr_name(a)?.as_str()!=name{continue;}
  if a[8]==0{
   let v=resident_value(a)?;
   return Some(DataAttr{resident:Some(v.to_vec()),runs:Vec::new(),size:v.len() as u64,initialized:v.len() as u64,start_vcn:0,flags:u16le(a,12)});
  }
  let (runs,size,initialized,start,flags)=nonresident_runs(a,volume_clusters)?;
  return Some(DataAttr{resident:None,runs,size,initialized,start_vcn:start,flags});
 }
 None
}

#[derive(Debug,Clone,PartialEq,Eq)]
pub struct UsnRecord{
 pub major:u16,
 pub usn:u64,
 pub timestamp:u64,
 pub reason:u32,
 pub file_ref:u64,
 pub parent_ref:u64,
 pub name:String,
}

fn utf16_name(raw:&[u8])->Option<String>{
 if raw.len()%2!=0||raw.len()>512{return None;}
 let units:Vec<u16>=raw.chunks_exact(2).map(|x|u16::from_le_bytes([x[0],x[1]])).collect();
 String::from_utf16(&units).ok()
}

/// Parse one USN_RECORD_V2 or V3. Returns the record and its padded length.
pub fn usn_record(b:&[u8])->Option<(UsnRecord,usize)>{
 if b.len()<60{return None;}
 let len=u32le(b,0) as usize;
 if len<60||len>b.len()||len>4096{return None;}
 let major=u16le(b,4);
 let (file_ref,parent_ref,usn,timestamp,reason,name_len,name_off)=if major==2{
  (u64le(b,8),u64le(b,16),u64le(b,24),u64le(b,32),u32le(b,40),u16le(b,56) as usize,u16le(b,58) as usize)
 }else if major==3{
  if len<76||b.len()<76{return None;}
  (u64le(b,8),u64le(b,24),u64le(b,40),u64le(b,48),u32le(b,56),u16le(b,72) as usize,u16le(b,74) as usize)
 }else{return None;};
 if name_off<60||name_len==0||name_len%2!=0||name_off.checked_add(name_len)?>len{return None;}
 let name=utf16_name(b.get(name_off..name_off+name_len)?)?;
 let padded=(len+7)&!7;
 Some((UsnRecord{major,usn,timestamp,reason,file_ref,parent_ref,name},padded.min(b.len())))
}

pub fn usn_reason_label(reason:u32)->String{
 let mut parts=Vec::new();
 if reason&0x0000_0100!=0{parts.push("create");}
 if reason&0x0000_0200!=0{parts.push("delete");}
 if reason&0x0000_1000!=0{parts.push("rename-old");}
 if reason&0x0000_2000!=0{parts.push("rename-new");}
 if reason&0x8000_0000!=0{parts.push("close");}
 if parts.is_empty(){format!("0x{reason:08x}")}else{parts.join("|")}
}

#[cfg(test)]
mod usn_tests{
 use super::*;
 fn v2(name:&str,reason:u32)->Vec<u8>{
  let units:Vec<u16>=name.encode_utf16().collect();
  let name_bytes=units.len()*2;
  let len=60+name_bytes;
  let mut b=vec![0u8;(len+7)&!7];
  b[0..4].copy_from_slice(&(len as u32).to_le_bytes());
  b[4]=2;
  b[8]=7; b[16]=5;
  b[24]=9;
  b[40..44].copy_from_slice(&reason.to_le_bytes());
  b[56..58].copy_from_slice(&(name_bytes as u16).to_le_bytes());
  b[58]=60;
  for (i,u) in units.iter().enumerate(){b[60+i*2..62+i*2].copy_from_slice(&u.to_le_bytes());}
  b
 }
 #[test]fn parse_v2_delete(){
  let raw=v2("gone.TXT",0x8000_0200);
  let (rec,n)=usn_record(&raw).unwrap();
  assert_eq!(rec.name,"gone.TXT");
  assert_eq!(rec.file_ref,7);
  assert_eq!(rec.parent_ref,5);
  assert!(n>=60);
  assert!(usn_reason_label(rec.reason).contains("delete"));
 }
 #[test]fn reject_short(){assert!(usn_record(&[0;20]).is_none());}
}
