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

pub fn deleted_album(bytes: &[u8]) -> Vec<u8> {
    assert!(bytes.len() <= 13 * 512);
    let mut img = vec![0u8; 40 * 512];
    img[3..11].copy_from_slice(b"EXFAT   ");
    img[72] = 40; img[80] = 24; img[84] = 1; img[88] = 25; img[92] = 15; img[96] = 2;
    img[108] = 9; img[110] = 1; img[510] = 85; img[511] = 170;
    img[24 * 512 + 8..24 * 512 + 12].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
    // deleted folder at root, cluster 3, size 512
    exfat_set(&mut img[25 * 512..], true, false, "Album", 3, 512);
    // deleted file inside deleted folder, cluster 4
    exfat_set(&mut img[26 * 512..], false, false, "shot.JPG", 4, bytes.len() as u16);
    img[27 * 512..27 * 512 + bytes.len()].copy_from_slice(bytes);
    img
}
