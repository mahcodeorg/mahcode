//! Picture cache (backed by Rune's `ImageCache` for off-thread decoding) and transcript views.
//!
//! No `clip_rounded`, `mask_fade_*`, or group opacity is used on or around pictures: rounding
//! happens directly on the image element with `.radius(8.0)` so Rune keeps partial redraw active.

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::mpsc::Sender;

use rune::{El, Image, ImageCache, ImageLimits, SurfaceFit, Tx, col, el, row, text};

use crate::model::attachments::{AttachmentRef, SentFileRef};
use crate::model::pictures::{
    self, Command, LoadedPicture, MAX_CACHE_BYTES, MAX_FILE_BYTES, MAX_IMAGE_PIXELS,
    MAX_PREVIEW_SIDE, PictureKey, PictureMessage, PictureSize, preview_size,
};
use crate::model::source::Source;
use crate::ui::State;
use crate::ui::kit::{self, Theme, icons, radius, size, space};

/// Maximum height of an inline reply image preview (`max-h-64` in `ImagePreviews.tsx`).
pub const MAX_REPLY_IMAGE_HEIGHT: f32 = 256.0;
/// Size of a sent message thumbnail (`64x64` in `Transcript.tsx`).
pub const SENT_THUMB_SIZE: f32 = 64.0;

#[derive(Clone, Debug)]
pub enum Entry {
    Loading,
    Ready {
        image: Image,
        dims: [u32; 2],
        decoded_bytes: usize,
        /// Encoded source bytes kept for `PictureSize::Full` so `ImageMenu` can save verbatim.
        save_bytes: Option<Arc<[u8]>>,
    },
    Failed(String),
}

type CacheKey = (PictureKey, PictureSize);

fn image_id(key: &PictureKey, size: PictureSize, bytes: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (i, slot) in out.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        let mut h = DefaultHasher::new();
        i.hash(&mut h);
        key.hash(&mut h);
        size.hash(&mut h);
        bytes.hash(&mut h);
        slot.copy_from_slice(&h.finish().to_le_bytes());
    }
    out
}

/// Computes display dimensions fitting inside `max_w x max_h` without enlarging.
pub fn display_size(dims: [u32; 2], max_w: f32, max_h: f32) -> [f32; 2] {
    let (w, h) = (dims[0] as f32, dims[1] as f32);
    if w <= 0.0 || h <= 0.0 {
        return [SENT_THUMB_SIZE, SENT_THUMB_SIZE];
    }
    let scale = (max_w / w).min(max_h / h).min(1.0);
    [(w * scale).round().max(1.0), (h * scale).round().max(1.0)]
}

/// Bounded LRU picture store holding decoded Rune `Image` handles and failure states.
#[derive(Default)]
pub struct PictureStore {
    cache: Option<ImageCache>,
    entries: HashMap<CacheKey, Entry>,
    order: VecDeque<CacheKey>,
    total_bytes: usize,
    sender: Option<Sender<Command>>,
    requested: RefCell<HashSet<CacheKey>>,
    /// When set (fixtures/tests), picture reads are served directly from this source.
    fixtures: Option<Source>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl PictureStore {
    pub fn connect(&mut self, sender: Sender<Command>) {
        self.sender = Some(sender);
    }

    pub fn connect_fixtures(&mut self, source: Source) {
        self.fixtures = Some(source);
    }

    pub fn connect_wake(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let cache_wake = Arc::clone(&wake);
        self.wake = Some(wake);
        self.cache = Some(ImageCache::new(cache_wake));
    }

    /// Clears all cached pictures and sender state for a server switch while keeping `wake`.
    pub fn reset(&mut self) {
        self.cache = self.wake.as_ref().map(|w| ImageCache::new(Arc::clone(w)));
        self.entries.clear();
        self.order.clear();
        self.total_bytes = 0;
        self.sender = None;
        self.requested.borrow_mut().clear();
        self.fixtures = None;
    }

    fn cache(&self) -> Option<&ImageCache> {
        self.cache.as_ref()
    }

    fn ensure_cache(&mut self) -> &ImageCache {
        if self.cache.is_none() {
            let wake = self.wake.clone().unwrap_or_else(|| Arc::new(|| {}));
            self.cache = Some(ImageCache::new(wake));
        }
        self.cache.as_ref().expect("cache initialized")
    }

    pub fn get(&self, key: &PictureKey, sz: PictureSize) -> Option<&Entry> {
        self.entries.get(&(key.clone(), sz))
    }

    /// Requests a picture when a visible row needs it. Deduplicates repeated view calls.
    pub fn ensure_requested(&self, key: &PictureKey, sz: PictureSize) {
        let id = (key.clone(), sz);
        if self.entries.contains_key(&id) || !self.requested.borrow_mut().insert(id.clone()) {
            return;
        }
        if let Some(tx) = &self.sender {
            let _ = tx.send(Command::Fetch {
                key: id.0,
                size: id.1,
                retry: false,
            });
        }
    }

    /// Synchronously fetches and decodes pictures referenced by `messages` (for fixtures/snapshots).
    pub fn preload_fixtures(
        &mut self,
        session_id: &str,
        messages: &[crate::model::types::Message],
    ) {
        for msg in messages {
            match msg.role {
                crate::model::types::Role::User => {
                    let split = crate::model::attachments::split_attachments(&msg.content);
                    for img in split.images {
                        let key = PictureKey::Attachment {
                            session_id: if img.session_id.is_empty() {
                                session_id.to_owned()
                            } else {
                                img.session_id
                            },
                            name: img.name,
                        };
                        self.requested
                            .borrow_mut()
                            .insert((key, PictureSize::Preview));
                    }
                }
                crate::model::types::Role::Assistant => {
                    for src in markdown_image_srcs(&msg.content) {
                        if let Some(path) = crate::model::attachments::local_image_path(&src) {
                            let key = PictureKey::File {
                                session_id: session_id.to_owned(),
                                path,
                            };
                            self.requested
                                .borrow_mut()
                                .insert((key, PictureSize::Preview));
                        }
                    }
                }
                _ => {}
            }
            for call in &msg.tool_calls {
                if let Some(path) = crate::model::attachments::tool_preview_path(
                    &call.tool_name,
                    call.result.as_deref(),
                ) {
                    let key = PictureKey::File {
                        session_id: session_id.to_owned(),
                        path,
                    };
                    self.requested
                        .borrow_mut()
                        .insert((key, PictureSize::Preview));
                }
            }
        }
        self.serve_fixtures();
    }

    /// Synchronously fetches and decodes any requested fixtures pictures (used in headless tests).
    pub fn serve_fixtures(&mut self) {
        let Some(source) = self.fixtures.clone() else {
            return;
        };
        let pending: Vec<CacheKey> = self.requested.borrow().iter().cloned().collect();
        if pending.is_empty() {
            return;
        }
        let mut batch = Vec::new();
        for (key, sz) in pending {
            if matches!(
                self.entries.get(&(key.clone(), sz)),
                Some(Entry::Ready { .. } | Entry::Failed(_))
            ) {
                continue;
            }
            match pictures::fetch(&source, &key) {
                Ok(([width, height], bytes)) => {
                    batch.push(PictureMessage::Ready(LoadedPicture {
                        key,
                        size: sz,
                        width,
                        height,
                        bytes: Arc::from(bytes),
                    }));
                }
                Err(message) => {
                    batch.push(PictureMessage::Failed(pictures::PictureError {
                        key,
                        size: sz,
                        message,
                    }));
                }
            }
        }
        if !batch.is_empty() {
            self.apply_batch(batch);
            // Wait for Rune's background decode so snapshots see finished pixels immediately.
            for entry in self.entries.values() {
                if let Entry::Ready { image, .. } = entry {
                    let _ = image.wait();
                }
            }
        }
    }

    /// Retries a failed picture load after user press.
    pub fn retry(&mut self, key: PictureKey, sz: PictureSize) {
        let id = (key.clone(), sz);
        self.remove_entry(&id);
        self.entries.insert(id.clone(), Entry::Loading);
        self.requested.borrow_mut().insert(id.clone());
        if let Some(tx) = &self.sender {
            let _ = tx.send(Command::Fetch {
                key,
                size: sz,
                retry: true,
            });
        }
    }

    /// Applies a coalesced batch of worker results in ONE state update.
    pub fn apply_batch(&mut self, batch: Vec<PictureMessage>) {
        if batch.is_empty() {
            return;
        }
        let limits = ImageLimits::new()
            .with_max_pixels(MAX_IMAGE_PIXELS)
            .with_max_encoded_bytes(MAX_FILE_BYTES as u64)
            .with_first_frame_only(true);

        for msg in batch {
            match msg {
                PictureMessage::Ready(pic) => {
                    let id = (pic.key.clone(), pic.size);
                    let target = match pic.size {
                        PictureSize::Preview => {
                            preview_size(pic.width, pic.height, MAX_PREVIEW_SIDE)
                        }
                        PictureSize::Full => [pic.width, pic.height],
                    };
                    let decoded_bytes = (target[0] as usize)
                        .saturating_mul(target[1] as usize)
                        .saturating_mul(4);
                    let save_bytes = (pic.size == PictureSize::Full).then(|| pic.bytes.clone());
                    let key_hash = image_id(&pic.key, pic.size, &pic.bytes);
                    let cache = self.ensure_cache();
                    let image = if pic.size == PictureSize::Preview
                        && pic.width.max(pic.height) > MAX_PREVIEW_SIDE
                    {
                        cache.load_resized_with_limits(
                            pic.bytes,
                            [target[0] as f32, target[1] as f32],
                            1.0,
                            SurfaceFit::Fit,
                            limits,
                        )
                    } else {
                        cache.load_keyed_with_limits(key_hash, pic.bytes, limits)
                    };
                    self.remove_entry(&id);
                    self.entries.insert(
                        id.clone(),
                        Entry::Ready {
                            image,
                            dims: [pic.width, pic.height],
                            decoded_bytes,
                            save_bytes,
                        },
                    );
                    self.order.push_back(id);
                    self.total_bytes = self.total_bytes.saturating_add(decoded_bytes);
                }
                PictureMessage::Failed(err) => {
                    let id = (err.key, err.size);
                    self.remove_entry(&id);
                    self.entries.insert(id.clone(), Entry::Failed(err.message));
                    self.order.push_back(id);
                }
            }
        }
        self.evict_over_budget();
    }

    /// Drops the full-resolution copy of `key` when the viewer closes or switches pictures.
    pub fn drop_full(&mut self, key: &PictureKey) {
        let id = (key.clone(), PictureSize::Full);
        self.remove_entry(&id);
        self.requested.borrow_mut().remove(&id);
    }

    fn remove_entry(&mut self, id: &CacheKey) {
        if let Some(Entry::Ready {
            image,
            decoded_bytes,
            ..
        }) = self.entries.remove(id)
        {
            self.total_bytes = self.total_bytes.saturating_sub(decoded_bytes);
            if let Some(cache) = &self.cache {
                cache.evict(image.id());
            }
        }
        self.order.retain(|k| k != id);
    }

    fn evict_over_budget(&mut self) {
        while self.total_bytes > MAX_CACHE_BYTES && self.order.len() > 1 {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(Entry::Ready {
                image,
                decoded_bytes,
                ..
            }) = self.entries.remove(&oldest)
            {
                self.total_bytes = self.total_bytes.saturating_sub(decoded_bytes);
                if let Some(cache) = &self.cache {
                    cache.evict(image.id());
                }
            }
            self.requested.borrow_mut().remove(&oldest);
        }
    }

    /// True if any picture entry is waiting on decode or fetch (used to keep tests quiet).
    pub fn has_pending(&self) -> bool {
        if let Some(cache) = self.cache() {
            let _ = cache;
        }
        self.entries.values().any(|e| match e {
            Entry::Loading => true,
            Entry::Ready { image, .. } => !image.is_ready(),
            Entry::Failed(_) => false,
        })
    }

    /// Test helper: injects an entry directly for deterministic rendering checks.
    pub fn insert_for_test(&mut self, key: PictureKey, sz: PictureSize, entry: Entry) {
        let id = (key, sz);
        self.remove_entry(&id);
        if let Entry::Ready { decoded_bytes, .. } = &entry {
            self.total_bytes = self.total_bytes.saturating_add(*decoded_bytes);
        }
        self.entries.insert(id.clone(), entry);
        self.order.push_back(id);
    }
}

fn opener_label(name: &str) -> String {
    format!("Open {name}")
}

fn attach_opener(
    el: El,
    accent: rune::Color,
    name: &str,
    items: Vec<crate::ui::viewer::ViewerItem>,
    index: usize,
) -> El {
    let items_enter = items.clone();
    el.focusable(true)
        .focus_ring(2.0, 2.0, accent)
        .role("button")
        .label(opener_label(name))
        .on_press(move |st: &mut State| {
            crate::ui::viewer::open(st, items.clone(), index);
        })
        .on_key(move |st: &mut State, ev: &rune::KeyEvent, _| {
            let m = ev.mods;
            if ev.key == rune::Key::Enter && !m.cmd && !m.ctrl && !m.alt && !m.logo {
                crate::ui::viewer::open(st, items_enter.clone(), index);
                return true;
            }
            false
        })
}

fn middle_truncate(name: &str) -> (String, String) {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= 14 {
        return (name.to_owned(), String::new());
    }
    let split = chars.len() - 9;
    (
        chars[..split].iter().collect(),
        chars[split..].iter().collect(),
    )
}

/// The thin line around a picture. It lies on top: a border on the picture itself is drawn white.
fn edge(color: rune::Color) -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(8.0)
        .border(1.0, color)
}

/// 64x64 rounded thumbnail for a sent picture in a user message (`Transcript.tsx`).
pub fn sent_thumbnail(
    s: &State,
    theme: &Theme,
    session_id: &str,
    att: &AttachmentRef,
    neighbours: &[crate::ui::viewer::ViewerItem],
    index: usize,
    reduced_motion: bool,
) -> El {
    let key = PictureKey::Attachment {
        session_id: if att.session_id.is_empty() {
            session_id.to_owned()
        } else {
            att.session_id.clone()
        },
        name: att.name.clone(),
    };
    s.pictures.ensure_requested(&key, PictureSize::Preview);
    let state = s.pictures.get(&key, PictureSize::Preview);
    let element_key = format!("sent-img-{}", att.name);
    match state {
        Some(Entry::Ready { image, .. }) if image.is_ready() && image.error().is_none() => {
            let thumb = el()
                .key(element_key)
                .size(SENT_THUMB_SIZE, SENT_THUMB_SIZE)
                .radius(8.0)
                .fill(theme.raised)
                .pixels_fit(image.pixels(), SurfaceFit::Fill)
                .child(edge(theme.border));
            attach_opener(thumb, theme.accent, &att.name, neighbours.to_vec(), index)
        }
        Some(Entry::Failed(_)) => failed_thumb(theme, element_key, key, &att.name),
        Some(Entry::Ready { image, .. }) if image.error().is_some() => {
            failed_thumb(theme, element_key, key, &att.name)
        }
        _ => col()
            .key(element_key)
            .size(SENT_THUMB_SIZE, SENT_THUMB_SIZE)
            .radius(8.0)
            .border(1.0, theme.border)
            .fill(theme.raised)
            .center()
            .role("image")
            .label("Loading image")
            .child(loading_ring(
                16.0,
                theme.faint,
                theme.raised,
                reduced_motion,
            )),
    }
}

fn failed_thumb(theme: &Theme, element_key: String, retry_key: PictureKey, name: &str) -> El {
    kit::focusable(col(), theme)
        .key(element_key)
        .size(SENT_THUMB_SIZE, SENT_THUMB_SIZE)
        .radius(8.0)
        .border(1.0, theme.danger.alpha(0.5))
        .fill(theme.raised)
        .center()
        .gap(2.0)
        .role("button")
        .label(format!("Retry loading {name}"))
        .on_press(move |st: &mut State| st.pictures.retry(retry_key.clone(), PictureSize::Preview))
        .child(icons::view(&icons::IMAGE, 16.0, theme.danger))
        .child(
            text("Retry")
                .font(theme.text(size::SMALL - 2.0, 500.0))
                .color(theme.danger),
        )
}

/// File chip for a non-image file in a sent message (`FileChips.tsx`).
pub fn file_chip(theme: &Theme, file: &SentFileRef) -> El {
    let (head, tail) = middle_truncate(&file.name);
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
    row()
        .key(format!("sent-file-{}", file.stored))
        .h(48.0)
        .w(224.0)
        .max_w_full()
        .px(space::M)
        .gap(space::S)
        .radius(radius::M)
        .border(1.0, theme.border)
        .fill(theme.raised)
        .center_y()
        .child(icons::view(&icons::FILE_TEXT, 16.0, theme.muted))
        .child(
            col().grow(1.0).min_w(0.0).child(name_row).child(
                text(file.size.clone())
                    .font(theme.text(size::SMALL - 1.0, 400.0))
                    .color(theme.faint),
            ),
        )
}

fn failed_reply_card(
    st: PicStyle,
    element_key: String,
    retry_key: PictureKey,
    path: &str,
    caption: &str,
    label: &str,
) -> El {
    let mut card = row()
        .focusable(true)
        .focus_ring(2.0, 2.0, st.accent)
        .key(element_key)
        .self_start()
        .h(36.0)
        .px(space::M)
        .gap(space::S)
        .radius(8.0)
        .border(1.0, st.danger.alpha(0.4))
        .fill(st.raised)
        .center_y()
        .role("button")
        .label(format!("Retry loading {label}"))
        .on_press(move |app: &mut State| {
            app.pictures.retry(retry_key.clone(), PictureSize::Preview)
        })
        .child(icons::view(&icons::IMAGE, 14.0, st.danger))
        .child(
            text(if caption.is_empty() {
                "Image failed · Retry".to_owned()
            } else {
                format!("{caption} · Retry")
            })
            .font(st.caption)
            .color(st.muted)
            .truncate(),
        );
    if !caption.is_empty() {
        card = card.help(path.to_owned());
    }
    card
}

/// Inline preview card for a local absolute image in a bot reply or tool row (`ImagePreviews.tsx`).
pub fn reply_image(
    s: &State,
    theme: &Theme,
    session_id: &str,
    path: &str,
    alt: &str,
    max_w: f32,
    reduced_motion: bool,
) -> El {
    let key = PictureKey::File {
        session_id: session_id.to_owned(),
        path: path.to_owned(),
    };
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let items = vec![crate::ui::viewer::ViewerItem {
        key: key.clone(),
        caption: alt.trim().to_owned(),
        name: name.to_owned(),
        opener_key: format!("img-0-{path}"),
    }];
    s.pictures.ensure_requested(&key, PictureSize::Preview);
    render_reply_image(
        PicStyle::from_theme(theme),
        session_id,
        path,
        alt,
        0,
        items,
        0,
        s.pictures.get(&key, PictureSize::Preview),
        max_w,
        reduced_motion,
    )
}

#[derive(Clone, Copy)]
struct PicStyle {
    border: rune::Color,
    raised: rune::Color,
    muted: rune::Color,
    faint: rune::Color,
    danger: rune::Color,
    accent: rune::Color,
    caption: rune::TextStyle,
}

impl PicStyle {
    fn from_theme(theme: &Theme) -> Self {
        Self {
            border: theme.border,
            raised: theme.raised,
            muted: theme.muted,
            faint: theme.faint,
            danger: theme.danger,
            accent: theme.accent,
            caption: theme.text(size::SMALL, 400.0),
        }
    }
}

/// Quiet 12-step spinner ring with no `clip_rounded` layer.
fn loading_ring(dim: f32, color: rune::Color, bg: rune::Color, reduced_motion: bool) -> El {
    let stops = [
        (0.0, color),
        (0.25, color),
        (0.26, color.alpha(0.22)),
        (1.0, color.alpha(0.22)),
    ];
    let inner_dim = (dim - 4.0).max(2.0);
    let mut ring = el()
        .size(dim, dim)
        .shrink_by(0.0)
        .radius(radius::PILL)
        .conic_gradient([0.5, 0.5], 0.0, stops);
    if !reduced_motion {
        ring = ring.looping(rune::LoopSpec::conic_angle(1.0).fps(12.0));
    }
    ring.child(
        el().absolute(2.0, 2.0)
            .size(inner_dim, inner_dim)
            .radius(radius::PILL)
            .fill(bg),
    )
}

#[allow(clippy::too_many_arguments)]
fn render_reply_image(
    st: PicStyle,
    session_id: &str,
    path: &str,
    alt: &str,
    index: usize,
    neighbours: Vec<crate::ui::viewer::ViewerItem>,
    neighbour_index: usize,
    entry: Option<&Entry>,
    max_w: f32,
    reduced_motion: bool,
) -> El {
    let key = PictureKey::File {
        session_id: session_id.to_owned(),
        path: path.to_owned(),
    };
    let caption = alt.trim();
    let label = if caption.is_empty() {
        path.rsplit(['/', '\\']).next().unwrap_or(path)
    } else {
        caption
    };
    let element_key = format!("img-{index}-{path}");

    match entry {
        Some(Entry::Ready { image, .. }) if image.error().is_some() => {
            failed_reply_card(st, element_key, key, path, caption, label)
        }
        Some(Entry::Ready { image, dims, .. }) => {
            let [dw, dh] = display_size(*dims, max_w.max(64.0), MAX_REPLY_IMAGE_HEIGHT);
            let frame = if image.is_ready() {
                let pic = el()
                    .key(element_key)
                    .size(dw, dh)
                    .radius(8.0)
                    .fill(st.raised)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit)
                    .child(edge(st.border));
                attach_opener(pic, st.accent, label, neighbours, neighbour_index)
            } else {
                // Header dimensions are known: hold exact space while pixels finish decoding.
                col()
                    .key(element_key)
                    .size(dw, dh)
                    .radius(8.0)
                    .border(1.0, st.border)
                    .fill(st.raised)
                    .center()
                    .role("image")
                    .label("Loading image")
                    .child(loading_ring(16.0, st.faint, st.raised, reduced_motion))
            };
            if caption.is_empty() {
                frame
            } else {
                col()
                    .max_w_full()
                    .items_start()
                    .gap(space::XS)
                    .child(frame)
                    .child(
                        text(caption.to_owned())
                            .font(st.caption)
                            .color(st.muted)
                            .wrap(),
                    )
            }
        }
        Some(Entry::Failed(_)) => failed_reply_card(st, element_key, key, path, caption, label),
        _ => col()
            .key(element_key)
            .size(SENT_THUMB_SIZE, SENT_THUMB_SIZE)
            .radius(8.0)
            .border(1.0, st.border)
            .fill(st.raised)
            .center()
            .role("image")
            .label("Loading image")
            .child(loading_ring(16.0, st.faint, st.raised, reduced_motion)),
    }
}

/// External `http(s)` image in a reply: shown as a clickable link, NEVER loaded.
fn remote_image_link(st: PicStyle, url: &str, alt: &str) -> El {
    let url_owned = url.to_owned();
    let label = if alt.trim().is_empty() {
        url
    } else {
        alt.trim()
    };
    row()
        .focusable(true)
        .focus_ring(2.0, 2.0, st.accent)
        .self_start()
        .h(28.0)
        .px(space::M)
        .gap(space::S)
        .radius(radius::S)
        .center_y()
        .border(1.0, st.border)
        .role("link")
        .label(label.to_owned())
        .on_press(move |_: &mut State, tx: &mut Tx| {
            let _ = tx.open_url(&url_owned);
        })
        .child(icons::view(&icons::GLOBE, 14.0, st.accent))
        .child(
            text(label.to_owned())
                .font(st.caption)
                .color(st.accent)
                .truncate(),
        )
}

/// Renders reply markdown with inline local picture cards and `http(s)` image links.
#[allow(clippy::too_many_arguments)]
pub fn reply_markdown(
    s: &State,
    session_id: &str,
    theme: &Theme,
    key: &str,
    source: &str,
    narrow: bool,
    max_w: f32,
    reduced_motion: bool,
) -> El {
    let session_id = session_id.to_owned();
    let mut entries: HashMap<String, Option<Entry>> = HashMap::new();
    let mut neighbours: Vec<crate::ui::viewer::ViewerItem> = Vec::new();
    if !session_id.is_empty() {
        for src in markdown_image_srcs(source) {
            if let Some(path) = crate::model::attachments::local_image_path(&src) {
                let pkey = PictureKey::File {
                    session_id: session_id.clone(),
                    path: path.clone(),
                };
                let idx = neighbours.len();
                let name = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_owned();
                neighbours.push(crate::ui::viewer::ViewerItem {
                    key: pkey.clone(),
                    caption: String::new(),
                    name,
                    opener_key: format!("img-{idx}-{path}"),
                });
                s.pictures.ensure_requested(&pkey, PictureSize::Preview);
                entries.insert(path, s.pictures.get(&pkey, PictureSize::Preview).cloned());
            }
        }
    }
    let st = PicStyle::from_theme(theme);
    let next_index = RefCell::new(0usize);
    kit::markdown_decorated::<State>(
        theme,
        key,
        source,
        kit::Prose::default(),
        move |src, alt| {
            if src.starts_with("http://") || src.starts_with("https://") {
                return Some(remote_image_link(st, src, alt));
            }
            let path = crate::model::attachments::local_image_path(src)?;
            // If `entries` does not hold this path, fall back to caption instead of a spinner.
            let entry = entries.get(&path)?;
            let mut idx = next_index.borrow_mut();
            let current = *idx;
            *idx += 1;
            let mut items = neighbours.clone();
            if let Some(item) = items.get_mut(current) {
                item.caption = alt.trim().to_owned();
            }
            Some(render_reply_image(
                st,
                &session_id,
                &path,
                alt,
                current,
                items,
                current,
                entry.as_ref(),
                max_w,
                reduced_motion,
            ))
        },
        |document| crate::ui::copy::code_buttons(s, theme, key, narrow, document),
    )
}

fn markdown_image_srcs(source: &str) -> Vec<String> {
    crate::model::attachments::markdown_image_srcs(source)
}
