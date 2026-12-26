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

/// Rebuild a classic stored ZIP with generated safe names, preserving payload bytes.
/// Original names remain in the salvage report, never become filesystem paths.
pub fn rebuild(input:&[u8])->Option<Vec<u8>>{
 let entries=salvage(input);if entries.is_empty(){return None;}
 let mut out=Vec::new();let mut central=Vec::new();
 fn w16(b:&mut Vec<u8>,v:u16){b.extend_from_slice(&v.to_le_bytes());}
 fn w32(b:&mut Vec<u8>,v:u32){b.extend_from_slice(&v.to_le_bytes());}
 for (i,e) in entries.iter().enumerate(){
 let name=format!("recovered_{:05}.bin",i+1);let data=&input[e.offset..e.offset+e.length];let crc=crc32(data);let n=data.len() as u32;let offset=out.len() as u32;
 out.extend_from_slice(b"PK\x03\x04");w16(&mut out,20);for _ in 0..4{w16(&mut out,0);}w32(&mut out,crc);w32(&mut out,n);w32(&mut out,n);w16(&mut out,name.len() as u16);w16(&mut out,0);out.extend_from_slice(name.as_bytes());out.extend_from_slice(data);
 central.extend_from_slice(b"PK\x01\x02");w16(&mut central,20);w16(&mut central,20);for _ in 0..4{w16(&mut central,0);}w32(&mut central,crc);w32(&mut central,n);w32(&mut central,n);w16(&mut central,name.len() as u16);for _ in 0..4{w16(&mut central,0);}w32(&mut central,0);w32(&mut central,offset);central.extend_from_slice(name.as_bytes());
 }
 let offset=out.len() as u32;let size=central.len() as u32;out.extend_from_slice(&central);out.extend_from_slice(b"PK\x05\x06");w16(&mut out,0);w16(&mut out,0);w16(&mut out,entries.len() as u16);w16(&mut out,entries.len() as u16);w32(&mut out,size);w32(&mut out,offset);w16(&mut out,0);Some(out)
}
#[cfg(test)]mod rebuild_tests{
 use super::*;
 #[test]fn empty(){assert!(rebuild(b"invalid").is_none());}
 #[test]fn roundtrip(){let mut b=vec![0;30];b[..4].copy_from_slice(b"PK\x03\x04");b[14..18].copy_from_slice(&crc32(b"abc").to_le_bytes());b[18..22].copy_from_slice(&3u32.to_le_bytes());b[22..26].copy_from_slice(&3u32.to_le_bytes());b[26]=1;b.extend_from_slice(b"xabc");let out=rebuild(&b).unwrap();let e=salvage(&out);assert_eq!(e.len(),1);assert_eq!(&out[e[0].offset..e[0].offset+e[0].length],b"abc");assert_eq!(&out[out.len()-22..out.len()-18],b"PK\x05\x06");}
}

fn safe_zip_name(name: &[u8]) -> Option<Vec<u8>> {
    if name.is_empty() || name.len() > 240 || name[0] == b'/' || name[0] == b'\\' {
        return None;
    }
    if name.windows(2).any(|w| w == b"..") || name.contains(&b'\\') || name.contains(&0) {
        return None;
    }
    Some(name.to_vec())
}

/// Rebuild a classic ZIP, preserving original entry names and stored/deflated payloads.
pub fn rebuild_named(input: &[u8]) -> Option<Vec<u8>> {
    if input.len() > 32 * 1024 * 1024 {
        return None;
    }
    let mut entries = Vec::new();
    let mut pos = 0usize;
    while let Some(h) = input.get(pos..).and_then(|b| b.get(..30)) {
        if entries.len() >= 4096 {
            break;
        }
        if &h[..4] != b"PK\x03\x04" {
            pos += 1;
            continue;
        }
        let flags = u16::from_le_bytes([h[6], h[7]]);
        let method = u16::from_le_bytes([h[8], h[9]]);
        let crc = u32::from_le_bytes(h[14..18].try_into().unwrap());
        let comp = u32::from_le_bytes(h[18..22].try_into().unwrap()) as usize;
        let uncomp = u32::from_le_bytes(h[22..26].try_into().unwrap()) as usize;
        let name_len = u16::from_le_bytes([h[26], h[27]]) as usize;
        let extra = u16::from_le_bytes([h[28], h[29]]) as usize;
        if flags & 9 != 0 || !matches!(method, 0 | 8) || name_len == 0 || name_len > 4096 {
            pos += 1;
            continue;
        }
        let name_at = pos + 30;
        let data_at = name_at + name_len + extra;
        let Some(end) = data_at.checked_add(comp) else { break };
        let Some(name) = input.get(name_at..name_at + name_len) else {
            pos += 1;
            continue;
        };
        let Some(payload) = input.get(data_at..end) else {
            pos += 1;
            continue;
        };
        let Some(safe) = safe_zip_name(name) else {
            pos += 1;
            continue;
        };
        if method == 0 && (comp != uncomp || crc32(payload) != crc) {
            pos += 1;
            continue;
        }
        entries.push((safe, method, crc, uncomp as u32, payload.to_vec(), h[10..14].to_vec()));
        pos = end;
    }
    if entries.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    let mut central = Vec::new();
    fn w16(b: &mut Vec<u8>, v: u16) {
        b.extend_from_slice(&v.to_le_bytes());
    }
    fn w32(b: &mut Vec<u8>, v: u32) {
        b.extend_from_slice(&v.to_le_bytes());
    }
    for (name, method, crc, uncomp, payload, time) in &entries {
        let offset = out.len() as u32;
        out.extend_from_slice(b"PK\x03\x04");
        w16(&mut out, 20);
        w16(&mut out, 0);
        w16(&mut out, *method);
        out.extend_from_slice(time);
        w32(&mut out, *crc);
        w32(&mut out, payload.len() as u32);
        w32(&mut out, *uncomp);
        w16(&mut out, name.len() as u16);
        w16(&mut out, 0);
        out.extend_from_slice(name);
        out.extend_from_slice(payload);
        central.extend_from_slice(b"PK\x01\x02");
        w16(&mut central, 20);
        w16(&mut central, 20);
        w16(&mut central, 0);
        w16(&mut central, *method);
        central.extend_from_slice(time);
        w32(&mut central, *crc);
        w32(&mut central, payload.len() as u32);
        w32(&mut central, *uncomp);
        w16(&mut central, name.len() as u16);
        w16(&mut central, 0);
        w16(&mut central, 0);
        w16(&mut central, 0);
        w16(&mut central, 0);
        w32(&mut central, 0);
        w32(&mut central, offset);
        central.extend_from_slice(name);
    }
    let offset = out.len() as u32;
    let size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(b"PK\x05\x06");
    w16(&mut out, 0);
    w16(&mut out, 0);
    w16(&mut out, count);
    w16(&mut out, count);
    w32(&mut out, size);
    w32(&mut out, offset);
    w16(&mut out, 0);
    Some(out)
}

pub fn build_stored(parts: &[(&[u8], &[u8])]) -> Vec<u8> {
    let mut raw = Vec::new();
    for (name, data) in parts {
        let crc = crc32(data);
        raw.extend_from_slice(b"PK\x03\x04");
        raw.extend_from_slice(&20u16.to_le_bytes());
        raw.extend_from_slice(&0u16.to_le_bytes());
        raw.extend_from_slice(&0u16.to_le_bytes());
        raw.extend_from_slice(&0u32.to_le_bytes());
        raw.extend_from_slice(&crc.to_le_bytes());
        raw.extend_from_slice(&(data.len() as u32).to_le_bytes());
        raw.extend_from_slice(&(data.len() as u32).to_le_bytes());
        raw.extend_from_slice(&(name.len() as u16).to_le_bytes());
        raw.extend_from_slice(&0u16.to_le_bytes());
        raw.extend_from_slice(name);
        raw.extend_from_slice(data);
    }
    rebuild_named(&raw).unwrap_or(raw)
}
