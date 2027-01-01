//! Composer attachment strip (48x48 picture thumbnails, file chips, progress, retry, remove,
//! inline errors) and drop-target overlay. Mirrors `Attachments.tsx` and `FileChips.tsx`.
//!
//! No `clip_rounded`, `mask_fade_*`, `group_opacity`, or looping animations at rest: Rune keeps
//! partial redraw active and asks for zero frames when idle.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use rune::{Color, El, Image, ImageCache, ImageLimits, SurfaceFit, col, el, row, text};

use super::State;
use super::kit::{self, Theme, icons, radius, size, space};
use crate::model::composer_attachments::{
    AttachmentKind, ComposerAttachment, MAX_FILE_BYTES, UploadPhase, format_size,
};
use crate::model::pictures::MAX_IMAGE_PIXELS;

#[path = "composer_attachments_state.rs"]
mod actions;
pub use actions::PendingSend;

const THUMB_SIZE: f32 = 48.0;
const THUMB_RADIUS: f32 = 8.0;
const CHIP_WIDTH: f32 = 224.0;
const BAR_H: f32 = 4.0;
const BAR_INSET_Y: f32 = 4.0;

/// Off-UI-thread decoded thumbnail cache for composer pictures.
#[derive(Default)]
pub struct ComposerThumbStore {
    cache: RefCell<Option<ImageCache>>,
    images: RefCell<HashMap<String, Image>>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl ComposerThumbStore {
    pub fn connect_wake(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        *self.cache.borrow_mut() = Some(ImageCache::new(Arc::clone(&wake)));
        self.wake = Some(wake);
    }

    pub fn image_for(&self, id: &str, bytes: &Arc<[u8]>) -> Image {
        if let Some(existing) = self.images.borrow().get(id) {
            return existing.clone();
        }
        let mut cache_ref = self.cache.borrow_mut();
        let cache = cache_ref.get_or_insert_with(|| {
            let wake = self.wake.clone().unwrap_or_else(|| Arc::new(|| {}));
            ImageCache::new(wake)
        });
        let limits = ImageLimits::new()
            .with_max_pixels(MAX_IMAGE_PIXELS)
            .with_max_encoded_bytes(MAX_FILE_BYTES)
            .with_first_frame_only(true);
        let img = cache.load_resized_with_limits(
            Arc::clone(bytes),
            [THUMB_SIZE * 2.0, THUMB_SIZE * 2.0],
            1.0,
            SurfaceFit::Fill,
            limits,
        );
        self.images.borrow_mut().insert(id.to_owned(), img.clone());
        img
    }

    /// Blocks until all cached thumbnails finish decoding (used in headless snapshots).
    pub fn wait_all(&self) {
        for img in self.images.borrow().values() {
            let _ = img.wait();
        }
    }

    pub fn evict(&self, id: &str) {
        if let Some(img) = self.images.borrow_mut().remove(id)
            && let Some(cache) = self.cache.borrow().as_ref()
        {
            cache.evict(img.id());
        }
    }
}

/// 1 px border drawn as an overlay child so `.pixels_fit(...)` is not tinted white.
fn edge(color: Color) -> El {
    el().w_full()
        .h_full()
        .radius(THUMB_RADIUS)
        .border(1.0, color)
}

pub fn middle_truncate(name: &str) -> (String, String) {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= 14 {
        return (name.to_owned(), String::new());
    }
    let split = chars.len() - 9;
    let head: String = chars[..split].iter().collect();
    let tail: String = chars[split..].iter().collect();
    (head, tail)
}

pub(super) fn file_name(theme: &Theme, name: &str) -> El {
    let (head, tail) = middle_truncate(name);
    let mut name_row = row().w_full().min_w(0.0).child(
        text(head)
            .font(theme.text(size::SMALL, 500.0))
            .color(theme.fg)
            .truncate()
            .shrink(),
    );
    if !tail.is_empty() {
        name_row = name_row.child(
            text(tail)
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.fg)
                .shrink_by(0.0),
        );
    }
    name_row
}

pub(super) fn file_icon(name: &str) -> &'static rune::Icon {
    let lower = name.to_ascii_lowercase();
    let image_name = lower.strip_suffix(".bin").unwrap_or(&lower);
    if matches!(
        image_name.rsplit_once('.').map(|(_, ext)| ext),
        Some(
            "heic"
                | "heif"
                | "svg"
                | "bmp"
                | "tif"
                | "tiff"
                | "ico"
                | "png"
                | "jpg"
                | "jpeg"
                | "gif"
                | "webp"
        )
    ) {
        return &icons::IMAGE;
    }
    match lower.rsplit_once('.').map(|(_, ext)| ext) {
        Some("pdf" | "doc" | "docx" | "docm" | "odt" | "rtf" | "txt" | "md" | "pages") => {
            &icons::FILE_TEXT
        }
        Some("xls" | "xlsx" | "xlsm" | "ods" | "csv" | "tsv" | "numbers") => &icons::FILE_TABLE,
        Some("ppt" | "pptx" | "pptm" | "odp" | "key") => &icons::PRESENTATION,
        Some("zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar") => &icons::FILE_ARCHIVE,
        Some("mp3" | "wav" | "m4a" | "ogg" | "flac" | "aac") => &icons::FILE_AUDIO,
        Some("mp4" | "mov" | "webm" | "mkv" | "avi" | "m4v") => &icons::FILE_VIDEO,
        Some(
            "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "java" | "kt" | "swift" | "c" | "h"
            | "cpp" | "hpp" | "cs" | "rb" | "php" | "sh" | "sql" | "html" | "css" | "json" | "yaml"
            | "yml" | "toml" | "xml",
        ) => &icons::BRACES,
        _ => &icons::FILE,
    }
}

fn progress_bar(theme: &Theme, id: &str, left: f32, width: f32, progress: f32) -> El {
    let fill_w = (width * progress.clamp(0.0, 1.0)).round();
    let r = BAR_H / 2.0;
    let top = THUMB_SIZE - BAR_INSET_Y - BAR_H;
    row()
        .key(format!("att-progress-{id}"))
        .absolute(left, top)
        .w(width)
        .h(BAR_H)
        .radius(r)
        .fill(theme.fg.alpha(0.15))
        .child(el().h_full().w(fill_w).radius(r).fill(theme.accent))
}

fn preparing_chip(a: &ComposerAttachment, theme: &Theme) -> El {
    let name_row = file_name(theme, &a.name);
    let remove_id = a.id.clone();
    row()
        .key(format!("att-prep-{}", a.id))
        .h(THUMB_SIZE)
        .w(CHIP_WIDTH)
        .max_w_full()
        .shrink_by(0.0)
        .pl(space::M)
        .pr(space::XS)
        .gap(space::S)
        .radius(radius::M)
        .border(1.0, theme.border)
        .fill(theme.raised)
        .center_y()
        .child(kit::spinner_ring(
            theme,
            16.0,
            theme.muted,
            !theme.avatar_motion,
        ))
        .child(
            col().grow(1.0).min_w(0.0).child(name_row).child(
                text("Preparing…")
                    .font(theme.text(size::SMALL - 1.0, 400.0))
                    .color(theme.faint)
                    .truncate(),
            ),
        )
        .child(kit::icon_button(
            theme,
            &format!("remove-att-{}", a.id),
            &icons::CLOSE,
            &format!("Remove {}", a.name),
            move |st: &mut State| st.remove_attachment(&remove_id),
        ))
}

fn thumbnail(s: &State, a: &ComposerAttachment, theme: &Theme) -> El {
    let AttachmentKind::Picture { bytes, .. } = &a.kind else {
        return el();
    };
    let img = s.composer_thumbs.image_for(&a.id, bytes);
    let failed = matches!(a.phase, UploadPhase::Failed(_));
    let uploading = matches!(a.phase, UploadPhase::Uploading);
    let border_color = if failed { theme.danger } else { theme.border };

    let mut pic = if img.is_ready() && img.error().is_none() {
        el().size(THUMB_SIZE, THUMB_SIZE)
            .radius(THUMB_RADIUS)
            .fill(theme.raised)
            .pixels_fit(img.pixels(), SurfaceFit::Fill)
            .child(edge(border_color))
    } else {
        el().size(THUMB_SIZE, THUMB_SIZE)
            .radius(THUMB_RADIUS)
            .fill(theme.raised)
            .border(1.0, border_color)
    };

    if uploading {
        pic = pic.child(progress_bar(
            theme,
            &a.id,
            THUMB_RADIUS,
            THUMB_SIZE - THUMB_RADIUS * 2.0,
            a.progress,
        ));
    }

    if failed {
        let retry_id = a.id.clone();
        pic = pic.child(
            kit::focusable(col(), theme)
                .key(format!("retry-att-{}", a.id))
                .absolute(0.0, 0.0)
                .size(THUMB_SIZE, THUMB_SIZE)
                .radius(THUMB_RADIUS)
                .fill(Color::BLACK.alpha(0.55))
                .center()
                .role("button")
                .label(format!("Retry {}", a.name))
                .help("Upload failed. Retry")
                .on_press(move |st: &mut State| st.retry_attachment(&retry_id))
                .child(icons::view(&icons::REFRESH, 16.0, Color::WHITE)),
        );
    }

    let remove_id = a.id.clone();
    let remove_btn = kit::focusable(row(), theme)
        .key(format!("remove-att-{}", a.id))
        .absolute(THUMB_SIZE - 20.0, 2.0)
        .size(20.0, 20.0)
        .radius(radius::PILL)
        .border(1.0, theme.border)
        .fill(theme.panel)
        .center()
        .role("button")
        .label(format!("Remove {}", a.name))
        .help("Remove")
        .on_press(move |st: &mut State| st.remove_attachment(&remove_id))
        .child(icons::view(&icons::CLOSE, 11.0, theme.muted));

    el().key(format!("att-thumb-{}", a.id))
        .size(THUMB_SIZE, THUMB_SIZE)
        .shrink_by(0.0)
        .child(pic)
        .child(remove_btn)
}

fn file_chip(a: &ComposerAttachment, theme: &Theme) -> El {
    let failed = matches!(a.phase, UploadPhase::Failed(_));
    let uploading = matches!(a.phase, UploadPhase::Uploading);
    let name_row = file_name(theme, &a.name);

    let subtitle = match &a.phase {
        UploadPhase::Preparing => "Preparing…".to_owned(),
        UploadPhase::Failed(_) => "Upload failed".to_owned(),
        UploadPhase::Uploading => format!("Uploading {}%", (a.progress * 100.0).round() as u32),
        UploadPhase::Ready | UploadPhase::Done => format_size(a.size),
    };

    let mut chip = row()
        .key(format!("att-file-{}", a.id))
        .h(THUMB_SIZE)
        .w(CHIP_WIDTH)
        .max_w_full()
        .shrink_by(0.0)
        .pl(space::M)
        .pr(space::XS)
        .gap(space::S)
        .radius(radius::M)
        .border(
            1.0,
            if failed {
                theme.danger.alpha(0.6)
            } else {
                theme.border
            },
        )
        .fill(theme.raised)
        .center_y()
        .child(icons::view(
            file_icon(&a.name),
            16.0,
            if failed { theme.danger } else { theme.muted },
        ))
        .child(
            col().grow(1.0).min_w(0.0).child(name_row).child(
                text(subtitle)
                    .font(theme.text(size::SMALL - 1.0, 400.0))
                    .color(if failed { theme.danger } else { theme.faint })
                    .truncate(),
            ),
        );

    if failed {
        let retry_id = a.id.clone();
        chip = chip.child(kit::icon_button(
            theme,
            &format!("retry-att-{}", a.id),
            &icons::REFRESH,
            &format!("Retry {}", a.name),
            move |st: &mut State| st.retry_attachment(&retry_id),
        ));
    }

    let remove_id = a.id.clone();
    chip = chip.child(kit::icon_button(
        theme,
        &format!("remove-att-{}", a.id),
        &icons::CLOSE,
        &format!("Remove {}", a.name),
        move |st: &mut State| st.remove_attachment(&remove_id),
    ));

    if uploading {
        let inset_x = space::M;
        chip = chip.child(progress_bar(
            theme,
            &a.id,
            inset_x,
            CHIP_WIDTH - inset_x * 2.0,
            a.progress,
        ));
    }
    chip
}

/// Strip of pending thumbnails, file chips, and inline validation/upload errors.
pub fn strip_view(s: &State, session_id: &str, theme: &Theme) -> Option<El> {
    let entry = s.attachments.get(session_id)?;
    if entry.items.is_empty() && entry.errors.is_empty() {
        return None;
    }

    let mut stack = col().w_full().gap(space::S);
    if !entry.items.is_empty() {
        let strip = row()
            .key("attachment-strip")
            .w_full()
            .flex_wrap()
            .gap(space::S)
            .px(space::M)
            .pt(space::M)
            .children(entry.items.iter().map(|a| {
                if a.phase == UploadPhase::Preparing {
                    preparing_chip(a, theme)
                } else if a.is_picture() {
                    thumbnail(s, a, theme)
                } else {
                    file_chip(a, theme)
                }
            }));
        stack = stack.child(strip);
    }

    if !entry.errors.is_empty() {
        let list = col()
            .key("attachment-error-list")
            .grow(1.0)
            .min_w(0.0)
            .min_h(28.0)
            .justify_center()
            .gap(2.0)
            .children(entry.errors.iter().enumerate().map(|(i, err)| {
                text(err.clone())
                    .key(format!("attachment-error-{i}"))
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.danger)
                    .wrap()
            }));
        let banner = row()
            .key("attachment-errors")
            .w_full()
            .px(space::M)
            .pt(space::XS)
            .child(
                row()
                    .w_full()
                    .gap(space::S)
                    .items_start()
                    .px(space::M)
                    .py(space::S)
                    .radius(radius::M)
                    .border(1.0, theme.danger.alpha(0.3))
                    .fill(theme.danger.alpha(0.05))
                    .child(list)
                    .child(kit::icon_button(
                        theme,
                        "dismiss-attachment-errors",
                        &icons::CLOSE,
                        "Dismiss",
                        State::dismiss_attachment_errors,
                    )),
            );
        stack = stack.child(banner);
    }

    Some(stack)
}

/// Overlay shown on the message box while files are dragged over the chat.
pub fn drop_overlay(theme: &Theme) -> El {
    row()
        .key("drop-files-overlay")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .radius(radius::L)
        .fill(theme.panel.alpha(0.92))
        .border(1.5, theme.accent)
        .border_dash(4.0, 4.0)
        .center()
        .child(
            text("Drop files here")
                .font(theme.text(size::BODY, 500.0))
                .color(theme.accent),
        )
}
