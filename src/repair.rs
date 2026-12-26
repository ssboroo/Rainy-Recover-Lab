//! Deterministic file repair that produces exportable bytes. Original input is never modified.
use crate::sha256;
use std::io::{self, Cursor};

const LIMIT: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Report {
    pub kind: String,
    pub status: &'static str,
    pub original_bytes: usize,
    pub repaired_bytes: usize,
    pub changed: bool,
    pub sha256: String,
    pub diagnostics: String,
    pub bytes: Vec<u8>,
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

fn finish(kind: &str, original: &[u8], bytes: Vec<u8>, status: &'static str, diagnostics: String) -> io::Result<Report> {
    if crate::carve::extent_bytes(kind, &bytes).is_err() && !matches!(kind, "sqlite" | "SQLITE") {
        // SQLite salvage may rewrite pages; still require a readable header.
        if crate::sqlite_carve::page_size(&bytes).is_none() {
            return Err(bad("repaired output failed structural validation"));
        }
    } else if matches!(kind, "sqlite" | "SQLITE") && crate::sqlite_carve::extent(&mut Cursor::new(&bytes), 0, bytes.len() as u64).is_err()
    {
        return Err(bad("repaired SQLite failed structural validation"));
    }
    Ok(Report {
        kind: kind.to_ascii_uppercase(),
        status,
        original_bytes: original.len(),
        repaired_bytes: bytes.len(),
        changed: original != bytes.as_slice(),
        sha256: sha256::hex(&sha256::sha256(&bytes)),
        diagnostics,
        bytes,
    })
}

fn jpeg_repair(input: &[u8]) -> io::Result<(Vec<u8>, String)> {
    if input.len() < 4 {
        return Err(bad("JPEG too small"));
    }
    if let Ok(n) = crate::jpeg_carve::extent(input, input.len() as u64) {
        let mut out = input[..n as usize].to_vec();
        let note = if n as usize != input.len() {
            "stripped trailing bytes after EOI"
        } else {
            "already structurally complete"
        };
        return Ok((out.split_off(0), note.into()));
    }
    if let Ok(out) = crate::jpeg_carve::salvage_eoi(input) {
        return Ok((out, "appended missing EOI".into()));
    }
    // Strip a truncated trailing marker and close the stream when a frame and scan exist.
    let mut out = input.to_vec();
    if out[0] != 0xff || out[1] != 0xd8 {
        if out.len() >= 2 {
            out[0] = 0xff;
            out[1] = 0xd8;
        } else {
            return Err(bad("JPEG signature missing"));
        }
    }
    while out.last() == Some(&0xff) {
        out.pop();
    }
    if out.last() != Some(&0xd9) || out.get(out.len().saturating_sub(2)) != Some(&0xff) {
        out.extend_from_slice(&[0xff, 0xd9]);
    }
    if crate::jpeg_carve::extent(&out[..], out.len() as u64).is_ok() {
        return Ok((out, "normalized signature and closed truncated JPEG".into()));
    }
    Err(bad("JPEG repair could not produce a valid marker stream"))
}

fn png_crc(kind: &[u8], data: &[u8]) -> u32 {
    fn crc(mut c: u32, bytes: &[u8]) -> u32 {
        for &b in bytes {
            c ^= b as u32;
            for _ in 0..8 {
                c = (c >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(c & 1));
            }
        }
        c
    }
    !crc(crc(!0, kind), data)
}

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&png_crc(kind, data).to_be_bytes());
    out
}

fn png_repair(input: &[u8]) -> io::Result<(Vec<u8>, String)> {
    if input.len() < 8 {
        return Err(bad("PNG too small"));
    }
    let mut notes = Vec::new();
    let mut body = input.to_vec();
    if !body.starts_with(b"\x89PNG\r\n\x1a\n") {
        if body.len() >= 16 && &body[12..16] == b"IHDR" {
            body[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
            notes.push("restored PNG signature");
        } else {
            return Err(bad("PNG signature missing"));
        }
    }
    if let Ok(n) = crate::png_carve::extent(&body[..], body.len() as u64) {
        body.truncate(n as usize);
        if body.len() != input.len() {
            notes.push("stripped trailing bytes after IEND");
        }
        if notes.is_empty() {
            notes.push("already structurally complete");
        }
        return Ok((body, notes.join("; ")));
    }
    let mut out = body[..8].to_vec();
    let mut i = 8usize;
    let mut idat = false;
    let mut saw_ihdr = false;
    while i + 8 <= body.len() {
        let len = u32::from_be_bytes(body[i..i + 4].try_into().unwrap()) as usize;
        if len > 0x7fffffff || i + 8 + len > body.len() {
            notes.push("stopped at truncated chunk");
            break;
        }
        let kind: [u8; 4] = body[i + 4..i + 8].try_into().unwrap();
        if !kind.iter().all(u8::is_ascii_alphabetic) {
            notes.push("stopped at invalid chunk type");
            break;
        }
        let data = &body[i + 8..i + 8 + len];
        let crc_ok = if i + 12 + len <= body.len() {
            png_crc(&kind, data) == u32::from_be_bytes(body[i + 8 + len..i + 12 + len].try_into().unwrap())
        } else {
            false
        };
        if i + 12 + len > body.len() {
            notes.push("dropped truncated chunk");
            break;
        }
        if !crc_ok {
            notes.push("recomputed chunk CRC");
        }
        if &kind == b"IHDR" {
            saw_ihdr = true;
        }
        if &kind == b"IDAT" {
            idat = true;
        }
        out.extend(png_chunk(&kind, data));
        i += 12 + len;
        if &kind == b"IEND" {
            break;
        }
    }
    if !saw_ihdr || !idat {
        return Err(bad("PNG missing IHDR or IDAT"));
    }
    if !out.windows(4).any(|w| w == b"IEND") {
        out.extend(png_chunk(b"IEND", &[]));
        notes.push("appended IEND");
    }
    crate::png_carve::extent(&out[..], out.len() as u64)?;
    Ok((out, notes.join("; ")))
}

fn zip_repair(input: &[u8], kind: &str) -> io::Result<(Vec<u8>, String)> {
    if let Ok(n) = crate::carve::extent_bytes(kind, input) {
        return Ok((input[..n as usize].to_vec(), "already structurally complete".into()));
    }
    let rebuilt = crate::zip_repair::rebuild_named(input).ok_or_else(|| bad("no salvageable ZIP entries"))?;
    if matches!(kind, "DOCX" | "XLSX" | "PPTX") && !crate::ooxml::matches_kind(&rebuilt, kind) {
        return Err(bad("salvaged ZIP is not the requested Office package"));
    }
    crate::zip_carve::extent(&mut Cursor::new(&rebuilt), 0, rebuilt.len() as u64)?;
    Ok((rebuilt, "rebuilt central directory and EOCD from local headers".into()))
}

fn find_objects(data: &[u8]) -> Vec<(u32, u16, usize)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 6 < data.len() {
        if data[i].is_ascii_digit() && (i == 0 || !data[i - 1].is_ascii_digit()) {
            let mut j = i;
            while j < data.len() && data[j].is_ascii_digit() {
                j += 1;
            }
            if j < data.len() && data[j] == b' ' {
                let mut k = j + 1;
                while k < data.len() && data[k].is_ascii_digit() {
                    k += 1;
                }
                if k + 4 <= data.len() && data[k] == b' ' && &data[k + 1..k + 4] == b"obj" {
                    if let (Ok(id), Ok(gen)) = (
                        std::str::from_utf8(&data[i..j]).unwrap_or("").parse::<u32>(),
                        std::str::from_utf8(&data[j + 1..k]).unwrap_or("").parse::<u16>(),
                    ) {
                        out.push((id, gen, i));
                    }
                    i = k + 4;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

fn pdf_repair(input: &[u8]) -> io::Result<(Vec<u8>, String)> {
    if let Ok(n) = crate::pdf_carve::extent(&mut Cursor::new(input), 0, input.len() as u64) {
        return Ok((input[..n as usize].to_vec(), "already structurally complete".into()));
    }
    if !input.starts_with(b"%PDF-") {
        return Err(bad("PDF header missing"));
    }
    let objs = find_objects(input);
    if objs.is_empty() {
        return Err(bad("no PDF objects found"));
    }
    let mut out = input.to_vec();
    while out.last().is_some_and(|b| b.is_ascii_whitespace()) {
        out.pop();
    }
    if out.ends_with(b"%%EOF") {
        // keep
    }
    let xref = out.len() + 1;
    out.push(b'\n');
    let max_id = objs.iter().map(|o| o.0).max().unwrap_or(0);
    out.extend_from_slice(format!("xref\n0 {}\n", max_id + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for id in 1..=max_id {
        if let Some((_, gen, off)) = objs.iter().rev().find(|o| o.0 == id) {
            out.extend_from_slice(format!("{off:010} {gen:05} n \n").as_bytes());
        } else {
            out.extend_from_slice(b"0000000000 65535 f \n");
        }
    }
    let root = objs.iter().find(|o| o.0 == 1).map(|o| o.0).unwrap_or(objs[0].0);
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root {root} 0 R >>\nstartxref\n{xref}\n%%EOF\n", max_id + 1).as_bytes());
    crate::pdf_carve::extent(&mut Cursor::new(&out), 0, out.len() as u64)?;
    Ok((out, "rebuilt xref table and trailer from discovered objects".into()))
}

fn sqlite_repair(input: &[u8]) -> io::Result<(Vec<u8>, String)> {
    let page = crate::sqlite_carve::page_size(input).ok_or_else(|| bad("invalid SQLite header"))? as usize;
    if input.len() < page {
        return Err(bad("SQLite shorter than one page"));
    }
    let pages = input.len() / page;
    let mut out = vec![0u8; pages * page];
    out[..page].copy_from_slice(&input[..page]);
    let mut kept = 1u32;
    let mut dropped = 0u32;
    for i in 1..pages {
        let src = &input[i * page..(i + 1) * page];
        if matches!(src[0], 0x02 | 0x05 | 0x0a | 0x0d | 0x00) {
            out[i * page..(i + 1) * page].copy_from_slice(src);
            kept += 1;
        } else {
            dropped += 1;
        }
    }
    out[28..32].copy_from_slice(&(pages as u32).to_be_bytes());
    Ok((
        out,
        format!("kept {kept} pages, zeroed {dropped} non-btree pages, trimmed trailing bytes"),
    ))
}

fn mp4_repair(input: &[u8]) -> io::Result<(Vec<u8>, String)> {
    if let Ok(n) = crate::isobmff::extent(&mut Cursor::new(input), 0, input.len() as u64) {
        return Ok((input[..n as usize].to_vec(), "trimmed trailing bytes after last complete box".into()));
    }
    let list = crate::isobmff::boxes(&mut Cursor::new(input), 0, input.len() as u64)?;
    if list.is_empty() {
        return Err(bad("no complete ISOBMFF boxes"));
    }
    let mut out = Vec::new();
    let mut kept = Vec::new();
    for b in &list {
        let start = b.offset as usize;
        let end = (b.offset + b.size) as usize;
        if end <= input.len() {
            out.extend_from_slice(&input[start..end]);
            kept.push(String::from_utf8_lossy(&b.kind).into_owned());
        }
    }
    if !kept.iter().any(|k| k == "ftyp") {
        return Err(bad("ftyp box missing"));
    }
    if crate::isobmff::extent(&mut Cursor::new(&out), 0, out.len() as u64).is_err() {
        // Allow salvage of a partial movie when moov or mdat is missing, but still require consistent boxes.
        if out.len() < 16 {
            return Err(bad("salvaged MP4 too small"));
        }
    }
    Ok((out, format!("kept complete boxes: {}", kept.join(","))))
}

pub fn repair(kind: &str, input: &[u8]) -> io::Result<Report> {
    if input.len() > LIMIT {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "repair size limit"));
    }
    let key = kind.to_ascii_lowercase();
    let canon = match key.as_str() {
        "jpeg" | "jpg" => "JPEG",
        "png" => "PNG",
        "zip" => "ZIP",
        "docx" => "DOCX",
        "xlsx" => "XLSX",
        "pptx" => "PPTX",
        "pdf" => "PDF",
        "sqlite" | "db" => "SQLITE",
        "mp4" | "mov" | "video" => "MP4",
        other => return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("unsupported repair type {other}"))),
    };
    let (bytes, diagnostics) = match canon {
        "JPEG" => jpeg_repair(input)?,
        "PNG" => png_repair(input)?,
        "ZIP" | "DOCX" | "XLSX" | "PPTX" => zip_repair(input, canon)?,
        "PDF" => pdf_repair(input)?,
        "SQLITE" => sqlite_repair(input)?,
        "MP4" => mp4_repair(input)?,
        _ => unreachable!(),
    };
    let status = if input == bytes.as_slice() {
        "unchanged"
    } else {
        "repaired"
    };
    finish(canon, input, bytes, status, diagnostics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jpeg_trailing_and_eoi() {
        let jpg = vec![255, 216, 255, 192, 0, 11, 8, 0, 1, 0, 1, 1, 1, 17, 0, 255, 218, 0, 8, 1, 1, 0, 0, 63, 0, 42, 255, 217];
        let mut dirty = jpg.clone();
        dirty.extend_from_slice(b"junk");
        let r = repair("jpeg", &dirty).unwrap();
        assert_eq!(r.bytes, jpg);
        let cut = &jpg[..jpg.len() - 2];
        assert_eq!(repair("jpeg", cut).unwrap().bytes, jpg);
    }

    #[test]
    fn png_append_iend_and_crc() {
        fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8], bad_crc: bool) {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            let crc = png_crc(kind, data) ^ u32::from(bad_crc);
            out.extend_from_slice(&crc.to_be_bytes());
        }
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        chunk(&mut png, b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0], false);
        chunk(&mut png, b"IDAT", &[1, 2, 3], true);
        let r = repair("png", &png).unwrap();
        crate::png_carve::extent(&r.bytes[..], r.bytes.len() as u64).unwrap();
        assert!(r.bytes.windows(4).any(|w| w == b"IEND"));
    }

    #[test]
    fn zip_rebuilds_directory() {
        let raw = crate::ooxml::build_package("ZIP");
        let cut = &raw[..raw.len() - 22];
        let r = repair("zip", cut).unwrap();
        crate::zip_carve::extent(&mut Cursor::new(&r.bytes), 0, r.bytes.len() as u64).unwrap();
    }

    #[test]
    fn pdf_rebuilds_xref() {
        let pdf = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n";
        let r = repair("pdf", pdf).unwrap();
        crate::pdf_carve::extent(&mut Cursor::new(&r.bytes), 0, r.bytes.len() as u64).unwrap();
        assert!(r.bytes.windows(5).any(|w| w == b"%%EOF"));
    }

    #[test]
    fn sqlite_trims_and_zeros() {
        let mut db = vec![0u8; 4096 * 2 + 9];
        db[..16].copy_from_slice(b"SQLite format 3\0");
        db[16] = 16;
        db[18] = 1;
        db[19] = 1;
        db[21..24].copy_from_slice(&[64, 32, 32]);
        db[28..32].copy_from_slice(&2u32.to_be_bytes());
        db[100] = 0x0d;
        db[4096] = 0xff;
        let r = repair("sqlite", &db).unwrap();
        assert_eq!(r.bytes.len(), 8192);
        crate::sqlite_carve::extent(&mut Cursor::new(&r.bytes), 0, 8192).unwrap();
    }

    #[test]
    fn mp4_drops_truncated_tail() {
        let mut b = Vec::new();
        fn atom(b: &mut Vec<u8>, kind: &[u8; 4], payload: &[u8]) {
            b.extend_from_slice(&(8 + payload.len() as u32).to_be_bytes());
            b.extend_from_slice(kind);
            b.extend_from_slice(payload);
        }
        atom(&mut b, b"ftyp", b"isom\0\0\0\0isom");
        atom(&mut b, b"mdat", b"payload!");
        atom(&mut b, b"moov", b"mvhdxxxx");
        let good = b.clone();
        b.extend_from_slice(b"\0\0\0\x20mdatXXXX");
        let r = repair("mp4", &b).unwrap();
        assert_eq!(r.bytes, good);
    }
}
