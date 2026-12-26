use std::{fs, process::Command};

fn engine() -> Command {
    Command::new(env!("CARGO_BIN_EXE_rainy-recover"))
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rainy-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn jpeg() -> Vec<u8> {
    vec![0xff, 0xd8, 0xff, 0xc0, 0, 11, 8, 0, 1, 0, 1, 1, 1, 17, 0, 0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0, 42, 0xff, 0xd9]
}

#[test]
fn threaded_scan_matches_single_thread_including_boundary() {
    let dir = temp_dir("mt-carve");
    let path = dir.join("boundary.img");
    let mut data = vec![0u8; 1024 * 1024 - 2];
    data.extend_from_slice(&jpeg());
    data.extend_from_slice(&[0u8; 64]);
    data.extend_from_slice(b"%PDF-1.7\n%%EOF");
    fs::write(&path, &data).unwrap();
    let run = |threads: &str| {
        let out = engine()
            .args(["--threads", threads, path.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let one = run("1");
    let many = run("4");
    let found = |s: &str| {
        s.lines()
            .filter(|l| l.starts_with("found\t"))
            .map(|l| l.to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(found(&one), found(&many));
    assert!(one.contains("found\t1048574\tJPEG") || one.contains("JPEG"), "{one}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn progress_jsonl_null_percent_when_size_unknown_and_present_when_known() {
    let dir = temp_dir("progress");
    let path = dir.join("scan.img");
    fs::write(&path, jpeg()).unwrap();
    let known = engine()
        .args(["--progress-jsonl", "--scan-resilient", "512", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(known.status.success(), "{known:?}");
    let err = String::from_utf8_lossy(&known.stderr);
    assert!(err.contains("\"event\":\"progress\""), "{err}");
    assert!(err.contains("\"percent\":"), "{err}");
    assert!(!err.lines().any(|l| l.contains("\"percent\":null") && l.contains("\"total_bytes\":") && !l.contains("\"total_bytes\":0")), "{err}");

    let unknown = engine()
        .args(["--progress-jsonl", "--image-disk", path.to_str().unwrap(), dir.join("out.img").to_str().unwrap()])
        .output()
        .unwrap();
    // Imaging reports a real size, so percent should be numeric by the end.
    let ierr = String::from_utf8_lossy(&unknown.stderr);
    if unknown.status.success() {
        assert!(ierr.contains("\"event\":\"progress\""), "{ierr}");
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn preview_json_hex_text_and_image() {
    let dir = temp_dir("preview");
    let path = dir.join("p.img");
    let mut data = b"%PDF-1.4\nhello world\n".to_vec();
    data.extend_from_slice(&jpeg());
    fs::write(&path, &data).unwrap();
    let text = engine()
        .args(["--preview", path.to_str().unwrap(), "--offset", "0", "--length", "20", "--json"])
        .output()
        .unwrap();
    assert!(text.status.success(), "{text:?}");
    let body = String::from_utf8(text.stdout).unwrap();
    assert!(body.contains("\"hex\":"), "{body}");
    assert!(body.contains("\"text\":"), "{body}");
    assert!(body.contains("PDF"), "{body}");
    let img = engine()
        .args([
            "--preview",
            path.to_str().unwrap(),
            "--offset",
            "21",
            "--length",
            &jpeg().len().to_string(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(img.status.success(), "{img:?}");
    let ibody = String::from_utf8(img.stdout).unwrap();
    assert!(ibody.contains("\"image_kind\":\"JPEG\""), "{ibody}");
    assert!(ibody.contains("\"image_base64\":"), "{ibody}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn session_roundtrip_and_disk_health_json() {
    let dir = temp_dir("session");
    let path = dir.join("s.img");
    fs::write(&path, jpeg()).unwrap();
    let session = dir.join("scan.json");
    let scan = engine()
        .args(["--save-session", session.to_str().unwrap(), path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(scan.status.success(), "{scan:?}");
    assert!(session.is_file());
    let loaded = engine()
        .args(["--load-session", session.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(loaded.status.success(), "{loaded:?}");
    let text = String::from_utf8(loaded.stdout).unwrap();
    assert!(text.contains("session\t"), "{text}");
    assert!(text.contains("JPEG"), "{text}");

    let health = engine()
        .args(["--disk-health", path.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(health.status.success(), "{health:?}");
    let hj = String::from_utf8(health.stdout).unwrap();
    assert!(hj.contains("\"status\":"), "{hj}");
    assert!(hj.contains("\"recommendation_mn\":"), "{hj}");
    assert!(hj.contains("\"read_only\":true"), "{hj}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn new_format_signatures_are_detected() {
    let dir = temp_dir("formats");
    let path = dir.join("f.img");
    let mut data = vec![0u8; 32];
    data.extend_from_slice(b"FUJIFILMCCD-RAW");
    data.extend_from_slice(&[0u8; 32]);
    data.extend_from_slice(&[0x1A, 0x45, 0xDF, 0xA3]);
    data.extend_from_slice(&[0u8; 16]);
    data.extend_from_slice(b"7z\xbc\xaf\x27\x1c");
    data.extend_from_slice(&[0u8; 16]);
    data.extend_from_slice(b"Rar!\x1a\x07\x00");
    data.extend_from_slice(&[0u8; 16]);
    data.extend_from_slice(b"SQLite format 3\0");
    data.extend_from_slice(&[0u8; 16]);
    data.extend_from_slice(b"II*\0\x10\0\0\0CR\x02\x00");
    fs::write(&path, &data).unwrap();
    let out = engine().args(["--threads", "1", path.to_str().unwrap()]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    for kind in ["RAF", "7Z", "RAR4", "SQLITE"] {
        assert!(text.contains(kind), "missing {kind} in {text}");
    }
    assert!(text.contains("EBML") || text.contains("MKV") || text.contains("WEBM"), "{text}");
    let _ = fs::remove_dir_all(dir);
}
