//! Composer attachment strip (48x48 picture thumbnails, file chips, progress, retry, remove,
//! inline errors) and drop-target overlay. Mirrors `Attachments.tsx` and `FileChips.tsx`.
//!
//! No `clip_rounded`, `mask_fade_*`, `group_opacity`, or looping animations at rest: Rune keeps
//! partial redraw active and asks for zero frames when idle.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;

use rune::{
    ClipboardContent, Color, El, FileDialogOptions, Image, ImageCache, ImageLimits, SurfaceFit, Tx,
    col, el, row, text,
};

use super::State;
use super::kit::{self, Theme, icons, radius, size, space};
use crate::model::composer_attachments::{
    AttachmentKind, ComposerAttachment, MAX_FILE_BYTES, UploadPhase, add_pasted_image, add_paths,
    build_message_content, format_size, is_accepted_image_ext,
};
use crate::model::pictures::MAX_IMAGE_PIXELS;
use crate::model::uploads::{UploadBytes, UploadCommand, UploadEvent};

/// Pending send waiting for all attachments in a chat to finish uploading.
#[derive(Clone, Debug)]
pub struct PendingSend {
    pub steer: bool,
    pub text: String,
    pub attachment_ids: Vec<String>,
}

const THUMB_SIZE: f32 = 48.0;
const CHIP_WIDTH: f32 = 224.0;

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
    el().w_full().h_full().radius(8.0).border(1.0, color)
}

fn middle_truncate(name: &str) -> (String, String) {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= 14 {
        return (name.to_owned(), String::new());
    }
    let split = chars.len() - 9;
    let head: String = chars[..split].iter().collect();
    let tail: String = chars[split..].iter().collect();
    (head, tail)
}

fn progress_bar(theme: &Theme, width: f32, top: f32, progress: f32) -> El {
    let fill_w = (width * progress.clamp(0.0, 1.0)).round();
    row()
        .absolute(0.0, top)
        .w(width)
        .h(4.0)
        .fill(theme.fg.alpha(0.15))
        .child(el().h_full().w(fill_w).fill(theme.accent))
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
            .radius(8.0)
            .fill(theme.raised)
            .pixels_fit(img.pixels(), SurfaceFit::Fill)
            .child(edge(border_color))
    } else {
        el().size(THUMB_SIZE, THUMB_SIZE)
            .radius(8.0)
            .fill(theme.raised)
            .border(1.0, border_color)
    };

    if uploading {
        pic = pic.child(progress_bar(
            theme,
            THUMB_SIZE,
            THUMB_SIZE - 4.0,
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
                .radius(8.0)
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
    let (head, tail) = middle_truncate(&a.name);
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

    let subtitle = match &a.phase {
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
            &icons::FILE_TEXT,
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
        chip = chip.child(progress_bar(
            theme,
            CHIP_WIDTH,
            THUMB_SIZE - 4.0,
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
                if a.is_picture() {
                    thumbnail(s, a, theme)
                } else {
                    file_chip(a, theme)
                }
            }));
        stack = stack.child(strip);
    }

    if !entry.errors.is_empty() {
        let list = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .children(entry.errors.iter().map(|err| {
                text(err.clone())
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

/// `+` button at the left of the composer toolbar; opens a multi-file dialog.
pub fn attach_button(theme: &Theme, enabled: bool) -> El {
    kit::icon_button(
        theme,
        "attach",
        &icons::PLUS,
        "Attach files",
        |_: &mut State, tx: &mut Tx| {
            let options = FileDialogOptions {
                title: "Attach files".into(),
                ..Default::default()
            };
            tx.open_files(options, |s: &mut State, res, _| {
                if let Ok(Some(paths)) = res {
                    s.attach_paths(&paths);
                }
            });
        },
    )
    .disabled(!enabled)
}

impl State {
    pub fn connect_uploads(&mut self, tx: Sender<UploadCommand>) {
        self.upload_tx = Some(tx);
    }

    pub fn stop_uploads(&mut self) {
        if let Some(tx) = self.upload_tx.take() {
            let _ = tx.send(UploadCommand::Stop);
        }
    }

    pub fn can_attach(&self) -> bool {
        self.managed.is_none() && self.bot().is_some_and(|b| !b.private)
    }

    pub fn attachments_of(&self, session_id: &str) -> &[ComposerAttachment] {
        self.attachments
            .get(session_id)
            .map_or(&[], |a| a.items.as_slice())
    }

    pub fn has_pending_send(&self, session_id: &str) -> bool {
        self.pending_send.contains_key(session_id)
    }

    pub fn attach_paths(&mut self, paths: &[PathBuf]) {
        self.composer_dragging = false;
        let Some(session_id) = self.own_session_id() else {
            return;
        };
        if !self.can_attach() || paths.is_empty() {
            return;
        }
        let entry = self.attachments.entry(session_id).or_default();
        let res = add_paths(&entry.items, paths);
        entry.items = res.attachments;
        entry.errors = res.errors;
    }

    pub fn attach_pasted_image(&mut self, png_bytes: Vec<u8>, dims: [u32; 2]) {
        let Some(session_id) = self.own_session_id() else {
            return;
        };
        if !self.can_attach() {
            return;
        }
        let entry = self.attachments.entry(session_id).or_default();
        let res = add_pasted_image(&entry.items, png_bytes, dims);
        entry.items = res.attachments;
        entry.errors = res.errors;
    }

    /// Handles clipboard paste in the composer field; returns `true` when attachments were taken.
    pub fn paste_attachments(&mut self, content: &ClipboardContent, _tx: &mut Tx) -> bool {
        if !self.can_attach() {
            return false;
        }
        let files = content.files();
        if !files.is_empty() {
            // Word/Excel puts an image beside text; if all files are images and text has more
            // than just filenames, let the default text paste run.
            let all_images = files.iter().all(|p| is_accepted_image_ext(p));
            let text = content.text().trim();
            if all_images && !text.is_empty() {
                let names: std::collections::HashSet<&str> = files
                    .iter()
                    .filter_map(|p| p.file_name().and_then(|n| n.to_str()))
                    .collect();
                let only_names = text.lines().all(|line| {
                    let base = Path::new(line.trim())
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("");
                    names.contains(base)
                });
                if !only_names {
                    return false;
                }
            }
            self.attach_paths(files);
            return true;
        }
        if let Some(img) = content.image() {
            if !content.text().trim().is_empty() {
                return false;
            }
            let (w, h) = img.size();
            self.attach_pasted_image(img.png().to_vec(), [w, h]);
            return true;
        }
        false
    }

    pub fn remove_attachment(&mut self, id: &str) {
        let Some(session_id) = self.own_session_id() else {
            return;
        };
        let Some(entry) = self.attachments.get_mut(&session_id) else {
            return;
        };
        if let Some(pos) = entry.items.iter().position(|a| a.id == id) {
            let removed = entry.items.remove(pos);
            self.composer_thumbs.evict(&removed.id);
            if let Some(tx) = &self.upload_tx {
                let _ = tx.send(UploadCommand::Cancel {
                    session_id: session_id.clone(),
                    attachment_id: removed.id,
                    upload_id: removed.upload_id,
                });
            }
            if let Some(pending) = self.pending_send.get(&session_id)
                && pending.attachment_ids.iter().any(|aid| aid == id)
            {
                self.pending_send.remove(&session_id);
            }
        }
        entry.errors.clear();
    }

    pub fn retry_attachment(&mut self, id: &str) {
        let Some(session_id) = self.own_session_id() else {
            return;
        };
        let Some(entry) = self.attachments.get_mut(&session_id) else {
            return;
        };
        let Some(att) = entry.items.iter_mut().find(|a| a.id == id) else {
            return;
        };
        att.phase = UploadPhase::Uploading;
        att.progress = 0.0;
        att.upload_id = None;
        let cmd = UploadCommand::Start {
            session_id: session_id.clone(),
            attachment_id: att.id.clone(),
            name: att.name.clone(),
            source: UploadBytes::from_attachment(att),
        };
        entry.errors.clear();
        if let Some(tx) = &self.upload_tx {
            let _ = tx.send(cmd);
        }
    }

    pub fn dismiss_attachment_errors(&mut self) {
        if let Some(session_id) = self.own_session_id()
            && let Some(entry) = self.attachments.get_mut(&session_id)
        {
            entry.errors.clear();
        }
    }

    pub(crate) fn start_send_with_attachments(
        &mut self,
        session_id: &str,
        text: String,
        steer: bool,
    ) {
        if self.pending_send.contains_key(session_id) {
            return;
        }
        let Some(entry) = self.attachments.get_mut(session_id) else {
            return;
        };
        let attachment_ids: Vec<String> = entry.items.iter().map(|a| a.id.clone()).collect();
        if attachment_ids.is_empty() {
            return;
        }
        entry.errors.clear();
        self.pending_send.insert(
            session_id.to_owned(),
            PendingSend {
                steer,
                text,
                attachment_ids,
            },
        );
        self.drive_pending_send(session_id);
    }

    fn drive_pending_send(&mut self, session_id: &str) {
        let Some(pending) = self.pending_send.get(session_id).cloned() else {
            return;
        };
        let Some(entry) = self.attachments.get_mut(session_id) else {
            self.pending_send.remove(session_id);
            return;
        };

        let mut all_done = true;
        for aid in &pending.attachment_ids {
            let Some(att) = entry.items.iter_mut().find(|a| &a.id == aid) else {
                self.pending_send.remove(session_id);
                return;
            };
            if att
                .stored
                .as_ref()
                .is_some_and(|s| s.session_id == session_id)
            {
                continue;
            }
            all_done = false;
            if matches!(att.phase, UploadPhase::Ready | UploadPhase::Failed(_)) {
                att.phase = UploadPhase::Uploading;
                att.progress = 0.0;
                att.upload_id = None;
                let cmd = UploadCommand::Start {
                    session_id: session_id.to_owned(),
                    attachment_id: att.id.clone(),
                    name: att.name.clone(),
                    source: UploadBytes::from_attachment(att),
                };
                if let Some(tx) = &self.upload_tx {
                    let _ = tx.send(cmd);
                } else {
                    att.phase = UploadPhase::Failed("No daemon connection".to_owned());
                    self.pending_send.remove(session_id);
                    return;
                }
            }
        }

        if all_done {
            let mut lines = Vec::new();
            for aid in &pending.attachment_ids {
                if let Some(att) = entry.items.iter().find(|a| &a.id == aid)
                    && let Some(stored) = &att.stored
                {
                    lines.extend(stored.lines.iter().cloned());
                }
            }
            let content = build_message_content(&pending.text, &lines);
            self.pending_send.remove(session_id);
            self.attachments.remove(session_id);
            for aid in &pending.attachment_ids {
                self.composer_thumbs.evict(aid);
            }
            self.dispatch_message(session_id, content, pending.steer);
        }
    }

    pub fn apply_upload(&mut self, event: UploadEvent) {
        match event {
            UploadEvent::Started {
                session_id,
                attachment_id,
                upload_id,
            } => {
                if let Some(entry) = self.attachments.get_mut(&session_id)
                    && let Some(att) = entry.items.iter_mut().find(|a| a.id == attachment_id)
                {
                    att.upload_id = Some(upload_id);
                }
            }
            UploadEvent::Progress {
                session_id,
                attachment_id,
                progress,
            } => {
                if let Some(entry) = self.attachments.get_mut(&session_id)
                    && let Some(att) = entry.items.iter_mut().find(|a| a.id == attachment_id)
                {
                    att.progress = progress;
                }
            }
            UploadEvent::Done {
                session_id,
                attachment_id,
                stored,
            } => {
                if let Some(entry) = self.attachments.get_mut(&session_id)
                    && let Some(att) = entry.items.iter_mut().find(|a| a.id == attachment_id)
                {
                    att.phase = UploadPhase::Done;
                    att.progress = 1.0;
                    att.stored = Some(stored);
                }
                self.drive_pending_send(&session_id);
            }
            UploadEvent::Failed {
                session_id,
                attachment_id,
                error,
            } => {
                if let Some(entry) = self.attachments.get_mut(&session_id) {
                    if let Some(att) = entry.items.iter_mut().find(|a| a.id == attachment_id) {
                        att.phase = UploadPhase::Failed(error.clone());
                    }
                    if !entry.errors.contains(&error) {
                        entry.errors.push(error);
                    }
                }
                self.pending_send.remove(&session_id);
            }
        }
    }
}
