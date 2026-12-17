use std::fs;
use std::path::PathBuf;

use crate::drop::{
    build_drop_pending_script, build_drop_script, build_drop_settled_script, decode_file_uri,
    encode_base64, load_dropped_images, parse_dropped_image_paths,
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
fn filters_dropped_paths_to_existing_images() {
    let dir = unique_temp_dir("drop_filter");
    let png = dir.join("shot.png");
    let txt = dir.join("notes.txt");
    fs::write(&png, b"\x89PNG\r\n\x1a\n").unwrap();
    fs::write(&txt, b"hello").unwrap();

    let found = parse_dropped_image_paths(
        &[],
        Some(&format!(
            "{}\n{}\n/nonexistent/missing.png",
            png.display(),
            txt.display()
        )),
    );
    assert_eq!(found, vec![png.clone()]);

    let loaded = load_dropped_images(&found);
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].name, "shot.png");
    assert_eq!(loaded[0].mime, "image/png");
    assert_eq!(loaded[0].base64, encode_base64(b"\x89PNG\r\n\x1a\n"));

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
