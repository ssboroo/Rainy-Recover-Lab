//! Canonical kinds and validated extent dispatch for checked export.
use std::io::{self, Cursor, Read, Seek, SeekFrom};

pub const EXPORTABLE: &[&str] = &[
    "JPEG", "PNG", "ZIP", "WAV", "WEBP", "AVI", "PDF", "MP4", "MOV", "SQLITE", "DOCX", "XLSX", "PPTX",
    "GIF", "GIF87a", "GIF89a", "BMP", "TIFF", "TIFF-LE", "TIFF-BE", "MP3", "FLAC", "MP4-ISOM", "MP4-MP42",
    "MP4-MP41", "M4A", "M4V", "CR2", "CR3", "NEF", "ARW", "DNG", "RAF", "MKV", "WEBM", "EBML", "7Z",
    "RAR", "RAR4", "RAR5",
];

pub fn exportable(kind: &str) -> bool {
    EXPORTABLE.contains(&kind)
}

pub fn canonical(kind: &str) -> &str {
    match kind {
        "GIF87a" | "GIF89a" => "GIF",
        "TIFF-LE" | "TIFF-BE" => "TIFF",
        "MP4-ISOM" | "MP4-MP42" | "MP4-MP41" | "M4A" | "M4V" => "MP4",
        "EBML" => "MKV",
        "RAR4" | "RAR5" => "RAR",
        other => other,
    }
}

pub fn extension(kind: &str) -> &'static str {
    match canonical(kind) {
        "JPEG" => "jpeg",
        "PNG" => "png",
        "ZIP" => "zip",
        "WAV" => "wav",
        "WEBP" => "webp",
        "AVI" => "avi",
        "PDF" => "pdf",
        "MP4" => "mp4",
        "MOV" => "mov",
        "SQLITE" => "sqlite",
        "DOCX" => "docx",
        "XLSX" => "xlsx",
        "PPTX" => "pptx",
        "GIF" => "gif",
        "BMP" => "bmp",
        "TIFF" => "tiff",
        "MP3" => "mp3",
        "FLAC" => "flac",
        "CR2" => "cr2",
        "CR3" => "cr3",
        "NEF" => "nef",
        "ARW" => "arw",
        "DNG" => "dng",
        "RAF" => "raf",
        "MKV" => "mkv",
        "WEBM" => "webm",
        "7Z" => "7z",
        "RAR" => "rar",
        _ => "bin",
    }
}

fn read_limit(r: &mut (impl Read + Seek), base: u64, limit: u64) -> io::Result<Vec<u8>> {
    let size = r.seek(SeekFrom::End(0))?;
    let remain = size.saturating_sub(base).min(limit);
    r.seek(SeekFrom::Start(base))?;
    let mut buf = vec![0u8; remain as usize];
    r.read_exact(&mut buf)?;
    Ok(buf)
}

pub fn extent_bytes(kind: &str, data: &[u8]) -> io::Result<u64> {
    let mut c = Cursor::new(data);
    extent(&mut c, kind, 0, data.len() as u64)
}

pub fn extent(r: &mut (impl Read + Seek), kind: &str, base: u64, limit: u64) -> io::Result<u64> {
    match canonical(kind) {
        "PNG" => {
            r.seek(SeekFrom::Start(base))?;
            crate::png_carve::extent(r, limit)
        }
        "JPEG" => {
            r.seek(SeekFrom::Start(base))?;
            crate::jpeg_carve::extent(r, limit)
        }
        "ZIP" => crate::zip_carve::extent(r, base, limit),
        "WAV" | "WEBP" | "AVI" => crate::riff::extent(r, base, limit, canonical(kind)),
        "PDF" => crate::pdf_carve::extent(r, base, limit),
        "MP4" | "MOV" => crate::isobmff::extent(r, base, limit),
        "SQLITE" => crate::sqlite_carve::extent(r, base, limit),
        "DOCX" | "XLSX" | "PPTX" => crate::ooxml::extent(r, base, limit, canonical(kind)),
        "GIF" => {
            let buf = read_limit(r, base, limit)?;
            crate::gif_carve::extent(buf.as_slice(), limit)
        }
        "BMP" => crate::bmp_carve::extent(r, base, limit),
        "TIFF" => crate::tiff_carve::extent(r, base, limit),
        "MP3" => {
            let buf = read_limit(r, base, limit)?;
            crate::audio_carve::mp3_extent(buf.as_slice(), limit)
        }
        "FLAC" => {
            let buf = read_limit(r, base, limit)?;
            crate::audio_carve::flac_extent(buf.as_slice(), limit)
        }
        "CR2" | "CR3" | "NEF" | "ARW" | "DNG" | "RAF" => crate::raw_carve::extent(r, kind, base, limit),
        "MKV" | "WEBM" => crate::mkv_carve::extent(r, base, limit),
        "7Z" => crate::archive_carve::sevenz_extent(r, base, limit),
        "RAR" => crate::archive_carve::rar_extent(r, base, limit),
        _ => Err(io::Error::new(io::ErrorKind::InvalidInput, "unsupported carve kind")),
    }
}

pub fn prefix_plausible(kind: &str, data: &[u8]) -> bool {
    match canonical(kind) {
        "PNG" => crate::reassemble::png_prefix(data),
        "JPEG" => crate::reassemble::jpeg_prefix(data),
        "ZIP" | "DOCX" | "XLSX" | "PPTX" => crate::reassemble::zip_prefix(data),
        "PDF" => crate::pdf_carve::prefix_ok(data),
        "MP4" | "MOV" => crate::isobmff::prefix_ok(data),
        "GIF" => crate::gif_carve::prefix_ok(data),
        _ => extent_bytes(kind, data).is_ok() || data.len() < 16,
    }
}
