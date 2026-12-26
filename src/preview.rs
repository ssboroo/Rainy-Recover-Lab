//! Read-only preview of an image range. No execution or rendering of active content.
use crate::json::quote;
use std::io::{self,Read,Seek,SeekFrom};
pub const MAX_PREVIEW:usize=64*1024;
pub const MAX_HEX_PREVIEW:usize=8*1024;
pub const MAX_IMAGE_PREVIEW:usize=4*1024*1024;
#[derive(Debug,PartialEq,Eq)]
pub struct Preview {pub bytes:Vec<u8>,pub truncated:bool}
pub fn read_range(r:&mut(impl Read+Seek),image_len:u64,offset:u64,length:u64,requested:usize)->io::Result<Preview>{
 let end=offset.checked_add(length).ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"range overflow"))?;
 if end>image_len{return Err(io::Error::new(io::ErrorKind::InvalidInput,"range outside image"));}
 let n=length.min(requested.min(MAX_PREVIEW) as u64) as usize;
 r.seek(SeekFrom::Start(offset))?;
 let mut bytes=vec![0;n];r.read_exact(&mut bytes)?;
 Ok(Preview{bytes,truncated:(n as u64)<length})
}
pub fn safe_text(p:&Preview)->String{
 String::from_utf8_lossy(&p.bytes).chars().map(|c|if c.is_control()&&c!='\n'&&c!='\t'{'\u{fffd}'}else{c}).collect()
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let a = chunk[0] as u32;
        let b = chunk.get(1).copied().unwrap_or(0) as u32;
        let c = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (a << 16) | (b << 8) | c;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

fn image_kind(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0xff, 0xd8, 0xff]) { Some("JPEG") }
    else if b.starts_with(b"\x89PNG\r\n\x1a\n") { Some("PNG") }
    else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") { Some("GIF") }
    else if b.starts_with(b"BM") { Some("BMP") }
    else { None }
}

fn image_complete(kind: &str, b: &[u8]) -> bool {
    match kind {
        "JPEG" => b.len() >= 4 && b.ends_with(&[0xff, 0xd9]),
        "PNG" => b.windows(8).any(|w| w == b"IEND\xaeB`\x82") || b.windows(4).any(|w| w == b"IEND"),
        "GIF" => b.last() == Some(&0x3b),
        "BMP" => b.len() >= 26,
        _ => false,
    }
}

fn printable_ratio(b: &[u8]) -> f32 {
    if b.is_empty() { return 0.0; }
    let n = b.iter().filter(|&&c| c == b'\n' || c == b'\t' || c == b'\r' || (0x20..0x7f).contains(&c) || c >= 0x80).count();
    n as f32 / b.len() as f32
}

pub fn json_preview(r: &mut (impl Read + Seek), image_len: u64, offset: u64, length: u64) -> io::Result<String> {
    let end = offset.checked_add(length).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "range overflow"))?;
    if length == 0 || end > image_len {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "range outside image"));
    }
    let hex_n = length.min(MAX_HEX_PREVIEW as u64) as usize;
    r.seek(SeekFrom::Start(offset))?;
    let mut hex_bytes = vec![0u8; hex_n];
    r.read_exact(&mut hex_bytes)?;
    let mut hex_lines = String::from("[");
    for (i, chunk) in hex_bytes.chunks(16).enumerate() {
        if i > 0 { hex_lines.push(','); }
        let hex = chunk.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
        let ascii: String = chunk.iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '.' }).collect();
        hex_lines.push_str(&format!(
            "{{\"offset\":{},\"hex\":{},\"ascii\":{}}}",
            offset + (i as u64) * 16,
            quote(&hex),
            quote(&ascii)
        ));
    }
    hex_lines.push(']');

    let text = if printable_ratio(&hex_bytes) >= 0.85 {
        let preview = Preview { bytes: hex_bytes.clone(), truncated: (hex_n as u64) < length };
        quote(&safe_text(&preview))
    } else {
        "null".into()
    };

    let image_n = length.min(MAX_IMAGE_PREVIEW as u64) as usize;
    let mut image_bytes = hex_bytes.clone();
    if image_n > hex_bytes.len() {
        r.seek(SeekFrom::Start(offset))?;
        image_bytes.resize(image_n, 0);
        r.read_exact(&mut image_bytes)?;
    }
    let kind = image_kind(&image_bytes);
    let (status, payload, image_kind_json) = if let Some(kind) = kind {
        let complete = image_complete(kind, &image_bytes) && (image_n as u64) >= length.min(MAX_IMAGE_PREVIEW as u64) && (length as usize) <= MAX_IMAGE_PREVIEW;
        let status = if complete { "intact" } else { "partial" };
        (status, quote(&base64(&image_bytes)), quote(kind))
    } else if text != "null" {
        ("partial", "null".into(), "null".into())
    } else {
        ("unknown", "null".into(), "null".into())
    };

    Ok(format!(
        "{{\"offset\":{offset},\"length\":{length},\"truncated\":{},\"status\":{},\"hex\":{hex_lines},\"text\":{text},\"image_kind\":{image_kind_json},\"image_base64\":{payload}}}",
        (hex_n as u64) < length,
        quote(status)
    ))
}
#[cfg(test)]mod tests{
 use super::*;use std::io::Cursor;
 #[test]fn range(){let mut r=Cursor::new(b"abcdef");let p=read_range(&mut r,6,1,4,2).unwrap();assert_eq!(p.bytes,b"bc");assert!(p.truncated);}
 #[test]fn overflow(){let mut r=Cursor::new(b"");assert!(read_range(&mut r,0,u64::MAX,2,1).is_err());}
 #[test]fn outside(){let mut r=Cursor::new(b"abc");assert!(read_range(&mut r,3,2,2,2).is_err());}
 #[test]fn cap(){let mut r=Cursor::new(vec![0;MAX_PREVIEW+1]);let p=read_range(&mut r,(MAX_PREVIEW+1)as u64,0,(MAX_PREVIEW+1)as u64,usize::MAX).unwrap();assert_eq!(p.bytes.len(),MAX_PREVIEW);assert!(p.truncated);}
 #[test]fn short_source(){let mut r=Cursor::new(b"a");assert!(read_range(&mut r,2,0,2,2).is_err());}
 #[test]fn controls(){assert_eq!(safe_text(&Preview{bytes:vec![65,27,10],truncated:false}),"A\u{fffd}\n");}
 #[test]fn base64_pad(){assert_eq!(base64(b"Man"),"TWFu");assert_eq!(base64(b"Ma"),"TWE=");}
 #[test]fn json_preview_text_and_hex(){
  let mut r=Cursor::new(b"%PDF-1.7\nhello");
  let j=json_preview(&mut r,14,0,14).unwrap();
  assert!(j.contains("\"hex\":"),"{j}");
  assert!(j.contains("\"text\":"),"{j}");
  assert!(j.contains("PDF"),"{j}");
 }
 #[test]fn json_preview_jpeg_base64_cap(){
  let mut jpeg=vec![0xff,0xd8,0xff,0xd9];
  jpeg.resize(64,0);
  jpeg[62]=0xff; jpeg[63]=0xd9;
  let n=jpeg.len() as u64;
  let mut r=Cursor::new(jpeg);
  let j=json_preview(&mut r,n,0,n).unwrap();
  assert!(j.contains("\"image_kind\":\"JPEG\""),"{j}");
  assert!(j.contains("\"image_base64\":"),"{j}");
 }
}
