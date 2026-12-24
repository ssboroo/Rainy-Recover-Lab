#[cfg(test)]
mod ext4;

#[cfg(test)]
mod ntfs;

#[cfg(test)]
mod exfat;

#[cfg(test)]
mod fat32;

#[cfg(test)]
mod sqlite_repair;

#[cfg(test)]
mod pdf_repair;

#[cfg(test)]
mod video_repair;

#[cfg(test)]
mod office_repair;

#[cfg(test)]
mod zip_repair;

#[cfg(test)]
mod png_repair;

#[cfg(test)]
mod recovery;

#[cfg(test)]
mod catalog;

#[cfg(test)]
mod preview;

mod zip_carve;

mod jpeg_carve;

mod png_carve;

mod validate;

use std::{env, fs::File, io::{self, Read, Write, Seek, SeekFrom, BufReader}, path::Path};

const SIGS: &[(&str, &[u8])] = &[
    ("JPEG", b"\xff\xd8\xff"),
    ("PNG", b"\x89PNG\r\n\x1a\n"),
    ("PDF", b"%PDF-"),
    ("ZIP", b"PK\x03\x04"),
    ("GIF87a", b"GIF87a"),
    ("GIF89a", b"GIF89a"),
    ("TIFF-LE", b"II\x2a\x00"),
    ("TIFF-BE", b"MM\x00\x2a"),
    ("7Z", b"7z\xbc\xaf\x27\x1c"),
    ("RAR4", b"Rar!\x1a\x07\x00"),
    ("RAR5", b"Rar!\x1a\x07\x01\x00"),
    ("FLAC", b"fLaC"),
    ("OGG", b"OggS"),
    ("GZIP", b"\x1f\x8b\x08"),
    ("ELF", b"\x7fELF"),
    ("SQLITE", b"SQLite format 3\x00"),
    ("OLE", b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"),
    ("PSD", b"8BPS"),
    ("EXR", b"\x76\x2f\x31\x01"),
    ("DJVU", b"AT&TFORM"),
    ("XZ", b"\xfd7zXZ\x00"),
    ("ZSTD", b"\x28\xb5\x2f\xfd"),
    ("BZIP2", b"BZh"),
    ("EBML", b"\x1a\x45\xdf\xa3"),
    ("FLV", b"FLV\x01"),
    ("MIDI", b"MThd"),
    ("PCAP-LE", b"\xd4\xc3\xb2\xa1"),
    ("PCAP-BE", b"\xa1\xb2\xc3\xd4"),
    ("PCAPNG", b"\x0a\x0d\x0d\x0a"),
    ("WASM", b"\x00asm"),
    ("DEX", b"dex\n"),
    ("CLASS", b"\xca\xfe\xba\xbe"),
    ("RTF", b"{\\rtf"),
    ("CHM", b"ITSF"),
];
const CHUNK: usize = 1024 * 1024;
const OVERLAP: usize = 15;

fn scan<R: Read>(mut reader: R, mut emit: impl FnMut(u64, &str) -> io::Result<()>) -> io::Result<()> {
    let mut buf = vec![0u8; CHUNK + OVERLAP];
    let mut buckets: [Vec<(&str, &[u8])>; 256] = std::array::from_fn(|_| Vec::new());
    for &(name, sig) in SIGS { buckets[sig[0] as usize].push((name, sig)); }
    let mut carry = 0;
    let mut base = 0u64;
    loop {
        let n = match reader.read(&mut buf[carry..carry + CHUNK]) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            other => other?,
        };
        if n == 0 { break; }
        let end = carry + n;
        for i in 0..end {
            for &(name, sig) in &buckets[buf[i] as usize] {
                if i + sig.len() > carry && buf[i..end].starts_with(sig) {
                    let offset = base.checked_add(i as u64).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "offset overflow"))?;
                    emit(offset, name)?;
                }
            }
        }
        let keep = end.min(OVERLAP);
        buf.copy_within(end - keep..end, 0);
        base = base.checked_add((end - keep) as u64).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "offset overflow"))?;
        carry = keep;
    }
    Ok(())
}

// Bound per-candidate work; larger candidates remain unverified.
const VERIFY_LIMIT: u64 = 16 * 1024 * 1024;
fn inspect_candidate(r: &mut (impl Read + Seek), size: u64, offset: u64, kind: &str) -> io::Result<(&'static str, u64)> {
    let remaining = size.checked_sub(offset).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput,"offset outside image"))?;
    r.seek(SeekFrom::Start(offset))?;
    let header = validate::inspect(&mut *r, kind)?;
    if matches!(header, validate::Evidence::Invalid | validate::Evidence::Truncated) { return Ok((header.label(),0)); }
    let limit = remaining.min(VERIFY_LIMIT);
    r.seek(SeekFrom::Start(offset))?;
    let result = match kind {
        "PNG" => png_carve::extent(&mut *r,limit),
        "JPEG" => jpeg_carve::extent(&mut *r,limit),
        "ZIP" => zip_carve::extent(r,offset,limit),
        _ => return Ok((header.label(),0)),
    };
    match result {
        Ok(n) => Ok(("extent-checked",n)),
        Err(e) if matches!(e.kind(),io::ErrorKind::InvalidData|io::ErrorKind::UnexpectedEof) => Ok(("extent-unverified",0)),
        Err(e) => Err(e),
    }
}

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let path = args.next().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "usage: rainy-recover IMAGE"))?;
    if args.next().is_some() { return Err(io::Error::new(io::ErrorKind::InvalidInput, "expected one image path")); }
    let p = Path::new(&path);
    if !p.is_file() { return Err(io::Error::new(io::ErrorKind::InvalidInput, "regular image file required")); }
    let f = File::open(p)?;
    if !f.metadata()?.is_file() { return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file")); }
    let size = f.metadata()?.len();
    let mut verifier = BufReader::new(File::open(p)?);
    eprintln!("Live candidates; extent checks do not establish decodability.");
    let output = std::sync::Mutex::new(io::BufWriter::new(io::stdout()));
    std::thread::scope(|scope| -> io::Result<()> {
        let (tx, rx) = std::sync::mpsc::sync_channel::<(u64, String)>(256);
        let worker_output = &output;
        let worker = scope.spawn(move || -> io::Result<()> {
            while let Ok((offset, kind)) = rx.recv() {
                let (status, length) = inspect_candidate(&mut verifier, size, offset, &kind)?;
                let mut out = worker_output.lock().map_err(|_| io::Error::other("output lock poisoned"))?;
                writeln!(out, "checked\t{offset}\t{kind}\t{status}\t{length}")?;
                out.flush()?;
            }
            Ok(())
        });
        let scanned = scan(f, |offset, kind| {
            {
                let mut out = output.lock().map_err(|_| io::Error::other("output lock poisoned"))?;
                writeln!(out, "found\t{offset}\t{kind}")?;
                out.flush()?;
            }
            tx.send((offset, kind.to_owned())).map_err(|_| io::Error::other("validation worker stopped"))
        });
        drop(tx);
        let checked = worker.join().map_err(|_| io::Error::other("validation worker panicked"))?;
        checked?;
        scanned?;
        let mut out = output.lock().map_err(|_| io::Error::other("output lock poisoned"))?;
        writeln!(out, "complete")?;
        out.flush()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hits(data: impl Read) -> Vec<(u64, String)> {
        let mut result = vec![];
        scan(data, |o,k| { result.push((o,k.to_owned())); Ok(()) }).unwrap();
        result.sort();
        result
    }
    #[test] fn signatures() { assert_eq!(hits(&b"abc%PDF-123PK\x03\x04"[..]), vec![(3,"PDF".into()),(11,"ZIP".into())]); }
    #[test] fn all_signatures_match_scalar_reference() {
        let mut data = vec![0u8; 8192];
        let mut seed = 42u32;
        for byte in &mut data { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); *byte = (seed >> 24) as u8; }
        for (i, &(_, sig)) in SIGS.iter().enumerate() { let p = i * 31; data[p..p+sig.len()].copy_from_slice(sig); }
        let mut expected = vec![];
        for i in 0..data.len() { for &(name, sig) in SIGS { if data[i..].starts_with(sig) { expected.push((i as u64,name.to_owned())); } } }
        expected.sort();
        assert_eq!(hits(&data[..]), expected);
        assert_eq!(hits(OneByte(&data)), expected);
    }
    #[test] fn candidate_header_status() {
        let mut r=io::Cursor::new(b"abc%PDF-1.7");
        assert_eq!(inspect_candidate(&mut r,11,3,"PDF").unwrap(),("plausible-header",0));
        assert!(inspect_candidate(&mut r,11,12,"PDF").is_err());
    }
    #[test] fn candidate_false_jpeg() {
        let mut r=io::Cursor::new([255,216,255,217]);
        assert_eq!(inspect_candidate(&mut r,4,0,"JPEG").unwrap(),("extent-unverified",0));
    }
    #[test] fn longest_signature_boundary() {
        let sig=b"SQLite format 3\x00";
        for split in 1..sig.len() {
            let mut data=vec![0;CHUNK-split];data.extend_from_slice(sig);
            assert!(hits(&data[..]).contains(&((CHUNK-split) as u64,"SQLITE".into())));
        }
    }
    #[test] fn empty() { assert!(hits(&b""[..]).is_empty()); }
    #[test] fn truncated() { assert!(hits(&b"%PDF"[..]).is_empty()); }
    #[test] fn stale_buffer_not_scanned() {
        let mut data = vec![0; CHUNK]; data[10..15].copy_from_slice(b"%PDF-"); data.extend_from_slice(b"%PDF");
        assert_eq!(hits(&data[..]), vec![(10,"PDF".into())]);
    }
    #[test] fn boundary() {
        for split in 1..8 {
            let mut data=vec![0; CHUNK-split]; data.extend_from_slice(b"\x89PNG\r\n\x1a\n");
            assert_eq!(hits(&data[..]),vec![((CHUNK-split) as u64,"PNG".into())]);
        }
    }
    struct OneByte<'a>(&'a [u8]);
    impl Read for OneByte<'_> {
        fn read(&mut self,b:&mut [u8])->io::Result<usize> {
            if self.0.is_empty() || b.is_empty() {return Ok(0);}
            b[0]=self.0[0]; self.0=&self.0[1..]; Ok(1)
        }
    }
    #[test] fn short_reads_no_duplicates() { assert_eq!(hits(OneByte(b"%PDF-abcPK\x03\x04")),vec![(0,"PDF".into()),(8,"ZIP".into())]); }
    #[test] fn output_error_propagates() { assert!(scan(&b"%PDF-"[..], |_,_| Err(io::Error::new(io::ErrorKind::BrokenPipe,"closed"))).is_err()); }
}
