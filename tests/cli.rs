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
