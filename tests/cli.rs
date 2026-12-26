use std::{fs, process::Command};

#[test]
fn read_only_commands() {
    let dir = std::env::temp_dir().join(format!("rainy-cli-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("fixture.img");
    let run = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
        .args(args).arg(&path).output().unwrap();
    let ok = |args: &[&str]| {
        let result = run(args);
        assert!(result.status.success(), "{:?}", result);
        String::from_utf8(result.stdout).unwrap()
    };
    let pdf = b"%PDF-1.7\n%%EOF";
    fs::write(&path, pdf).unwrap();
    assert!(ok(&[]).contains("found\t0\tPDF"));
    let resilient = ok(&["--scan-resilient","512"]);
    assert!(resilient.contains("found\t0\tPDF"));
    assert!(resilient.contains("complete\t14\t0"));
    assert!(!run(&["--scan-resilient","1"]).status.success());
    assert!(!run(&["--disk-info"]).status.success());
    let large = ok(&["--scan-large"]);
    let token = large.lines().next().unwrap().split('\t').last().unwrap();
    assert_eq!(ok(&["--resume", token]), large);
    assert!(ok(&["--scan-range","0","1"]).contains("found\t0\tPDF"));
    assert!(!ok(&["--scan-range","1","5"]).contains("\tPDF"));
    assert!(!run(&["--scan-range","0","0"]).status.success());
    assert!(!run(&["--resume","bad"]).status.success());
    assert!(ok(&["--diagnose", "pdf"]).contains("eof=true"));
    let preview = |offset: &str| Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
        .arg("--preview-text").arg(&path).args([offset, "3"]).output().unwrap();
    assert!(String::from_utf8(preview("1").stdout).unwrap().contains("PDF"));
    assert!(!preview("18446744073709551615").status.success());
    assert!(!run(&["--fat32-deleted"]).status.success());
    assert!(!run(&["--verify", "JPEG", "0"]).status.success());
    assert_eq!(fs::read(&path).unwrap().as_slice(), pdf);
    let mut volume = vec![0u8; 2048];
    for i in [0, 4, 32] { volume[1024 + i] = 1; }
    volume[1080..1082].copy_from_slice(&[0x53, 0xef]);
    fs::write(&path, volume).unwrap();
    assert!(!run(&["--resume",token]).status.success());
    assert!(ok(&["--geometry"]).contains("ext4 Some"));
    let jpg = [0u8,255,216,255,192,0,11,8,0,1,0,1,1,1,17,0,255,218,0,8,1,1,0,0,63,0,42,255,217];
    fs::write(&path, jpg).unwrap();
    assert!(ok(&["--verify", "JPEG", "1"]).contains("readable\t1\tJPEG\t28"));
    assert_eq!(fs::read(&path).unwrap(), jpg);
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn list_disks_and_image_disk_cli() {
    let listed = Command::new(env!("CARGO_BIN_EXE_rainy-recover")).arg("--list-disks").output().unwrap();
    assert!(listed.status.success(), "{listed:?}");
    let text = String::from_utf8_lossy(&listed.stdout);
    assert!(text.starts_with("disk_number\tdevice_path\tsize_bytes\tsector_bytes\tbus_type\tremovable\tread_only\toffline\tmodel\tdrive_letters"), "{text}");
    for line in text.lines().skip(1) {
        assert_eq!(line.split('\t').count(), 10, "{line}");
    }

    let dir = std::env::temp_dir().join(format!("rainy-image-disk-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let src = dir.join("source.img");
    let dest = dir.join("clone.img");
    let map = dir.join("clone.map");
    let data: Vec<u8> = (0..4096).map(|i| (i % 173) as u8).collect();
    fs::write(&src, &data).unwrap();
    let imaged = Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
        .args(["--image-disk", src.to_str().unwrap(), dest.to_str().unwrap(), "--mapfile", map.to_str().unwrap(), "--sector", "512"])
        .output().unwrap();
    assert!(imaged.status.success(), "{imaged:?}");
    assert_eq!(fs::read(&dest).unwrap(), data);
    assert_eq!(fs::read(&src).unwrap(), data);
    let map_text = fs::read_to_string(&map).unwrap();
    assert!(map_text.contains('+'), "{map_text}");
    let resumed = Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
        .args(["--image-disk", src.to_str().unwrap(), dest.to_str().unwrap(), "--mapfile", map.to_str().unwrap()])
        .output().unwrap();
    assert!(resumed.status.success(), "{resumed:?}");
    assert_eq!(fs::read(&dest).unwrap(), data);
    let orphan = dir.join("orphan.img");
    fs::write(&orphan, b"partial").unwrap();
    let again = Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
        .args(["--image-disk", src.to_str().unwrap(), orphan.to_str().unwrap()])
        .output().unwrap();
    assert!(!again.status.success());
    let alias = Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
        .args(["--image-disk", src.to_str().unwrap(), src.to_str().unwrap()])
        .output().unwrap();
    assert!(!alias.status.success());
    assert_eq!(fs::read(&src).unwrap(), data);
    let scan = Command::new(env!("CARGO_BIN_EXE_rainy-recover")).arg(&src).output().unwrap();
    assert!(scan.status.success(), "{scan:?}");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn physical_path_open_errors_are_actionable() {
    let missing = if cfg!(windows) { r"\\.\PhysicalDrive31" } else { "/dev/rainy-missing-disk" };
    let out = Command::new(env!("CARGO_BIN_EXE_rainy-recover")).args(["--partitions", missing]).output().unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.is_empty());
}

#[test]
fn fat32_deleted_preserves_parent_and_filters_extension() {
    use std::io::{Seek, SeekFrom, Write};
    let path = std::env::temp_dir().join(format!("rainy-fat-{}.img", std::process::id()));
    let mut f = fs::File::create_new(&path).unwrap();
    f.set_len(70000 * 512).unwrap();
    let mut boot = [0u8; 512];
    boot[11..13].copy_from_slice(&512u16.to_le_bytes());
    boot[13] = 1;
    boot[14] = 32;
    boot[16] = 2;
    boot[32..36].copy_from_slice(&70000u32.to_le_bytes());
    boot[36..40].copy_from_slice(&600u32.to_le_bytes());
    boot[44] = 2;
    boot[510..].copy_from_slice(&[0x55, 0xaa]);
    f.write_all(&boot).unwrap();
    let data = 1232 * 512;
    f.seek(SeekFrom::Start(data)).unwrap();
    let mut root = [0u8; 512];
    root[..11].copy_from_slice(b"DCIM       ");
    root[11] = 16;
    root[26] = 3;
    f.write_all(&root).unwrap();
    let mut sub = [0u8; 512];
    sub[..11].copy_from_slice(b"\xe5HOTO   JPG");
    sub[11] = 32;
    sub[26] = 5;
    sub[28] = 40;
    sub[32..43].copy_from_slice(b"\xe5EPORT  PDF");
    sub[43] = 32;
    f.write_all(&sub).unwrap();
    drop(f);
    let run = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
        .arg("--fat32-deleted").args(args).arg(&path).output().unwrap();
    let all = run(&[]);
    assert!(all.status.success());
    let text = String::from_utf8(all.stdout).unwrap();
    assert!(text.contains("JPG\t/DCIM/\t?HOTO.JPG\t40\t631296\t5"));
    assert!(text.contains("PDF\t/DCIM/\t?EPORT.PDF"));
    let filtered = run(&["jpg"]);
    assert!(filtered.status.success());
    assert_eq!(String::from_utf8(filtered.stdout).unwrap().lines().count(), 2);
    assert!(!run(&["bad-ext"]).status.success());
    let mut f = fs::OpenOptions::new().write(true).open(&path).unwrap();
    f.seek(SeekFrom::Start(data + 26)).unwrap();
    f.write_all(&[2]).unwrap();
    drop(f);
    assert!(!run(&[]).status.success());
    fs::remove_file(path).unwrap();
}

#[test]
fn fragmented_fat32_image() {
    use std::io::{Seek,SeekFrom,Write};
    let path=std::env::temp_dir().join(format!("rainy-chain-{}.img",std::process::id()));
    let mut f=fs::File::create_new(&path).unwrap();
    f.set_len(70000*512).unwrap();
    let mut boot=[0u8;512];
    boot[11..13].copy_from_slice(&512u16.to_le_bytes());
    boot[13]=1;boot[14]=32;boot[16]=2;boot[44]=2;
    boot[32..36].copy_from_slice(&70000u32.to_le_bytes());
    boot[36..40].copy_from_slice(&600u32.to_le_bytes());
    boot[510..].copy_from_slice(&[85,170]);
    f.write_all(&boot).unwrap();
    let root=1232*512u64;
    let mut entry=[0;32];entry[..11].copy_from_slice(b"\xe5HOTO   JPG");entry[26]=8;
    entry[28..].copy_from_slice(&600u32.to_le_bytes());
    f.seek(SeekFrom::Start(root)).unwrap();f.write_all(&entry).unwrap();
    let mut jpeg=vec![255,216,255,192,0,11,8,0,1,0,1,1,1,17,0,255,218,0,8,1,1,0,0,63,0];
    jpeg.resize(598,42);jpeg.extend_from_slice(&[255,217]);
    for (pos,data) in [(root+6*512,&jpeg[..512]),(root+512,&jpeg[512..])] {
        f.seek(SeekFrom::Start(pos)).unwrap();f.write_all(data).unwrap();
    }
    drop(f);
    let run=||Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
        .args(["--fat-chain",&root.to_string(),"CHECK"]).arg(&path).output().unwrap();
    let link=|copy:u64,cluster:u64,value:u32|{
        let mut file=fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.seek(SeekFrom::Start((32+600*copy)*512+cluster*4)).unwrap();
        file.write_all(&value.to_le_bytes()).unwrap();
    };
    assert!(!run().status.success());
    for i in 0..2 {link(i,8,3);link(i,3,0x0fffffff);}
    let result=run();
    assert!(result.status.success(),"{result:?}");
    assert!(String::from_utf8(result.stdout).unwrap().contains("assembled\tJPEG\t600"));
    link(1,8,4);assert!(!run().status.success());
    for n in [8,0,0x0ffffff7,0x0fffffff,2,70001] {
        for i in 0..2 {link(i,8,n);}
        assert!(!run().status.success());
    }
    fs::remove_file(path).unwrap();
}

fn ntfs_fixup(b: &mut [u8]) {
    b[..4].copy_from_slice(b"FILE");
    b[4] = 48; b[6] = 2; b[16] = 1; b[20] = 56;
    b[48] = 42; b[510] = 42;
}

fn ntfs_name_attr(a: &mut [u8], name: &str, parent: u8) -> usize {
    a[0] = 0x30; a[4] = 128; a[16] = 66 + 2 * name.len() as u8; a[20] = 24;
    a[24] = parent; a[30] = 1; a[88] = name.len() as u8;
    for (i, v) in name.bytes().enumerate() { a[90 + i * 2] = v; }
    128
}

fn ntfs_resident_data(a: &mut [u8], data: &[u8]) -> usize {
    let len = (24 + data.len() + 7) & !7;
    a[0] = 0x80; a[4] = len as u8; a[16] = data.len() as u8; a[20] = 24;
    a[24..24 + data.len()].copy_from_slice(data);
    len
}

fn ntfs_nonres_data(a: &mut [u8], lcn: u8, clusters: u8, size: u16) -> usize {
    a[0] = 0x80; a[4] = 72; a[8] = 1; a[24] = clusters - 1; a[32] = 64;
    a[40..42].copy_from_slice(&(u16::from(clusters) * 512).to_le_bytes());
    a[48..50].copy_from_slice(&size.to_le_bytes());
    a[56..58].copy_from_slice(&size.to_le_bytes());
    a[64..68].copy_from_slice(&[0x11, clusters, lcn, 0]);
    72
}

fn build_ntfs() -> Vec<u8> {
    let mut img = vec![0u8; 32 * 512];
    img[3..11].copy_from_slice(b"NTFS    ");
    img[12] = 2; img[13] = 1; img[40] = 32; img[48] = 4; img[64] = 1;
    img[510] = 85; img[511] = 170;
    {
        let b = &mut img[4 * 512..5 * 512];
        ntfs_fixup(b); b[22] = 1;
        let a = &mut b[56..];
        a[0] = 128; a[4] = 72; a[8] = 1; a[24] = 11; a[32] = 64;
        a[40..42].copy_from_slice(&6144u16.to_le_bytes());
        a[48..50].copy_from_slice(&6144u16.to_le_bytes());
        a[56..58].copy_from_slice(&6144u16.to_le_bytes());
        a[64..68].copy_from_slice(&[0x11, 12, 4, 0]);
        a[72..76].fill(255);
        b[24..28].copy_from_slice(&132u32.to_le_bytes());
    }
    {
        let b = &mut img[9 * 512..10 * 512];
        ntfs_fixup(b); b[22] = 3;
        let used = ntfs_name_attr(&mut b[56..], ".", 5);
        b[56 + used..60 + used].fill(255);
        b[24..28].copy_from_slice(&(60 + used as u32).to_le_bytes());
    }
    {
        let b = &mut img[10 * 512..11 * 512];
        ntfs_fixup(b); b[22] = 1;
        let a = &mut b[56..];
        let n = ntfs_resident_data(a, &[0u8; 8]);
        a[n..n + 4].fill(255);
        b[24..28].copy_from_slice(&(60 + n as u32).to_le_bytes());
    }
    {
        let b = &mut img[11 * 512..12 * 512];
        ntfs_fixup(b); b[22] = 0;
        let n1 = ntfs_name_attr(&mut b[56..], "note.TXT", 5);
        let n2 = ntfs_resident_data(&mut b[56 + n1..], b"hello");
        b[56 + n1 + n2..60 + n1 + n2].fill(255);
        b[24..28].copy_from_slice(&(60 + n1 as u32 + n2 as u32).to_le_bytes());
    }
    {
        let b = &mut img[12 * 512..13 * 512];
        ntfs_fixup(b); b[22] = 0;
        let n1 = ntfs_name_attr(&mut b[56..], "blob.BIN", 5);
        let n2 = ntfs_nonres_data(&mut b[56 + n1..], 20, 1, 20);
        b[56 + n1 + n2..60 + n1 + n2].fill(255);
        b[24..28].copy_from_slice(&(60 + n1 as u32 + n2 as u32).to_le_bytes());
    }
    img[20 * 512..20 * 512 + 20].copy_from_slice(b"0123456789abcdefghij");
    {
        let b = &mut img[13 * 512..14 * 512];
        ntfs_fixup(b); b[22] = 0;
        let n1 = ntfs_name_attr(&mut b[56..], "list.DAT", 5);
        let a = &mut b[56 + n1..];
        a[0] = 0x20; a[4] = 56; a[16] = 32; a[20] = 24;
        a[24] = 0x80; a[28] = 32; a[40] = 10;
        a[56..60].fill(255);
        b[24..28].copy_from_slice(&(60 + n1 as u32 + 56).to_le_bytes());
    }
    {
        let b = &mut img[14 * 512..15 * 512];
        ntfs_fixup(b); b[22] = 0; b[32] = 9;
        let n = ntfs_nonres_data(&mut b[56..], 21, 1, 12);
        b[56 + n..60 + n].fill(255);
        b[24..28].copy_from_slice(&(60 + n as u32).to_le_bytes());
    }
    img[21 * 512..21 * 512 + 12].copy_from_slice(b"ATTRLISTDATA");
    img
}

fn exfat_set(b: &mut [u8], name: &str, cluster: u8, size: u16, contig: bool) {
    b[0] = 5; b[1] = 2; b[4] = 32;
    b[32] = 0x40; b[33] = if contig { 3 } else { 1 };
    b[35] = name.encode_utf16().count() as u8;
    b[40..42].copy_from_slice(&size.to_le_bytes());
    b[52] = cluster;
    b[56..58].copy_from_slice(&size.to_le_bytes());
    b[64] = 0x41;
    for (i, c) in name.encode_utf16().enumerate() {
        b[66 + 2 * i..68 + 2 * i].copy_from_slice(&c.to_le_bytes());
    }
    let mut sum = 0u16;
    for (j, &v) in b[..96].iter().enumerate() {
        if j != 2 && j != 3 {
            sum = sum.rotate_right(1).wrapping_add((if j % 32 == 0 { v | 128 } else { v }) as u16);
        }
    }
    b[2..4].copy_from_slice(&sum.to_le_bytes());
}

fn build_exfat() -> Vec<u8> {
    let mut img = vec![0u8; 40 * 512];
    img[3..11].copy_from_slice(b"EXFAT   ");
    img[72] = 40; img[80] = 24; img[84] = 1; img[88] = 25; img[92] = 15; img[96] = 2;
    img[108] = 9; img[110] = 1; img[510] = 85; img[511] = 170;
    img[24 * 512 + 8..24 * 512 + 12].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
    img[24 * 512 + 24..24 * 512 + 28].copy_from_slice(&7u32.to_le_bytes());
    img[24 * 512 + 28..24 * 512 + 32].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
    exfat_set(&mut img[25 * 512..], "keep.TXT", 4, 5, true);
    img[27 * 512..27 * 512 + 5].copy_from_slice(b"HELLO");
    exfat_set(&mut img[25 * 512 + 96..], "chain.BIN", 6, 600, false);
    img[29 * 512..30 * 512].fill(1);
    img[30 * 512..30 * 512 + 88].fill(2);
    img
}

fn mbr_wrap(volume: &[u8], start_lba: u32) -> Vec<u8> {
    let mut disk = vec![0u8; (start_lba as usize + volume.len() / 512 + 8) * 512];
    disk[510] = 0x55; disk[511] = 0xaa;
    disk[450] = 0x07;
    disk[454..458].copy_from_slice(&start_lba.to_le_bytes());
    disk[458..462].copy_from_slice(&(volume.len() as u32 / 512).to_le_bytes());
    let off = start_lba as usize * 512;
    disk[off..off + volume.len()].copy_from_slice(volume);
    disk
}

#[test]
fn partitions_and_volume_windows() {
    let dir = std::env::temp_dir().join(format!("rainy-part-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("disk.img");
    let volume = build_ntfs();
    fs::write(&path, mbr_wrap(&volume, 8)).unwrap();
    let run = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_rainy-recover")).args(args).arg(&path).output().unwrap();
    let parts = run(&["--partitions"]);
    assert!(parts.status.success(), "{parts:?}");
    let text = String::from_utf8(parts.stdout).unwrap();
    assert!(text.contains("1\tMBR\t07"));
    assert!(text.contains("\t4096\t"));
    assert!(!run(&["--deleted"]).status.success());
    let listed = run(&["--partition", "1", "--deleted"]);
    assert!(listed.status.success(), "{listed:?}");
    let listed = String::from_utf8(listed.stdout).unwrap();
    assert!(listed.contains("note.TXT"), "{listed}");
    assert!(listed.contains("blob.BIN"), "{listed}");
    assert!(listed.contains("list.DAT"), "{listed}");
    let recovered = run(&["--partition", "1", "--ntfs-recover", "8", "CHECK"]);
    assert!(recovered.status.success(), "{recovered:?}");
    assert!(String::from_utf8(recovered.stdout).unwrap().contains("recovered\tNTFS\tblob.BIN\t20\t"));
    let geo = run(&["--volume-offset", "4096", "--volume-length", "16384", "--geometry"]);
    assert!(geo.status.success(), "{geo:?}");
    assert!(String::from_utf8(geo.stdout).unwrap().contains("NTFS Some"));
    fs::write(&path, &volume).unwrap();
    assert!(run(&["--deleted"]).status.success());
    fs::remove_file(&path).unwrap();
    fs::remove_dir(&dir).unwrap();
}

#[test]
fn ntfs_deleted_resident_nonresident_and_attribute_list() {
    let path = std::env::temp_dir().join(format!("rainy-ntfs-{}.img", std::process::id()));
    fs::write(&path, build_ntfs()).unwrap();
    let run = |id: &str| Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
        .args(["--ntfs-recover", id, "CHECK"]).arg(&path).output().unwrap();
    for (id, name, size) in [("7", "note.TXT", "5"), ("8", "blob.BIN", "20"), ("9", "list.DAT", "12")] {
        let out = run(id);
        assert!(out.status.success(), "{id} {out:?}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains(&format!("recovered\tNTFS\t{name}\t{size}\t")), "{text}");
        assert!(text.contains("complete"));
    }
    assert!(!run("5").status.success());
    fs::remove_file(path).unwrap();
}

#[test]
fn exfat_deleted_contiguous_and_chained() {
    let path = std::env::temp_dir().join(format!("rainy-exfat-{}.img", std::process::id()));
    fs::write(&path, build_exfat()).unwrap();
    let listed = Command::new(env!("CARGO_BIN_EXE_rainy-recover")).args(["--deleted"]).arg(&path).output().unwrap();
    assert!(listed.status.success(), "{listed:?}");
    let text = String::from_utf8(listed.stdout).unwrap();
    assert!(text.contains("keep.TXT"), "{text}");
    assert!(text.contains("chain.BIN"), "{text}");
    let run = |cluster: &str| Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
        .args(["--exfat-recover", cluster, "CHECK"]).arg(&path).output().unwrap();
    let a = run("4");
    assert!(a.status.success(), "{a:?}");
    assert!(String::from_utf8(a.stdout).unwrap().contains("recovered\texFAT\tkeep.TXT\t5\t"));
    let b = run("6");
    assert!(b.status.success(), "{b:?}");
    assert!(String::from_utf8(b.stdout).unwrap().contains("recovered\texFAT\tchain.BIN\t600\t"));
    fs::remove_file(path).unwrap();
}

#[test]
fn gpt_disk_lists_named_partition() {
    let path = std::env::temp_dir().join(format!("rainy-gpt-{}.img", std::process::id()));
    let mut img = vec![0u8; 128 * 512];
    img[510] = 0x55; img[511] = 0xaa;
    img[450] = 0xee; img[454] = 1; img[458] = 127;
    let mut entries = vec![0u8; 128 * 128];
    entries[0] = 0xa2; entries[1] = 0xa0; entries[2] = 0xd0; entries[3] = 0xeb;
    entries[32] = 8; entries[40] = 15;
    for (i, c) in "DATA".encode_utf16().enumerate() {
        entries[56 + i * 2] = c as u8;
    }
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 { crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 }; }
        }
        !crc
    }
    let array_crc = crc32(&entries);
    img[2 * 512..2 * 512 + entries.len()].copy_from_slice(&entries);
    img[95 * 512..95 * 512 + entries.len()].copy_from_slice(&entries);
    let mut header = vec![0u8; 92];
    header[..8].copy_from_slice(b"EFI PART");
    header[12] = 92; header[24] = 1; header[32] = 127; header[40] = 8; header[48] = 94;
    header[72] = 2; header[80] = 128; header[84] = 128;
    header[88..92].copy_from_slice(&array_crc.to_le_bytes());
    let crc = crc32(&header);
    header[16..20].copy_from_slice(&crc.to_le_bytes());
    img[512..512 + 92].copy_from_slice(&header);
    header[24] = 127; header[32] = 1; header[72] = 95; header[16..20].fill(0);
    let crc = crc32(&header);
    header[16..20].copy_from_slice(&crc.to_le_bytes());
    img[127 * 512..127 * 512 + 92].copy_from_slice(&header);
    fs::write(&path, img).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_rainy-recover")).args(["--partitions"]).arg(&path).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("GPT"));
    assert!(text.contains("DATA"));
    fs::remove_file(path).unwrap();
}
