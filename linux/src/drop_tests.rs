use std::fs;
use std::path::PathBuf;

use crate::drop::{
    build_drop_pending_script, build_drop_script, build_drop_settled_script, decode_file_uri,
    build_drop_rejected_script, encode_base64, load_dropped_files, parse_dropped_paths,
};

fn unique_temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mahcode_gui_{name}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn decodes_file_uris_and_plain_paths() {
    assert_eq!(
        decode_file_uri("file:///home/nc/My%20Shots/shot.png"),
        Some(PathBuf::from("/home/nc/My Shots/shot.png"))
    );
    assert_eq!(
        decode_file_uri("file://localhost/tmp/test.webp"),
        Some(PathBuf::from("/tmp/test.webp"))
    );
    assert_eq!(
        decode_file_uri("/home/nc/Pictures/shot.jpg"),
        Some(PathBuf::from("/home/nc/Pictures/shot.jpg"))
    );
    assert_eq!(decode_file_uri("https://example.com/a.png"), None);
    assert_eq!(decode_file_uri("just some text"), None);
}

#[test]
fn takes_any_dragged_file_and_reports_what_it_cannot() {
    let dir = unique_temp_dir("drop_filter");
    let png = dir.join("shot.png");
    let txt = dir.join("notes.txt");
    let big = dir.join("film.mp4");
    fs::write(&png, b"\x89PNG\r\n\x1a\n").unwrap();
    fs::write(&txt, b"hello").unwrap();
    fs::File::create(&big).unwrap().set_len(31 * 1024 * 1024).unwrap();

    // Plain text that names a file attaches only a picture.
    let text = format!("{}\n{}\n/nonexistent/missing.png", png.display(), txt.display());
    assert_eq!(parse_dropped_paths(&[], Some(&text)), vec![png.clone()]);

    let uris: Vec<String> = [&png, &txt, &big, &dir]
        .iter()
        .map(|p| format!("file://{}", p.display()))
        .collect();
    let (loaded, rejected) = load_dropped_files(&parse_dropped_paths(&uris, None));
    assert_eq!(loaded.len(), 2);
    assert_eq!((loaded[0].name.as_str(), loaded[0].mime), ("shot.png", "image/png"));
    assert_eq!(loaded[1].mime, "application/octet-stream");
    assert_eq!(loaded[0].base64, encode_base64(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(rejected.len(), 2);
    assert!(!rejected[0].folder && rejected[1].folder);
    assert!(build_drop_rejected_script(&rejected).contains("name:\"film.mp4\",size:32505856"));

    let pending = build_drop_pending_script(7, 1);
    assert!(pending.contains("mahcode:drop-pending"));
    assert!(pending.contains("id:7,count:1"));

    let script = build_drop_script(&loaded, Some(7));
    assert!(script.contains("DataTransfer"));
    assert!(script.contains("shot.png"));
    assert!(script.contains("mahcode:drop-settled"));
    assert!(script.contains("id:7"));

    let settled = build_drop_settled_script(7);
    assert!(settled.contains("mahcode:drop-settled"));
    assert!(settled.contains("id:7"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn base64_encodes_standard_vectors() {
    assert_eq!(encode_base64(b""), "");
    assert_eq!(encode_base64(b"f"), "Zg==");
    assert_eq!(encode_base64(b"fo"), "Zm8=");
    assert_eq!(encode_base64(b"foo"), "Zm9v");
}

#[test]
fn enforces_total_batch_byte_limit() {
    let dir = unique_temp_dir("drop_batch_limit");
    let f1 = dir.join("one.bin");
    let f2 = dir.join("two.bin");
    let f3 = dir.join("three.bin");
    fs::File::create(&f1)
        .unwrap()
        .set_len(26 * 1024 * 1024)
        .unwrap();
    fs::File::create(&f2)
        .unwrap()
        .set_len(20 * 1024 * 1024)
        .unwrap();
    fs::File::create(&f3)
        .unwrap()
        .set_len(10 * 1024 * 1024)
        .unwrap();

    let (loaded, rejected) = load_dropped_files(&[f1, f2, f3]);
    assert_eq!(loaded.len(), 2, "first two files (46 MiB) fit in 50 MiB cap");
    assert_eq!(rejected.len(), 1, "third file (56 MiB total) must be rejected");
    assert_eq!(rejected[0].name, "three.bin");

    let _ = fs::remove_dir_all(&dir);
}
