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
