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

pub fn build_ntfs() -> Vec<u8> {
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
