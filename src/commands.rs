use crate::source::BlockSource;
use rainy_recover::{catalog, exfat, ext4, fat32, partition, recovery};
use std::{ffi::OsString, io::{self, Read, Write}};

pub const HELP: &str = "rainy-recover IMAGE
  --list-disks
  --disk-info NUMBER (Windows metadata only)
  --image-disk SOURCE DEST_IMAGE [--mapfile PATH] [--sector 512|4096]
  --scan-resilient 512|4096 IMAGE
  --fat-chain ENTRY_OFFSET CHECK|PREVIEW|DRIVE VOLUME_IMAGE\n  --fragments KIND OFFSET:LENGTH,OFFSET:LENGTH CHECK|PREVIEW|DRIVE IMAGE\n  --export-batch DRIVE IMAGE (stdin: KIND OFFSET per line)
  --scan-large IMAGE
  --scan-range START LENGTH IMAGE
  --resume TOKEN IMAGE
  --partitions DISK_IMAGE
  --partition INDEX | --volume-offset START --volume-length LEN
  --geometry VOLUME_IMAGE
  --deleted [EXT] NTFS_OR_EXFAT_VOLUME_IMAGE
  --fat32-deleted VOLUME_IMAGE
  --fat32-deleted EXT VOLUME_IMAGE
  --ntfs-recover RECORD CHECK|PREVIEW|DRIVE VOLUME_IMAGE
  --exfat-recover FIRST_CLUSTER CHECK|PREVIEW|DRIVE VOLUME_IMAGE
  --ext4-deleted [EXT] VOLUME_IMAGE
  --ext4-recover INODE CHECK|PREVIEW|DRIVE VOLUME_IMAGE
  --ntfs-journal VOLUME_IMAGE
  --export KIND OFFSET DEST_DRIVE IMAGE (Windows x64, e.g. E:)
  --verify KIND OFFSET IMAGE
  --smart-carve [512|4096] IMAGE
  --reassemble KIND OFFSET CHECK|DRIVE IMAGE
  --preview-hex|--preview-text|--preview-image-info IMAGE OFFSET LENGTH
  --preview SOURCE --offset BYTES --length BYTES --json
  --disk-health SOURCE --json
  --save-session PATH
  --load-session PATH
  --threads N
  --progress-jsonl
  --diagnose png|pdf|sqlite|video|zip FILE
  --repair-preview jpeg|png|zip|docx|xlsx|pptx|pdf|sqlite|mp4|mov FILE
  --repair-export KIND FILE|OFFSET CHECK|DRIVE [IMAGE]
  --identify CATALOG FILE
  --identify-external ABSOLUTE_SF_PATH ABSOLUTE_SIGNATURE_PATH FILE
  --identify-hybrid CATALOG ABSOLUTE_SF_PATH ABSOLUTE_SIGNATURE_PATH FILE
IMAGE may be a regular .img/.raw/.dd file or a read-only physical path
(\\\\.\\PhysicalDriveN, \\\\.\\X:, PhysicalDriveN, --disk N, /dev/...).
Scan budget: 16 MiB per hit. Explicit verify/export: 4 GiB per candidate.\nOffsets and lengths are decimal bytes. Verify reads to a sink without exporting.";

pub fn usage() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, HELP)
}

pub enum Action<'a> {
    Geometry,
    Batch(&'a str),
    FatChain(u64,&'a str),
    Fragments(&'a str,&'a str,&'a str),
    SmartCarve(u64),
    Reassemble(&'a str,u64,&'a str),
    Resilient(usize),
    Volume(Option<&'a str>),
    Deleted(Option<&'a str>),
    Verify(&'a str, u64),
    Export(&'a str, u64, &'a str),
    Partitions,
    NtfsRecover(u64, &'a str),
    ExfatRecover(u64, &'a str),
    Ext4Deleted(Option<&'a str>),
    Ext4Recover(u64, &'a str),
    NtfsJournal,
}

fn drive_ok(d: &str) -> bool {
    d == "CHECK" || (d.len()==2 && d.as_bytes()[0].is_ascii_alphabetic() && d.ends_with(':'))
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
            if !drive_ok(d) && d != "PREVIEW" { return Err(usage()); }
            Action::FatChain(entry.to_str().and_then(|s|s.parse().ok()).ok_or_else(usage)?,d)
        }
        [cmd,k,m,d] if cmd=="--fragments" => {
            let k=k.to_str().ok_or_else(usage)?;
            let d=d.to_str().ok_or_else(usage)?;
            if !super::exportable(k) || (!drive_ok(d) && d != "PREVIEW") {
                return Err(usage());
            }
            Action::Fragments(k,m.to_str().ok_or_else(usage)?,d)
        }
        [cmd] if cmd == "--smart-carve" => Action::SmartCarve(512),
        [cmd, cluster] if cmd == "--smart-carve" => match cluster.to_str() {
            Some("512") => Action::SmartCarve(512),
            Some("4096") => Action::SmartCarve(4096),
            _ => return Err(usage()),
        },
        [cmd, k, offset, d] if cmd == "--reassemble" => {
            let k = k.to_str().ok_or_else(usage)?;
            let d = d.to_str().ok_or_else(usage)?;
            if !super::exportable(k) || !drive_ok(d) {
                return Err(usage());
            }
            Action::Reassemble(k, offset.to_str().and_then(|s| s.parse().ok()).ok_or_else(usage)?, d)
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
        [cmd] if cmd == "--partitions" => Action::Partitions,
        [cmd] if cmd == "--fat32-deleted" => Action::Deleted(None),
        [cmd, ext] if cmd == "--fat32-deleted" => {
            let s = ext.to_str().ok_or_else(usage)?;
            if s.is_empty() || s.len() > 32 || !s.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err(usage());
            }
            Action::Deleted(Some(s))
        }
        [cmd, id, d] if cmd == "--ntfs-recover" || cmd == "--exfat-recover" || cmd == "--ext4-recover" => {
            let d = d.to_str().ok_or_else(usage)?;
            if !drive_ok(d) && d != "PREVIEW" { return Err(usage()); }
            let n = id.to_str().and_then(|s| s.parse().ok()).ok_or_else(usage)?;
            if cmd == "--ntfs-recover" { Action::NtfsRecover(n, d) }
            else if cmd == "--exfat-recover" { Action::ExfatRecover(n, d) }
            else { Action::Ext4Recover(n, d) }
        }
        [cmd] if cmd == "--ext4-deleted" => Action::Ext4Deleted(None),
        [cmd, ext] if cmd == "--ext4-deleted" => {
            let s = ext.to_str().ok_or_else(usage)?;
            if s.is_empty() || s.len() > 32 || !s.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err(usage());
            }
            Action::Ext4Deleted(Some(s))
        }
        [cmd] if cmd == "--ntfs-journal" => Action::NtfsJournal,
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

fn window(file: &BlockSource, origin: u64, volume_len: u64) -> io::Result<partition::Window<BlockSource>> {
    partition::Window::new(file.try_clone()?, origin, volume_len)
}

fn shift_map(map: &str, origin: u64) -> io::Result<String> {
    if origin == 0 { return Ok(map.to_owned()); }
    let mut parts = Vec::new();
    for field in map.split(',') {
        let (start, n) = field.split_once(':').ok_or_else(usage)?;
        let start = start.parse::<u64>().map_err(|_| usage())?.checked_add(origin).ok_or_else(usage)?;
        parts.push(format!("{start}:{n}"));
    }
    Ok(parts.join(","))
}

pub fn run(action: Action<'_>, mut file: BlockSource, image_size: u64, origin: u64, volume_len: u64, out: &mut impl Write) -> io::Result<()> {
    match action {
        Action::Partitions => partition::list(&mut file, image_size, out),
        Action::Resilient(sector) => {
            let sector = if file.is_device() { file.sector() } else { sector };
            if origin == 0 && volume_len == image_size {
                super::maybe_progress("deep-scan", image_size);
                let result = if super::runtime_threads() > 1 && !file.is_device() {
                    writeln!(out, "size\t{image_size}")?;
                    let mut hits = super::collect_hits(&file, 0, image_size)?;
                    let mut verifier = file.try_clone()?;
                    super::reclassify_hits(&mut verifier, image_size, &mut hits)?;
                    for (offset, kind) in &hits {
                        writeln!(out, "found\t{offset}\t{kind}")?;
                    }
                    writeln!(out, "complete\t{image_size}\t0")?;
                    out.flush()?;
                    if let Some(path) = super::save_session_path() {
                        let items = hits.into_iter().map(|(offset, kind)| super::session::Item {
                            offset, kind, size: 0, integrity: "found".into()
                        }).collect();
                        let sess = super::session::Session::new("source", "scan-resilient", "deep-scan", items);
                        super::session::save(&path, &sess)?;
                    }
                    Ok(())
                } else {
                    super::media::image(file, image_size, sector, out)
                };
                super::finish_progress();
                result
            } else {
                Err(io::Error::new(io::ErrorKind::Unsupported, "resilient scan uses the whole image"))
            }
        }
        Action::FatChain(entry,drive)=>{
            let mut vol = window(&file, origin, volume_len)?;
            let (kind,map)=super::fat_index::chain(&mut vol, volume_len, entry)?;
            let map = shift_map(&map, origin)?;
            let chain = super::fragments::Chain::from_fat(file.try_clone()?, image_size, &map)?;
            check_or_export_parts(file, chain, kind, &map, drive, out)
        }
        Action::SmartCarve(cluster) => {
            super::maybe_progress("smart-carve", volume_len);
            let result = smart_carve(file, image_size, origin, volume_len, cluster, out);
            super::finish_progress();
            result
        }
        Action::Reassemble(kind, offset, drive) => {
            reassemble_one(file, image_size, origin, kind, offset, drive, out)
        }
        Action::Fragments(kind,map,drive)=>{
            let chain = super::fragments::Chain::new(file.try_clone()?, image_size, map)?;
            check_or_export_parts(file, chain, kind, map, drive, out)
        }
        Action::Batch(drive) => super::batch::run(file,image_size,drive,out),
        Action::Volume(ext) => {
            super::maybe_progress("ntfs-exfat", volume_len);
            let mut vol = window(&file, origin, volume_len)?;
            let result = super::volume_index::list(&mut vol, volume_len, ext, out);
            super::progress::set_bytes(volume_len);
            super::finish_progress();
            result
        }
        Action::Geometry => {
            let mut vol = window(&file, origin, volume_len)?;
            let mut head = vec![0; volume_len.min(2048) as usize];
            vol.read_exact(&mut head)?;
            writeln!(out, "FAT32 {:?}", fat32::parse(&head, volume_len))?;
            writeln!(out, "exFAT {:?}", exfat::parse(&head, volume_len))?;
            writeln!(out, "NTFS {:?}", super::fs_recover::ntfs_geometry(&mut vol, &head, volume_len))?;
            writeln!(out, "ext4 {:?}", ext4::parse(head.get(1024..).unwrap_or_default(), volume_len))
        }
        Action::Deleted(ext) => {
            super::maybe_progress("fat32", volume_len);
            let mut vol = window(&file, origin, volume_len)?;
            let result = super::fat_index::list(&mut vol, volume_len, ext, out);
            super::progress::set_bytes(volume_len);
            super::finish_progress();
            result
        }
        Action::NtfsRecover(record, drive) => {
            recover_file(super::fs_recover::ntfs(file.try_clone()?, origin, volume_len, record)?, file, drive, out)
        }
        Action::ExfatRecover(record, drive) => {
            recover_file(super::fs_recover::exfat(file.try_clone()?, origin, volume_len, record)?, file, drive, out)
        }
        Action::Ext4Deleted(ext) => {
            super::maybe_progress("ext4", volume_len);
            let mut vol = window(&file, origin, volume_len)?;
            let result = super::ext4_index::list(&mut vol, volume_len, ext, out);
            super::progress::set_bytes(volume_len);
            super::finish_progress();
            result
        }
        Action::Ext4Recover(inode, drive) => {
            recover_file(super::fs_recover::ext4(file.try_clone()?, origin, volume_len, inode)?, file, drive, out)
        }
        Action::NtfsJournal => {
            super::ntfs_journal::list(file, origin, volume_len, out)
        }
        Action::Export(kind, offset, drive) => {
            let offset = offset.checked_add(origin).ok_or_else(usage)?;
            super::export::run(file, kind, offset, drive, out)
        }
        Action::Verify(kind, offset) => {
            verify(file, image_size, origin, kind, offset, out)
        }
    }
}

fn recover_file(mut recovered: super::fs_recover::Recovered<BlockSource>, file: BlockSource, drive: &str, out: &mut impl Write) -> io::Result<()> {
            if drive == "CHECK" { return super::fs_recover::check(recovered, out); }
            if drive == "PREVIEW" {
                if !recovered.complete || matches!(recovered.integrity, "allocated" | "partial") {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "content incomplete or reallocated"));
                }
                return writeln!(out, "{}", rainy_recover::preview::json_preview(
                    &mut recovered.payload, recovered.size, 0, recovered.size)?);
            }
            #[cfg(all(windows,target_pointer_width="64"))]
            return super::export::recovered(file, recovered, drive, out);
            #[cfg(not(all(windows,target_pointer_width="64")))]
            {
                let _ = (file, recovered, drive);
                Err(io::ErrorKind::Unsupported.into())
            }
}

fn check_or_export_parts(
    file: BlockSource,
    mut chain: super::fragments::Chain<BlockSource>,
    kind: &str,
    map: &str,
    drive: &str,
    out: &mut impl Write,
) -> io::Result<()> {
    let n = super::export::candidate(&mut chain, kind, 0)?;
    if n != chain.len {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "fragment length mismatch"));
    }
    if drive == "PREVIEW" {
        return writeln!(out, "{}", rainy_recover::preview::json_preview(&mut chain, n, 0, n)?);
    }
    if drive == "CHECK" {
        return writeln!(out, "assembled\t{kind}\t{n}");
    }
    #[cfg(all(windows, target_pointer_width = "64"))]
    return super::export::assembled(file, chain, kind, map, drive, out);
    #[cfg(not(all(windows, target_pointer_width = "64")))]
    {
        let _ = (file, map);
        Err(io::ErrorKind::Unsupported.into())
    }
}

fn smart_carve(mut file: BlockSource, image_size: u64, origin: u64, volume_len: u64, cluster: u64, out: &mut impl Write) -> io::Result<()> {
    let mut hits = Vec::new();
    let collected = super::collect_hits(&file, origin, volume_len)?;
    for (offset, kind) in collected {
        if matches!(rainy_recover::carve::canonical(&kind), "PNG"|"JPEG"|"ZIP"|"DOCX"|"XLSX"|"PPTX"|"PDF"|"MP4"|"MOV") {
            hits.push((offset, kind));
        }
    }
    hits.sort();
    hits.dedup();
    for (rel, kind) in hits {
        let start = origin + rel;
        match rainy_recover::reassemble::reassemble(&mut file, image_size, &kind, start, cluster) {
            Ok(found) => {
                writeln!(out, "reassembled\t{start}\t{}\t{}\t{}\t{}\t{}", found.kind, found.confidence, found.length, found.integrity, found.map)?;
            }
            Err(_) => {
                writeln!(out, "unresolved\t{start}\t{kind}")?;
            }
        }
    }
    writeln!(out, "complete")?;
    Ok(())
}

fn reassemble_one(mut file: BlockSource, image_size: u64, origin: u64, kind: &str, offset: u64, drive: &str, out: &mut impl Write) -> io::Result<()> {
    let start = offset.checked_add(origin).ok_or_else(usage)?;
    let found = rainy_recover::reassemble::reassemble(&mut file, image_size, kind, start, 512)
        .or_else(|_| rainy_recover::reassemble::reassemble(&mut file, image_size, kind, start, 4096))?;
    writeln!(out, "reassembled\t{start}\t{}\t{}\t{}\t{}\t{}", found.kind, found.confidence, found.length, found.integrity, found.map)?;
    if drive == "CHECK" {
        return Ok(());
    }
    if found.fragments.len() == 1 {
        return super::export::run(file, kind, start, drive, out);
    }
    let map = found.map.clone();
    let mut chain = super::fragments::Chain::new(file.try_clone()?, image_size, &map)?;
    let n = super::export::candidate(&mut chain, kind, 0)?;
    if n != chain.len && n != found.length {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "fragment length mismatch"));
    }
    #[cfg(all(windows, target_pointer_width = "64"))]
    return super::export::assembled(file, chain, kind, &map, drive, out);
    #[cfg(not(all(windows, target_pointer_width = "64")))]
    {
        let _ = (chain, drive);
        Err(io::ErrorKind::Unsupported.into())
    }
}

fn verify(mut file: BlockSource, image_size: u64, origin: u64, kind: &str, offset: u64, out: &mut impl Write) -> io::Result<()> {
            let offset = offset.checked_add(origin).ok_or_else(usage)?;
            let length = super::export::candidate(&mut file, kind, offset)?;
            let invalid = |e: catalog::Error| io::Error::new(io::ErrorKind::InvalidData, format!("{e:?}"));
            let mut list = catalog::Catalog::new(image_size, 1);
            list.found(offset, kind).map_err(invalid)?;
            list.checked(offset, kind, Some(length)).map_err(invalid)?;
            list.finish().map_err(invalid)?;
            list.select(offset, kind, true).map_err(invalid)?;
            for (start, name, len) in list.selected().map_err(invalid)? {
                let n = recovery::copy_extent(&mut file, &mut io::sink(), image_size, start, len)?;
                writeln!(out, "readable\t{start}\t{name}\t{n}")?;
            }
            Ok(())
}
