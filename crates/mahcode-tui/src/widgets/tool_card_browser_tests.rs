//! Unit tests for browser tool card compact summaries and inline screenshot previews.

use super::*;
use crate::markdown::MarkdownRenderer;
use crate::theme::TuiTheme;
use base64::Engine as _;
use image::{ImageFormat, Rgb, RgbImage};
use mahcode_core::ImageAttachment;
use ratatui::buffer::CellWidth;
use serde_json::json;
use std::io::Cursor;

fn synthetic_png(width: u32, height: u32, top: [u8; 3], bot: [u8; 3]) -> ImageAttachment {
    let mut img = RgbImage::new(width, height);
    for x in 0..width {
        for y in 0..height {
            let color = if y < height / 2 { top } else { bot };
            img.put_pixel(x, y, Rgb(color));
        }
    }
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)
        .expect("encode synthetic png");
    ImageAttachment {
        media_type: "image/png".to_string(),
        data: base64::engine::general_purpose::STANDARD.encode(buf.into_inner()),
    }
}

fn render_lines(state: &ToolCardState, width: u16) -> Vec<Line<'static>> {
    let theme = TuiTheme::dark();
    let renderer = MarkdownRenderer::new();
    ToolCardWidget {
        state,
        theme: &theme,
        renderer: &renderer,
    }
    .render_lines(width)
}

fn line_text(line: &Line<'_>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

fn line_cell_width(line: &Line<'_>) -> usize {
    line.spans
        .iter()
        .map(|span| usize::from(span.content.as_ref().cell_width()))
        .sum()
}

#[test]
fn browser_compact_title_summaries_cover_core_actions_and_privacy() {
    let nav = ToolCardState {
        tool_name: "browser_navigate".into(),
        arguments: json!({ "url": "https://example.com/login" }),
        completed: true,
        ..Default::default()
    };
    assert_eq!(
        title_parts(&nav),
        (
            "browser_navigate".to_string(),
            "https://example.com/login".to_string()
        )
    );

    let shot = ToolCardState {
        tool_name: "browser_computer".into(),
        arguments: json!({ "action": "screenshot" }),
        images: vec![synthetic_png(8, 4, [255, 0, 0], [0, 0, 255])],
        completed: true,
        ..Default::default()
    };
    assert_eq!(
        title_parts(&shot),
        ("browser_computer".to_string(), "screenshot".to_string())
    );

    let zoom = ToolCardState {
        tool_name: "browser_computer".into(),
        arguments: json!({ "action": "zoom", "region": [10, 20, 300, 400] }),
        images: vec![synthetic_png(8, 4, [0, 255, 0], [0, 0, 255])],
        completed: true,
        ..Default::default()
    };
    assert_eq!(
        title_parts(&zoom),
        (
            "browser_computer".to_string(),
            "zoom 10,20,300,400".to_string()
        )
    );

    let click_ref = ToolCardState {
        tool_name: "browser_computer".into(),
        arguments: json!({ "action": "left_click", "ref": "ref_42" }),
        completed: true,
        ..Default::default()
    };
    assert_eq!(
        title_parts(&click_ref).1,
        "left_click ref_42"
    );

    let click_coord = ToolCardState {
        tool_name: "browser_computer".into(),
        arguments: json!({ "action": "left_click", "coordinate": [120, 340] }),
        completed: true,
        ..Default::default()
    };
    assert_eq!(
        title_parts(&click_coord).1,
        "left_click 120,340"
    );

    let drag = ToolCardState {
        tool_name: "browser_computer".into(),
        arguments: json!({
            "action": "left_click_drag",
            "start_coordinate": [10, 20],
            "coordinate": [100, 200]
        }),
        completed: true,
        ..Default::default()
    };
    assert_eq!(title_parts(&drag).1, "drag 10,20 → 100,200");

    // Typed text must NOT be echoed in the collapsed title.
    let typed = ToolCardState {
        tool_name: "browser_computer".into(),
        arguments: json!({ "action": "type", "text": "super-secret-password" }),
        completed: true,
        ..Default::default()
    };
    let typed_detail = title_parts(&typed).1;
    assert_eq!(typed_detail, "type 21 chars");
    assert!(!typed_detail.contains("super-secret"));

    let key = ToolCardState {
        tool_name: "browser_computer".into(),
        arguments: json!({ "action": "key", "text": "cmd+a" }),
        completed: true,
        ..Default::default()
    };
    assert_eq!(title_parts(&key).1, "key cmd+a");

    let scroll = ToolCardState {
        tool_name: "browser_computer".into(),
        arguments: json!({ "action": "scroll", "scroll_direction": "down" }),
        completed: true,
        ..Default::default()
    };
    assert_eq!(title_parts(&scroll).1, "scroll down");

    // Form input must omit value for privacy.
    let form = ToolCardState {
        tool_name: "browser_form_input".into(),
        arguments: json!({ "ref": "ref_7", "value": "my-api-token-123" }),
        completed: true,
        ..Default::default()
    };
    let form_detail = title_parts(&form).1;
    assert_eq!(form_detail, "ref_7");
    assert!(!form_detail.contains("my-api-token"));

    let batch = ToolCardState {
        tool_name: "browser_batch".into(),
        arguments: json!({
            "actions": [
                { "name": "navigate", "input": { "url": "https://example.com" } },
                { "name": "computer", "input": { "action": "screenshot" } }
            ]
        }),
        images: vec![synthetic_png(8, 4, [1, 2, 3], [4, 5, 6])],
        completed: true,
        ..Default::default()
    };
    assert_eq!(title_parts(&batch).1, "2 actions · screenshot");

    let find = ToolCardState {
        tool_name: "browser_find".into(),
        arguments: json!({ "query": "Sign in button" }),
        completed: true,
        ..Default::default()
    };
    assert_eq!(title_parts(&find).1, "Sign in button");

    let resize = ToolCardState {
        tool_name: "browser_resize_window".into(),
        arguments: json!({ "width": 1280, "height": 720 }),
        completed: true,
        ..Default::default()
    };
    assert_eq!(title_parts(&resize).1, "1280×720");

    let upload = ToolCardState {
        tool_name: "browser_file_upload".into(),
        arguments: json!({ "ref": "ref_9", "paths": ["/tmp/a.png", "/tmp/b.png"] }),
        completed: true,
        ..Default::default()
    };
    assert_eq!(title_parts(&upload).1, "ref_9 (2 files)");
}

#[test]
fn collapsed_screenshot_card_renders_inline_half_block_preview_within_width() {
    let state = ToolCardState {
        tool_name: "browser_computer".into(),
        arguments: json!({ "action": "screenshot" }),
        output: Some("Captured viewport".into()),
        completed: true,
        ..Default::default()
    }
    .with_images(vec![synthetic_png(16, 8, [240, 60, 60], [60, 120, 240])]);

    for width in [20_u16, 40, 80] {
        let lines = render_lines(&state, width);
        assert!(lines.len() >= 5, "collapsed screenshot should show title + preview");
        let joined: Vec<String> = lines.iter().map(line_text).collect();
        assert!(joined[0].contains("browser_computer"));
        if width >= 40 {
            assert!(joined[0].contains("screenshot"));
        }
        assert!(joined.iter().any(|l| l.contains("16×8")));
        assert!(joined.iter().any(|l| l.contains('▀')));
        for line in &lines {
            assert!(
                line_cell_width(line) <= usize::from(width),
                "line {:?} exceeded width {width}",
                line_text(line)
            );
        }
    }
}

#[test]
fn collapsed_non_screenshot_browser_cards_stay_single_line() {
    for (tool_name, arguments) in [
        ("browser_navigate", json!({ "url": "https://example.com" })),
        ("browser_read_page", json!({ "filter": "interactive" })),
        (
            "browser_computer",
            json!({ "action": "left_click", "ref": "ref_5" }),
        ),
    ] {
        let state = ToolCardState {
            tool_name: tool_name.into(),
            arguments,
            output: Some("ok".into()),
            completed: true,
            ..Default::default()
        };
        let lines = render_lines(&state, 80);
        assert_eq!(
            lines.len(),
            1,
            "{tool_name} without images must collapse to 1 quiet row"
        );
    }
}

#[test]
fn multi_screenshot_card_shows_overflow_collapsed_and_all_previews_plus_details_expanded() {
    let mut state = ToolCardState {
        tool_name: "browser_batch".into(),
        arguments: json!({
            "actions": [
                { "name": "computer", "input": { "action": "screenshot" } },
                { "name": "computer", "input": { "action": "screenshot" } }
            ]
        }),
        output: Some("Ran 2 actions".into()),
        completed: true,
        ..Default::default()
    }
    .with_images(vec![
        synthetic_png(12, 4, [255, 0, 0], [0, 255, 0]),
        synthetic_png(14, 6, [0, 0, 255], [255, 255, 0]),
    ]);

    let collapsed = render_lines(&state, 80);
    let collapsed_text: Vec<String> = collapsed.iter().map(line_text).collect();
    assert!(collapsed_text[0].contains("2 actions · 2 screenshots"));
    assert!(collapsed_text.iter().any(|l| l.contains("12×4")));
    assert!(!collapsed_text.iter().any(|l| l.contains("14×6")));
    assert!(
        collapsed_text
            .iter()
            .any(|l| l.contains("(+1 more screenshot; click to expand)"))
    );

    state.toggle_expand();
    let expanded = render_lines(&state, 80);
    let expanded_text: Vec<String> = expanded.iter().map(line_text).collect();
    assert!(expanded_text.iter().any(|l| l.contains("12×4")));
    assert!(expanded_text.iter().any(|l| l.contains("14×6")));
    assert!(expanded_text.iter().any(|l| l.contains("arguments")));
    assert!(expanded_text.iter().any(|l| l.contains("output")));
    assert!(expanded_text.iter().any(|l| l.contains("Ran 2 actions")));
}

#[test]
fn generic_mcp_tool_with_images_renders_preview_collapsed_and_expanded() {
    let mut state = ToolCardState {
        tool_name: "call_mcp_tool".into(),
        arguments: json!({
            "ServerName": "vision",
            "ToolName": "capture_frame"
        }),
        output: Some("frame ok".into()),
        completed: true,
        ..Default::default()
    }
    .with_images(vec![synthetic_png(10, 4, [80, 160, 240], [20, 40, 60])]);

    let collapsed = render_lines(&state, 80);
    let collapsed_text: Vec<String> = collapsed.iter().map(line_text).collect();
    assert!(collapsed_text.iter().any(|l| l.contains("10×4")));
    assert!(collapsed_text.iter().any(|l| l.contains('▀')));
    assert!(!collapsed_text.iter().any(|l| l.contains("frame ok")));

    state.toggle_expand();
    let expanded = render_lines(&state, 80);
    let expanded_text: Vec<String> = expanded.iter().map(line_text).collect();
    assert!(expanded_text.iter().any(|l| l.contains("10×4")));
    assert!(expanded_text.iter().any(|l| l.contains('▀')));
    assert!(expanded_text.iter().any(|l| l.contains("capture_frame")));
    assert!(expanded_text.iter().any(|l| l.contains("frame ok")));
}
