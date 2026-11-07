//! In-memory cached ANSI half-block image thumbnail generator for the TUI transcript.

use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, RwLock};

static THUMBNAIL_CACHE: LazyLock<RwLock<HashMap<PathBuf, Vec<Line<'static>>>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// Scans text for file paths ending in image extensions (.png, .jpg, .jpeg, .webp, .gif, .bmp),
/// only returning paths that **actually exist on disk as a file**.
pub fn extract_existing_image_files(text: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let exts = [".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp"];
    let lower = text.to_lowercase();

    for ext in &exts {
        let mut search_from = 0;
        while let Some(pos) = lower[search_from..].find(ext) {
            let ext_end = search_from + pos + ext.len();
            let prefix = &text[..ext_end];

            let mut candidates = Vec::new();
            if let Some(q) = prefix.rfind(['\'', '"']) {
                candidates.push(&prefix[q + 1..]);
            }
            if let Some(s) = prefix.rfind(" /") {
                candidates.push(&prefix[s + 1..]);
            }
            if prefix.starts_with('/') || prefix.starts_with('~') {
                candidates.push(prefix);
            }
            // Candidate starting at any '/' or '~'
            let mut slash_from = 0;
            while let Some(rel_slash) = prefix[slash_from..].find(['/', '~']) {
                let slash_idx = slash_from + rel_slash;
                candidates.push(&prefix[slash_idx..]);
                slash_from = slash_idx + 1;
            }
            let mut cur = prefix;
            for _ in 0..10 {
                candidates.push(cur);
                if let Some(space_idx) = cur.rfind(' ') {
                    cur = &cur[..space_idx];
                } else {
                    break;
                }
            }

            for cand in candidates {
                let clean = cand.trim_matches(|c| {
                    c == '\'' || c == '"' || c == '(' || c == ')' || c == '<' || c == '>' || c == '`' || c == '[' || c == ']'
                });
                let path = if clean.starts_with("~/") {
                    std::env::home_dir()
                        .map(|h| h.join(&clean[2..]))
                        .unwrap_or_else(|| PathBuf::from(clean))
                } else {
                    PathBuf::from(clean)
                };
                // Confirm the path actually exists on disk so random examples like "hello.png" are ignored
                if path.is_file() {
                    if !found.contains(&path) {
                        found.push(path);
                    }
                    break;
                }
            }

            search_from = ext_end;
        }
    }
    found
}

/// Returns a cached or newly generated half-block thumbnail for the given image file.
pub fn get_cached_image_thumbnail(path: &Path, max_width: u16) -> Option<Vec<Line<'static>>> {
    if !path.is_file() {
        return None;
    }
    {
        if let Ok(cache) = THUMBNAIL_CACHE.read() {
            if let Some(lines) = cache.get(path) {
                return Some(lines.clone());
            }
        }
    }

    let lines = generate_thumbnail(path, max_width);
    if let Some(ref l) = lines {
        if let Ok(mut cache) = THUMBNAIL_CACHE.write() {
            cache.insert(path.to_path_buf(), l.clone());
        }
    }
    lines
}

fn generate_thumbnail(path: &Path, max_width: u16) -> Option<Vec<Line<'static>>> {
    let max_w = (max_width.saturating_sub(4)).clamp(20, 52) as usize;
    let max_h = 36; // up to 18 terminal text rows (36 vertical pixels)
    let script = r#"
import json, sys
try:
    from PIL import Image
    im = Image.open(sys.argv[1]).convert("RGB")
    w, h = im.size
    max_w = int(sys.argv[2])
    max_h = int(sys.argv[3])
    scale = min(max_w / w, max_h / h)
    tw = max(10, int(round(w * scale)))
    th = max(6, int(round(h * scale)))
    if th % 2 != 0: th += 1
    im = im.resize((tw, th), Image.Resampling.LANCZOS)
    rows = []
    for y in range(0, th, 2):
        row = []
        for x in range(tw):
            r1, g1, b1 = im.getpixel((x, y))
            r2, g2, b2 = im.getpixel((x, y+1)) if y+1 < th else (0,0,0)
            row.append([r1, g1, b1, r2, g2, b2])
        rows.append(row)
    print(json.dumps({"w": w, "h": h, "tw": tw, "rows": rows}))
except Exception:
    pass
"#;

    let output = std::process::Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(path)
        .arg(max_w.to_string())
        .arg(max_h.to_string())
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let data: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    let w = data.get("w")?.as_u64()?;
    let h = data.get("h")?.as_u64()?;
    let tw = data.get("tw")?.as_u64()? as usize;
    let rows = data.get("rows")?.as_array()?;

    let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("image");
    let mut lines = Vec::new();

    let border_style = Style::default().fg(Color::Rgb(90, 90, 110));
    let title_style = Style::default().fg(Color::Cyan);

    // Title line above the box
    lines.push(Line::from(vec![
        Span::styled(format!("🖼️  {filename} ({w}×{h}px)"), title_style),
    ]));

    // Top border exactly matching width
    lines.push(Line::from(vec![
        Span::styled(format!("┌{}┐", "─".repeat(tw)), border_style),
    ]));

    // Half-block pixel rows
    for row in rows {
        let Some(pixels) = row.as_array() else { continue };
        let mut spans = Vec::new();
        spans.push(Span::styled("│", border_style));
        for p in pixels {
            let Some(rgb) = p.as_array() else { continue };
            if rgb.len() >= 6 {
                let r1 = rgb[0].as_u64().unwrap_or(0) as u8;
                let g1 = rgb[1].as_u64().unwrap_or(0) as u8;
                let b1 = rgb[2].as_u64().unwrap_or(0) as u8;
                let r2 = rgb[3].as_u64().unwrap_or(0) as u8;
                let g2 = rgb[4].as_u64().unwrap_or(0) as u8;
                let b2 = rgb[5].as_u64().unwrap_or(0) as u8;
                spans.push(Span::styled(
                    "▀",
                    Style::default()
                        .fg(Color::Rgb(r1, g1, b1))
                        .bg(Color::Rgb(r2, g2, b2)),
                ));
            }
        }
        spans.push(Span::styled("│", border_style));
        lines.push(Line::from(spans));
    }

    // Bottom border exactly matching width
    lines.push(Line::from(vec![
        Span::styled(format!("└{}┘", "─".repeat(tw)), border_style),
    ]));

    Some(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
