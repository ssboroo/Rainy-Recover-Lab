mod commands;
fn exportable(kind:&str)->bool {
    rainy_recover::carve::exportable(kind)
}
mod media;
mod fragments;
mod batch;
mod large_scan;
mod export;
mod fat_index;
mod volume_index;
mod payload;
mod fs_recover;
mod source;
mod disks;
mod imaging;
mod ext4_index;
mod ntfs_journal;
mod progress;
mod scan_mt;
mod session;
mod disk_health;
use rainy_recover::{jpeg_carve, pdf_repair, png_carve, png_repair, preview, riff, sqlite_repair, video_repair, zip_carve};

mod validate;

use source::BlockSource;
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
    ("RAF", b"FUJIFILMCCD-RAW"),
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
    ("ICO", b"\x00\x00\x01\x00"),
    ("CUR", b"\x00\x00\x02\x00"),
    ("BMP", b"BM"),
    ("MP3", b"ID3"),
    ("JPEG2000", b"\x00\x00\x00\x0c\x6a\x50\x20\x20\x0d\x0a\x87\x0a"),
    ("J2K", b"\xff\x4f\xff\x51"),
    ("QOI", b"\x71\x6f\x69\x66"),
    ("DDS", b"\x44\x44\x53\x20"),
    ("KTX1", b"\xab\x4b\x54\x58\x20\x31\x31\xbb\x0d\x0a\x1a\x0a"),
    ("KTX2", b"\xab\x4b\x54\x58\x20\x32\x30\xbb\x0d\x0a\x1a\x0a"),
    ("BLENDER", b"\x42\x4c\x45\x4e\x44\x45\x52"),
    ("GLB", b"\x67\x6c\x54\x46"),
    ("FBX", b"\x4b\x61\x79\x64\x61\x72\x61\x20\x46\x42\x58\x20\x42\x69\x6e"),
    ("AU", b"\x2e\x73\x6e\x64"),
    ("AMR", b"\x23\x21\x41\x4d\x52\x0a"),
    ("AMR-WB", b"\x23\x21\x41\x4d\x52\x2d\x57\x42\x0a"),
    ("WAVPACK", b"\x77\x76\x70\x6b"),
    ("APE", b"\x4d\x41\x43\x20"),
    ("MUSEPACK", b"\x4d\x50\x43\x4b"),
    ("VOC", b"\x43\x72\x65\x61\x74\x69\x76\x65\x20\x56\x6f\x69\x63\x65"),
    ("XM", b"\x45\x78\x74\x65\x6e\x64\x65\x64\x20\x4d\x6f\x64\x75\x6c\x65"),
    ("IT", b"\x49\x4d\x50\x4d"),
    ("CAB", b"\x4d\x53\x43\x46"),
    ("AR", b"\x21\x3c\x61\x72\x63\x68\x3e\x0a"),
    ("CPIO-NEWC", b"\x30\x37\x30\x37\x30\x31"),
    ("CPIO-CRC", b"\x30\x37\x30\x37\x30\x32"),
    ("LZIP", b"\x4c\x5a\x49\x50"),
    ("LZ4", b"\x04\x22\x4d\x18"),
    ("SNAPPY", b"\xff\x06\x00\x00\x73\x4e\x61\x50\x70\x59"),
    ("RPM", b"\xed\xab\xee\xdb"),
    ("XAR", b"\x78\x61\x72\x21"),
    ("PST", b"\x21\x42\x44\x4e"),
    ("REGF", b"\x72\x65\x67\x66"),
    ("EVTX", b"\x45\x6c\x66\x46\x69\x6c\x65\x00"),
    ("VHDX", b"\x76\x68\x64\x78\x66\x69\x6c\x65"),
    ("VMDK", b"\x4b\x44\x4d\x56"),
    ("QCOW", b"\x51\x46\x49\xfb"),
    ("ANDROID-BOOT", b"\x41\x4e\x44\x52\x4f\x49\x44\x21"),
    ("ANDROID-SPARSE", b"\x3a\xff\x26\xed"),
    ("DTB", b"\xd0\x0d\xfe\xed"),
    ("MACHO32-LE", b"\xce\xfa\xed\xfe"),
    ("MACHO64-LE", b"\xcf\xfa\xed\xfe"),
    ("MACHO32-BE", b"\xfe\xed\xfa\xce"),
    ("MACHO64-BE", b"\xfe\xed\xfa\xcf"),
    ("LLVM-BITCODE", b"\x42\x43\xc0\xde"),
    ("JAVA-SERIAL", b"\xac\xed\x00\x05"),
    ("PARQUET", b"\x50\x41\x52\x31"),
    ("AVRO", b"\x4f\x62\x6a\x01"),
    ("ARROW", b"\x41\x52\x52\x4f\x57\x31"),
    ("HDF5", b"\x89\x48\x44\x46\x0d\x0a\x1a\x0a"),
    ("NETCDF-CLASSIC", b"\x43\x44\x46\x01"),
    ("NETCDF-64", b"\x43\x44\x46\x02"),
    ("FITS", b"\x53\x49\x4d\x50\x4c\x45\x20\x20\x3d"),
    ("MAT5", b"\x4d\x41\x54\x4c\x41\x42\x20\x35\x2e\x30\x20\x4d\x41\x54"),
    ("WOFF", b"\x77\x4f\x46\x46"),
    ("WOFF2", b"\x77\x4f\x46\x32"),
    ("OTF", b"\x4f\x54\x54\x4f"),
    ("TTC", b"\x74\x74\x63\x66"),
    ("LIT", b"\x49\x54\x4f\x4c\x49\x54\x4c\x53"),
    ("ONE-NOTE", b"\xe4\x52\x5c\x7b\x8c\xd8\xa7\x4d\xae\xb1\x53\x78\xd0\x29"),
    ("DWG-2000", b"\x41\x43\x31\x30\x31\x35"),
    ("DWG-2004", b"\x41\x43\x31\x30\x31\x38"),
    ("DWG-2007", b"\x41\x43\x31\x30\x32\x31"),
    ("DWG-2010", b"\x41\x43\x31\x30\x32\x34"),
    ("DWG-2013", b"\x41\x43\x31\x30\x32\x37"),
    ("DWG-2018", b"\x41\x43\x31\x30\x33\x32"),
    ("DWG-R14", b"\x41\x43\x31\x30\x31\x34"),
    ("DWG-R13", b"\x41\x43\x31\x30\x31\x32"),
    ("STEP", b"\x49\x53\x4f\x2d\x31\x30\x33\x30\x33\x2d\x32\x31\x3b"),
    ("DXF-BINARY", b"\x41\x75\x74\x6f\x43\x41\x44\x20\x42\x69\x6e\x61\x72\x79"),
    ("PLY", b"\x70\x6c\x79\x0a\x66\x6f\x72\x6d\x61\x74\x20"),
    ("PCD", b"\x23\x20\x2e\x50\x43\x44\x20\x76"),
    ("LAS", b"\x4c\x41\x53\x46"),
    ("E57", b"\x41\x53\x54\x4d\x2d\x45\x35\x37"),
    ("GRIB", b"\x47\x52\x49\x42"),
    ("BUFR", b"\x42\x55\x46\x52"),
    ("SPSS-SAV", b"\x24\x46\x4c\x32"),
    ("SPSS-ZSAV", b"\x24\x46\x4c\x33"),
    ("STATA-XML", b"\x3c\x73\x74\x61\x74\x61\x5f\x64\x74\x61\x3e"),
    ("SAS-XPORT", b"\x48\x45\x41\x44\x45\x52\x20\x52\x45\x43\x4f\x52\x44\x2a\x2a\x2a"),
    ("FCS", b"\x46\x43\x53\x33\x2e\x30"),
    ("FCS31", b"\x46\x43\x53\x33\x2e\x31"),
    ("FCS20", b"\x46\x43\x53\x32\x2e\x30"),
    ("NRRD", b"\x4e\x52\x52\x44\x30\x30\x30"),
    ("VRT", b"\x3c\x56\x52\x54\x44\x61\x74\x61\x73\x65\x74"),
    ("GIMP-XCF", b"\x67\x69\x6d\x70\x20\x78\x63\x66\x20"),
    ("RADIANCE", b"\x23\x3f\x52\x41\x44\x49\x41\x4e\x43\x45"),
    ("RGBE", b"\x23\x3f\x52\x47\x42\x45"),
    ("XPM", b"\x2f\x2a\x20\x58\x50\x4d\x20\x2a\x2f"),
    ("UNITYFS", b"\x55\x6e\x69\x74\x79\x46\x53\x00"),
    ("UNITYRAW", b"\x55\x6e\x69\x74\x79\x52\x61\x77\x00"),
    ("UNITYWEB", b"\x55\x6e\x69\x74\x79\x57\x65\x62\x00"),
    ("GODOT-PCK", b"\x47\x44\x50\x43"),
    ("QUAKE-PAK", b"\x50\x41\x43\x4b"),
    ("DOOM-IWAD", b"\x49\x57\x41\x44"),
    ("DOOM-PWAD", b"\x50\x57\x41\x44"),
    ("VALVE-VTF", b"\x56\x54\x46\x00"),
    ("SMACKER2", b"\x53\x4d\x4b\x32"),
    ("SMACKER4", b"\x53\x4d\x4b\x34"),
    ("FL-STUDIO", b"\x46\x4c\x68\x64"),
    ("REAPER", b"\x3c\x52\x45\x41\x50\x45\x52\x5f\x50\x52\x4f\x4a\x45\x43\x54"),
    ("QEMU-QED", b"\x51\x45\x44\x00"),
    ("VBOX-SAV", b"\x7f\x56\x69\x72\x74\x75\x61\x6c\x42\x6f\x78"),
    ("AFF", b"\x41\x46\x46\x31\x30\x0d\x0a"),
    ("WIM", b"\x4d\x53\x57\x49\x4d\x00\x00\x00"),
    ("ANDROID-BACKUP", b"\x41\x4e\x44\x52\x4f\x49\x44\x20\x42\x41\x43\x4b\x55\x50\x0a"),
    ("APPLE-BPLIST", b"\x62\x70\x6c\x69\x73\x74\x30\x30"),
    ("APPLE-KEYCHAIN", b"\x6b\x79\x63\x68"),
    ("POSTSCRIPT", b"\x25\x21\x50\x53\x2d\x41\x64\x6f\x62\x65\x2d"),
    ("GIT-BUNDLE", b"\x23\x20\x76\x32\x20\x67\x69\x74\x20\x62\x75\x6e\x64\x6c\x65"),
    ("GIT-BUNDLE3", b"\x23\x20\x76\x33\x20\x67\x69\x74\x20\x62\x75\x6e\x64\x6c\x65"),
    ("ZOO", b"\x5a\x4f\x4f\x20"),
    ("RDATA", b"\x52\x44\x58\x33\x0a"),
    ("RDATA2", b"\x52\x44\x58\x32\x0a"),
    ("RDATA-ASCII", b"\x52\x44\x41\x33\x0a"),
    ("RDATA-BINARY", b"\x52\x44\x42\x33\x0a"),
    ("BDF-FONT", b"\x53\x54\x41\x52\x54\x46\x4f\x4e\x54\x20"),
    ("PDB-MSF", b"\x4d\x69\x63\x72\x6f\x73\x6f\x66\x74\x20\x43\x2f\x43\x2b\x2b"),
    ("DEX-ODEX", b"\x64\x65\x79\x0a"),
    ("OAT", b"\x6f\x61\x74\x0a"),
    ("DEX-VDEX", b"\x76\x64\x65\x78"),
    ("JXL-CONTAINER", b"\x00\x00\x00\x0c\x4a\x58\x4c\x20\x0d\x0a\x87\x0a"),
    ("BPG", b"\x42\x50\x47\xfb"),
    ("NUMPY", b"\x93\x4e\x55\x4d\x50\x59"),
    ("EWF-E01", b"\x45\x56\x46\x09\x0d\x0a\xff\x00"),
    ("EWF-EX01", b"\x45\x56\x46\x32\x0d\x0a\x81\x00"),
    ("LZOP", b"\x89\x4c\x5a\x4f\x00\x0d\x0a\x1a\x0a"),
    ("PCF-FONT", b"\x01\x66\x63\x70"),
    ("PSF2", b"\x72\xb5\x4a\x86"),
    ("GIT-IDX", b"\xff\x74\x4f\x63"),
    ("MACHO-FAT64", b"\xca\xfe\xba\xbf"),
    ("LLVM-WRAPPER", b"\xde\xc0\x17\x0b"),
    ("JPEG-XR-LE", b"\x49\x49\xbc\x01"),
    ("JPEG-XR-BE", b"\x4d\x4d\x01\xbc"),
];

const OFFSET_RULES: &[(&str, usize, &[u8], usize, &[u8])] = &[
 ("WAV",0,b"RIFF",8,b"WAVE"),("AVI",0,b"RIFF",8,b"AVI "),
 ("WEBP",0,b"RIFF",8,b"WEBP"),("ANI",0,b"RIFF",8,b"ACON"),
 ("AIFF",0,b"FORM",8,b"AIFF"),("AIFC",0,b"FORM",8,b"AIFC"),
 ("IFF-ILBM",0,b"FORM",8,b"ILBM"),("IFF-8SVX",0,b"FORM",8,b"8SVX"),
 ("RF64-WAV",0,b"RF64",8,b"WAVE"),
 ("MP4-ISOM",4,b"ftyp",8,b"isom"),("MP4-MP42",4,b"ftyp",8,b"mp42"),
 ("MP4-MP41",4,b"ftyp",8,b"mp41"),("MOV",4,b"ftyp",8,b"qt  "),
 ("M4A",4,b"ftyp",8,b"M4A "),("M4V",4,b"ftyp",8,b"M4V "),
 ("HEIC",4,b"ftyp",8,b"heic"),("HEIX",4,b"ftyp",8,b"heix"),
 ("AVIF",4,b"ftyp",8,b"avif"),("AVIF-SEQUENCE",4,b"ftyp",8,b"avis"),
 ("3GP",4,b"ftyp",8,b"3gp4"),("3G2",4,b"ftyp",8,b"3g2a"),
 ("CR3",4,b"ftyp",8,b"crx "),("JP2-BRAND",4,b"ftyp",8,b"jp2 "),
 ("CR2",0,b"II\x2a\x00",8,b"CR\x02\x00"),
];
fn offset_matches(b:&[u8])->impl Iterator<Item=&'static str>+'_ {
 OFFSET_RULES.iter().filter_map(move |&(name,a,x,c,y)|{
 if b.get(a..a+x.len())==Some(x)&&b.get(c..c+y.len())==Some(y){Some(name)}else{None}
 })
}
#[cfg(test)]mod offset_tests{
 use super::*;
 #[test]fn riff(){assert_eq!(offset_matches(b"RIFF1234WEBP").collect::<Vec<_>>(),vec!["WEBP"]);}
 #[test]fn brand(){assert_eq!(offset_matches(b"1234ftypavif").collect::<Vec<_>>(),vec!["AVIF"]);}
 #[test]fn truncated(){assert_eq!(offset_matches(b"RIFF1234").count(),0);}
 #[test]fn wrong_container(){assert_eq!(offset_matches(b"XXXX1234WAVE").count(),0);}
}

const CHUNK: usize = 1024 * 1024;
const OVERLAP: usize = 31;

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
        // Include carry in the test: a nonzero prefix may end in this chunk.
        // No registered signature or offset rule consists entirely of zeroes.
        if buf[..end].chunks_exact(8).all(|v| v == [0; 8])
            && buf[end - end % 8..end].iter().all(|&b| b == 0) {
            carry = end.min(OVERLAP);
            base = base.checked_add((end-carry) as u64)
                .ok_or_else(|| io::Error::other("offset overflow"))?;
            continue;
        }
        for i in 0..end {
            for &(name, sig) in &buckets[buf[i] as usize] {
                if i + sig.len() > carry && buf[i..end].starts_with(sig) {
                    let offset = base.checked_add(i as u64).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "offset overflow"))?;
                    emit(offset, name)?;
                }
            }
        }
        for i in 0..end {
            if i+12>carry && i+12<=end && (matches!(buf[i], b'R'|b'F') || &buf[i+4..i+8]==b"ftyp") {
                for name in offset_matches(&buf[i..i+12]) {
                    emit(base.checked_add(i as u64).ok_or_else(||io::Error::new(io::ErrorKind::InvalidData,"offset overflow"))?,name)?;
                }
            }
            if i+4>carry && i+4<=end && buf[i]==0xff && buf[i+1]&0xe0==0xe0
                && rainy_recover::audio_carve::mp3_header_plausible(&buf[i..i+4]) {
                emit(base.checked_add(i as u64).ok_or_else(||io::Error::new(io::ErrorKind::InvalidData,"offset overflow"))?,"MP3")?;
            }
        }
        let keep = end.min(OVERLAP);
        buf.copy_within(end - keep..end, 0);
        base = base.checked_add((end - keep) as u64).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "offset overflow"))?;
        carry = keep;
    }
    Ok(())
}

static THREADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static PROGRESS_JSONL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SAVE_SESSION: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

fn runtime_threads() -> usize {
    let n = THREADS.load(std::sync::atomic::Ordering::SeqCst);
    scan_mt::resolve_threads(if n == 0 { None } else { Some(n) })
}

fn take_global_flags(args: &mut Vec<std::ffi::OsString>) -> io::Result<()> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--progress-jsonl" {
            PROGRESS_JSONL.store(true, std::sync::atomic::Ordering::SeqCst);
            args.remove(i);
            continue;
        }
        if args[i] == "--threads" {
            let n = args.get(i + 1).and_then(|s| s.to_str()).and_then(|s| s.parse::<usize>().ok()).ok_or_else(commands::usage)?;
            if n == 0 || n > 64 {
                return Err(commands::usage());
            }
            THREADS.store(n, std::sync::atomic::Ordering::SeqCst);
            args.drain(i..=i + 1);
            continue;
        }
        if args[i] == "--save-session" {
            let path = args.get(i + 1).ok_or_else(commands::usage)?;
            *SAVE_SESSION.lock().map_err(|_| io::Error::other("session lock"))? = Some(path.into());
            args.drain(i..=i + 1);
            continue;
        }
        i += 1;
    }
    Ok(())
}

fn maybe_progress(phase: &str, total: u64) {
    if PROGRESS_JSONL.load(std::sync::atomic::Ordering::SeqCst) {
        progress::request();
        progress::enable(phase, total);
    }
}

fn finish_progress() {
    progress::finish();
}

fn save_session_path() -> Option<std::path::PathBuf> {
    SAVE_SESSION.lock().ok().and_then(|g| g.clone())
}

fn collect_hits(file: &BlockSource, origin: u64, volume_len: u64) -> io::Result<Vec<(u64, String)>> {
    scan_mt::collect_with(file, origin, volume_len, runtime_threads(), OVERLAP, |reader| {
        let mut hits = Vec::new();
        scan(reader, |off, kind| {
            hits.push((off, kind.to_owned()));
            Ok(())
        })?;
        Ok(hits)
    })
}

fn preview_json_cmd(args: &[std::ffi::OsString]) -> io::Result<()> {
    let bad = || io::Error::new(io::ErrorKind::InvalidInput, "usage: rainy-recover --preview SOURCE --offset BYTES --length BYTES --json");
    let mut source = None;
    let mut offset = None;
    let mut length = None;
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--offset" {
            offset = args.get(i + 1).and_then(|s| s.to_str()?.parse().ok());
            i += 2;
            continue;
        }
        if args[i] == "--length" {
            length = args.get(i + 1).and_then(|s| s.to_str()?.parse().ok());
            i += 2;
            continue;
        }
        if args[i] == "--json" {
            json = true;
            i += 1;
            continue;
        }
        if source.is_none() {
            source = Some(args[i].clone());
            i += 1;
            continue;
        }
        return Err(bad());
    }
    if !json {
        return Err(bad());
    }
    let path = source.ok_or_else(bad)?;
    let offset = offset.ok_or_else(bad)?;
    let length = length.ok_or_else(bad)?;
    let class = source::classify_path(&path.to_string_lossy());
    let mut file = BlockSource::open_classified(Path::new(&path).to_path_buf(), class, false)?;
    let size = file.len();
    let body = preview::json_preview(&mut file, size, offset, length)?;
    println!("{body}");
    Ok(())
}

// Bound per-candidate work; larger candidates remain unverified.
const VERIFY_LIMIT: u64 = 16 * 1024 * 1024;
fn inspect_candidate(r: &mut (impl Read + Seek), size: u64, offset: u64, kind: &str) -> io::Result<(&'static str, u64)> {
    inspect_with_budget(r, size, offset, kind, VERIFY_LIMIT)
}

fn inspect_with_budget(r: &mut (impl Read + Seek), size: u64, offset: u64, kind: &str, budget: u64) -> io::Result<(&'static str, u64)> {
    let remaining = size.checked_sub(offset).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput,"offset outside image"))?;
    r.seek(SeekFrom::Start(offset))?;
    let header = validate::inspect(&mut *r, kind)?;
    if matches!(header, validate::Evidence::Invalid | validate::Evidence::Truncated) { return Ok((header.label(),0)); }
    let limit = remaining.min(budget);
    r.seek(SeekFrom::Start(offset))?;
    let result = match kind {
        "PNG" => png_carve::extent(&mut *r,limit),
        "JPEG" => jpeg_carve::extent(&mut *r,limit),
        "ZIP" => zip_carve::extent(r,offset,limit),
        "WAV" | "WEBP" | "AVI" => riff::extent(r,offset,limit,kind),
        "PDF" | "SQLITE" | "GIF" | "GIF87a" | "GIF89a" | "BMP" | "TIFF" | "TIFF-LE" | "TIFF-BE"
        | "MP3" | "FLAC" | "MP4" | "MOV" | "MP4-ISOM" | "MP4-MP42" | "MP4-MP41" | "M4A" | "M4V"
        | "DOCX" | "XLSX" | "PPTX" | "CR2" | "CR3" | "NEF" | "ARW" | "DNG" | "RAF" | "MKV" | "WEBM"
        | "EBML" | "7Z" | "RAR" | "RAR4" | "RAR5" => rainy_recover::carve::extent(r,kind,offset,limit),
        _ => return Ok((header.label(),0)),
    };
    match result {
        Ok(n) => Ok(("extent-checked",n)),
        Err(e) if matches!(e.kind(),io::ErrorKind::InvalidData|io::ErrorKind::UnexpectedEof) => Ok(("extent-unverified",0)),
        Err(e) => Err(e),
    }
}


 // Bounded, offline subtype recognition from ZIP local entry names.
 // Names are evidence only, not proof of valid package contents.
 fn zip_subtypes(b:&[u8])->Vec<&'static str>{
 let mut p=0usize;let mut names=std::collections::BTreeSet::new();
 for _ in 0..4096{
 let Some(h)=b.get(p..p+30)else{break;};
 if &h[..4]!=b"PK\x03\x04"{break;}
 let flags=u16::from_le_bytes([h[6],h[7]]);
 if flags&9!=0{break;}
 let size=u32::from_le_bytes(h[18..22].try_into().unwrap()) as usize;
 let n=u16::from_le_bytes([h[26],h[27]]) as usize;
 let extra=u16::from_le_bytes([h[28],h[29]]) as usize;
 let Some(name)=b.get(p+30..p+30+n)else{break;};
 if n<=4096{names.insert(name);}
 let Some(next)=(p+30+n+extra).checked_add(size)else{break;};
 if next>b.len(){break;}p=next;
 }
 let rules:&[(&str,&[&[u8]])]=&[
 ("DOCX",&[b"[Content_Types].xml",b"word/document.xml"]),
 ("XLSX",&[b"[Content_Types].xml",b"xl/workbook.xml"]),
 ("PPTX",&[b"[Content_Types].xml",b"ppt/presentation.xml"]),
 ("EPUB",&[b"mimetype",b"META-INF/container.xml"]),
 ("APK",&[b"AndroidManifest.xml",b"classes.dex"]),
 ("JAR",&[b"META-INF/MANIFEST.MF"]),
 ("AAB",&[b"BundleConfig.pb",b"base/manifest/AndroidManifest.xml"]),
 ("KRA",&[b"maindoc.xml",b"mergedimage.png"]),
 ("ORA",&[b"stack.xml",b"mergedimage.png"]),
 ("USDZ-CANDIDATE",&[b"default.usd"]),
 ("ODF-CANDIDATE",&[b"content.xml",b"META-INF/manifest.xml"]),
 ("XPS-CANDIDATE",&[b"[Content_Types].xml",b"FixedDocumentSequence.fdseq"]),
 ];
 rules.iter().filter_map(|(kind,required)|if required.iter().all(|n|names.contains(n)){Some(*kind)}else{None}).collect()
 }
 #[cfg(test)]mod subtype_tests{
 use super::*;
 fn entry(name:&[u8])->Vec<u8>{let mut b=vec![0;30];b[..4].copy_from_slice(b"PK\x03\x04");b[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());b.extend_from_slice(name);b}
 #[test]fn docx(){let mut b=entry(b"[Content_Types].xml");b.extend(entry(b"word/document.xml"));assert_eq!(zip_subtypes(&b),vec!["DOCX"]);}
 #[test]fn partial(){assert!(zip_subtypes(&entry(b"word/document.xml")).is_empty());}
 #[test]fn apk(){let mut b=entry(b"AndroidManifest.xml");b.extend(entry(b"classes.dex"));assert_eq!(zip_subtypes(&b),vec!["APK"]);}
 }


 // External catalog: ID<TAB>offset<TAB>hex bytes, exact matches only.
 // Intended for known file starts, not arbitrary raw carving.
 fn catalog_rules(s:&str)->Option<Vec<(String,String,bool,usize,usize,Vec<(u8,u8,u8)>,Option<String>)>>{
 if s.len()>4*1024*1024{return None;}
 let mut rules=Vec::new();let mut seen=std::collections::BTreeSet::new();
 for line in s.lines(){
 if line.is_empty()||line.starts_with('#'){continue;}
 let mut fields=line.split('\t');
 let raw_id=fields.next()?;let (id,group)=raw_id.split_once('@').unwrap_or((raw_id,""));if group.len()>32||!group.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'){return None;}let position=fields.next()?;let (tail,position)=match position.strip_prefix("EOF:"){Some(v)=>(true,v),None=>(false,position)};let (lo,hi)=position.split_once("..").unwrap_or((position,position));let offset:usize=lo.parse().ok()?;let max:usize=hi.parse().ok()?;if max<offset||max-offset>256{return None;}let hex=fields.next()?;
 if fields.next().is_some()||id.is_empty()||id.len()>80||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b"-_./".contains(&b))||hex.len()<8||hex.len()>8192||!hex.is_ascii()||rules.len()>=32768{return None;}
 if hex.contains('{'){
 if tail||sequence::expression(&[],hex,offset,max).is_none(){return None;}
 let rule=(id.to_owned(),group.to_owned(),tail,offset,max,Vec::new(),Some(hex.to_owned()));
 if seen.insert(rule.clone()){rules.push(rule);}continue;
 }
 if hex.len()>896{return None;}
 let mut bytes=Vec::new();let mut p=0;let mut fixed=0;
 while p<hex.len(){
 if bytes.len()>=128{return None;}
 if hex.as_bytes()[p]==b'['{
 let token=hex.get(p..p+7)?;
 if &token[3..4]!=":"||&token[6..7]!="]"{return None;}
 let lo=u8::from_str_radix(&token[1..3],16).ok()?;let hi=u8::from_str_radix(&token[4..6],16).ok()?;
 if lo>hi{return None;}if lo==hi{fixed+=8;}
 bytes.push((lo,hi,1));p+=7;
 }else{
 let pair=hex.as_bytes().get(p..p+2)?;let mut value=0u8;let mut mask=0u8;
 for &ch in pair{value<<=4;mask<<=4;if ch!=b'?' {value|=(ch as char).to_digit(16)? as u8;mask|=15;}}
 fixed+=mask.count_ones();bytes.push((value,mask,0));p+=2;
 }}
 if fixed<32{return None;}
 if max.checked_add(bytes.len())?>65536{return None;}
 let rule=(id.to_owned(),group.to_owned(),tail,offset,max,bytes,None);
 if seen.insert(rule.clone()){rules.push(rule);}
 }
 Some(rules)
 }
 fn identify_catalog(b:&[u8],tail_bytes:&[u8],rules:&[(String,String,bool,usize,usize,Vec<(u8,u8,u8)>,Option<String>)])->Vec<String>{
 let mut hits=std::collections::BTreeSet::new();
 let mut groups=std::collections::BTreeMap::new();
 for (id,group,tail,offset,max,bytes,expression) in rules{
 let window=if *tail{tail_bytes}else{b};
 let matched=if let Some(expr)=expression{sequence::expression(window,expr,*offset,*max)==Some(true)}else{(*offset..=*max).any(|position|{let start=if *tail{position.checked_add(bytes.len()).and_then(|n|window.len().checked_sub(n))}else{Some(position)};
 start.and_then(|s|s.checked_add(bytes.len()).and_then(|end|window.get(s..end))).map_or(false,|slice|bytes.iter().zip(slice).all(|(pattern,actual)|if pattern.2==1{*actual>=pattern.0&&*actual<=pattern.1}else{(*actual & pattern.1)==pattern.0}))})};
 if group.is_empty(){if matched{hits.insert(id.clone());}}else{let ok=groups.entry((id,group)).or_insert(true);*ok &= matched;}
 }
 for ((id,_),ok) in groups{if ok{hits.insert(id.clone());}}
 hits.into_iter().collect()
 }
 #[cfg(test)]mod catalog_rule_tests{
 use super::*;
 #[test]fn offset(){let r=catalog_rules("example\t2\t41424344").unwrap();assert_eq!(identify_catalog(b"xxABCD",b"",&r),vec!["example"]);}
 #[test]fn wildcard(){let r=catalog_rules("a\t0\t4142??4344").unwrap();assert_eq!(identify_catalog(b"ABxCD",b"",&r),vec!["a"]);assert!(identify_catalog(b"ABxCE",b"",&r).is_empty());assert!(identify_catalog(b"AB",b"",&r).is_empty());assert!(catalog_rules("a\t0\t????????").is_none());}
 #[test]fn eof(){let r=catalog_rules("a\tEOF:2\t41424344").unwrap();assert_eq!(identify_catalog(b"",b"xxABCDzz",&r),vec!["a"]);assert!(identify_catalog(b"ABCD",b"ABCD",&r).is_empty());}
 #[test]fn conjunction(){let r=catalog_rules("a@g1\t0\t41424344\na@g1\tEOF:0\t45464748\na@g2\t0\t494a4b4c").unwrap();assert!(identify_catalog(b"ABCD",b"XXXX",&r).is_empty());assert_eq!(identify_catalog(b"ABCD",b"EFGH",&r),vec!["a"]);assert_eq!(identify_catalog(b"IJKL",b"XXXX",&r),vec!["a"]);}
 #[test]fn range(){let r=catalog_rules("a\t1..3\t41424344\nb\tEOF:1..3\t41424344").unwrap();assert_eq!(identify_catalog(b"xxABCD",b"ABCDxx",&r),vec!["a","b"]);assert!(identify_catalog(b"xxxxABCD",b"ABCDxxxx",&r).is_empty());assert!(catalog_rules("a\t0..257\t41424344").is_none());}
 #[test]fn nibble_mask(){let r=catalog_rules("a\t0\t41424344A??F").unwrap();assert_eq!(identify_catalog(b"ABCD\xA5\x2F",b"",&r),vec!["a"]);assert!(identify_catalog(b"ABCD\xB5\x2F",b"",&r).is_empty());}
 #[test]fn byte_range(){let r=catalog_rules("a\t0\t41424344[10:7F]").unwrap();assert_eq!(identify_catalog(b"ABCD\x10",b"",&r),vec!["a"]);assert_eq!(identify_catalog(b"ABCD\x7F",b"",&r),vec!["a"]);assert!(identify_catalog(b"ABCD\x80",b"",&r).is_empty());assert!(catalog_rules("a\t0\t41424344[7F:10]").is_none());}
 #[test]fn multi_anchor(){let r=catalog_rules("a\t0\t4142{1,3}4344").unwrap();assert_eq!(identify_catalog(b"ABxxCD",b"",&r),vec!["a"]);assert!(identify_catalog(b"ABCD",b"",&r).is_empty());assert!(catalog_rules("a\tEOF:0\t4142{1,3}4344").is_none());}
 #[test]fn duplicate(){assert_eq!(catalog_rules("a\t0\t41424344\na\t0\t41424344").unwrap().len(),1);}
 #[test]fn invalid(){for s in ["a\t65535\t41424344","a\t0\tzzzzzzzz","a\t0\t1234"]{assert!(catalog_rules(s).is_none());}}
 }

// Optional offline Siegfried identification backend. No shell, no source writes.
fn identify_external(engine: &Path, signature: &Path, file: &Path) -> io::Result<()> {
    if !engine.is_absolute() || !engine.is_file() || !signature.is_absolute() || !signature.is_file() || !file.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput,"expected absolute engine path and regular input file"));
    }
    let file = file.canonicalize()?;
    let signature = signature.canonicalize()?;
    let home = signature.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput,"missing signature directory"))?;
    let status = std::process::Command::new(engine)
        .arg("-home").arg(home).arg("-sig").arg(&signature)
        .arg("-json").arg(file)
        .stdin(std::process::Stdio::null())
        .status()?;
    if !status.success() {
        return Err(io::Error::new(io::ErrorKind::Other,"external identification failed"));
    }
    Ok(())
}

fn native_identify(catalog: &Path, file: &Path) -> io::Result<Vec<String>> {
    let bad=||io::Error::new(io::ErrorKind::InvalidInput,"invalid catalog or input");
    if !catalog.is_file() || !file.is_file(){return Err(bad());}
        let mut s=String::new();File::open(catalog)?.take(4*1024*1024+1).read_to_string(&mut s)?;
        let rules=catalog_rules(&s).ok_or_else(bad)?;
        let mut input=File::open(file)?;let size=input.metadata()?.len();let mut b=Vec::new();(&mut input).take(65536).read_to_end(&mut b)?;input.seek(SeekFrom::Start(size.saturating_sub(65536)))?;let mut tail=Vec::new();input.take(65536).read_to_end(&mut tail)?;

    Ok(identify_catalog(&b,&tail,&rules))
}

fn repair_preview(kind: &str, path: &Path) -> io::Result<()> {
    const LIMIT: u64 = 32*1024*1024;
    if !path.is_file() {return Err(io::Error::new(io::ErrorKind::InvalidInput,"regular file required"));}
    let file=File::open(path)?;
    let mut input=Vec::new();
    file.take(LIMIT+1).read_to_end(&mut input)?;
    if input.len() as u64>LIMIT {return Err(io::Error::new(io::ErrorKind::InvalidInput,"repair size limit"));}
    let report=rainy_recover::repair::repair(kind,&input)?;
    println!("original_bytes={} candidate_bytes={} changed={} status={} sha256={} diagnostics={} assessment=extent-checked-only",
        report.original_bytes,report.repaired_bytes,report.changed,report.status,report.sha256,report.diagnostics);
    Ok(())
}

fn repair_export_file(kind: &str, path: &Path, dest: &str) -> io::Result<()> {
    const LIMIT: u64 = 32*1024*1024;
    if !path.is_file() {return Err(io::Error::new(io::ErrorKind::InvalidInput,"regular file required"));}
    if dest != "CHECK" && !(dest.len()==2 && dest.as_bytes()[0].is_ascii_alphabetic() && dest.ends_with(':')) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput,"destination must be CHECK or a drive letter"));
    }
    let mut input=Vec::new();
    File::open(path)?.take(LIMIT+1).read_to_end(&mut input)?;
    if input.len() as u64>LIMIT {return Err(io::Error::new(io::ErrorKind::InvalidInput,"repair size limit"));}
    let report=rainy_recover::repair::repair(kind,&input)?;
    println!("repair\t{}\t{}\t{}\t{}\t{}\t{}",report.kind,report.status,report.original_bytes,report.repaired_bytes,report.sha256,report.diagnostics);
    if dest=="CHECK" {return Ok(());}
    #[cfg(all(windows,target_pointer_width="64"))]
    {
        let source=File::open(path)?;
        return export::repaired_bytes(source,kind,report.bytes,dest,&mut io::stdout().lock());
    }
    #[cfg(not(all(windows,target_pointer_width="64")))]
    Err(io::Error::new(io::ErrorKind::Unsupported,"repair export requires Windows x64 volume checks"))
}

fn diagnose_file(kind: &str, path: &Path) -> io::Result<()> {
    if !path.is_file() {return Err(io::Error::new(io::ErrorKind::InvalidInput,"regular file required"));}
    let mut file=File::open(path)?;
    let length=file.metadata()?.len();
    if length>32*1024*1024 {return Err(io::Error::new(io::ErrorKind::InvalidInput,"diagnostic size limit"));}
    match kind {
        "zip" => {
            let mut data = vec![0; length as usize];
            file.read_exact(&mut data)?;
            let entries = rainy_recover::zip_repair::salvage(&data);
            println!("stored={} office={:?}", entries.len(), rainy_recover::office_repair::classify(&entries));
        }
        "pdf"=>{let mut b=Vec::new();file.take(32*1024*1024+1).read_to_end(&mut b)?;
            let r=pdf_repair::inspect(&b).ok_or_else(||io::Error::new(io::ErrorKind::InvalidData,"invalid PDF"))?;
            println!("header={} eof={} classic_xref={} assessment={}",r.header,r.eof,r.classic_xref_target,if !r.header || !r.eof {"structural-warning"} else {"inconclusive"});}
        "sqlite"=>{let r=sqlite_repair::inspect(file,length)?;println!("page_size={} complete_pages={} trailing_bytes={} assessment={}",r.page_size,r.complete_pages,r.trailing_bytes,if r.trailing_bytes>0 {"structural-warning"} else {"inconclusive"});}
        "video"=>{let r=video_repair::inspect(&mut file,length,65536)?;println!("atoms={} incomplete={} assessment={}",r.len(),r.iter().filter(|a|!a.complete).count(),if r.iter().any(|a|!a.complete) {"structural-warning"} else {"inconclusive"});}
        "png"=>{let r=png_repair::diagnose(file,length,65536)?;println!("chunks={} bad_crc={} assessment={}",r.len(),r.iter().filter(|a|!a.crc_ok).count(),if r.iter().any(|a|!a.crc_ok) {"structural-warning"} else {"inconclusive"});}
        _=>return Err(io::Error::new(io::ErrorKind::InvalidInput,"unsupported diagnostic")),
    }
    Ok(())
}

fn image_info(path:&Path,offset:u64,length:u64)->io::Result<()> {
    let mut file=BlockSource::open(path,false)?;
    let size=file.len();
    let p=preview::read_range(&mut file,size,offset,length,65536)?;
    let b=&p.bytes;
    let info=if b.len()>=33 && b.starts_with(b"\x89PNG\r\n\x1a\n") && b[8..12]==[0,0,0,13] && &b[12..16]==b"IHDR" {
        Some(("PNG",u32::from_be_bytes(b[16..20].try_into().unwrap()),u32::from_be_bytes(b[20..24].try_into().unwrap())))
    } else if b.len()>=13 && (b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a")) {
        Some(("GIF",u16::from_le_bytes([b[6],b[7]]) as u32,u16::from_le_bytes([b[8],b[9]]) as u32))
    } else if b.len()>=26 && b.starts_with(b"BM") && u32::from_le_bytes(b[14..18].try_into().unwrap())>=40 {
        let w=i32::from_le_bytes(b[18..22].try_into().unwrap());
        let h=i32::from_le_bytes(b[22..26].try_into().unwrap());
        if w>0 && h!=i32::MIN {Some(("BMP",w as u32,h.unsigned_abs()))} else {None}
    } else if b.len()>=30 && b.starts_with(b"RIFF") && &b[8..16]==b"WEBPVP8X" && u32::from_le_bytes(b[16..20].try_into().unwrap())==10 {
        Some(("WEBP",1+u32::from_le_bytes([b[24],b[25],b[26],0]),1+u32::from_le_bytes([b[27],b[28],b[29],0])))
    } else {None};
    match info {
        Some((kind,w,h)) if w>0 && h>0 => println!("format={} width={} height={} assessment=header-only",kind,w,h),
        _=>println!("assessment=unknown-or-invalid-header"),
    }
    Ok(())
}

fn preview_file(path:&Path,offset:u64,length:u64,text_mode:bool)->io::Result<()> {
    let mut file=BlockSource::open(path,false)?;
    let size=file.len();
    let p=preview::read_range(&mut file,size,offset,length,4096)?;
    if text_mode {
        println!("{}",preview::safe_text(&p).chars().map(|c|if matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {'\u{fffd}'} else {c}).collect::<String>());
    } else {
    for (i,chunk) in p.bytes.chunks(16).enumerate(){
        print!("{:016x}  ",offset+i as u64*16);
        for b in chunk {print!("{:02x} ",b);}
        println!();
    }
    }
    println!("preview_bytes={} truncated={}",p.bytes.len(),p.truncated);
    Ok(())
}

enum VolumeSpec {
    Whole,
    Partition(u32),
    Window(u64, u64),
}

fn split_volume(options: &[std::ffi::OsString]) -> io::Result<(VolumeSpec, &[std::ffi::OsString])> {
    match options {
        [cmd, index, rest @ ..] if cmd == "--partition" => {
            let n = index.to_str().and_then(|s| s.parse().ok()).ok_or_else(commands::usage)?;
            Ok((VolumeSpec::Partition(n), rest))
        }
        [a, start, b, len, rest @ ..] if a == "--volume-offset" && b == "--volume-length" => {
            let start = start.to_str().and_then(|s| s.parse().ok()).ok_or_else(commands::usage)?;
            let len = len.to_str().and_then(|s| s.parse().ok()).ok_or_else(commands::usage)?;
            Ok((VolumeSpec::Window(start, len), rest))
        }
        _ => Ok((VolumeSpec::Whole, options)),
    }
}

fn resolve_volume(file: &mut BlockSource, size: u64, spec: VolumeSpec) -> io::Result<(u64, u64)> {
    match spec {
        VolumeSpec::Whole => Ok((0, size)),
        VolumeSpec::Window(start, len) => {
            if len == 0 || start.checked_add(len).filter(|end| *end <= size).is_none() {
                return Err(commands::usage());
            }
            Ok((start, len))
        }
        VolumeSpec::Partition(index) => {
            let table = rainy_recover::partition::scan(file, size)?;
            let part = rainy_recover::partition::select(&table, index)?;
            Ok((part.start_bytes, part.length_bytes))
        }
    }
}

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--preview")){
        args.next();
        let rest: Vec<_> = args.collect();
        return preview_json_cmd(&rest);
    }
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--disk-health")){
        args.next();
        let bad=||io::Error::new(io::ErrorKind::InvalidInput,"usage: rainy-recover --disk-health SOURCE --json");
        let path=args.next().ok_or_else(bad)?;
        let json = args.next().as_deref() == Some(std::ffi::OsStr::new("--json"));
        if args.next().is_some() { return Err(bad()); }
        return disk_health::run(Path::new(&path), json || true, &mut io::stdout().lock());
    }
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--load-session")){
        args.next();
        let bad=||io::Error::new(io::ErrorKind::InvalidInput,"usage: rainy-recover --load-session PATH");
        let path=args.next().ok_or_else(bad)?;
        if args.next().is_some(){return Err(bad());}
        let session=session::load(Path::new(&path))?;
        return session::emit(&session, &mut io::stdout().lock());
    }
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--preview-image-info")){
        args.next();
        let bad=||io::Error::new(io::ErrorKind::InvalidInput,"usage: rainy-recover --preview-image-info IMAGE OFFSET LENGTH");
        let path=args.next().ok_or_else(bad)?;
        let offset=args.next().and_then(|s|s.to_str()?.parse::<u64>().ok()).ok_or_else(bad)?;
        let length=args.next().and_then(|s|s.to_str()?.parse::<u64>().ok()).ok_or_else(bad)?;
        if args.next().is_some(){return Err(bad());}
        return image_info(Path::new(&path),offset,length);
    }
    if matches!(env::args_os().nth(1).as_deref().and_then(|s|s.to_str()),Some("--preview-hex" | "--preview-text")){
        let text_mode=args.next().as_deref()==Some(std::ffi::OsStr::new("--preview-text"));
        let bad=||io::Error::new(io::ErrorKind::InvalidInput,"usage: rainy-recover --preview-hex|--preview-text IMAGE OFFSET LENGTH");
        let path=args.next().ok_or_else(bad)?;
        let offset=args.next().and_then(|s|s.to_str()?.parse::<u64>().ok()).ok_or_else(bad)?;
        let length=args.next().and_then(|s|s.to_str()?.parse::<u64>().ok()).ok_or_else(bad)?;
        if args.next().is_some(){return Err(bad());}
        return preview_file(Path::new(&path),offset,length,text_mode);
    }
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--repair-preview")){
        args.next();
        let bad=||io::Error::new(io::ErrorKind::InvalidInput,"usage: rainy-recover --repair-preview jpeg|png|zip|docx|xlsx|pptx|pdf|sqlite|mp4|mov FILE");
        let kind=args.next().ok_or_else(bad)?;
        let file=args.next().ok_or_else(bad)?;
        if args.next().is_some(){return Err(bad());}
        return repair_preview(kind.to_str().ok_or_else(bad)?,Path::new(&file));
    }
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--repair-export")){
        args.next();
        let bad=||io::Error::new(io::ErrorKind::InvalidInput,"usage: rainy-recover --repair-export KIND FILE|OFFSET CHECK|DRIVE [IMAGE]");
        let kind=args.next().ok_or_else(bad)?;
        let second=args.next().ok_or_else(bad)?;
        let dest=args.next().ok_or_else(bad)?;
        let image=args.next();
        if args.next().is_some(){return Err(bad());}
        let kind=kind.to_str().ok_or_else(bad)?;
        let dest=dest.to_str().ok_or_else(bad)?;
        if let Some(image)=image {
            let offset=second.to_str().and_then(|s|s.parse::<u64>().ok()).ok_or_else(bad)?;
            let path=Path::new(&image);
            let mut file=BlockSource::open(path,false)?;
            let size=file.len();
            if offset>=size {return Err(bad());}
            let limit=(size-offset).min(32*1024*1024);
            file.seek(SeekFrom::Start(offset))?;
            let mut input=vec![0u8;limit as usize];
            file.read_exact(&mut input)?;
            let report=rainy_recover::repair::repair(kind,&input)?;
            println!("repair\t{}\t{}\t{}\t{}\t{}\t{}",report.kind,report.status,report.original_bytes,report.repaired_bytes,report.sha256,report.diagnostics);
            if dest=="CHECK" {return Ok(());}
            #[cfg(all(windows,target_pointer_width="64"))]
            return export::repaired_bytes(file.as_file().try_clone()?,kind,report.bytes,dest,&mut io::stdout().lock());
            #[cfg(not(all(windows,target_pointer_width="64")))]
            return Err(io::Error::new(io::ErrorKind::Unsupported,"repair export requires Windows x64 volume checks"));
        }
        return repair_export_file(kind,Path::new(&second),dest);
    }
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--diagnose")){
        args.next();
        let bad=||io::Error::new(io::ErrorKind::InvalidInput,"usage: rainy-recover --diagnose png|pdf|sqlite|video|zip FILE");
        let kind=args.next().ok_or_else(bad)?;
        let file=args.next().ok_or_else(bad)?;
        if args.next().is_some(){return Err(bad());}
        return diagnose_file(kind.to_str().ok_or_else(bad)?,Path::new(&file));
    }
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--identify-external")) {
        args.next();
        let bad=||io::Error::new(io::ErrorKind::InvalidInput,"usage: rainy-recover --identify-external ABSOLUTE_SF_PATH ABSOLUTE_SIGNATURE_PATH FILE");
        let engine=args.next().ok_or_else(bad)?;let signature=args.next().ok_or_else(bad)?;let file=args.next().ok_or_else(bad)?;
        if args.next().is_some(){return Err(bad());}
        return identify_external(Path::new(&engine),Path::new(&signature),Path::new(&file));
    }
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--identify-hybrid")){
        args.next();
        let bad=||io::Error::new(io::ErrorKind::InvalidInput,"usage: rainy-recover --identify-hybrid CATALOG ABSOLUTE_SF_PATH ABSOLUTE_SIGNATURE_PATH FILE");
        let catalog=args.next().ok_or_else(bad)?;
        let engine=args.next().ok_or_else(bad)?;
        let signature=args.next().ok_or_else(bad)?;
        let file=args.next().ok_or_else(bad)?;
        if args.next().is_some(){return Err(bad());}
        for id in native_identify(Path::new(&catalog),Path::new(&file))? {
            eprintln!("native-candidate\t{id}");
        }
        return identify_external(Path::new(&engine),Path::new(&signature),Path::new(&file));
    }
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--identify")){
        args.next();
        let bad=||io::Error::new(io::ErrorKind::InvalidInput,"usage: rainy-recover --identify CATALOG FILE");
        let catalog=args.next().ok_or_else(bad)?;let file=args.next().ok_or_else(bad)?;
        if args.next().is_some()||!Path::new(&catalog).is_file()||!Path::new(&file).is_file(){return Err(bad());}
        let mut s=String::new();File::open(catalog)?.take(4*1024*1024+1).read_to_string(&mut s)?;
        let rules=catalog_rules(&s).ok_or_else(bad)?;
        let mut input=File::open(file)?;let size=input.metadata()?.len();let mut b=Vec::new();(&mut input).take(65536).read_to_end(&mut b)?;input.seek(SeekFrom::Start(size.saturating_sub(65536)))?;let mut tail=Vec::new();input.take(65536).read_to_end(&mut tail)?;
        for id in identify_catalog(&b,&tail,&rules){println!("candidate\\t{id}");}
        return Ok(());
    }
    let mut rest: Vec<_> = args.collect();
    take_global_flags(&mut rest)?;
    if matches!(rest.as_slice(), [arg] if arg == "--help") {
        println!("{}", commands::HELP);
        return Ok(());
    }
    if matches!(rest.as_slice(), [arg] if arg == "--list-disks") {
        return disks::list(&mut io::stdout().lock());
    }
    if rest.first().is_some_and(|arg| arg == "--image-disk") {
        let plan = imaging::parse_args(&rest[1..])?;
        if PROGRESS_JSONL.load(std::sync::atomic::Ordering::SeqCst) {
            progress::request();
        }
        let result = imaging::run(plan, &mut io::stdout().lock());
        finish_progress();
        return result;
    }
    if let [cmd, id] = rest.as_slice() {
        if cmd == "--disk-info" {
            return media::info(id.to_str().and_then(|s|s.parse().ok()).ok_or_else(commands::usage)?);
        }
    }
    let disk_source = if let Some(i) = rest.iter().position(|a| a == "--disk") {
        let n = rest.get(i+1).and_then(|s| s.to_str()).and_then(|s| s.parse().ok()).ok_or_else(commands::usage)?;
        rest.drain(i..=i+1);
        Some(source::disk_shorthand(n).open_path)
    } else { None };
    let owned_path;
    let (path, options) = if let Some(p) = disk_source.as_ref() {
        owned_path = std::ffi::OsString::from(p);
        (&owned_path, rest.as_slice())
    } else {
        rest.split_last().ok_or_else(commands::usage)?
    };
    let (origin_spec, options) = split_volume(options)?;
    let large = large_scan::parse(options)?;
    let action = if large.is_none() { commands::parse(options)? } else { None };
    let p = Path::new(path);
    let exclusive = large.is_some() || matches!(&action, Some(commands::Action::Export(..) | commands::Action::Batch(_) | commands::Action::Fragments(..) | commands::Action::FatChain(..) | commands::Action::Resilient(_) | commands::Action::NtfsRecover(..) | commands::Action::ExfatRecover(..) | commands::Action::Ext4Recover(..) | commands::Action::SmartCarve(_) | commands::Action::Reassemble(..)));
    let class = source::classify_path(&p.to_string_lossy());
    let mut f = BlockSource::open_classified(p.to_path_buf(), class, exclusive)?;
    let size = f.len();
    let (origin, volume_len) = resolve_volume(&mut f, size, origin_spec)?;
    if let Some(plan) = large {
        let plan = match plan {
            large_scan::Plan::Full if origin != 0 || volume_len != size => large_scan::Plan::Range(origin, volume_len),
            other => other,
        };
        maybe_progress("deep-scan", volume_len);
        let result = large_scan::run(f, p, plan);
        finish_progress();
        return result;
    }
    if let Some(action) = action {
        return commands::run(action, f, size, origin, volume_len, &mut io::stdout().lock());
    }
    maybe_progress("deep-scan", volume_len);
    let mut verifier = BufReader::new(f.try_clone()?);
    eprintln!("Live candidates; extent checks do not establish decodability.");
    let mut hits = collect_hits(&f, origin, volume_len)?;
    reclassify_hits(&mut verifier, size, &mut hits)?;
    let mut session_items = Vec::new();
    let mut out = io::BufWriter::new(io::stdout());
    for (rel, kind) in hits {
        let offset = origin.checked_add(rel).ok_or_else(|| io::Error::other("offset overflow"))?;
        writeln!(out, "found\t{offset}\t{kind}")?;
        let (status, length) = inspect_candidate(&mut verifier, size, offset, &kind)?;
        writeln!(out, "checked\t{offset}\t{kind}\t{status}\t{length}")?;
        if kind=="ZIP" && status=="extent-checked" && length<=VERIFY_LIMIT {
            verifier.seek(SeekFrom::Start(offset))?;
            let mut package=vec![0;length as usize];verifier.read_exact(&mut package)?;
            for subtype in zip_subtypes(&package){writeln!(out,"subtype\t{offset}\t{subtype}\tname-evidence")?;}
        }
        session_items.push(session::Item { offset, kind, size: length, integrity: status.to_owned() });
        progress::add_items(1);
    }
    writeln!(out, "complete")?;
    out.flush()?;
    if let Some(path) = SAVE_SESSION.lock().ok().and_then(|g| g.clone()) {
        let sess = session::Session::new(&p.to_string_lossy(), &session::fingerprint(p, size), "deep-scan", session_items);
        session::save(&path, &sess)?;
    }
    finish_progress();
    Ok(())
}

fn reclassify_hits(r: &mut (impl Read + Seek), size: u64, hits: &mut Vec<(u64, String)>) -> io::Result<()> {
    for (offset, kind) in hits.iter_mut() {
        if matches!(kind.as_str(), "TIFF-LE" | "TIFF-BE") {
            if let Ok(raw) = rainy_recover::raw_carve::classify_tiff(r, *offset, size.saturating_sub(*offset).min(VERIFY_LIMIT)) {
                if raw != "TIFF" {
                    *kind = raw.to_owned();
                }
            }
        } else if kind == "EBML" {
            if let Ok(doc) = rainy_recover::mkv_carve::doctype(r, *offset, size.saturating_sub(*offset).min(4096)) {
                *kind = doc.to_owned();
            }
        }
    }
    hits.sort();
    hits.dedup();
    Ok(())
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
        for i in 0..data.len() {
            if i+12<=data.len() && (matches!(data[i], b'R'|b'F') || &data[i+4..i+8]==b"ftyp") {
                for name in offset_matches(&data[i..i+12]) { expected.push((i as u64, name.to_owned())); }
            }
            if i+4<=data.len() && data[i]==0xff && data[i+1]&0xe0==0xe0 && rainy_recover::audio_carve::mp3_header_plausible(&data[i..i+4]) {
                expected.push((i as u64, "MP3".into()));
            }
        }
        expected.sort();
        expected.dedup();
        assert_eq!(hits(&data[..]), expected);
        assert_eq!(hits(OneByte(&data)), expected);
    }
    #[test] fn candidate_header_status() {
        let mut r=io::Cursor::new(b"abc%PDF-1.7");
        assert_eq!(inspect_candidate(&mut r,11,3,"PDF").unwrap(),("extent-unverified",0));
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

mod sequence;
