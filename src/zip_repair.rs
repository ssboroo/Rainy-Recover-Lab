//! Salvage uncompressed local ZIP entries without trusting names as paths.
#[derive(Debug,PartialEq,Eq)]
pub struct Entry {pub name:Vec<u8>,pub offset:usize,pub length:usize}
fn crc32(b:&[u8])->u32{let mut c=!0u32;for &v in b{c^=v as u32;for _ in 0..8{c=(c>>1)^(0xedb88320 & 0u32.wrapping_sub(c&1));}}!c}
pub fn salvage(input:&[u8])->Vec<Entry>{
 let mut out=Vec::new();let mut pos=0usize;
 if input.len()>32*1024*1024{return out;}
 while let Some(h)=input.get(pos..).and_then(|b|b.get(..30)){
 if out.len()>=4096{break;}
 if &h[..4]!=b"PK\x03\x04"{pos+=1;continue;}
 let u16at=|i:usize|u16::from_le_bytes([h[i],h[i+1]]);
 let u32at=|i:usize|u32::from_le_bytes(h[i..i+4].try_into().unwrap());
 let flags=u16at(6);let method=u16at(8);let size=u32at(18) as usize;let name=u16at(26) as usize;let extra=u16at(28) as usize;
 if flags&!0x0800!=0||method!=0||size!=u32at(22) as usize||name==0||name>4096||size==u32::MAX as usize{pos+=1;continue;}
 let start=pos+30+name+extra;
 let Some(end)=start.checked_add(size) else{break;};
 let Some(data)=input.get(start..end) else{pos+=1;continue;};
 if crc32(data)==u32at(14){out.push(Entry{name:input[pos+30..pos+30+name].to_vec(),offset:start,length:size});pos=end;}else{pos+=1;}
 }
 out
}
#[cfg(test)]mod tests{
 use super::*;
 fn fixture()->Vec<u8>{let mut b=vec![0;30];b[..4].copy_from_slice(b"PK\x03\x04");b[14..18].copy_from_slice(&crc32(b"abc").to_le_bytes());b[18..22].copy_from_slice(&3u32.to_le_bytes());b[22..26].copy_from_slice(&3u32.to_le_bytes());b[26]=1;b.extend_from_slice(b"xabc");b}
 #[test]fn missing_directory(){let b=fixture();let e=salvage(&b);assert_eq!(e.len(),1);assert_eq!(&b[e[0].offset..e[0].offset+e[0].length],b"abc");}
 #[test]fn corrupt(){let mut b=fixture();b[33]^=1;assert!(salvage(&b).is_empty());}
 #[test]fn truncated(){let b=fixture();assert!(salvage(&b[..33]).is_empty());}
}
