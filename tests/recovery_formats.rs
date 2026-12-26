use rainy_recover::{carve, ooxml, reassemble, repair, sha256, zip_repair};
use std::io::Cursor;
use std::process::Command;

fn sha(data: &[u8]) -> String {
    sha256::hex(&sha256::sha256(data))
}

fn png_with(idat: usize) -> Vec<u8> {
    fn crc(mut c: u32, bytes: &[u8]) -> u32 {
        for &b in bytes {
            c ^= b as u32;
            for _ in 0..8 {
                c = (c >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(c & 1));
            }
        }
        c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&(!crc(crc(!0, kind), data)).to_be_bytes());
    }
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut b, b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
    chunk(&mut b, b"IDAT", &vec![3u8; idat]);
    chunk(&mut b, b"IEND", &[]);
    b
}

fn png() -> Vec<u8> {
    fn crc(mut c: u32, bytes: &[u8]) -> u32 {
        for &b in bytes {
            c ^= b as u32;
            for _ in 0..8 {
                c = (c >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(c & 1));
            }
        }
        c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&(!crc(crc(!0, kind), data)).to_be_bytes());
    }
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut b, b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
    chunk(&mut b, b"IDAT", &vec![3u8; 700]);
    chunk(&mut b, b"IEND", &[]);
    b
}

fn jpeg() -> Vec<u8> {
    let mut b = vec![255, 216, 255, 192, 0, 11, 8, 0, 1, 0, 1, 1, 1, 17, 0, 255, 218, 0, 8, 1, 1, 0, 0, 63, 0];
    b.extend(std::iter::repeat(42u8).take(700));
    b.extend_from_slice(&[255, 217]);
    b
}

fn pdf() -> Vec<u8> {
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let obj = pdf.len();
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Note (");
    pdf.extend(std::iter::repeat(b'A').take(600));
    pdf.extend_from_slice(b") >>\nendobj\n");
    let xref = pdf.len();
    pdf.extend_from_slice(b"xref\n0 2\n0000000000 65535 f \n");
    pdf.extend_from_slice(format!("{obj:010} 00000 n \n").as_bytes());
    pdf.extend_from_slice(b"trailer\n<< /Size 2 /Root 1 0 R >>\nstartxref\n");
    pdf.extend_from_slice(format!("{xref}\n%%EOF\n").as_bytes());
    pdf
}

fn mp4() -> Vec<u8> {
    let mut b = Vec::new();
    fn atom(b: &mut Vec<u8>, kind: &[u8; 4], payload: &[u8]) {
        b.extend_from_slice(&(8 + payload.len() as u32).to_be_bytes());
        b.extend_from_slice(kind);
        b.extend_from_slice(payload);
    }
    atom(&mut b, b"ftyp", b"isom\0\0\0\0isom");
    atom(&mut b, b"mdat", &vec![7u8; 700]);
    atom(&mut b, b"moov", b"mvhdxxxx");
    b
}

fn gif() -> Vec<u8> {
    let mut b = b"GIF89a".to_vec();
    b.extend_from_slice(&[1, 0, 1, 0, 0x80, 0, 0]);
    b.extend_from_slice(&[0, 0, 0, 255, 255, 255]);
    b.extend_from_slice(&[0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
    b.push(2);
    b.extend_from_slice(&[2, 0x4c, 0x01, 0]);
    b.push(0x3b);
    b
}

fn bmp() -> Vec<u8> {
    let mut b = vec![0u8; 58];
    b[..2].copy_from_slice(b"BM");
    b[2..6].copy_from_slice(&58u32.to_le_bytes());
    b[10] = 54;
    b[14] = 40;
    b[18] = 1;
    b[22] = 1;
    b[26] = 1;
    b[28] = 24;
    b[34..38].copy_from_slice(&4u32.to_le_bytes());
    b
}

fn tiff() -> Vec<u8> {
    let mut b = b"II*\0".to_vec();
    b.extend_from_slice(&8u32.to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    let mut entry = |tag: u16, typ: u16, n: u32, val: u32| {
        b.extend_from_slice(&tag.to_le_bytes());
        b.extend_from_slice(&typ.to_le_bytes());
        b.extend_from_slice(&n.to_le_bytes());
        b.extend_from_slice(&val.to_le_bytes());
    };
    entry(256, 3, 1, 1);
    entry(257, 3, 1, 1);
    entry(273, 4, 1, 62);
    entry(279, 4, 1, 4);
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&[1, 2, 3, 4]);
    b
}

fn sqlite() -> Vec<u8> {
    let mut b = vec![0u8; 4096];
    b[..16].copy_from_slice(b"SQLite format 3\0");
    b[16] = 16;
    b[18] = 1;
    b[19] = 1;
    b[21..24].copy_from_slice(&[64, 32, 32]);
    b[28..32].copy_from_slice(&1u32.to_be_bytes());
    b[100] = 0x0d;
    b
}

fn mp3() -> Vec<u8> {
    let mut frame = vec![0u8; 417];
    frame[0] = 0xff;
    frame[1] = 0xfb;
    frame[2] = 0x90;
    let mut out = Vec::new();
    for _ in 0..4 {
        out.extend_from_slice(&frame);
    }
    out
}

fn flac() -> Vec<u8> {
    let mut b = b"fLaC".to_vec();
    b.extend_from_slice(&[0x80, 0, 0, 34]);
    b.extend_from_slice(&[0u8; 34]);
    b.extend_from_slice(&[0xff, 0xf8, 0x00, 0x00, 0x00, 0x00, 0x11, 0x22]);
    b
}

fn split_image(file: &[u8], cluster: usize) -> (Vec<u8>, u64) {
    // Out-of-order fragments so a contiguous footer scan cannot swallow the gap.
    let mut image = vec![0x5Au8; cluster * 8];
    let start = cluster * 4;
    image[start..start + cluster].copy_from_slice(&file[..cluster]);
    let rest = file.len() - cluster;
    image[cluster..cluster + rest].copy_from_slice(&file[cluster..]);
    (image, start as u64)
}

#[test]
fn validated_formats_accept_and_reject() {
    let cases: Vec<(&str, Vec<u8>, Vec<u8>)> = vec![
        ("PDF", pdf(), b"%PDF-1.4\n%%EOF\n".to_vec()),
        ("MP4", mp4(), b"\0\0\0\x18ftypisom\0\0\0\0isomXXXX".to_vec()),
        ("SQLITE", sqlite(), {
            let mut b = sqlite();
            b[16] = 3;
            b
        }),
        ("DOCX", ooxml::build_package("DOCX"), ooxml::build_package("ZIP")),
        ("XLSX", ooxml::build_package("XLSX"), ooxml::build_package("DOCX")),
        ("PPTX", ooxml::build_package("PPTX"), ooxml::build_package("XLSX")),
        ("GIF", gif(), b"GIF89a\0\0\0\0\0\0\0xxxx".to_vec()),
        ("BMP", bmp(), b"BM\0\0\0\0not-a-bitmap-header!!!!".to_vec()),
        ("TIFF", tiff(), b"II*\0\x08\0\0\0xxxx".to_vec()),
        ("MP3", mp3(), vec![0xff, 0xfb, 0x90, 0x00, 1, 2, 3, 4]),
        ("FLAC", flac(), b"fLaC\x00\x00\x00\x00".to_vec()),
        ("PNG", png(), b"\x89PNG\r\n\x1a\nnot-a-png".to_vec()),
        ("JPEG", jpeg(), vec![255, 216, 255, 217]),
        ("ZIP", ooxml::build_package("ZIP"), b"PK\x03\x04truncated".to_vec()),
    ];
    for (kind, good, bad) in cases {
        let n = carve::extent_bytes(kind, &good).unwrap_or_else(|e| panic!("{kind} valid: {e}"));
        assert_eq!(n, good.len() as u64, "{kind} length");
        assert!(carve::extent_bytes(kind, &bad).is_err(), "{kind} should reject corrupt");
    }
}

#[test]
fn fragmented_reassembly_matches_sha256() {
    for (kind, file) in [
        ("PNG", png()),
        ("JPEG", jpeg()),
        ("ZIP", zip_repair::build_stored(&[(b"pad.bin", &[1u8; 800])])),
        ("DOCX", zip_repair::build_stored(&[
            (b"[Content_Types].xml", b"<Types></Types>"),
            (b"word/document.xml", &[b'x'; 800]),
        ])),
        ("PDF", pdf()),
        ("MP4", mp4()),
    ] {
        assert!(file.len() > 512, "{kind} fixture too small");
        let (image, start) = split_image(&file, 512);
        let mut cur = Cursor::new(image);
        let got = reassemble::reassemble(&mut cur, (512 * 8) as u64, kind, start, 512)
            .unwrap_or_else(|e| panic!("{kind} reassemble: {e}"));
        let bytes = reassemble::assemble_bytes(&mut cur, &got.fragments).unwrap();
        assert_eq!(sha(&bytes[..file.len()]), sha(&file), "{kind} hash {:?}", got);
        assert!(got.fragments.len() >= 2, "{kind} expected fragments");
    }
}

#[test]
fn multi_fragment_png() {
    let file = png_with(1600);
    let cluster = 512usize;
    let mut image = vec![0x11u8; cluster * 10];
    image[cluster..cluster * 2].copy_from_slice(&file[..cluster]);
    image[cluster * 4..cluster * 5].copy_from_slice(&file[cluster..cluster * 2]);
    image[cluster * 7..cluster * 7 + (file.len() - cluster * 2)].copy_from_slice(&file[cluster * 2..]);
    assert_eq!(&image[cluster..cluster * 2], &file[..cluster]);
    assert_eq!(&image[cluster * 4..cluster * 5], &file[cluster..cluster * 2]);
    assert_eq!(&image[cluster * 7..cluster * 7 + (file.len() - cluster * 2)], &file[cluster * 2..]);
    let mut cur = Cursor::new(image);
    let got = reassemble::reassemble(&mut cur, (cluster * 10) as u64, "PNG", cluster as u64, 512).unwrap();
    let bytes = reassemble::assemble_bytes(&mut cur, &got.fragments).unwrap();
    assert_eq!(sha(&bytes[..file.len()]), sha(&file));
    assert!(got.fragments.len() >= 3);
}

#[test]
fn repair_outputs_validate() {
    let jpg = jpeg();
    let mut dirty = jpg.clone();
    dirty.extend_from_slice(b"TRAIL");
    let r = repair::repair("jpeg", &dirty).unwrap();
    carve::extent_bytes("JPEG", &r.bytes).unwrap();
    assert_eq!(r.bytes, jpg);

    let mut png_cut = png();
    png_cut.truncate(png_cut.len() - 12);
    let r = repair::repair("png", &png_cut).unwrap();
    carve::extent_bytes("PNG", &r.bytes).unwrap();

    let zip = ooxml::build_package("DOCX");
    let r = repair::repair("docx", &zip[..zip.len() - 22]).unwrap();
    carve::extent_bytes("DOCX", &r.bytes).unwrap();

    let pdf_cut = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n";
    let r = repair::repair("pdf", pdf_cut).unwrap();
    carve::extent_bytes("PDF", &r.bytes).unwrap();

    let mut db = sqlite();
    db.extend_from_slice(&[1, 2, 3]);
    let r = repair::repair("sqlite", &db).unwrap();
    carve::extent_bytes("SQLITE", &r.bytes).unwrap();

    let mut movie = mp4();
    movie.extend_from_slice(b"\0\0\0\x20mdatXXXX");
    let r = repair::repair("mp4", &movie).unwrap();
    carve::extent_bytes("MP4", &r.bytes).unwrap();
}

#[test]
fn cli_verify_smart_carve_and_repair() {
    let dir = std::env::temp_dir().join(format!("rainy-formats-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("formats.img");
    let file = pdf();
    let mut image = vec![0u8; 4096];
    image[100..100 + file.len()].copy_from_slice(&file);
    std::fs::write(&path, &image).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
            .args(args)
            .arg(&path)
            .output()
            .unwrap()
    };
    let verify = run(&["--verify", "PDF", "100"]);
    assert!(verify.status.success(), "{verify:?}");
    assert!(String::from_utf8_lossy(&verify.stdout).contains("readable\t100\tPDF"));

    let (frag, start) = split_image(&png(), 512);
    std::fs::write(&path, &frag).unwrap();
    let smart = Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
        .args(["--reassemble", "PNG", &start.to_string(), "CHECK"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(smart.status.success(), "{smart:?}");
    let text = String::from_utf8_lossy(&smart.stdout);
    assert!(text.contains("reassembled"), "{text}");

    let broken = dir.join("broken.jpg");
    let mut jpg = jpeg();
    jpg.truncate(jpg.len() - 2);
    std::fs::write(&broken, &jpg).unwrap();
    let repaired = Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
        .args(["--repair-export", "jpeg"])
        .arg(&broken)
        .arg("CHECK")
        .output()
        .unwrap();
    assert!(repaired.status.success(), "{repaired:?}");
    assert!(String::from_utf8_lossy(&repaired.stdout).contains("repair\tJPEG"));
    assert_eq!(std::fs::read(&broken).unwrap(), jpg);
    let _ = std::fs::remove_dir_all(dir);
}

// Synthetic 8 TB address space with just eight clusters backed by memory.
// Any seek into the rest of the medium fails. The second part precedes the first.
#[test]
fn fragmented_png_in_the_last_clusters_of_8tb() {
    use std::io::{self, Read, Seek, SeekFrom};
    struct Tail {
        base: u64,
        data: Cursor<Vec<u8>>,
    }
    impl Read for Tail {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.data.read(buf)
        }
    }
    impl Seek for Tail {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
            let relative = match pos {
                SeekFrom::Start(n) => SeekFrom::Start(n.checked_sub(self.base)
                    .ok_or_else(|| io::Error::other("read outside tail"))?),
                other => other,
            };
            self.data.seek(relative).map(|n| n + self.base)
        }
    }
    const SIZE: u64 = 8_000_000_000_000;
    for unit in [512usize, 4096] {
        let file = png_with(unit + 123);
        let (data, start) = split_image(&file, unit);
        let base = SIZE - data.len() as u64;
        let mut disk = Tail { base, data: Cursor::new(data) };
        let got = reassemble::reassemble(&mut disk, SIZE, "PNG", base + start, unit as u64).unwrap();
        assert_eq!(got.fragments.len(), 2);
        assert_eq!(got.fragments[1].offset, base + unit as u64);
        assert_eq!(reassemble::assemble_bytes(&mut disk, &got.fragments).unwrap(), file);
    }
}
