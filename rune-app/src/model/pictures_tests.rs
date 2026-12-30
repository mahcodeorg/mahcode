use std::io::{Cursor, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use super::{
    Command, MAX_CONCURRENT_LOADS, MAX_FILE_BYTES, MAX_IMAGE_PIXELS, MAX_PREVIEW_SIDE, PictureKey,
    PictureMessage, PictureSize, is_absolute_local_path, preview_size, probe_header, read_limited,
    run,
};
use crate::model::api::{self, Client};
use crate::model::source::Source;

fn make_png_header(w: u32, h: u32) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    b.extend_from_slice(&13u32.to_be_bytes());
    b.extend_from_slice(b"IHDR");
    b.extend_from_slice(&w.to_be_bytes());
    b.extend_from_slice(&h.to_be_bytes());
    b.extend_from_slice(&[8, 6, 0, 0, 0]);
    b.extend_from_slice(&[0; 4]);
    b
}

fn make_gif_header(w: u16, h: u16) -> Vec<u8> {
    let mut b = b"GIF89a".to_vec();
    b.extend_from_slice(&w.to_le_bytes());
    b.extend_from_slice(&h.to_le_bytes());
    b.extend_from_slice(&[0, 0, 0]);
    b
}

fn make_jpeg_sof0(w: u16, h: u16) -> Vec<u8> {
    let mut b = vec![
        0xFF, 0xD8, // SOI
        0xFF, 0xE0, 0x00, 0x06, b'J', b'F', b'I', b'F', // APP0 segment
        0xFF, 0xC0, 0x00, 0x0B, 0x08, // SOF0
    ];
    b.extend_from_slice(&h.to_be_bytes());
    b.extend_from_slice(&w.to_be_bytes());
    b.extend_from_slice(&[0x03, 0x01, 0x11, 0x00]);
    b
}

fn make_webp_vp8x(w: u32, h: u32) -> Vec<u8> {
    let mut b = b"RIFF".to_vec();
    b.extend_from_slice(&22u32.to_le_bytes());
    b.extend_from_slice(b"WEBP");
    b.extend_from_slice(b"VP8X");
    b.extend_from_slice(&10u32.to_le_bytes());
    b.extend_from_slice(&[0; 4]);
    let wm1 = (w - 1).to_le_bytes();
    let hm1 = (h - 1).to_le_bytes();
    b.extend_from_slice(&wm1[..3]);
    b.extend_from_slice(&hm1[..3]);
    b
}

fn make_webp_vp8l(w: u32, h: u32) -> Vec<u8> {
    let mut b = b"RIFF".to_vec();
    b.extend_from_slice(&17u32.to_le_bytes());
    b.extend_from_slice(b"WEBP");
    b.extend_from_slice(b"VP8L");
    b.extend_from_slice(&5u32.to_le_bytes());
    b.push(0x2F);
    let bits = (w - 1) | ((h - 1) << 14);
    b.extend_from_slice(&bits.to_le_bytes());
    b
}

#[test]
fn probes_supported_formats_and_rejects_bad_headers() {
    assert_eq!(probe_header(&make_png_header(320, 200)), Ok([320, 200]));
    assert_eq!(probe_header(&make_gif_header(120, 90)), Ok([120, 90]));
    assert_eq!(probe_header(&make_jpeg_sof0(640, 480)), Ok([640, 480]));
    assert_eq!(probe_header(&make_webp_vp8x(800, 600)), Ok([800, 600]));
    assert_eq!(probe_header(&make_webp_vp8l(512, 256)), Ok([512, 256]));

    assert!(probe_header(&[]).is_err());
    let png = make_png_header(100, 100);
    assert!(probe_header(&png[..12]).is_err());
    assert!(probe_header(b"GIF89a\x01").is_err());
    assert!(probe_header(&[0xFF, 0xD8, 0xFF]).is_err());
    assert!(probe_header(b"<svg width=\"10\" height=\"10\"></svg>").is_err());
    assert!(probe_header(b"not an image at all").is_err());
    assert!(probe_header(&make_png_header(0, 10)).is_err());
    assert!(probe_header(&make_gif_header(10, 0)).is_err());
    let huge = make_png_header(10_000, 5_000);
    const { assert!(10_000u64 * 5_000u64 > MAX_IMAGE_PIXELS) };
    assert!(probe_header(&huge).is_err());
    assert!(probe_header(&make_png_header(u32::MAX, u32::MAX)).is_err());
}

#[test]
fn read_limited_stops_oversized_streams_and_rejects_empty() {
    assert!(read_limited(Cursor::new(Vec::<u8>::new()), 1024).is_err());
    let ok = read_limited(Cursor::new(vec![1u8; 10]), 10);
    assert_eq!(ok.unwrap().len(), 10);
    let too_big = read_limited(Cursor::new(vec![1u8; 11]), 10);
    assert!(too_big.is_err());
    assert_eq!(MAX_FILE_BYTES, 30 * 1024 * 1024);
}

#[test]
fn preview_size_scales_down_only_and_keeps_aspect() {
    assert_eq!(preview_size(400, 300, MAX_PREVIEW_SIDE), [400, 300]);
    assert_eq!(preview_size(2048, 1024, MAX_PREVIEW_SIDE), [1024, 512]);
    assert_eq!(preview_size(500, 2000, MAX_PREVIEW_SIDE), [256, 1024]);
    assert_eq!(preview_size(0, 100, MAX_PREVIEW_SIDE), [0, 0]);
}

#[test]
fn absolute_local_path_rejects_urls_and_relative_paths() {
    assert!(is_absolute_local_path("/tmp/a.png"));
    assert!(is_absolute_local_path("C:\\Users\\a.png"));
    assert!(is_absolute_local_path("C:/Users/a.png"));
    assert!(!is_absolute_local_path("https://example.com/a.png"));
    assert!(!is_absolute_local_path("http://example.com/a.png"));
    assert!(!is_absolute_local_path("data:image/png;base64,AAAA"));
    assert!(!is_absolute_local_path("relative/a.png"));
    assert!(!is_absolute_local_path("//server/share/a.png"));
    assert!(!is_absolute_local_path(""));
}

#[test]
fn api_paths_percent_encode_segments_and_query() {
    assert_eq!(
        api::attachment_path("s1", "a.png"),
        "/api/sessions/s1/attachments/a.png"
    );
    assert_eq!(
        api::image_path("s1", "/home/u/my pic.png"),
        "/api/sessions/s1/image?path=%2Fhome%2Fu%2Fmy%20pic.png"
    );
}

#[test]
fn fixtures_source_reads_scoped_files_and_blocks_traversal() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-fixtures-pictures");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("attachments/s1")).unwrap();
    std::fs::create_dir_all(dir.join("images")).unwrap();
    let png = make_png_header(16, 16);
    std::fs::write(dir.join("attachments/s1/pic.png"), &png).unwrap();
    std::fs::write(dir.join("images/wide.png"), &png).unwrap();

    let source = Source::Fixtures(dir.clone());
    assert_eq!(source.attachment("s1", "pic.png", 1024).unwrap(), png);
    assert_eq!(source.image("s1", "/fake/dir/wide.png", 1024).unwrap(), png);
    assert!(source.attachment("s1", "missing.png", 1024).is_err());
    assert!(source.attachment("s1", "../escape.png", 1024).is_err());
    assert!(
        source
            .image("s1", "https://example.com/wide.png", 1024)
            .is_err()
    );
    assert!(source.attachment("s1", "pic.png", 4).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn client_handles_200_404_and_oversized_streaming_response() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let png = make_png_header(32, 24);
    let png_reply = png.clone();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_srv = Arc::clone(&hits);

    let server = std::thread::spawn(move || {
        for stream in listener.incoming().take(3) {
            let mut stream = stream.unwrap();
            let mut req = [0u8; 1024];
            let n = stream.read(&mut req).unwrap_or(0);
            let line = String::from_utf8_lossy(&req[..n]);
            hits_srv.fetch_add(1, Ordering::SeqCst);
            if line.contains("missing.png") {
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            } else if line.contains("huge.png") {
                // No Content-Length header: streaming cap must stop reading past the limit.
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
                let _ = stream.write_all(&vec![0x42u8; 2048]);
            } else {
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    png_reply.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&png_reply);
            }
        }
    });

    let client = Client::new(&format!("http://{addr}"));
    assert_eq!(client.attachment("s1", "ok.png", 1024).unwrap(), png);
    assert!(client.attachment("s1", "missing.png", 1024).is_err());
    assert!(client.image("s1", "/abs/huge.png", 128).is_err());
    server.join().unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 3);
}

/// Waits until the worker has delivered `count` messages, however slow the machine is.
fn wait_for(delivered: &Mutex<Vec<PictureMessage>>, count: usize) {
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while delivered.lock().unwrap().len() < count {
        assert!(
            std::time::Instant::now() < end,
            "no message {count} in 10 s"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn worker_deduplicates_remembers_failure_and_retries() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-fixtures-worker-pic");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("images")).unwrap();
    let png = make_png_header(64, 32);
    std::fs::write(dir.join("images/one.png"), &png).unwrap();

    let source = Source::Fixtures(dir.clone());
    let (tx, rx) = mpsc::channel();
    let delivered: Arc<Mutex<Vec<PictureMessage>>> = Arc::new(Mutex::new(Vec::new()));
    let delivered_cb = Arc::clone(&delivered);
    let tx_worker = tx.clone();

    let ok_key = PictureKey::File {
        session_id: "s1".into(),
        path: "/abs/one.png".into(),
    };
    let miss_key = PictureKey::File {
        session_id: "s1".into(),
        path: "/abs/later.png".into(),
    };

    tx.send(Command::Fetch {
        key: ok_key.clone(),
        size: PictureSize::Preview,
        retry: false,
    })
    .unwrap();
    tx.send(Command::Fetch {
        key: ok_key.clone(),
        size: PictureSize::Preview,
        retry: false,
    })
    .unwrap();
    tx.send(Command::Fetch {
        key: miss_key.clone(),
        size: PictureSize::Preview,
        retry: false,
    })
    .unwrap();
    // The worker starts only now, so both requests for `ok_key` are in the queue before the first
    // load can end. A request after that is a new load (see the next test).
    let handle = std::thread::spawn(move || {
        run(source, rx, tx_worker, move |batch| {
            delivered_cb.lock().unwrap().extend(batch);
        });
    });
    wait_for(&delivered, 2);

    // Repeated non-retry fetch of failed item must be ignored.
    tx.send(Command::Fetch {
        key: miss_key.clone(),
        size: PictureSize::Preview,
        retry: false,
    })
    .unwrap();
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(delivered.lock().unwrap().len(), 2);

    // Now place the file and retry.
    std::fs::write(dir.join("images/later.png"), &png).unwrap();
    tx.send(Command::Fetch {
        key: miss_key.clone(),
        size: PictureSize::Preview,
        retry: true,
    })
    .unwrap();
    wait_for(&delivered, 3);
    tx.send(Command::Stop).unwrap();
    drop(tx);
    handle.join().unwrap();

    let got = delivered.lock().unwrap();
    assert_eq!(got.len(), 3);
    assert!(matches!(
        &got[2],
        PictureMessage::Ready(p) if p.key == miss_key && p.width == 64 && p.height == 32
    ));
    assert_eq!(MAX_CONCURRENT_LOADS, 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn worker_requeues_picture_after_completion_without_retry() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-fixtures-requeue-pic");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("images")).unwrap();
    let png = make_png_header(32, 32);
    std::fs::write(dir.join("images/evict.png"), &png).unwrap();

    let source = Source::Fixtures(dir.clone());
    let (tx, rx) = mpsc::channel();
    let delivered: Arc<Mutex<Vec<PictureMessage>>> = Arc::new(Mutex::new(Vec::new()));
    let delivered_cb = Arc::clone(&delivered);
    let tx_worker = tx.clone();
    let handle = std::thread::spawn(move || {
        run(source, rx, tx_worker, move |batch| {
            delivered_cb.lock().unwrap().extend(batch);
        });
    });

    let key = PictureKey::File {
        session_id: "s1".into(),
        path: "/abs/evict.png".into(),
    };
    tx.send(Command::Fetch {
        key: key.clone(),
        size: PictureSize::Preview,
        retry: false,
    })
    .unwrap();
    wait_for(&delivered, 1);
    assert_eq!(delivered.lock().unwrap().len(), 1);

    // After eviction on the UI side, requesting the same key without `retry` must load it again.
    tx.send(Command::Fetch {
        key: key.clone(),
        size: PictureSize::Preview,
        retry: false,
    })
    .unwrap();
    wait_for(&delivered, 2);
    tx.send(Command::Stop).unwrap();
    drop(tx);
    handle.join().unwrap();

    assert_eq!(delivered.lock().unwrap().len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}
