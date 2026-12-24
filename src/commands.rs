use rainy_recover::{
    catalog, exfat, ext4, fat32, ntfs, office_repair, pdf_repair, png_repair, preview,
    recovery, sqlite_repair, video_repair, zip_repair,
};
use std::{ffi::OsString, fs::File, io::{self, Read, Write}};

pub const HELP: &str = "rainy-recover IMAGE
rainy-recover --geometry VOLUME_IMAGE
rainy-recover --inspect pdf|png|zip|sqlite|video FILE
rainy-recover --preview OFFSET LENGTH IMAGE
rainy-recover --verify JPEG|PNG|ZIP OFFSET IMAGE
Offsets and lengths are decimal bytes. Verify reads to a sink without exporting.";

pub fn usage() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, HELP)
}

pub enum Action<'a> {
    Geometry,
    Inspect(&'a str),
    Preview(u64, u64),
    Verify(&'a str, u64),
}

pub fn parse(args: &[OsString]) -> io::Result<Option<Action<'_>>> {
    let number = |s: &OsString| s.to_str().and_then(|v| v.parse::<u64>().ok()).ok_or_else(usage);
    Ok(Some(match args {
        [] => return Ok(None),
        [cmd] if cmd == "--geometry" => Action::Geometry,
        [cmd, kind] if cmd == "--inspect" => match kind.to_str() {
            Some(k @ ("pdf" | "png" | "zip" | "sqlite" | "video")) => Action::Inspect(k),
            _ => return Err(usage()),
        },
        [cmd, offset, len] if cmd == "--preview" => Action::Preview(number(offset)?, number(len)?),
        [cmd, kind, offset] if cmd == "--verify" => match kind.to_str() {
            Some(k @ ("JPEG" | "PNG" | "ZIP")) => Action::Verify(k, number(offset)?),
            _ => return Err(usage()),
        },
        _ => return Err(usage()),
    }))
}

pub fn run(action: Action<'_>, mut file: File, size: u64, out: &mut impl Write) -> io::Result<()> {
    match action {
        Action::Geometry => {
            let mut head = vec![0; size.min(2048) as usize];
            file.read_exact(&mut head)?;
            writeln!(out, "FAT32 {:?}", fat32::parse(&head, size))?;
            writeln!(out, "exFAT {:?}", exfat::parse(&head, size))?;
            writeln!(out, "NTFS {:?}", ntfs::parse(&head, size))?;
            writeln!(out, "ext4 {:?}", ext4::parse(head.get(1024..).unwrap_or_default(), size))
        }
        Action::Preview(offset, length) => {
            let p = preview::read_range(&mut file, size, offset, length, preview::MAX_PREVIEW)?;
            writeln!(out, "truncated={}\n{}", p.truncated, preview::safe_text(&p))
        }
        Action::Verify(kind, offset) => {
            let (status, length) = super::inspect_candidate(&mut file, size, offset, kind)?;
            if status != "extent-checked" {
                return Err(io::Error::new(io::ErrorKind::InvalidData, status));
            }
            let invalid = |e: catalog::Error| io::Error::new(io::ErrorKind::InvalidData, format!("{e:?}"));
            let mut list = catalog::Catalog::new(size, 1);
            list.found(offset, kind).map_err(invalid)?;
            list.checked(offset, kind, Some(length)).map_err(invalid)?;
            list.finish().map_err(invalid)?;
            list.select(offset, kind, true).map_err(invalid)?;
            for (start, name, len) in list.selected().map_err(invalid)? {
                let n = recovery::copy_extent(&mut file, &mut io::sink(), size, start, len)?;
                writeln!(out, "readable\t{start}\t{name}\t{n}")?;
            }
            Ok(())
        }
        Action::Inspect("sqlite") => writeln!(out, "{:?}", sqlite_repair::inspect(file, size)?),
        Action::Inspect("video") => writeln!(out, "{:?}", video_repair::inspect(&mut file, size, 4096)?),
        Action::Inspect("png") => {
            let chunks = png_repair::diagnose(file, size.min(32 * 1024 * 1024), 4096)?;
            writeln!(out, "chunks={} bad_crc={}", chunks.len(), chunks.iter().filter(|c| !c.crc_ok).count())
        }
        Action::Inspect(kind) => {
            if size > 32 * 1024 * 1024 {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "32 MiB inspection limit"));
            }
            let mut data = vec![0; size as usize];
            file.read_exact(&mut data)?;
            match kind {
                "pdf" => writeln!(out, "{:?}", pdf_repair::inspect(&data)),
                "zip" => {
                    let entries = zip_repair::salvage(&data);
                    writeln!(out, "stored={} office={:?}", entries.len(), office_repair::classify(&entries))
                }
                _ => Err(usage()),
            }
        }
    }
}
