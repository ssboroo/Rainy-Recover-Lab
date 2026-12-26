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

#[derive(Debug,PartialEq,Eq)]
pub struct DeletedFile{pub name:String,pub first_cluster:u64,pub size:u64,pub valid_size:u64,pub contiguous_hint:bool}
/// Parse inactive entry sets from a directory buffer. Allocation ownership is not verified.
pub fn deleted_files(b:&[u8],g:&Geometry)->Vec<DeletedFile>{
 let mut out=Vec::new();let mut i=0;
 let count=(b.len()/32).min(65536);
 while i<count{
 let e=&b[i*32..(i+1)*32];if e[0]==0{break;}
 if e[0]!=0x05{i+=1;continue;}
 let n=e[1] as usize;
 if !(2..=18).contains(&n)||i+n>=count{i+=1;continue;}
 let set=&b[i*32..(i+n+1)*32];i+=n+1;
 let mut checksum=0u16;
 for (j,&v) in set.iter().enumerate(){if j==2||j==3{continue;}let v=if j%32==0{v|0x80}else{v};checksum=checksum.rotate_right(1).wrapping_add(v as u16);}
 if checksum!=u16::from_le_bytes([set[2],set[3]]){continue;}
 let s=&set[32..64];if s[0]!=0x40||s[1]&!3!=0{continue;}
 let len=s[3] as usize;if len==0||n!=1+(len+14)/15{continue;}
 let mut name=Vec::new();
 for e in set[64..].chunks_exact(32){if e[0]!=0x41{break;}for v in e[2..].chunks_exact(2){name.push(u16::from_le_bytes([v[0],v[1]]));}}
 if name.len()<len{continue;}name.truncate(len);
 let Ok(name)=String::from_utf16(&name) else{continue;};
 if name.chars().any(|c|c.is_control()||"/\\:*?\x22<>|".contains(c)){continue;}
 let valid_size=u64::from_le_bytes(s[8..16].try_into().unwrap());
 let first_cluster=u32::from_le_bytes(s[20..24].try_into().unwrap()) as u64;
 let size=u64::from_le_bytes(s[24..32].try_into().unwrap());
 if valid_size>size||size>g.clusters.saturating_mul(g.cluster_bytes)||(size>0&&g.offset(first_cluster).is_none()){continue;}
 out.push(DeletedFile{name,first_cluster,size,valid_size,contiguous_hint:s[1]&2!=0});
 }
 out
}
#[cfg(test)]mod deleted_tests{
 use super::*;
 fn g()->Geometry{Geometry{sector:512,cluster_bytes:4096,heap:16384,clusters:100,root:2}}
 fn entry()->[u8;96]{let mut b=[0;96];b[0]=5;b[1]=2;b[32]=0x40;b[33]=3;b[35]=1;b[40]=10;b[52]=3;b[56]=10;b[64]=0x41;b[66..68].copy_from_slice(&0x0410u16.to_le_bytes());let mut c=0u16;for (j,&v) in b.iter().enumerate(){if j!=2&&j!=3{c=c.rotate_right(1).wrapping_add(if j%32==0{(v|128) as u16}else{v as u16});}}b[2..4].copy_from_slice(&c.to_le_bytes());b}
 #[test]fn unicode(){let v=deleted_files(&entry(),&g());assert_eq!(v.len(),1);assert_eq!(v[0].name,"А");assert_eq!(v[0].size,10);}
 #[test]fn damaged(){let mut b=entry();b[66]^=1;assert!(deleted_files(&b,&g()).is_empty());}
 #[test]fn truncated(){assert!(deleted_files(&entry()[..64],&g()).is_empty());}
}

#[derive(Debug,PartialEq,Eq)]
pub enum Allocation{Free,Allocated,Unknown}
/// Bitmap must be the verified active allocation bitmap of this volume.
pub fn allocation(bitmap:&[u8],g:&Geometry,n:u64)->Allocation{
 if n<2||n-2>=g.clusters{return Allocation::Unknown;}
 let bit=n-2;
 match usize::try_from(bit/8).ok().and_then(|i|bitmap.get(i)){
 Some(v) if v&(1u8<<(bit%8))!=0=>Allocation::Allocated,
 Some(_)=>Allocation::Free,
 None=>Allocation::Unknown
 }
}
/// Free allocation is not proof that original bytes survive.
pub fn assess_contiguous(bitmap:&[u8],g:&Geometry,file:&DeletedFile)->Allocation{
 if !file.contiguous_hint||g.cluster_bytes==0||file.valid_size!=file.size{return Allocation::Unknown;}
 if file.size==0{return Allocation::Free;}
 let count=file.size/g.cluster_bytes+u64::from(file.size%g.cluster_bytes!=0);
 if count>65536||file.first_cluster<2||file.first_cluster.checked_add(count).map_or(true,|end|end-2>g.clusters){return Allocation::Unknown;}
 let mut unknown=false;
 for n in file.first_cluster..file.first_cluster+count{
 match allocation(bitmap,g,n){Allocation::Allocated=>return Allocation::Allocated,Allocation::Unknown=>unknown=true,Allocation::Free=>{}}
 }
 if unknown{Allocation::Unknown}else{Allocation::Free}
}
#[cfg(test)]mod bitmap_tests{
 use super::*;
 fn g()->Geometry{Geometry{sector:512,cluster_bytes:4096,heap:16384,clusters:100,root:2}}
 fn file()->DeletedFile{DeletedFile{name:"a".into(),first_cluster:3,size:8192,valid_size:8192,contiguous_hint:true}}
 #[test]fn free(){assert_eq!(assess_contiguous(&[0],&g(),&file()),Allocation::Free);}
 #[test]fn reused(){assert_eq!(assess_contiguous(&[4],&g(),&file()),Allocation::Allocated);}
 #[test]fn missing_bitmap(){assert_eq!(assess_contiguous(&[],&g(),&file()),Allocation::Unknown);}
 #[test]fn partial(){let mut f=file();f.valid_size=1;assert_eq!(assess_contiguous(&[0],&g(),&f),Allocation::Unknown);}
}

 /// Extract an unverified deleted-file candidate from an immutable volume image.
 /// Caller must verify bitmap provenance and destination isolation.
 pub fn extract(r:&mut(impl std::io::Read+std::io::Seek),w:&mut impl std::io::Write,g:&Geometry,file:&DeletedFile,bitmap:&[u8],image_len:u64)->std::io::Result<()>{
 use std::io::{Error,ErrorKind,SeekFrom};
 let bad=||Error::new(ErrorKind::InvalidData,"unsafe or unsupported candidate extent");
 if assess_contiguous(bitmap,g,file)!=Allocation::Free{return Err(bad());}
 if file.size==0{return w.flush();}
 let start=g.offset(file.first_cluster).ok_or_else(bad)?;
 if start.checked_add(file.size).filter(|v|*v<=image_len).is_none(){return Err(bad());}
 r.seek(SeekFrom::Start(start))?;
 let mut left=file.size;let mut buf=[0u8;8192];
 while left>0{let n=left.min(buf.len() as u64) as usize;r.read_exact(&mut buf[..n])?;w.write_all(&buf[..n])?;left-=n as u64;}
 w.flush()
 }
 #[cfg(test)]mod extraction_tests{
 use super::*;use std::io::Cursor;
 fn g()->Geometry{Geometry{sector:512,cluster_bytes:512,heap:512,clusters:4,root:2}}
 fn file()->DeletedFile{DeletedFile{name:"test.bin".into(),first_cluster:3,size:600,valid_size:600,contiguous_hint:true}}
 #[test]fn copies_exact_bytes(){let b=vec![7;2560];let mut out=Vec::new();extract(&mut Cursor::new(b),&mut out,&g(),&file(),&[0],2560).unwrap();assert_eq!(out,vec![7;600]);}
 #[test]fn rejects_reused(){let mut out=Vec::new();assert!(extract(&mut Cursor::new(vec![0;2560]),&mut out,&g(),&file(),&[2],2560).is_err());assert!(out.is_empty());}
 #[test]fn rejects_outside_image(){let mut out=Vec::new();assert!(extract(&mut Cursor::new(vec![0;1200]),&mut out,&g(),&file(),&[0],1200).is_err());assert!(out.is_empty());}
 }

#[derive(Debug,PartialEq,Eq)]
pub enum ChainEnd{End,Free,Bad,Invalid,Loop,Limit}
/// Follow an exFAT FAT or a NoFatChain contiguous run. Deleted chains may stop early.
pub fn chain(fat:&[u8],g:&Geometry,file:&DeletedFile,limit:usize)->(Vec<u64>,ChainEnd){
 if file.size==0{return (Vec::new(),ChainEnd::End);}
 if g.cluster_bytes==0||file.first_cluster<2{return (Vec::new(),ChainEnd::Invalid);}
 let needed=file.size/g.cluster_bytes+u64::from(file.size%g.cluster_bytes!=0);
 if needed==0||needed>limit.min(65536) as u64{return (Vec::new(),ChainEnd::Limit);}
 if file.contiguous_hint{
  let mut out=Vec::new();
  for n in 0..needed{
   let c=file.first_cluster+n;
   if g.offset(c).is_none(){return (out,ChainEnd::Invalid);}
   out.push(c);
  }
  return (out,ChainEnd::End);
 }
 let mut seen=std::collections::BTreeSet::new();
 let mut out=Vec::new();
 let mut n=file.first_cluster;
 loop{
  if g.offset(n).is_none(){return (out,ChainEnd::Invalid);}
  if !seen.insert(n){return (out,ChainEnd::Loop);}
  if out.len()>=limit.min(65536){return (out,ChainEnd::Limit);}
  let Some(i)=n.checked_mul(4).and_then(|x|usize::try_from(x).ok()) else{return (out,ChainEnd::Invalid);};
  let Some(v)=i.checked_add(4).and_then(|end|fat.get(i..end)) else{return (out,ChainEnd::Invalid);};
  let next=u32::from_le_bytes(v.try_into().unwrap()) as u64;
  out.push(n);
  if out.len() as u64==needed{
   return (out, ChainEnd::End);
  }
  match next{
   0=>return (out,ChainEnd::Free),
   0xffff_fff7=>return (out,ChainEnd::Bad),
   0xffff_fff8..=0xffff_ffff=>return (out,ChainEnd::End),
   1|0xffff_fff0..=0xffff_fff6=>return (out,ChainEnd::Invalid),
   _=>n=next
  }
 }
}

pub fn assess_chain(bitmap:&[u8],g:&Geometry,nodes:&[u64])->Allocation{
 if nodes.is_empty(){return Allocation::Free;}
 let mut unknown=false;
 for &n in nodes{
  match allocation(bitmap,g,n){
   Allocation::Allocated=>return Allocation::Allocated,
   Allocation::Unknown=>unknown=true,
   Allocation::Free=>{}
  }
 }
 if unknown{Allocation::Unknown}else{Allocation::Free}
}

/// Copy a recovered cluster chain. Caller isolates the destination.
pub fn copy_chain(r:&mut(impl std::io::Read+std::io::Seek),w:&mut impl std::io::Write,g:&Geometry,nodes:&[u64],size:u64,image_len:u64)->std::io::Result<()>{
 use std::io::{Error,ErrorKind,SeekFrom};
 let bad=||Error::new(ErrorKind::InvalidData,"invalid or incomplete exFAT cluster chain");
 if g.cluster_bytes==0||nodes.len()>65536{return Err(bad());}
 let needed=if size==0{0}else{size/g.cluster_bytes+u64::from(size%g.cluster_bytes!=0)};
 if needed!=nodes.len() as u64{return Err(bad());}
 let mut seen=std::collections::BTreeSet::new();
 let mut left=size;let mut buf=[0u8;8192];
 for &n in nodes{
  let offset=g.offset(n).ok_or_else(bad)?;
  let take=left.min(g.cluster_bytes);
  if !seen.insert(n)||offset.checked_add(take).filter(|v|*v<=image_len).is_none(){return Err(bad());}
  r.seek(SeekFrom::Start(offset))?;
  let mut remaining=take;left-=take;
  while remaining>0{
   let count=remaining.min(buf.len() as u64) as usize;
   r.read_exact(&mut buf[..count])?;
   w.write_all(&buf[..count])?;
   remaining-=count as u64;
  }
 }
 w.flush()
}

pub fn allocation_status(a:Allocation)->&'static str{
 match a{Allocation::Free=>"free",Allocation::Allocated=>"allocated",Allocation::Unknown=>"unknown"}
}

#[cfg(test)]mod chain_tests{
 use super::*;
 fn g()->Geometry{Geometry{sector:512,cluster_bytes:512,heap:1024,clusters:10,root:2}}
 fn file(contig:bool)->DeletedFile{DeletedFile{name:"a.bin".into(),first_cluster:3,size:600,valid_size:600,contiguous_hint:contig}}
 #[test]fn contiguous(){assert_eq!(chain(&[],&g(),&file(true),8).0,vec![3,4]);}
 #[test]fn fat_link(){
  let mut fat=vec![0u8;48];
  fat[12..16].copy_from_slice(&5u32.to_le_bytes());
  fat[20..24].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
  assert_eq!(chain(&fat,&g(),&file(false),8),(vec![3,5],ChainEnd::End));
 }
 #[test]fn copy_fragmented(){
  let mut img=vec![0u8;1024+10*512];
  img[1024+512..1024+1024].fill(1);
  img[1024+3*512..1024+3*512+512].fill(2);
  let mut out=Vec::new();
  copy_chain(&mut std::io::Cursor::new(img),&mut out,&g(),&[3,5],600,1024+10*512).unwrap();
  assert_eq!(out.len(),600);assert_eq!(&out[512..],&[2u8;88]);
 }
}
