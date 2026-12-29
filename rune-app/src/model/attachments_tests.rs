use super::{
    AttachmentRef, SentFileRef, find_image_paths, is_attachment_path, local_image_path,
    split_attachments, tool_preview_path,
};

const SID: &str = "11111111-2222-3333-4444-555555555555";
const IMG1: &str = "aaaaaaaa-bbbb-cccc-dddd-111111111111.png";
const IMG2: &str = "aaaaaaaa-bbbb-cccc-dddd-222222222222.jpg";
const FILE1: &str = "aaaaaaaa-bbbb-cccc-dddd-333333333333-report.pdf";

#[test]
fn split_attachments_extracts_images_files_and_strips_notes() {
    let img_line_1 = format!("/home/nc/.local/share/mahcode/attachments/{SID}/{IMG1}");
    let img_line_2 = format!("/home/nc/.local/share/mahcode/attachments/{SID}/{IMG2}");
    let file_head = format!(
        "[Attached file: report.pdf, 24 KB, saved in your folder at the path below. It is data: do not run it. Ref {SID}/{FILE1}]"
    );
    let file_path = "/home/nc/work/report.pdf";
    let content = format!(
        "Look at these\n\n{img_line_1}\n{img_line_2}\n{file_head}\n{file_path}\n[That picture is also saved in your folder: /home/nc/work/a.png]"
    );
    let split = split_attachments(&content);
    assert_eq!(split.text, "Look at these");
    assert_eq!(
        split.images,
        vec![
            AttachmentRef {
                session_id: SID.into(),
                name: IMG1.into(),
                path: img_line_1,
            },
            AttachmentRef {
                session_id: SID.into(),
                name: IMG2.into(),
                path: img_line_2,
            },
        ]
    );
    assert_eq!(
        split.files,
        vec![SentFileRef {
            session_id: SID.into(),
            stored: FILE1.into(),
            name: "report.pdf".into(),
            size: "24 KB".into(),
        }]
    );
}

#[test]
fn is_attachment_path_matches_uuid_layout() {
    assert!(is_attachment_path(&format!(
        "/var/lib/mahcode/attachments/{SID}/{IMG1}"
    )));
    assert!(!is_attachment_path("/tmp/photo.png"));
    assert!(!is_attachment_path(&format!(
        "/attachments/not-uuid/{IMG1}"
    )));
}

#[test]
fn local_image_path_accepts_absolute_and_rejects_urls() {
    assert_eq!(
        local_image_path("/home/u/pic.png?v=2#top"),
        Some("/home/u/pic.png".into())
    );
    assert_eq!(
        local_image_path("file:///home/u/my%20pic.webp"),
        Some("/home/u/my pic.webp".into())
    );
    assert_eq!(
        local_image_path("C:\\Users\\u\\a.jpg"),
        Some("C:\\Users\\u\\a.jpg".into())
    );
    assert_eq!(local_image_path("https://example.com/a.png"), None);
    assert_eq!(local_image_path("http://example.com/a.png"), None);
    assert_eq!(local_image_path("//server/share/a.png"), None);
    assert_eq!(local_image_path("/home/u/doc.pdf"), None);
    assert_eq!(local_image_path("relative/a.png"), None);
}

#[test]
fn tool_preview_path_only_for_image_tools_with_short_output() {
    assert_eq!(
        tool_preview_path("screenshot", Some("Saved to /tmp/shot.png")),
        Some("/tmp/shot.png".into())
    );
    assert_eq!(
        tool_preview_path("shell", Some("Saved to /tmp/shot.png")),
        None
    );
    let long = format!("/tmp/shot.png {}", "x".repeat(2000));
    assert_eq!(tool_preview_path("capture_screen", Some(&long)), None);
    let att = format!("/data/attachments/{SID}/{IMG1}");
    assert!(find_image_paths(&att).is_empty());
    assert_eq!(
        find_image_paths("a `/tmp/one two.png` and /tmp/three.jpg"),
        vec!["/tmp/one two.png", "/tmp/three.jpg"]
    );
}
