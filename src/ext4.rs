//! Conservative ext4 superblock geometry, not checksum or inode validation.
#[derive(Debug,PartialEq,Eq)]
pub struct Geometry{
 pub block_size:u64,pub blocks:u64,pub inodes:u64,pub inode_size:u64,pub blocks_per_group:u64,
 pub inodes_per_group:u64,pub first_data_block:u64,pub desc_size:u64,pub groups:u64,pub incompat:u64,
}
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
 let inodes_per_group=u32at(40);
 let first_data_block=u32at(20);
 let desc_size=if incompat&0x80!=0 {
  let n=u16::from_le_bytes([s[254],s[255]]) as u64;
  if n==0 {64} else {n}
 } else {32};
 if desc_size<32||desc_size>block_size||desc_size%4!=0{return None;}
 let groups=if blocks<=first_data_block {1} else {(blocks-first_data_block+blocks_per_group-1)/blocks_per_group};
 Some(Geometry{block_size,blocks,inodes,inode_size,blocks_per_group,inodes_per_group,first_data_block,desc_size,groups,incompat})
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

#[derive(Debug,PartialEq,Eq)]
pub struct Extent{pub logical:u64,pub physical:u64,pub blocks:u64,pub unwritten:bool}
/// Parse a leaf node only; caller verifies metadata checksum and ownership.
pub fn leaf_extents(b:&[u8],volume_blocks:u64)->Option<Vec<Extent>>{
 if b.len()<12||b.len()>65536||b[..2]!=[10,243]{return None;}
 let read=|i:usize|u16::from_le_bytes([b[i],b[i+1]]) as usize;
 let count=read(2);let max=read(4);
 if read(6)!=0||count>max||max>(b.len()-12)/12{return None;}
 let mut out=Vec::new();let mut end=0u64;
 for a in b[12..12+count*12].chunks_exact(12){
 let logical=u32::from_le_bytes(a[..4].try_into().ok()?) as u64;
 let raw=u16::from_le_bytes(a[4..6].try_into().ok()?);
 let unwritten=raw>32768;let blocks=if unwritten{raw-32768}else{raw} as u64;
 let physical=((u16::from_le_bytes(a[6..8].try_into().ok()?) as u64)<<32)|u32::from_le_bytes(a[8..12].try_into().ok()?) as u64;
 if blocks==0||logical<end||physical==0||physical.checked_add(blocks)?>volume_blocks{return None;}
 end=logical.checked_add(blocks)?;if end>1u64<<32{return None;}
 out.push(Extent{logical,physical,blocks,unwritten});
 }
 Some(out)
}
#[cfg(test)]mod extent_tests{
 use super::*;
 fn leaf()->[u8;60]{let mut b=[0;60];b[0]=10;b[1]=243;b[2]=1;b[4]=4;b[16]=3;b[20]=10;b}
 #[test]fn valid(){assert_eq!(leaf_extents(&leaf(),100),Some(vec![Extent{logical:0,physical:10,blocks:3,unwritten:false}]));}
 #[test]fn unwritten(){let mut b=leaf();b[17]=128;assert!(leaf_extents(&b,100).unwrap()[0].unwritten);}
 #[test]fn outside(){assert!(leaf_extents(&leaf(),12).is_none());}
 #[test]fn internal(){let mut b=leaf();b[6]=1;assert!(leaf_extents(&b,100).is_none());}
}

#[derive(Debug,PartialEq,Eq)]
pub struct ExtentIndex{pub logical:u64,pub child:u64}
/// Parse internal extent indexes. Traversal and checksum verification are separate.
pub fn extent_indexes(b:&[u8],volume_blocks:u64)->Option<(u16,Vec<ExtentIndex>)>{
 if b.len()<12||b.len()>65536||b[..2]!=[10,243]{return None;}
 let read=|i:usize|u16::from_le_bytes([b[i],b[i+1]]);
 let count=read(2) as usize;let max=read(4) as usize;let depth=read(6);
 if depth==0||depth>5||count==0||count>max||max>(b.len()-12)/12{return None;}
 let mut out=Vec::new();let mut previous=None;let mut children=std::collections::BTreeSet::new();
 for a in b[12..12+count*12].chunks_exact(12){
 let logical=u32::from_le_bytes(a[..4].try_into().ok()?) as u64;
 let child=u32::from_le_bytes(a[4..8].try_into().ok()?) as u64|((u16::from_le_bytes(a[8..10].try_into().ok()?) as u64)<<32);
 if previous.map_or(false,|v|logical<=v)||child==0||child>=volume_blocks||!children.insert(child){return None;}
 previous=Some(logical);out.push(ExtentIndex{logical,child});
 }
 Some((depth,out))
}
#[cfg(test)]mod index_tests{
 use super::*;
 fn node()->[u8;60]{let mut b=[0;60];b[0]=10;b[1]=243;b[2]=1;b[4]=4;b[6]=1;b[16]=20;b}
 #[test]fn valid(){assert_eq!(extent_indexes(&node(),100),Some((1,vec![ExtentIndex{logical:0,child:20}])));}
 #[test]fn outside(){assert!(extent_indexes(&node(),20).is_none());}
 #[test]fn excessive_depth(){let mut b=node();b[6]=6;assert!(extent_indexes(&b,100).is_none());}
 #[test]fn duplicate_child(){let mut b=node();b[2]=2;b[24]=1;b[28]=20;assert!(extent_indexes(&b,100).is_none());}
}

 /// Read extent nodes through a caller-provided checksum-verified block reader.
 pub fn walk_extents(root:&[u8],volume:u64,block_size:usize,mut read:impl FnMut(u64)->Option<Vec<u8>>)->Option<Vec<Extent>>{
 if !block_size.is_power_of_two()||!(1024..=65536).contains(&block_size)||root.len()!=60{return None;}
 let depth=u16::from_le_bytes(root[6..8].try_into().ok()?);
 let mut stack=vec![(root.to_vec(),depth,0u64,1u64<<32)];
 let mut seen=std::collections::BTreeSet::new();let mut out=Vec::new();
 while let Some((node,d,lo,hi))=stack.pop(){
 if node.len()<12||u16::from_le_bytes(node[6..8].try_into().ok()?)!=d{return None;}
 if d==0{
 for e in leaf_extents(&node,volume)?{
 if e.logical<lo||e.logical.checked_add(e.blocks)?>hi||out.len()>=65536{return None;}out.push(e);
 }
 }else{
 let (_,indexes)=extent_indexes(&node,volume)?;
 for i in (0..indexes.len()).rev(){
 let x=&indexes[i];let upper=indexes.get(i+1).map_or(hi,|v|v.logical);
 if x.logical<lo||upper>hi||x.logical>=upper||seen.len()>=256||!seen.insert(x.child){return None;}
 let child=read(x.child)?;if child.len()!=block_size{return None;}
 stack.push((child,d-1,x.logical,upper));
 }
 }
 }
 Some(out)
 }
 #[cfg(test)]mod walk_tests{
 use super::*;
 fn root()->[u8;60]{let mut b=[0;60];b[..2].copy_from_slice(&[10,243]);b[2]=1;b[4]=4;b[6]=1;b[16]=20;b}
 fn child()->Vec<u8>{let mut b=vec![0;1024];b[..2].copy_from_slice(&[10,243]);b[2]=1;b[4]=1;b[16]=3;b[20]=30;b}
 #[test]fn tree(){assert_eq!(walk_extents(&root(),100,1024,|n|if n==20{Some(child())}else{None}).unwrap()[0].physical,30);}
 #[test]fn missing(){assert!(walk_extents(&root(),100,1024,|_|None).is_none());}
 #[test]fn wrong_depth(){assert!(walk_extents(&root(),100,1024,|_|{let mut b=child();b[6]=1;Some(b)}).is_none());}
 }

#[derive(Debug,PartialEq,Eq)]
pub enum Allocation{Free,Allocated,Unknown}
/// Callback supplies verified allocation bits for ordinary non-bigalloc ext4.
/// Free blocks are not proof that historical contents survive.
pub fn assess_extents(extents:&[Extent],volume:u64,mut allocated:impl FnMut(u64)->Option<bool>)->Allocation{
 if extents.is_empty()||extents.len()>65536{return Allocation::Unknown;}
 let mut budget=1048576u64;let mut logical_end=0;let mut ranges=Vec::new();
 for e in extents{
 let Some(end)=e.physical.checked_add(e.blocks)else{return Allocation::Unknown;};
 let Some(next)=e.logical.checked_add(e.blocks)else{return Allocation::Unknown;};
 if e.blocks==0||e.logical<logical_end||e.physical==0||end>volume||e.blocks>budget{return Allocation::Unknown;}
 logical_end=next;budget-=e.blocks;ranges.push((e.physical,end));
 }
 ranges.sort_unstable();
 if ranges.windows(2).any(|w|w[0].1>w[1].0){return Allocation::Unknown;}
 let mut unknown=false;
 for (start,end) in ranges{for n in start..end{match allocated(n){Some(true)=>return Allocation::Allocated,Some(false)=>{},None=>unknown=true}}}
 if unknown{Allocation::Unknown}else{Allocation::Free}
}
#[cfg(test)]mod allocation_tests{
 use super::*;
 fn extent()->Extent{Extent{logical:0,physical:10,blocks:3,unwritten:false}}
 #[test]fn free(){assert_eq!(assess_extents(&[extent()],100,|_|Some(false)),Allocation::Free);}
 #[test]fn reused(){assert_eq!(assess_extents(&[extent()],100,|n|Some(n==11)),Allocation::Allocated);}
 #[test]fn missing(){assert_eq!(assess_extents(&[extent()],100,|_|None),Allocation::Unknown);}
 #[test]fn outside(){assert_eq!(assess_extents(&[extent()],12,|_|Some(false)),Allocation::Unknown);}
 #[test]fn overlap(){let mut e=extent();e.logical=3;assert_eq!(assess_extents(&[extent(),e],100,|_|Some(false)),Allocation::Unknown);}
}

pub const EXTENTS_FL: u32 = 0x80000;
pub const MODE_FILE: u16 = 0x8000;
pub const MODE_DIR: u16 = 0x4000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupDesc {
    pub block_bitmap: u64,
    pub inode_bitmap: u64,
    pub inode_table: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inode {
    pub mode: u16,
    pub size: u64,
    pub deletion_time: u32,
    pub links: u16,
    pub flags: u32,
    pub blocks: [u8; 60],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub inode: u32,
    pub name: String,
    pub file_type: u8,
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappedBlock {
    pub logical: u64,
    pub physical: Option<u64>,
    pub unwritten: bool,
}

pub fn allocation_status(free: u64, allocated: u64, unknown: u64) -> &'static str {
    if allocated > 0 && free > 0 { "partial" }
    else if allocated > 0 { "allocated" }
    else if unknown > 0 { "unknown" }
    else { "free" }
}

pub fn parse_group_desc(b: &[u8], desc_size: u64, incompat: u64) -> Option<GroupDesc> {
    if b.len() < 32 || desc_size < 32 { return None; }
    let lo = |i: usize| -> Option<u64> { Some(u32::from_le_bytes(b[i..i+4].try_into().ok()?) as u64) };
    let hi = |i: usize| -> Option<u64> { if incompat & 0x80 != 0 && b.len() >= i + 4 {
        Some(u32::from_le_bytes(b[i..i+4].try_into().ok()?) as u64)
    } else { Some(0) } };
    Some(GroupDesc {
        block_bitmap: lo(0)? | (hi(32)? << 32),
        inode_bitmap: lo(4)? | (hi(36)? << 32),
        inode_table: lo(8)? | (hi(40)? << 32),
    })
}

pub fn parse_inode(b: &[u8]) -> Option<Inode> {
    if b.len() < 128 || b.len() > 65536 { return None; }
    let mode = u16::from_le_bytes(b[..2].try_into().ok()?);
    let size = u32::from_le_bytes(b[4..8].try_into().ok()?) as u64
        | ((u32::from_le_bytes(b[108..112].try_into().ok()?) as u64) << 32);
    let deletion_time = u32::from_le_bytes(b[20..24].try_into().ok()?);
    let links = u16::from_le_bytes(b[26..28].try_into().ok()?);
    let flags = u32::from_le_bytes(b[32..36].try_into().ok()?);
    let blocks: [u8; 60] = b[40..100].try_into().ok()?;
    Some(Inode { mode, size, deletion_time, links, flags, blocks })
}

pub fn deleted_file_inode(inode: &Inode) -> bool {
    inode.mode & 0xf000 == MODE_FILE && inode.links == 0 && inode.deletion_time != 0
        && inode.flags & (0x4 | 0x800 | 0x1000_0000) == 0
}

fn dir_name(raw: &[u8]) -> Option<String> {
    if raw.is_empty() || raw.len() > 255 { return None; }
    if raw.iter().any(|&b| b == 0 || b == b'/' || b < 0x20) { return None; }
    Some(String::from_utf8_lossy(raw).into_owned())
}

fn push_dir_entry(out: &mut Vec<DirEntry>, inode: u32, name_len: u8, file_type: u8, name: &[u8], deleted: bool) {
    if name_len == 0 || name.len() < name_len as usize { return; }
    let Some(name) = dir_name(&name[..name_len as usize]) else { return; };
    if matches!(name.as_str(), "." | "..") { return; }
    if out.len() >= 65536 { return; }
    out.push(DirEntry { inode, name, file_type, deleted });
}

/// Parse live directory entries and recover unlinked names from rec_len slack.
pub fn directory_entries(block: &[u8]) -> Vec<DirEntry> {
    let mut out = Vec::new();
    let mut off = 0usize;
    while off + 8 <= block.len() {
        let inode = u32::from_le_bytes(block[off..off+4].try_into().unwrap());
        let rec_len = u16::from_le_bytes(block[off+4..off+6].try_into().unwrap()) as usize;
        let name_len = block[off+6];
        let file_type = block[off+7];
        if rec_len < 8 || rec_len % 4 != 0 || off + rec_len > block.len() { break; }
        let needed = (8 + name_len as usize + 3) & !3;
        if inode != 0 && needed <= rec_len {
            push_dir_entry(&mut out, inode, name_len, file_type, &block[off+8..off+rec_len], false);
        }
        let mut slack = off + if inode == 0 { 8 } else { needed.max(8) };
        if inode == 0 && needed <= rec_len {
            push_dir_entry(&mut out, inode, name_len, file_type, &block[off+8..off+rec_len], true);
            slack = off + needed.max(8);
        }
        while slack + 8 <= off + rec_len {
            let d_inode = u32::from_le_bytes(block[slack..slack+4].try_into().unwrap());
            let d_len = block[slack+6];
            let d_type = block[slack+7];
            let d_needed = (8 + d_len as usize + 3) & !3;
            if d_len == 0 || d_needed < 8 || slack + d_needed > off + rec_len { slack += 4; continue; }
            push_dir_entry(&mut out, d_inode, d_len, d_type, &block[slack+8..off+rec_len], true);
            slack += d_needed;
        }
        off += rec_len;
    }
    out
}

fn u32_block(b: &[u8], i: usize) -> Option<u64> {
    Some(u32::from_le_bytes(b.get(i..i+4)?.try_into().ok()?) as u64)
}

fn fill_hole(logical: &mut u64, needed: u64, count: u64, out: &mut Vec<MappedBlock>) {
    for _ in 0..count {
        if *logical >= needed { break; }
        out.push(MappedBlock { logical: *logical, physical: None, unwritten: false });
        *logical += 1;
    }
}

fn walk_indirect(
    phys: u64, depth: u32, logical: &mut u64, needed: u64, volume: u64, ptrs: u64, block_size: usize,
    out: &mut Vec<MappedBlock>, read: &mut dyn FnMut(u64) -> Option<Vec<u8>>,
) -> Option<()> {
    if *logical >= needed { return Some(()); }
    if depth == 0 || depth > 3 { return None; }
    if phys == 0 {
        fill_hole(logical, needed, ptrs.checked_pow(depth)?, out);
        return Some(());
    }
    if phys >= volume { return None; }
    let block = read(phys)?;
    if block.len() != block_size { return None; }
    for i in 0..ptrs as usize {
        if *logical >= needed { break; }
        let child = u32_block(&block, i * 4)?;
        if depth == 1 {
            if child >= volume { return None; }
            out.push(MappedBlock {
                logical: *logical,
                physical: if child == 0 { None } else { Some(child) },
                unwritten: false,
            });
            *logical += 1;
        } else {
            walk_indirect(child, depth - 1, logical, needed, volume, ptrs, block_size, out, read)?;
        }
    }
    Some(())
}

fn classic_blocks(
    inode: &Inode, volume: u64, block_size: usize, mut read: impl FnMut(u64) -> Option<Vec<u8>>,
) -> Option<Vec<MappedBlock>> {
    if block_size < 1024 || block_size % 4 != 0 { return None; }
    let ptrs = (block_size / 4) as u64;
    let needed = if inode.size == 0 { 0 } else { inode.size.div_ceil(block_size as u64) };
    if needed > 1 << 20 { return None; }
    let mut out = Vec::new();
    let mut logical = 0u64;
    for i in 0..12 {
        if logical >= needed { break; }
        let phys = u32_block(&inode.blocks, i * 4)?;
        if phys >= volume { return None; }
        out.push(MappedBlock { logical, physical: if phys == 0 { None } else { Some(phys) }, unwritten: false });
        logical += 1;
    }
    if logical < needed {
        walk_indirect(u32_block(&inode.blocks, 48)?, 1, &mut logical, needed, volume, ptrs, block_size, &mut out, &mut read)?;
    }
    if logical < needed {
        walk_indirect(u32_block(&inode.blocks, 52)?, 2, &mut logical, needed, volume, ptrs, block_size, &mut out, &mut read)?;
    }
    if logical < needed {
        walk_indirect(u32_block(&inode.blocks, 56)?, 3, &mut logical, needed, volume, ptrs, block_size, &mut out, &mut read)?;
    }
    if logical < needed { None } else { Some(out) }
}

/// Map inode data blocks through extent trees or classic direct/indirect pointers.
pub fn map_inode(
    inode: &Inode, volume: u64, block_size: usize, mut read: impl FnMut(u64) -> Option<Vec<u8>>,
) -> Option<Vec<MappedBlock>> {
    if inode.flags & EXTENTS_FL != 0 {
        let extents = walk_extents(&inode.blocks, volume, block_size, &mut read)?;
        let mut out = Vec::new();
        for e in extents {
            for i in 0..e.blocks {
                out.push(MappedBlock { logical: e.logical + i, physical: Some(e.physical + i), unwritten: e.unwritten });
            }
        }
        Some(out)
    } else {
        classic_blocks(inode, volume, block_size, read)
    }
}

pub fn assess_mapped(blocks: &[MappedBlock], volume: u64, mut allocated: impl FnMut(u64) -> Option<bool>) -> &'static str {
    if blocks.is_empty() { return "free"; }
    let mut free = 0u64;
    let mut used = 0u64;
    let mut unknown = 0u64;
    for b in blocks {
        let Some(phys) = b.physical else { free += 1; continue; };
        if phys == 0 || phys >= volume { return "unknown"; }
        match allocated(phys) {
            Some(true) => used += 1,
            Some(false) => free += 1,
            None => unknown += 1,
        }
    }
    allocation_status(free, used, unknown)
}

pub fn inode_offset(g: &Geometry, groups: &[GroupDesc], inode: u64) -> Option<u64> {
    if inode == 0 || inode > g.inodes || g.inodes_per_group == 0 { return None; }
    let group = (inode - 1) / g.inodes_per_group;
    let index = (inode - 1) % g.inodes_per_group;
    let table = groups.get(group as usize)?.inode_table;
    table.checked_mul(g.block_size)?.checked_add(index.checked_mul(g.inode_size)?)
}

pub fn group_desc_offset(g: &Geometry) -> Option<u64> {
    g.first_data_block.checked_add(1)?.checked_mul(g.block_size)
}

#[cfg(test)]
mod recover_tests {
    use super::*;

    fn dir_block() -> Vec<u8> {
        let mut b = vec![0u8; 1024];
        // .
        b[0] = 2; b[4] = 12; b[6] = 1; b[8] = b'.';
        // .. covering slack that still holds gone.txt
        b[12] = 2; b[16] = 12; b[18] = 2; b[20] = b'.'; b[21] = b'.';
        // live file
        b[24] = 12; b[28] = 20; b[30] = 9; b[31] = 1; b[32..41].copy_from_slice(b"alive.txt");
        // deleted name in slack after live rec_len? place a deleted entry then expand previous
        b[44] = 13; b[48] = 16; b[50] = 8; b[51] = 1; b[52..60].copy_from_slice(b"gone.txt");
        // merge deleted slot into alive.txt rec_len
        let rec = 1000u16 - 24;
        b[28..30].copy_from_slice(&rec.to_le_bytes());
        b
    }

    #[test]
    fn slack_deleted_name() {
        let entries = directory_entries(&dir_block());
        assert!(entries.iter().any(|e| e.name == "alive.txt" && !e.deleted && e.inode == 12));
        assert!(entries.iter().any(|e| e.name == "gone.txt" && e.deleted));
    }

    #[test]
    fn classic_direct_map() {
        let mut raw = [0u8; 128];
        raw[1] = 0x80; raw[4] = 4; raw[20] = 1; raw[40] = 10;
        let inode = parse_inode(&raw).unwrap();
        let mapped = map_inode(&inode, 100, 1024, |_| None).unwrap();
        assert_eq!(mapped, vec![MappedBlock { logical: 0, physical: Some(10), unwritten: false }]);
    }

    #[test]
    fn group_desc_32() {
        let mut b = [0u8; 32];
        b[0] = 3; b[4] = 4; b[8] = 5;
        let g = parse_group_desc(&b, 32, 0).unwrap();
        assert_eq!((g.block_bitmap, g.inode_bitmap, g.inode_table), (3, 4, 5));
    }

    #[test]
    fn partial_status() {
        assert_eq!(allocation_status(1, 1, 0), "partial");
        assert_eq!(allocation_status(2, 0, 0), "free");
        assert_eq!(allocation_status(0, 2, 0), "allocated");
        assert_eq!(allocation_status(0, 0, 1), "unknown");
    }
}
