use rainy_recover::{catalog, exfat, ext4, fat32, ntfs, recovery};
use std::{ffi::OsString, fs::File, io::{self, Read, Write}};

pub const HELP: &str = "rainy-recover IMAGE
  --disk-info NUMBER (Windows metadata only)
  --scan-resilient 512|4096 IMAGE
  --fat-chain ENTRY_OFFSET CHECK|DRIVE VOLUME_IMAGE\n  --fragments KIND OFFSET:LENGTH,OFFSET:LENGTH CHECK|DRIVE IMAGE\n  --export-batch DRIVE IMAGE (stdin: KIND OFFSET per line)
  --scan-large IMAGE
  --scan-range START LENGTH IMAGE
  --resume TOKEN IMAGE
  --geometry VOLUME_IMAGE
  --deleted [EXT] NTFS_OR_EXFAT_VOLUME_IMAGE
  --fat32-deleted VOLUME_IMAGE
  --fat32-deleted EXT VOLUME_IMAGE
  --export JPEG|PNG|ZIP|WAV|WEBP|AVI OFFSET DEST_DRIVE IMAGE (Windows x64, e.g. E:)\n  --verify JPEG|PNG|ZIP|WAV|WEBP|AVI OFFSET IMAGE
  --preview-hex|--preview-text|--preview-image-info IMAGE OFFSET LENGTH
  --diagnose png|pdf|sqlite|video|zip FILE
  --repair-preview jpeg|png FILE
  --identify CATALOG FILE
  --identify-external ABSOLUTE_SF_PATH ABSOLUTE_SIGNATURE_PATH FILE
  --identify-hybrid CATALOG ABSOLUTE_SF_PATH ABSOLUTE_SIGNATURE_PATH FILE
Scan budget: 16 MiB per hit. Explicit verify/export: 4 GiB per candidate.\nOffsets and lengths are decimal bytes. Verify reads to a sink without exporting.";

pub fn usage() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, HELP)
}

pub enum Action<'a> {
    Geometry,
    Batch(&'a str),
    FatChain(u64,&'a str),
    Fragments(&'a str,&'a str,&'a str),
    Resilient(usize),
    Volume(Option<&'a str>),
    Deleted(Option<&'a str>),
    Verify(&'a str, u64),
    Export(&'a str, u64, &'a str),
}

pub fn parse(args: &[OsString]) -> io::Result<Option<Action<'_>>> {
    Ok(Some(match args {
        [] => return Ok(None),
        [cmd, sector] if cmd == "--scan-resilient" => match sector.to_str() {
            Some("512") => Action::Resilient(512),
            Some("4096") => Action::Resilient(4096),
            _ => return Err(usage()),
        },
        [cmd,entry,d] if cmd=="--fat-chain"=>{
            let d=d.to_str().ok_or_else(usage)?;
            if !(d=="CHECK" || (d.len()==2 && d.as_bytes()[0].is_ascii_alphabetic() && d.ends_with(':'))) {
                return Err(usage());
            }
            Action::FatChain(entry.to_str().and_then(|s|s.parse().ok()).ok_or_else(usage)?,d)
        }
        [cmd,k,m,d] if cmd=="--fragments" => {
            let k=k.to_str().ok_or_else(usage)?;
            let d=d.to_str().ok_or_else(usage)?;
            if !super::exportable(k) || !(d=="CHECK" || (d.len()==2 && d.as_bytes()[0].is_ascii_alphabetic() && d.ends_with(':'))) {
                return Err(usage());
            }
            Action::Fragments(k,m.to_str().ok_or_else(usage)?,d)
        }
        [cmd, drive] if cmd == "--export-batch" => {
            let d = drive.to_str().ok_or_else(usage)?;
            if d.len()!=2 || !d.as_bytes()[0].is_ascii_alphabetic() || !d.ends_with(':') {
                return Err(usage());
            }
            Action::Batch(d)
        }
        [cmd] if cmd == "--deleted" => Action::Volume(None),
        [cmd, ext] if cmd == "--deleted" => {
            let s = ext.to_str().ok_or_else(usage)?;
            if s.is_empty() || s.len() > 32 || !s.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err(usage());
            }
            Action::Volume(Some(s))
        }
        [cmd] if cmd == "--geometry" => Action::Geometry,
        [cmd] if cmd == "--fat32-deleted" => Action::Deleted(None),
        [cmd, ext] if cmd == "--fat32-deleted" => {
            let s = ext.to_str().ok_or_else(usage)?;
            if s.is_empty() || s.len() > 3 || !s.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err(usage());
            }
            Action::Deleted(Some(s))
        }
        [cmd, kind, offset, drive] if cmd == "--export" => {
            let kind = kind.to_str().ok_or_else(usage)?;
            let drive = drive.to_str().ok_or_else(usage)?;
            let offset = offset.to_str().and_then(|n| n.parse().ok()).ok_or_else(usage)?;
            if !super::exportable(kind) || drive.len() != 2
                || !drive.as_bytes()[0].is_ascii_alphabetic() || !drive.ends_with(':') {
                return Err(usage());
            }
            Action::Export(kind, offset, drive)
        }
        [cmd, kind, offset] if cmd == "--verify" => {
            let kind = kind.to_str().ok_or_else(usage)?;
            if !super::exportable(kind) { return Err(usage()); }
            let n = offset.to_str().and_then(|s| s.parse().ok()).ok_or_else(usage)?;
            Action::Verify(kind, n)
        }
        _ => return Err(usage()),
    }))
}

pub fn run(action: Action<'_>, mut file: File, size: u64, out: &mut impl Write) -> io::Result<()> {
    match action {
        Action::Resilient(sector) => super::media::image(file,size,sector,out),
        Action::FatChain(entry,drive)=>{
            let (kind,map)=super::fat_index::chain(&mut file,size,entry)?;
            run(Action::Fragments(kind,&map,drive),file,size,out)
        }
        Action::Fragments(kind,map,drive)=>{
            let mut chain=super::fragments::Chain::new(file.try_clone()?,size,map)?;
            let n=super::export::candidate(&mut chain,kind,0)?;
            if n!=chain.len {return Err(io::Error::new(io::ErrorKind::InvalidData,"fragment length mismatch"));}
            if drive=="CHECK" {return writeln!(out,"assembled\t{kind}\t{n}");}
            #[cfg(all(windows,target_pointer_width="64"))]
            return super::export::assembled(file,chain,kind,map,drive,out);
            #[cfg(not(all(windows,target_pointer_width="64")))]
            return Err(io::ErrorKind::Unsupported.into());
        }
        Action::Batch(drive) => super::batch::run(file,size,drive,out),
        Action::Volume(ext) => super::volume_index::list(&mut file, size, ext, out),
        Action::Geometry => {
            let mut head = vec![0; size.min(2048) as usize];
            file.read_exact(&mut head)?;
            writeln!(out, "FAT32 {:?}", fat32::parse(&head, size))?;
            writeln!(out, "exFAT {:?}", exfat::parse(&head, size))?;
            writeln!(out, "NTFS {:?}", ntfs::parse(&head, size))?;
            writeln!(out, "ext4 {:?}", ext4::parse(head.get(1024..).unwrap_or_default(), size))
        }
        Action::Deleted(ext) => super::fat_index::list(&mut file, size, ext, out),
        Action::Export(kind, offset, drive) => super::export::run(file, kind, offset, drive, out),
        Action::Verify(kind, offset) => {
            let length = super::export::candidate(&mut file, kind, offset)?;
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
    }
}
