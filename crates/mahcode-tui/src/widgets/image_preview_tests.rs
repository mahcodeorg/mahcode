//! Unit tests for pure-Rust half-block image preview rendering.

use super::*;
use image::{ImageFormat, Rgb, RgbImage};
use mahcode_core::ImageAttachment;
use ratatui::buffer::CellWidth;
use std::io::Cursor;

fn encode_image(img: &RgbImage, format: ImageFormat) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, format).expect("encode synthetic image");
    buf.into_inner()
}

fn png_attachment(img: &RgbImage) -> ImageAttachment {
    let bytes = encode_image(img, ImageFormat::Png);
    ImageAttachment {
        media_type: "image/png".to_string(),
        data: base64::engine::general_purpose::STANDARD.encode(bytes),
    }
}

fn jpeg_attachment(img: &RgbImage) -> ImageAttachment {
    let bytes = encode_image(img, ImageFormat::Jpeg);
    ImageAttachment {
        media_type: "image/jpeg".to_string(),
        data: base64::engine::general_purpose::STANDARD.encode(bytes),
    }
}

fn line_cell_width(line: &Line<'_>) -> usize {
    line.spans
        .iter()
        .map(|span| usize::from(span.content.as_ref().cell_width()))
        .sum()
}

fn line_text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

#[test]
fn ignores_nonexistent_files() {
    let text = "Here is an example image like hello.png or test.jpg in text";
    let found = extract_existing_image_files(text);
    assert!(found.is_empty());
}

#[test]
fn finds_real_image_with_spaces() {
    let path = std::env::temp_dir().join(format!("test_img_{}.png", std::process::id()));
    let _ = std::fs::write(&path, b"test");
    let text = format!("Check this out: {} right now", path.display());
    let found = extract_existing_image_files(&text);
    let _ = std::fs::remove_file(&path);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0], path);
}

#[test]
fn finds_real_image_glued_to_surrounding_text_without_spaces() {
    let path = std::env::temp_dir().join(format!("test_glued_{}.png", std::process::id()));
    let _ = std::fs::write(&path, b"test");
    let sample = format!("someText[{}]moreTextAfter", path.display());
    let found = extract_existing_image_files(&sample);
    let _ = std::fs::remove_file(&path);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0], path);
}

#[test]
fn collects_windows_drive_path_candidates_with_spaces_and_glued_text() {
    let mut spaced = Vec::new();
    push_windows_drive_candidates(
        r"Check this out: C:\Users\runner\My Pictures\shot.png",
        &mut spaced,
    );
    assert!(spaced.contains(&r"C:\Users\runner\My Pictures\shot.png"));

    let mut glued = Vec::new();
    push_windows_drive_candidates(r"someText[D:\temp\glued.png", &mut glued);
    assert!(glued.contains(&r"D:\temp\glued.png"));

    let mut forward = Vec::new();
    push_windows_drive_candidates("prefix e:/assets/pic.webp", &mut forward);
    assert!(forward.contains(&"e:/assets/pic.webp"));
}

#[test]
fn renders_exact_half_block_rgb_colors_for_two_row_png() {
    let mut img = RgbImage::new(4, 2);
    for x in 0..4 {
        img.put_pixel(x, 0, Rgb([220, 30, 40]));
        img.put_pixel(x, 1, Rgb([10, 140, 250]));
    }
    let att = png_attachment(&img);

    let lines = render_attachment_preview(&att, None, 40, 12, Color::DarkGray, Color::Gray);
    // Caption + top border + 1 half-block row + bottom border = 4 lines.
    assert_eq!(lines.len(), 4);
    assert_eq!(line_text(&lines[0]), "screenshot · 4×2");
    assert_eq!(line_text(&lines[1]), "┌────┐");
    assert_eq!(line_text(&lines[2]), "│▀▀▀▀│");
    assert_eq!(line_text(&lines[3]), "└────┘");

    // Verify exact top/bottom RGB colors on every pixel span.
    let pixel_row = &lines[2];
    assert_eq!(pixel_row.spans.len(), 6);
    for span in &pixel_row.spans[1..5] {
        assert_eq!(span.content, "▀");
        assert_eq!(span.style.fg, Some(Color::Rgb(220, 30, 40)));
        assert_eq!(span.style.bg, Some(Color::Rgb(10, 140, 250)));
    }
}

#[test]
fn decodes_jpeg_attachment_and_respects_custom_label() {
    let img = RgbImage::from_pixel(32, 16, Rgb([40, 180, 90]));
    let att = jpeg_attachment(&img);

    let lines = render_attachment_preview(
        &att,
        Some("zoom"),
        50,
        12,
        Color::DarkGray,
        Color::Gray,
    );
    assert!(lines.len() >= 4);
    assert_eq!(line_text(&lines[0]), "zoom · 32×16");
    assert!(lines.iter().any(|l| line_text(l).contains('▀')));
}

#[test]
fn respects_strict_cell_width_across_viewport_widths() {
    let img = RgbImage::from_pixel(128, 72, Rgb([120, 80, 200]));
    let att = png_attachment(&img);

    for width in [8_u16, 12, 16, 40, 80] {
        let lines = render_attachment_preview(&att, None, width, 12, Color::DarkGray, Color::Gray);
        assert!(!lines.is_empty(), "width={width} should emit at least 1 line");
        for (idx, line) in lines.iter().enumerate() {
            let cw = line_cell_width(line);
            assert!(
                cw <= usize::from(width),
                "width={width} line {idx} ({:?}) overflowed: {cw} > {width}",
                line_text(line)
            );
        }
    }
}

#[test]
fn narrow_width_falls_back_to_single_caption_without_borders() {
    let img = RgbImage::from_pixel(64, 32, Rgb([10, 20, 30]));
    let att = png_attachment(&img);

    let lines = render_attachment_preview(&att, None, 10, 12, Color::DarkGray, Color::Gray);
    assert_eq!(lines.len(), 1);
    let text = line_text(&lines[0]);
    assert!(text.starts_with('['));
    assert!(!text.contains('┌'));
    assert!(!text.contains('▀'));
    assert!(line_cell_width(&lines[0]) <= 10);
}

#[test]
fn invalid_base64_and_corrupt_bytes_return_muted_fallback() {
    let bad_b64 = ImageAttachment {
        media_type: "image/png".to_string(),
        data: "%%%not-valid-base64%%%".to_string(),
    };
    let lines = render_attachment_preview(&bad_b64, None, 60, 12, Color::DarkGray, Color::Gray);
    assert_eq!(lines.len(), 1);
    assert_eq!(
        line_text(&lines[0]),
        "[image · image/png · preview unavailable]"
    );

    let corrupt = ImageAttachment {
        media_type: "image/jpeg".to_string(),
        data: base64::engine::general_purpose::STANDARD.encode(b"not a real jpeg"),
    };
    let lines = render_attachment_preview(&corrupt, None, 20, 12, Color::DarkGray, Color::Gray);
    assert_eq!(lines.len(), 1);
    assert!(line_text(&lines[0]).starts_with("[image"));
    assert!(line_cell_width(&lines[0]) <= 20);
}

#[test]
fn supports_data_url_prefix_and_embedded_whitespace() {
    let img = RgbImage::from_pixel(8, 4, Rgb([200, 100, 50]));
    let b64 = base64::engine::general_purpose::STANDARD.encode(encode_image(&img, ImageFormat::Png));
    let midpoint = b64.len() / 2;
    let att = ImageAttachment {
        media_type: "image/png".to_string(),
        data: format!("data:image/png;base64, {}\n{} ", &b64[..midpoint], &b64[midpoint..]),
    };

    let lines = render_attachment_preview(&att, None, 40, 12, Color::DarkGray, Color::Gray);
    assert_eq!(lines.len(), 5); // caption + top + 2 pixel rows + bottom
    assert_eq!(line_text(&lines[0]), "screenshot · 8×4");
    assert!(line_text(&lines[2]).contains('▀'));
}

#[test]
fn file_thumbnail_renders_real_temp_png_in_pure_rust() {
    let path = std::env::temp_dir().join(format!(
        "mc_thumb_{}.png",
        std::process::id()
    ));
    let mut img = RgbImage::new(10, 4);
    for x in 0..10 {
        for y in 0..4 {
            img.put_pixel(x, y, Rgb([100, 150, 200]));
        }
    }
    let bytes = encode_image(&img, ImageFormat::Png);
    std::fs::write(&path, bytes).expect("write temp png");

    let thumb = get_cached_image_thumbnail(&path, 40);
    let _ = std::fs::remove_file(&path);

    let lines = thumb.expect("pure-rust thumbnail generated without python");
    assert_eq!(lines.len(), 5);
    assert!(line_text(&lines[0]).contains("10×4"));
    assert_eq!(line_text(&lines[1]), "┌──────────┐");
    assert_eq!(line_text(&lines[2]), "│▀▀▀▀▀▀▀▀▀▀│");
    assert_eq!(line_text(&lines[4]), "└──────────┘");
    for line in &lines {
        assert!(line_cell_width(line) <= 40);
    }
}
