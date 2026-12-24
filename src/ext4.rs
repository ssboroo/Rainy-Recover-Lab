//! Conservative ext4 superblock geometry, not checksum or inode validation.
#[derive(Debug,PartialEq,Eq)]
pub struct Geometry{pub block_size:u64,pub blocks:u64,pub inodes:u64,pub inode_size:u64,pub blocks_per_group:u64}
pub fn parse(s:&[u8],image_len:u64)->Option<Geometry>{
 if s.len()<1024||s[56..58]!=[0x53,0xef]{return None;}
 let u32at=|i:usize|u32::from_le_bytes(s[i..i+4].try_into().unwrap()) as u64;
 let shift=u32at(24);if shift>6{return None;}
 let block_size=1024u64<<shift;
 let incompat=u32at(96);
 let blocks=u32at(4)|if incompat&0x80!=0{u32at(336)<<32}else{0};
 let inodes=u32at(0);let blocks_per_group=u32at(32);
 let inode_size=if u32at(76)==0{128}else{u16::from_le_bytes([s[88],s[89]]) as u64};
 if blocks==0||inodes==0||blocks_per_group==0||inode_size<128||inode_size>block_size||!inode_size.is_power_of_two()||blocks.checked_mul(block_size)?>image_len{return None;}
 Some(Geometry{block_size,blocks,inodes,inode_size,blocks_per_group})
}
#[cfg(test)]mod tests{
 use super::*;
 fn sb()->[u8;1024]{let mut b=[0;1024];b[0]=32;b[4..8].copy_from_slice(&100u32.to_le_bytes());b[24]=2;b[32]=100;b[56]=0x53;b[57]=0xef;b[76]=1;b[89]=1;b}
 #[test]fn geometry(){let g=parse(&sb(),409600).unwrap();assert_eq!(g.block_size,4096);assert_eq!(g.inode_size,256);}
 #[test]fn truncated(){assert!(parse(&sb(),4096).is_none());}
 #[test]fn invalid_shift(){let mut b=sb();b[24]=255;assert!(parse(&b,409600).is_none());}
}

#[derive(Debug,PartialEq,Eq)]
pub struct DeletedInode{pub size:u64,pub deletion_time:u32,pub flags:u32,pub extent_root:[u8;60]}
/// Inspect a supplied inode. Caller must verify inode bitmap and checksum.
pub fn deleted_inode(b:&[u8])->Option<DeletedInode>{
 if b.len()<128||b.len()>65536{return None;}
 let mode=u16::from_le_bytes(b[..2].try_into().ok()?);
 let links=u16::from_le_bytes(b[26..28].try_into().ok()?);
 let deletion_time=u32::from_le_bytes(b[20..24].try_into().ok()?);
 if mode&0xf000!=0x8000||links!=0||deletion_time==0{return None;}
 let size=u32::from_le_bytes(b[4..8].try_into().ok()?) as u64|((u32::from_le_bytes(b[108..112].try_into().ok()?) as u64)<<32);
 let flags=u32::from_le_bytes(b[32..36].try_into().ok()?);
 // Extent-based, non-encrypted, non-inline, non-compressed candidates only.
 if flags&0x80000==0||flags&(0x4|0x800|0x10000000)!=0{return None;}
 let extent_root:[u8;60]=b[40..100].try_into().ok()?;
 if extent_root[..2]!=[0x0a,0xf3]{return None;}
 Some(DeletedInode{size,deletion_time,flags,extent_root})
}
#[cfg(test)]mod inode_tests{
 use super::*;
 fn inode()->[u8;128]{let mut b=[0;128];b[1]=0x80;b[4]=42;b[20]=1;b[34]=8;b[40]=10;b[41]=0xf3;b}
 #[test]fn deleted(){assert_eq!(deleted_inode(&inode()).unwrap().size,42);}
 #[test]fn linked(){let mut b=inode();b[26]=1;assert!(deleted_inode(&b).is_none());}
 #[test]fn encrypted(){let mut b=inode();b[33]=8;assert!(deleted_inode(&b).is_none());}
 #[test]fn truncated(){assert!(deleted_inode(&[0;64]).is_none());}
}
