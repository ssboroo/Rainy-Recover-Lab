use std::{fs, io::Cursor, process::Command};

fn run(args: &[&str], image: &std::path::Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_rainy-recover")).args(args).arg(image).output().unwrap()
}

fn write_u16(b: &mut [u8], i: usize, v: u16) { b[i..i+2].copy_from_slice(&v.to_le_bytes()); }
fn write_u32(b: &mut [u8], i: usize, v: u32) { b[i..i+4].copy_from_slice(&v.to_le_bytes()); }

fn ext4_dirent(block: &mut [u8], off: usize, inode: u32, rec_len: u16, name: &str, ftype: u8) {
    write_u32(block, off, inode);
    write_u16(block, off + 4, rec_len);
    block[off + 6] = name.len() as u8;
    block[off + 7] = ftype;
    block[off + 8..off + 8 + name.len()].copy_from_slice(name.as_bytes());
}

fn ext4_inode(img: &mut [u8], table: usize, ino: usize, mode: u16, size: u32, dtime: u32, links: u16, flags: u32, block: u32, extent: bool) {
    let off = table + (ino - 1) * 128;
    write_u16(img, off, mode);
    write_u32(img, off + 4, size);
    write_u32(img, off + 20, dtime);
    write_u16(img, off + 26, links);
    write_u32(img, off + 32, flags);
    if extent {
        img[off + 40] = 0x0a; img[off + 41] = 0xf3;
        write_u16(img, off + 42, 1);
        write_u16(img, off + 44, 4);
        write_u16(img, off + 56, 1); // one block
        write_u32(img, off + 60, block);
    } else {
        write_u32(img, off + 40, block);
    }
}

fn build_ext4(extent_file: bool, indirect: bool) -> (Vec<u8>, u32, Vec<u8>) {
    let bs = 1024usize;
    let blocks = 64usize;
    let mut img = vec![0u8; blocks * bs];
    let sb = 1024;
    write_u32(&mut img, sb, 32); // inodes
    write_u32(&mut img, sb + 4, blocks as u32);
    write_u32(&mut img, sb + 20, 1); // first data block
    write_u32(&mut img, sb + 24, 0); // 1024-byte blocks
    write_u32(&mut img, sb + 32, 64); // blocks per group
    write_u32(&mut img, sb + 40, 32); // inodes per group
    img[sb + 56] = 0x53; img[sb + 57] = 0xef;
    write_u32(&mut img, sb + 76, 1);
    write_u16(&mut img, sb + 88, 128);
    write_u32(&mut img, sb + 84, 11);
    // group descriptor at block 2
    let gd = 2 * bs;
    write_u32(&mut img, gd, 3); // block bitmap
    write_u32(&mut img, gd + 4, 4); // inode bitmap
    write_u32(&mut img, gd + 8, 5); // inode table
    let table = 5 * bs;
    // bitmaps: mark metadata used, leave file data free after deletion
    img[3 * bs + 0] = 0xff;
    img[3 * bs + 1] = 0x03;
    img[4 * bs + 0] = 0xff;
    img[4 * bs + 1] = 0x0f;
    // root directory inode 2, classic one block at 10
    ext4_inode(&mut img, table, 2, 0x41ed, 1024, 0, 2, 0, 10, false);
    let payload = b"EXT4-DELETED-BYTES-OK".to_vec();
    let file_block = 12u32;
    let ino = 12usize;
    if indirect {
        // 13 blocks: 12 direct + 1 indirect
        let mut data = vec![0u8; 13 * bs];
        for (i, chunk) in data.chunks_mut(bs).enumerate() {
            chunk.fill(b'A' + (i as u8 % 26));
        }
        data[..payload.len()].copy_from_slice(&payload);
        for i in 0..12 {
            write_u32(&mut img, table + (ino - 1) * 128 + 40 + i * 4, 13 + i as u32);
            let dst = (13 + i) * bs;
            img[dst..dst + bs].copy_from_slice(&data[i * bs..(i + 1) * bs]);
        }
        write_u32(&mut img, table + (ino - 1) * 128 + 40 + 48, 25); // single indirect
        write_u32(&mut img, 25 * bs, 26);
        img[26 * bs..26 * bs + bs].copy_from_slice(&data[12 * bs..]);
        ext4_inode(&mut img, table, ino, 0x81a4, data.len() as u32, 1_700_000_000, 0, 0, 0, false);
        // rewrite block pointers after ext4_inode cleared? ext4_inode with block 0 overwrote first pointer.
        for i in 0..12 {
            write_u32(&mut img, table + (ino - 1) * 128 + 40 + i * 4, 13 + i as u32);
        }
        write_u32(&mut img, table + (ino - 1) * 128 + 40 + 48, 25);
        write_u16(&mut img, table + (ino - 1) * 128 + 26, 0);
        write_u32(&mut img, table + (ino - 1) * 128 + 20, 1_700_000_000);
        write_u32(&mut img, table + (ino - 1) * 128 + 4, data.len() as u32);
        let dir = &mut img[10 * bs..11 * bs];
        ext4_dirent(dir, 0, 2, 12, ".", 2);
        ext4_dirent(dir, 12, 2, 12, "..", 2);
        ext4_dirent(dir, 24, ino as u32, 1000, "indirect.bin", 1);
        return (img, ino as u32, data);
    }
    ext4_inode(&mut img, table, ino, 0x81a4, payload.len() as u32, 1_700_000_001, 0, if extent_file { 0x80000 } else { 0 }, file_block, extent_file);
    img[file_block as usize * bs..file_block as usize * bs + payload.len()].copy_from_slice(&payload);
    let dir = &mut img[10 * bs..11 * bs];
    ext4_dirent(dir, 0, 2, 12, ".", 2);
    ext4_dirent(dir, 12, 2, 12, "..", 2);
    // live slot covering deleted name in slack
    ext4_dirent(dir, 24, 13, 24, "keep.txt", 1);
    ext4_dirent(dir, 48, ino as u32, 976, if extent_file { "extent.txt" } else { "direct.txt" }, 1);
    // merge deleted entry into keep.txt rec_len
    write_u16(dir, 28, 1000);
    write_u32(dir, 48, ino as u32);
    (img, ino as u32, payload)
}

fn mbr_wrap(volume: &[u8], start_lba: u32) -> Vec<u8> {
    let mut disk = vec![0u8; (start_lba as usize + volume.len() / 512 + 8) * 512];
    disk[510] = 0x55; disk[511] = 0xaa;
    disk[450] = 0x83;
    disk[454..458].copy_from_slice(&start_lba.to_le_bytes());
    disk[458..462].copy_from_slice(&(volume.len() as u32 / 512).to_le_bytes());
    let off = start_lba as usize * 512;
    disk[off..off + volume.len()].copy_from_slice(volume);
    disk
}

fn gpt_wrap(volume: &[u8]) -> Vec<u8> {
    let start_lba = 8u32;
    let vol_sectors = (volume.len() / 512) as u32;
    let last = start_lba + vol_sectors + 33;
    let mut img = vec![0u8; (last as usize + 1) * 512];
    img[510] = 0x55; img[511] = 0xaa;
    img[450] = 0xee; img[454] = 1;
    img[458..462].copy_from_slice(&(last - 1).to_le_bytes());
    let mut entries = vec![0u8; 128 * 128];
    entries[0] = 0xa2; entries[1] = 0xa0; entries[2] = 0xd0; entries[3] = 0xeb;
    entries[32..40].copy_from_slice(&(start_lba as u64).to_le_bytes());
    entries[40..48].copy_from_slice(&((start_lba + vol_sectors - 1) as u64).to_le_bytes());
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
    let backup_entries = last - 33;
    img[backup_entries as usize * 512..backup_entries as usize * 512 + entries.len()].copy_from_slice(&entries);
    let mut header = vec![0u8; 92];
    header[..8].copy_from_slice(b"EFI PART");
    header[12] = 92; header[24] = 1;
    header[32..40].copy_from_slice(&(last as u64).to_le_bytes());
    header[40..48].copy_from_slice(&8u64.to_le_bytes());
    header[48..56].copy_from_slice(&((last - 3) as u64).to_le_bytes());
    header[72] = 2; header[80] = 128; header[84] = 128;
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
    let off = start_lba as usize * 512;
    img[off..off + volume.len()].copy_from_slice(volume);
    img
}

fn recover_bytes(img: &[u8], inode: u32) -> Vec<u8> {
    let dir = std::env::temp_dir().join(format!("rainy-ext4-{}-{}", std::process::id(), inode));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("vol.img");
    fs::write(&path, img).unwrap();
    let listed = run(&["--ext4-deleted"], &path);
    assert!(listed.status.success(), "{listed:?}");
    let text = String::from_utf8(listed.stdout).unwrap();
    assert!(text.contains(&format!("{inode}\t")), "{text}");
    let checked = Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
        .args(["--ext4-recover", &inode.to_string(), "CHECK"]).arg(&path).output().unwrap();
    assert!(checked.status.success(), "{checked:?}");
    // Reconstruct bytes through the library mapper for an exact comparison.
    let mut cursor = Cursor::new(img.to_vec());
    let (g, info, mapped, _, _) = {
        // Use CLI listing evidence plus direct reads of mapped blocks from the image.
        let _ = &mut cursor;
        rainy_recover::ext4::parse(&img[1024..2048], img.len() as u64).unwrap();
        ((), (), mapped_from_image(img, inode), (), ())
    };
    let _ = (g, info);
    fs::remove_file(&path).ok();
    fs::remove_dir(&dir).ok();
    mapped
}

fn mapped_from_image(img: &[u8], inode: u32) -> Vec<u8> {
    let g = rainy_recover::ext4::parse(&img[1024..2048], img.len() as u64).unwrap();
    let gd = rainy_recover::ext4::group_desc_offset(&g).unwrap() as usize;
    let desc = rainy_recover::ext4::parse_group_desc(&img[gd..gd + g.desc_size as usize], g.desc_size, g.incompat).unwrap();
    let groups = [desc];
    let off = rainy_recover::ext4::inode_offset(&g, &groups, inode as u64).unwrap() as usize;
    let raw = &img[off..off + g.inode_size as usize];
    let info = rainy_recover::ext4::parse_inode(raw).unwrap();
    let mapped = rainy_recover::ext4::map_inode(&info, g.blocks, g.block_size as usize, |n| {
        let start = n as usize * g.block_size as usize;
        Some(img[start..start + g.block_size as usize].to_vec())
    }).unwrap();
    let mut out = Vec::new();
    let mut left = info.size;
    for b in mapped {
        let take = left.min(g.block_size) as usize;
        if b.unwritten || b.physical.is_none() {
            out.extend(std::iter::repeat(0).take(take));
        } else {
            let start = b.physical.unwrap() as usize * g.block_size as usize;
            out.extend_from_slice(&img[start..start + take]);
        }
        left -= take as u64;
    }
    out
}

#[test]
fn ext4_extent_and_direct_deleted_recovery() {
    for extent in [true, false] {
        let (img, inode, payload) = build_ext4(extent, false);
        let bytes = recover_bytes(&img, inode);
        assert_eq!(bytes, payload, "extent={extent}");
        let dir = std::env::temp_dir().join(format!("rainy-ext4-part-{}-{extent}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("disk.img");
        fs::write(&path, mbr_wrap(&img, 8)).unwrap();
        let listed = Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
            .args(["--partition", "1", "--ext4-deleted"]).arg(&path).output().unwrap();
        assert!(listed.status.success(), "{listed:?}");
        let text = String::from_utf8(listed.stdout).unwrap();
        let name = if extent { "extent.txt" } else { "direct.txt" };
        assert!(text.contains(name), "{text}");
        let gpt = dir.join("gpt.img");
        fs::write(&gpt, gpt_wrap(&img)).unwrap();
        let listed = Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
            .args(["--partition", "1", "--ext4-recover", &inode.to_string(), "CHECK"]).arg(&gpt).output().unwrap();
        assert!(listed.status.success(), "{listed:?}");
        fs::remove_dir_all(&dir).ok();
    }
}

#[test]
fn ext4_indirect_deleted_recovery() {
    let (img, inode, payload) = build_ext4(false, true);
    assert_eq!(mapped_from_image(&img, inode), payload);
    let dir = std::env::temp_dir().join(format!("rainy-ext4-ind-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("vol.img");
    fs::write(&path, &img).unwrap();
    let checked = Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
        .args(["--ext4-recover", &inode.to_string(), "CHECK"]).arg(&path).output().unwrap();
    assert!(checked.status.success(), "{checked:?}");
    fs::remove_dir_all(&dir).ok();
}

fn fat32_boot(img: &mut [u8]) {
    img[11..13].copy_from_slice(&512u16.to_le_bytes());
    img[13] = 1; img[14] = 32; img[16] = 2; img[44] = 2;
    img[32..36].copy_from_slice(&70000u32.to_le_bytes());
    img[36..40].copy_from_slice(&600u32.to_le_bytes());
    img[510] = 0x55; img[511] = 0xaa;
}

fn fat_lfn(seq: u8, checksum: u8, text: &str, deleted: bool) -> [u8; 32] {
    let mut e = [0xffu8; 32];
    e[0] = if deleted { 0xe5 } else { seq };
    e[11] = 0x0f; e[13] = checksum;
    e[26] = 0; e[27] = 0;
    let units: Vec<u16> = text.encode_utf16().collect();
    let slots = [1usize, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
    for (i, slot) in slots.iter().enumerate() {
        let v = if i < units.len() { units[i] } else if i == units.len() { 0 } else { 0xffff };
        e[*slot..*slot + 2].copy_from_slice(&v.to_le_bytes());
    }
    e
}

#[test]
fn fat32_lfn_and_deleted_subdirectory() {
    let path = std::env::temp_dir().join(format!("rainy-fat-lfn-{}.img", std::process::id()));
    let mut img = vec![0u8; 70000 * 512];
    fat32_boot(&mut img);
    let root = 1232 * 512;
    // deleted directory LONGDIR -> cluster 4
    img[root] = 0xe5;
    img[root + 1..root + 12].copy_from_slice(b"ONGDIR     ");
    img[root + 11] = 0x10;
    img[root + 26] = 4;
    let dir = (1232 + 2) * 512; // cluster 4
    img[dir..dir + 11].copy_from_slice(b".          ");
    img[dir + 11] = 0x10; img[dir + 26] = 4;
    img[dir + 32..dir + 43].copy_from_slice(b"..         ");
    img[dir + 43] = 0x10; img[dir + 32 + 26] = 2;
    let short = *b"PHOTO   JPG";
    let sum = rainy_recover::fat32::lfn_checksum(&short);
    let lfn2 = fat_lfn(0x42, sum, "o.jpg", true);
    let lfn1 = fat_lfn(0x01, sum, "Vacation Phot", true);
    img[dir + 64..dir + 96].copy_from_slice(&lfn2);
    img[dir + 96..dir + 128].copy_from_slice(&lfn1);
    img[dir + 128] = 0xe5;
    img[dir + 129..dir + 139].copy_from_slice(b"HOTO   JPG");
    img[dir + 139] = 0x20;
    img[dir + 128 + 26] = 5;
    img[dir + 128 + 28] = 12;
    fs::write(&path, &img).unwrap();
    let listed = run(&["--fat32-deleted"], &path);
    assert!(listed.status.success(), "{listed:?}");
    let text = String::from_utf8(listed.stdout).unwrap();
    assert!(text.contains("Vacation Photo.jpg"), "{text}");
    assert!(text.contains("LONGDIR") || text.contains("?ONGDIR") || text.contains("ONGDIR"), "{text}");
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
    for (i, v) in name.encode_utf16().enumerate() {
        a[90 + i * 2..92 + i * 2].copy_from_slice(&v.to_le_bytes());
    }
    128
}

#[test]
fn ntfs_nested_deleted_path_and_usn_journal() {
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
        ntfs_fixup(b); b[22] = 2; // deleted directory Docs
        let used = ntfs_name_attr(&mut b[56..], "Docs", 5);
        b[56 + used..60 + used].fill(255);
        b[24..28].copy_from_slice(&(60 + used as u32).to_le_bytes());
    }
    {
        let b = &mut img[11 * 512..12 * 512];
        ntfs_fixup(b); b[22] = 2; // deleted directory Sub
        let used = ntfs_name_attr(&mut b[56..], "Sub", 6);
        b[56 + used..60 + used].fill(255);
        b[24..28].copy_from_slice(&(60 + used as u32).to_le_bytes());
    }
    {
        let b = &mut img[12 * 512..13 * 512];
        ntfs_fixup(b); b[22] = 0;
        let n1 = ntfs_name_attr(&mut b[56..], "photo.jpg", 7);
        b[56 + n1..60 + n1].fill(255);
        b[24..28].copy_from_slice(&(60 + n1 as u32).to_le_bytes());
    }
    {
        let b = &mut img[13 * 512..14 * 512];
        ntfs_fixup(b); b[22] = 0;
        let n1 = ntfs_name_attr(&mut b[56..], "lost.TXT", 99);
        b[56 + n1..60 + n1].fill(255);
        b[24..28].copy_from_slice(&(60 + n1 as u32).to_le_bytes());
    }
    {
        // $UsnJrnl with resident $J
        let b = &mut img[14 * 512..15 * 512];
        ntfs_fixup(b); b[22] = 1;
        let n1 = ntfs_name_attr(&mut b[56..], "$UsnJrnl", 5);
        let a = &mut b[56 + n1..];
        let name = "$J";
        let units: Vec<u16> = name.encode_utf16().collect();
        let rec_name = "gone.TXT";
        let rec_units: Vec<u16> = rec_name.encode_utf16().collect();
        let usn_len = 60 + rec_units.len() * 2;
        let usn_pad = (usn_len + 7) & !7;
        let value_len = usn_pad;
        let name_off = 24 + units.len() * 2;
        let value_off = (name_off + 7) & !7;
        let attr_len = (value_off + value_len + 7) & !7;
        a[0] = 0x80; a[4] = attr_len as u8; a[9] = units.len() as u8; a[10] = 24;
        a[16] = value_len as u8; a[20] = value_off as u8;
        for (i, u) in units.iter().enumerate() {
            a[24 + i * 2..26 + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        let j = &mut a[value_off..value_off + usn_pad];
        j[0..4].copy_from_slice(&(usn_len as u32).to_le_bytes());
        j[4] = 2; j[8] = 8; j[16] = 7; j[24] = 11;
        j[40..44].copy_from_slice(&0x0000_0200u32.to_le_bytes());
        j[56..58].copy_from_slice(&((rec_units.len() * 2) as u16).to_le_bytes());
        j[58] = 60;
        for (i, u) in rec_units.iter().enumerate() {
            j[60 + i * 2..62 + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        a[attr_len..attr_len + 4].fill(255);
        b[24..28].copy_from_slice(&(60 + n1 as u32 + attr_len as u32).to_le_bytes());
    }
    let path = std::env::temp_dir().join(format!("rainy-ntfs-path-{}.img", std::process::id()));
    fs::write(&path, &img).unwrap();
    let listed = run(&["--deleted"], &path);
    assert!(listed.status.success(), "{listed:?}");
    let text = String::from_utf8(listed.stdout).unwrap();
    assert!(text.contains("/Docs/Sub/") && text.contains("photo.jpg"), "{text}");
    assert!(text.contains("orphan/99/") && text.contains("lost.TXT"), "{text}");
    let journal = run(&["--ntfs-journal"], &path);
    assert!(journal.status.success(), "{journal:?}");
    let jtext = String::from_utf8(journal.stdout).unwrap();
    assert!(jtext.contains("gone.TXT") && jtext.contains("delete"), "{jtext}");
    fs::remove_file(path).unwrap();
}

fn exfat_set(b: &mut [u8], folder: bool, live: bool, name: &str, cluster: u8, size: u16) {
    let mark = if live { 128 } else { 0 };
    b[0] = 5 | mark; b[1] = 2; b[4] = if folder { 16 } else { 32 };
    b[32] = 64 | mark; b[33] = 3; b[35] = name.encode_utf16().count() as u8;
    b[40..48].copy_from_slice(&(size as u64).to_le_bytes());
    b[52] = cluster;
    b[56..64].copy_from_slice(&(size as u64).to_le_bytes());
    b[64] = 65 | mark;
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

#[test]
fn exfat_deleted_subdirectory_file() {
    let mut img = vec![0u8; 40 * 512];
    img[3..11].copy_from_slice(b"EXFAT   ");
    img[72] = 40; img[80] = 24; img[84] = 1; img[88] = 25; img[92] = 15; img[96] = 2;
    img[108] = 9; img[110] = 1; img[510] = 85; img[511] = 170;
    img[24 * 512 + 8..24 * 512 + 12].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
    // deleted folder at root, cluster 3, size 512
    exfat_set(&mut img[25 * 512..], true, false, "Album", 3, 512);
    // deleted file inside deleted folder, cluster 4
    exfat_set(&mut img[26 * 512..], false, false, "shot.JPG", 4, 5);
    img[27 * 512..27 * 512 + 5].copy_from_slice(b"HELLO");
    let path = std::env::temp_dir().join(format!("rainy-exfat-sub-{}.img", std::process::id()));
    fs::write(&path, &img).unwrap();
    let listed = run(&["--deleted"], &path);
    assert!(listed.status.success(), "{listed:?}");
    let text = String::from_utf8(listed.stdout).unwrap();
    assert!(text.contains("/Album/") && text.contains("shot.JPG"), "{text}");
    let recovered = Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
        .args(["--exfat-recover", "4", "CHECK"]).arg(&path).output().unwrap();
    assert!(recovered.status.success(), "{recovered:?}");
    assert!(String::from_utf8(recovered.stdout).unwrap().contains("recovered\texFAT\tshot.JPG\t5\t"));
    fs::remove_file(path).unwrap();
}
