//! OOXML classification on a structurally validated classic ZIP.
use crate::office_repair::{self, Kind};
use std::io::{self, Read, Seek, SeekFrom};

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid OOXML package")
}

pub fn local_names(data: &[u8]) -> Vec<Vec<u8>> {
    let mut names = Vec::new();
    let mut p = 0usize;
    for _ in 0..4096 {
        let Some(h) = data.get(p..p + 30) else { break };
        if &h[..4] != b"PK\x03\x04" {
            break;
        }
        let flags = u16::from_le_bytes([h[6], h[7]]);
        if flags & 9 != 0 {
            break;
        }
        let size = u32::from_le_bytes(h[18..22].try_into().unwrap()) as usize;
        let n = u16::from_le_bytes([h[26], h[27]]) as usize;
        let extra = u16::from_le_bytes([h[28], h[29]]) as usize;
        let Some(name) = data.get(p + 30..p + 30 + n) else { break };
        if n > 0 && n <= 4096 {
            names.push(name.to_vec());
        }
        let Some(next) = (p + 30 + n + extra).checked_add(size) else { break };
        if next > data.len() {
            break;
        }
        p = next;
    }
    names
}

pub fn classify_zip(data: &[u8]) -> Kind {
    let entries: Vec<crate::zip_repair::Entry> = local_names(data)
        .into_iter()
        .map(|name| crate::zip_repair::Entry {
            name,
            offset: 0,
            length: 1,
        })
        .collect();
    office_repair::classify(&entries)
}

pub fn kind_name(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Word => Some("DOCX"),
        Kind::Excel => Some("XLSX"),
        Kind::PowerPoint => Some("PPTX"),
        _ => None,
    }
}

pub fn matches_kind(data: &[u8], kind: &str) -> bool {
    matches!(
        (classify_zip(data), kind),
        (Kind::Word, "DOCX") | (Kind::Excel, "XLSX") | (Kind::PowerPoint, "PPTX")
    )
}

pub fn extent_zip_bytes(data: &[u8], kind: &str) -> io::Result<u64> {
    let n = crate::zip_carve::extent(&mut io::Cursor::new(data), 0, data.len() as u64)?;
    if n as usize > data.len() {
        return Err(bad());
    }
    if !matches_kind(&data[..n as usize], kind) {
        return Err(bad());
    }
    Ok(n)
}

pub fn extent(r: &mut (impl Read + Seek), base: u64, limit: u64, kind: &str) -> io::Result<u64> {
    let n = crate::zip_carve::extent(r, base, limit)?;
    if n > 32 * 1024 * 1024 {
        // Classification uses local names; large packages still validate as ZIP first.
    }
    let take = n.min(32 * 1024 * 1024) as usize;
    r.seek(SeekFrom::Start(base))?;
    let mut data = vec![0u8; take];
    r.read_exact(&mut data)?;
    if !matches_kind(&data, kind) {
        return Err(bad());
    }
    Ok(n)
}

pub fn build_package(kind: &str) -> Vec<u8> {
    let parts: &[(&[u8], &[u8])] = match kind {
        "DOCX" => &[
            (b"[Content_Types].xml", b"<Types></Types>"),
            (b"word/document.xml", b"<w:document/>"),
        ],
        "XLSX" => &[
            (b"[Content_Types].xml", b"<Types></Types>"),
            (b"xl/workbook.xml", b"<workbook/>"),
        ],
        "PPTX" => &[
            (b"[Content_Types].xml", b"<Types></Types>"),
            (b"ppt/presentation.xml", b"<p:presentation/>"),
        ],
        _ => &[(b"readme.txt", b"hello")],
    };
    crate::zip_repair::build_stored(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classifies_office() {
        let docx = build_package("DOCX");
        assert_eq!(kind_name(classify_zip(&docx)), Some("DOCX"));
        assert!(extent_zip_bytes(&docx, "DOCX").is_ok());
        assert!(extent_zip_bytes(&docx, "XLSX").is_err());
        let zip = build_package("ZIP");
        assert!(extent_zip_bytes(&zip, "DOCX").is_err());
    }
}
