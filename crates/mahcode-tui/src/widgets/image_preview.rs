//! Pure-Rust, in-memory cached ANSI half-block (`▀`) image preview renderer for the TUI.

use base64::Engine as _;
use image::ImageReader;
use image::imageops::FilterType;
use ratatui::buffer::CellWidth;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, RwLock};

use crate::widgets::single_line;

const MAX_CACHE_ENTRIES: usize = 64;
const MAX_ENCODED_BYTES: usize = 28 * 1024 * 1024;
const MAX_DECODED_BYTES: usize = 20 * 1024 * 1024;
const MAX_IMAGE_DIMENSION: u32 = 16_384;
const MAX_DECODE_ALLOC_BYTES: u64 = 128 * 1024 * 1024;

struct BoundedCache<K, V> {
    max_entries: usize,
    map: HashMap<K, V>,
    order: VecDeque<K>,
}

impl<K: Eq + Hash + Clone, V> BoundedCache<K, V> {
    fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn get(&self, key: &K) -> Option<&V> {
        self.map.get(key)
    }

    fn insert(&mut self, key: K, value: V) {
        if !self.map.contains_key(&key) {
            while self.map.len() >= self.max_entries {
                if let Some(oldest) = self.order.pop_front() {
                    self.map.remove(&oldest);
                } else {
                    break;
                }
            }
            self.order.push_back(key.clone());
        }
        self.map.insert(key, value);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct AttachmentCacheKey {
    hash: u64,
    data_len: usize,
    max_width: u16,
    max_rows: u16,
}

type PreviewLines = Vec<Line<'static>>;

static FILE_THUMBNAIL_CACHE: LazyLock<RwLock<BoundedCache<(PathBuf, u16), PreviewLines>>> =
    LazyLock::new(|| RwLock::new(BoundedCache::new(MAX_CACHE_ENTRIES)));

static ATTACHMENT_PREVIEW_CACHE: LazyLock<RwLock<BoundedCache<AttachmentCacheKey, PreviewLines>>> =
    LazyLock::new(|| RwLock::new(BoundedCache::new(MAX_CACHE_ENTRIES)));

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
            push_windows_drive_candidates(prefix, &mut candidates);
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
                    matches!(c, '\'' | '"' | '(' | ')' | '<' | '>' | '`' | '[' | ']')
                });
                let path = if let Some(rest) = clean.strip_prefix("~/") {
                    std::env::home_dir()
                        .map(|h| h.join(rest))
                        .unwrap_or_else(|| PathBuf::from(clean))
                } else {
                    PathBuf::from(clean)
                };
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

fn push_windows_drive_candidates<'a>(prefix: &'a str, candidates: &mut Vec<&'a str>) {
    let bytes = prefix.as_bytes();
    for i in 0..bytes.len().saturating_sub(2) {
        if bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && matches!(bytes[i + 2], b'\\' | b'/')
        {
            candidates.push(&prefix[i..]);
        }
    }
}

/// Returns a cached or newly generated half-block thumbnail for the given image file.
pub fn get_cached_image_thumbnail(path: &Path, max_width: u16) -> Option<Vec<Line<'static>>> {
    if !path.is_file() || max_width == 0 {
        return None;
    }
    let cache_key = (path.to_path_buf(), max_width);
    if let Ok(cache) = FILE_THUMBNAIL_CACHE.read()
        && let Some(lines) = cache.get(&cache_key)
    {
        return Some(lines.clone());
    }

    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_DECODED_BYTES as u64 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let (rgb, orig_w, orig_h) = decode_rgb_image(&bytes, None)?;
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("image");
    let lines = render_rgb_preview(
        &rgb,
        orig_w,
        orig_h,
        filename,
        max_width.min(54),
        18,
        Color::Rgb(90, 90, 110),
        Color::Cyan,
    );

    if let Ok(mut cache) = FILE_THUMBNAIL_CACHE.write() {
        cache.insert(cache_key, lines.clone());
    }
    Some(lines)
}

/// Renders an inline ANSI half-block (`▀`) preview for a base64-encoded
/// [`mahcode_core::ImageAttachment`], using a bounded cache for O(1) redraws.
///
/// Every returned [`Line`] is guaranteed to have display width `<= max_width`.
/// Decode failures return a single muted fallback line and never panic.
pub fn render_attachment_preview(
    attachment: &mahcode_core::ImageAttachment,
    label: Option<&str>,
    max_width: u16,
    max_rows: u16,
    border_color: Color,
    caption_color: Color,
) -> Vec<Line<'static>> {
    if max_width == 0 {
        return vec![Line::from("")];
    }

    let cache_key = attachment_cache_key(
        attachment,
        label,
        max_width,
        max_rows,
        border_color,
        caption_color,
    );
    if let Ok(cache) = ATTACHMENT_PREVIEW_CACHE.read()
        && let Some(lines) = cache.get(&cache_key)
    {
        return lines.clone();
    }

    let title = label
        .map(single_line)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "screenshot".to_string());

    let lines = decode_base64_payload(&attachment.data)
        .and_then(|bytes| decode_rgb_image(&bytes, Some(&attachment.media_type)))
        .map(|(rgb, orig_w, orig_h)| {
            render_rgb_preview(
                &rgb,
                orig_w,
                orig_h,
                &title,
                max_width,
                max_rows,
                border_color,
                caption_color,
            )
        })
        .unwrap_or_else(|| fallback_preview_line(&attachment.media_type, max_width, caption_color));

    if let Ok(mut cache) = ATTACHMENT_PREVIEW_CACHE.write() {
        cache.insert(cache_key, lines.clone());
    }
    lines
}

fn attachment_cache_key(
    attachment: &mahcode_core::ImageAttachment,
    label: Option<&str>,
    max_width: u16,
    max_rows: u16,
    border_color: Color,
    caption_color: Color,
) -> AttachmentCacheKey {
    let mut hasher = DefaultHasher::new();
    attachment.media_type.hash(&mut hasher);
    attachment.data.hash(&mut hasher);
    label.hash(&mut hasher);
    max_width.hash(&mut hasher);
    max_rows.hash(&mut hasher);
    border_color.hash(&mut hasher);
    caption_color.hash(&mut hasher);
    AttachmentCacheKey {
        hash: hasher.finish(),
        data_len: attachment.data.len(),
        max_width,
        max_rows,
    }
}

fn decode_base64_payload(raw: &str) -> Option<Vec<u8>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_ENCODED_BYTES {
        return None;
    }

    let payload = if trimmed.starts_with("data:") {
        let (_, rest) = trimmed.split_once(";base64,")?;
        rest.trim()
    } else {
        trimmed
    };
    if payload.is_empty() || payload.len() > MAX_ENCODED_BYTES {
        return None;
    }

    let cleaned: Cow<'_, str> = if payload.bytes().any(|b| b.is_ascii_whitespace()) {
        Cow::Owned(
            payload
                .bytes()
                .filter(|b| !b.is_ascii_whitespace())
                .map(char::from)
                .collect(),
        )
    } else {
        Cow::Borrowed(payload)
    };
    if cleaned.is_empty() || cleaned.len() > MAX_ENCODED_BYTES {
        return None;
    }

    let bytes = base64::engine::general_purpose::STANDARD
        .decode(cleaned.as_bytes())
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(cleaned.as_bytes()))
        .ok()?;
    if bytes.is_empty() || bytes.len() > MAX_DECODED_BYTES {
        return None;
    }
    Some(bytes)
}

fn decode_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);
    limits
}

fn decode_rgb_image(
    bytes: &[u8],
    media_type_hint: Option<&str>,
) -> Option<(image::RgbImage, u32, u32)> {
    if bytes.is_empty() || bytes.len() > MAX_DECODED_BYTES {
        return None;
    }
    let guessed = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let format = guessed.format().or_else(|| {
        media_type_hint
            .map(str::trim)
            .and_then(image::ImageFormat::from_mime_type)
    })?;

    let mut dim_reader = ImageReader::with_format(Cursor::new(bytes), format);
    dim_reader.limits(decode_limits());
    let (orig_w, orig_h) = dim_reader.into_dimensions().ok()?;
    if orig_w == 0 || orig_h == 0 || orig_w > MAX_IMAGE_DIMENSION || orig_h > MAX_IMAGE_DIMENSION {
        return None;
    }

    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(decode_limits());
    let img = reader.decode().ok()?;
    Some((img.to_rgb8(), orig_w, orig_h))
}

#[allow(clippy::too_many_arguments)]
fn render_rgb_preview(
    rgb: &image::RgbImage,
    orig_w: u32,
    orig_h: u32,
    label: &str,
    max_width: u16,
    max_rows: u16,
    border_color: Color,
    caption_color: Color,
) -> Vec<Line<'static>> {
    let title = single_line(label);
    let title = if title.is_empty() {
        "screenshot"
    } else {
        title.as_str()
    };

    if max_width < 12 {
        let caption = truncate_cells(&format!("[{title} {orig_w}×{orig_h}]"), usize::from(max_width));
        return vec![Line::from(Span::styled(
            caption,
            Style::default()
                .fg(caption_color)
                .add_modifier(Modifier::DIM),
        ))];
    }

    let max_inner_w = usize::from(max_width.saturating_sub(2)).max(1);
    let max_pixel_h = (usize::from(max_rows.max(1)) * 2).max(2);
    let scale = (max_inner_w as f64 / orig_w as f64)
        .min(max_pixel_h as f64 / orig_h as f64)
        .min(1.0);
    let tw = ((orig_w as f64 * scale).round() as usize).clamp(1, max_inner_w);
    let mut th = ((orig_h as f64 * scale).round() as usize).clamp(2, max_pixel_h);
    if th % 2 != 0 {
        if th < max_pixel_h {
            th += 1;
        } else {
            th = th.saturating_sub(1).max(2);
        }
    }

    let resized: Cow<'_, image::RgbImage> =
        if rgb.width() == tw as u32 && rgb.height() == th as u32 {
            Cow::Borrowed(rgb)
        } else {
            Cow::Owned(image::imageops::resize(
                rgb,
                tw as u32,
                th as u32,
                FilterType::Triangle,
            ))
        };

    let border_style = Style::default().fg(border_color);
    let caption_style = Style::default().fg(caption_color);

    let mut lines = Vec::with_capacity(3 + th / 2);
    let caption = truncate_cells(&format!("{title} · {orig_w}×{orig_h}"), usize::from(max_width));
    lines.push(Line::from(Span::styled(caption, caption_style)));
    lines.push(Line::from(Span::styled(
        format!("┌{}┐", "─".repeat(tw)),
        border_style,
    )));

    for y in (0..th).step_by(2) {
        let mut spans = Vec::with_capacity(tw + 2);
        spans.push(Span::styled("│", border_style));
        for x in 0..tw {
            let top = resized.get_pixel(x as u32, y as u32).0;
            let bot = if y + 1 < th {
                resized.get_pixel(x as u32, (y + 1) as u32).0
            } else {
                top
            };
            spans.push(Span::styled(
                "▀",
                Style::default()
                    .fg(Color::Rgb(top[0], top[1], top[2]))
                    .bg(Color::Rgb(bot[0], bot[1], bot[2])),
            ));
        }
        spans.push(Span::styled("│", border_style));
        lines.push(Line::from(spans));
    }

    lines.push(Line::from(Span::styled(
        format!("└{}┘", "─".repeat(tw)),
        border_style,
    )));

    lines
}

fn fallback_preview_line(
    media_type: &str,
    max_width: u16,
    caption_color: Color,
) -> Vec<Line<'static>> {
    let mime = single_line(media_type);
    let mime = if mime.is_empty() {
        "unknown"
    } else {
        mime.as_str()
    };
    let text = truncate_cells(
        &format!("[image · {mime} · preview unavailable]"),
        usize::from(max_width),
    );
    vec![Line::from(Span::styled(
        text,
        Style::default()
            .fg(caption_color)
            .add_modifier(Modifier::DIM),
    ))]
}

/// Truncates `text` at grapheme boundaries so its terminal display width is
/// strictly `<= max_width`, appending `…` when truncated.
pub(crate) fn truncate_cells(text: &str, max_width: usize) -> String {
    if usize::from(text.cell_width()) <= max_width {
        return text.to_string();
    }
    if max_width == 0 {
        return String::new();
    }
    if max_width == 1 {
        return "…".to_string();
    }
    let limit = max_width - 1;
    let mut output = String::new();
    let mut used = 0;
    for grapheme in Line::from(text.to_string()).styled_graphemes(Style::default()) {
        let cw = usize::from(grapheme.symbol.cell_width());
        if used + cw > limit {
            break;
        }
        output.push_str(grapheme.symbol);
        used += cw;
    }
    output.push('…');
    output
}

#[cfg(test)]
#[path = "image_preview_tests.rs"]
mod tests;
