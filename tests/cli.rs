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
    assert!(ok(&["--inspect", "pdf"]).contains("eof: true"));
    assert!(ok(&["--preview", "1", "3"]).contains("PDF"));
    assert!(!run(&["--preview", "18446744073709551615", "2"]).status.success());
    assert!(!run(&["--verify", "JPEG", "0"]).status.success());
    assert_eq!(fs::read(&path).unwrap().as_slice(), pdf);
    let mut volume = vec![0u8; 2048];
    for i in [0, 4, 32] { volume[1024 + i] = 1; }
    volume[1080..1082].copy_from_slice(&[0x53, 0xef]);
    fs::write(&path, volume).unwrap();
    assert!(ok(&["--geometry"]).contains("ext4 Some"));
    let jpg = [0u8,255,216,255,192,0,11,8,0,1,0,1,1,1,17,0,255,218,0,8,1,1,0,0,63,0,42,255,217];
    fs::write(&path, jpg).unwrap();
    assert!(ok(&["--verify", "JPEG", "1"]).contains("readable\t1\tJPEG\t28"));
    assert_eq!(fs::read(&path).unwrap(), jpg);
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
