use std::{fs, process::Command};

fn engine() -> Command {
    Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn ntfs_fixup(b: &mut [u8]) {
    b[..4].copy_from_slice(b"FILE");
    b[4] = 48;
    b[6] = 2;
    b[16] = 1;
    b[20] = 56;
    b[48] = 42;
    b[510] = 42;
}

fn ntfs_name_attr(a: &mut [u8], name: &str, parent: u8) -> usize {
    a[0] = 0x30;
    a[4] = 128;
    a[16] = 66 + 2 * name.len() as u8;
    a[20] = 24;
    a[24] = parent;
    a[30] = 1;
    a[88] = name.len() as u8;
    for (i, v) in name.encode_utf16().enumerate() {
        a[90 + i * 2..92 + i * 2].copy_from_slice(&v.to_le_bytes());
    }
    128
}

fn ntfs_deleted_photo() -> Vec<u8> {
    let mut img = vec![0u8; 32 * 512];
    img[3..11].copy_from_slice(b"NTFS    ");
    img[12] = 2;
    img[13] = 1;
    img[40] = 32;
    img[48] = 4;
    img[64] = 1;
    img[510] = 85;
    img[511] = 170;
    {
        let b = &mut img[4 * 512..5 * 512];
        ntfs_fixup(b);
        b[22] = 1;
        let a = &mut b[56..];
        a[0] = 128;
        a[4] = 72;
        a[8] = 1;
        a[24] = 11;
        a[32] = 64;
        a[40..42].copy_from_slice(&6144u16.to_le_bytes());
        a[48..50].copy_from_slice(&6144u16.to_le_bytes());
        a[56..58].copy_from_slice(&6144u16.to_le_bytes());
        a[64..68].copy_from_slice(&[0x11, 12, 4, 0]);
        a[72..76].fill(255);
        b[24..28].copy_from_slice(&132u32.to_le_bytes());
    }
    {
        let b = &mut img[9 * 512..10 * 512];
        ntfs_fixup(b);
        b[22] = 3;
        let used = ntfs_name_attr(&mut b[56..], ".", 5);
        b[56 + used..60 + used].fill(255);
        b[24..28].copy_from_slice(&(60 + used as u32).to_le_bytes());
    }
    {
        let b = &mut img[12 * 512..13 * 512];
        ntfs_fixup(b);
        b[22] = 0;
        let n1 = ntfs_name_attr(&mut b[56..], "photo.jpg", 5);
        b[56 + n1..60 + n1].fill(255);
        b[24..28].copy_from_slice(&(60 + n1 as u32).to_le_bytes());
    }
    img
}

fn fat32_boot(img: &mut [u8]) {
    img[11..13].copy_from_slice(&512u16.to_le_bytes());
    img[13] = 1;
    img[14] = 32;
    img[16] = 2;
    img[44] = 2;
    img[32..36].copy_from_slice(&70000u32.to_le_bytes());
    img[36..40].copy_from_slice(&600u32.to_le_bytes());
    img[82..90].copy_from_slice(b"FAT32   ");
    img[510] = 0x55;
    img[511] = 0xaa;
}

fn fat32_deleted_photo() -> Vec<u8> {
    let mut img = vec![0u8; 70000 * 512];
    fat32_boot(&mut img);
    let root = 1232 * 512;
    img[root] = 0xe5;
    img[root + 1..root + 11].copy_from_slice(b"HOTO   JPG");
    img[root + 11] = 0x20;
    img[root + 26] = 5;
    img[root + 28] = 12;
    img
}

fn gpt_two(ntfs: &[u8], fat: &[u8]) -> Vec<u8> {
    let ntfs_start = 34u32;
    let ntfs_sectors = (ntfs.len() / 512) as u32;
    let fat_start = ntfs_start + ntfs_sectors;
    let fat_sectors = (fat.len() / 512) as u32;
    let last_usable = fat_start + fat_sectors - 1;
    let last = last_usable + 33;
    let mut img = vec![0u8; (last as usize + 1) * 512];
    img[510] = 0x55;
    img[511] = 0xaa;
    img[450] = 0xee;
    img[454] = 1;
    img[458..462].copy_from_slice(&(last - 1).to_le_bytes());
    let mut entries = vec![0u8; 128 * 128];
    // Microsoft basic data GUID
    entries[0] = 0xa2;
    entries[1] = 0xa0;
    entries[2] = 0xd0;
    entries[3] = 0xeb;
    entries[16] = 0xa2;
    entries[17] = 0xa0;
    entries[18] = 0xd0;
    entries[19] = 0xeb;
    entries[32..40].copy_from_slice(&(ntfs_start as u64).to_le_bytes());
    entries[40..48].copy_from_slice(&((ntfs_start + ntfs_sectors - 1) as u64).to_le_bytes());
    for (i, c) in "NTFSVOL".encode_utf16().enumerate() {
        entries[56 + i * 2] = c as u8;
    }
    let fat_entry = 128;
    entries[fat_entry] = 0xa2;
    entries[fat_entry + 1] = 0xa0;
    entries[fat_entry + 2] = 0xd0;
    entries[fat_entry + 3] = 0xeb;
    entries[fat_entry + 16] = 0xa2;
    entries[fat_entry + 17] = 0xa0;
    entries[fat_entry + 18] = 0xd0;
    entries[fat_entry + 19] = 0xeb;
    entries[fat_entry + 32..fat_entry + 40].copy_from_slice(&(fat_start as u64).to_le_bytes());
    entries[fat_entry + 40..fat_entry + 48]
        .copy_from_slice(&((fat_start + fat_sectors - 1) as u64).to_le_bytes());
    for (i, c) in "FATVOL".encode_utf16().enumerate() {
        entries[fat_entry + 56 + i * 2] = c as u8;
    }
    let array_crc = crc32(&entries);
    img[2 * 512..2 * 512 + entries.len()].copy_from_slice(&entries);
    let backup_entries = last - 32;
    img[backup_entries as usize * 512..backup_entries as usize * 512 + entries.len()]
        .copy_from_slice(&entries);
    let mut header = vec![0u8; 92];
    header[..8].copy_from_slice(b"EFI PART");
    header[12] = 92;
    header[24] = 1;
    header[32..40].copy_from_slice(&(last as u64).to_le_bytes());
    header[40..48].copy_from_slice(&8u64.to_le_bytes());
    header[48..56].copy_from_slice(&(last_usable as u64).to_le_bytes());
    header[72] = 2;
    header[80] = 128;
    header[84] = 128;
    header[88..92].copy_from_slice(&array_crc.to_le_bytes());
    let crc = crc32(&header);
    header[16..20].copy_from_slice(&crc.to_le_bytes());
    img[512..512 + 92].copy_from_slice(&header);
    header[24..32].copy_from_slice(&(last as u64).to_le_bytes());
    header[32..40].copy_from_slice(&1u64.to_le_bytes());
    header[72..80].copy_from_slice(&(backup_entries as u64).to_le_bytes());
    header[16..20].fill(0);
    let crc = crc32(&header);
    header[16..20].copy_from_slice(&crc.to_le_bytes());
    img[last as usize * 512..last as usize * 512 + 92].copy_from_slice(&header);
    let ntfs_off = ntfs_start as usize * 512;
    img[ntfs_off..ntfs_off + ntfs.len()].copy_from_slice(ntfs);
    let fat_off = fat_start as usize * 512;
    img[fat_off..fat_off + fat.len()].copy_from_slice(fat);
    img
}

fn geometry_kind(text: &str) -> Option<&'static str> {
    let fat = text.lines().any(|l| l.starts_with("FAT32 Some"));
    let exfat = text.lines().any(|l| l.starts_with("exFAT Some"));
    let ntfs = text.lines().any(|l| l.starts_with("NTFS Some"));
    let ext4 = text.lines().any(|l| l.starts_with("ext4 Some"));
    match (ntfs, exfat, fat, ext4) {
        (true, _, _, _) => Some("ntfs"),
        (_, true, _, _) => Some("exfat"),
        (_, _, true, _) => Some("fat32"),
        (_, _, _, true) => Some("ext4"),
        _ => None,
    }
}

#[test]
fn gpt_ntfs_and_fat32_deleted_files_are_found_without_manual_partition_choice() {
    let dir = std::env::temp_dir().join(format!("rainy-auto-gpt-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("disk.img");
    fs::write(&path, gpt_two(&ntfs_deleted_photo(), &fat32_deleted_photo())).unwrap();

    let whole = engine().args(["--deleted"]).arg(&path).output().unwrap();
    let whole_text = String::from_utf8_lossy(&whole.stdout);
    assert!(
        !whole_text.contains("photo.jpg"),
        "whole-disk offset 0 must not be treated as NTFS: {whole_text}"
    );

    let parts = engine().args(["--partitions"]).arg(&path).output().unwrap();
    assert!(parts.status.success(), "{parts:?}");
    let part_text = String::from_utf8(parts.stdout).unwrap();
    assert!(part_text.contains("GPT"), "{part_text}");

    let mut found_ntfs = false;
    let mut found_fat = false;
    for line in part_text.lines().skip(1) {
        let cols: Vec<_> = line.split('\t').collect();
        if cols.len() < 8 {
            continue;
        }
        let index = cols[0];
        let geo = engine()
            .args(["--partition", index, "--geometry"])
            .arg(&path)
            .output()
            .unwrap();
        assert!(geo.status.success(), "{geo:?}");
        let geo_text = String::from_utf8(geo.stdout).unwrap();
        match geometry_kind(&geo_text) {
            Some("ntfs") | Some("exfat") => {
                let listed = engine()
                    .args(["--partition", index, "--deleted"])
                    .arg(&path)
                    .output()
                    .unwrap();
                assert!(listed.status.success(), "{listed:?}");
                let text = String::from_utf8(listed.stdout).unwrap();
                if text.contains("photo.jpg") {
                    found_ntfs = true;
                }
            }
            Some("fat32") => {
                let listed = engine()
                    .args(["--partition", index, "--fat32-deleted"])
                    .arg(&path)
                    .output()
                    .unwrap();
                assert!(listed.status.success(), "{listed:?}");
                let text = String::from_utf8(listed.stdout).unwrap();
                if text.contains("HOTO.JPG") || text.contains("?HOTO.JPG") || text.contains("PHOTO.JPG")
                {
                    found_fat = true;
                }
            }
            Some("ext4") => {
                let listed = engine()
                    .args(["--partition", index, "--ext4-deleted"])
                    .arg(&path)
                    .output()
                    .unwrap();
                let _ = listed;
            }
            _ => {}
        }
    }
    assert!(found_ntfs, "NTFS deleted photo.jpg was not auto-discovered\n{part_text}");
    assert!(found_fat, "FAT32 deleted PHOTO.JPG was not auto-discovered\n{part_text}");
    let _ = fs::remove_dir_all(dir);
}
