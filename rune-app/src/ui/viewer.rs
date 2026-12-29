//! Full-window image viewer built on `rune_kit::ImageZoom`.
//!
//! Uses `ImageZoom` directly (no own zoom maths) so the controls bar sits at the top right inside
//! `cx.safe_area()` with 44x44 targets on narrow windows and 36x36 on wide, phones use the full
//! window without side margins, and no layer effects (`clip_fade_linear`, `clip_rounded`,
//! `mask_fade_*`, `group_opacity`) are placed on or around the moving image.

use std::sync::Arc;

use rune::{
    Color, Cursor, Drag, El, Image, ImageMenu, Key, KeyEvent, Phase, SurfaceFit, Tx, WheelEvent,
    col, el, row, text,
};
use rune_kit::ImageZoom;

use crate::model::pictures::{PictureKey, PictureSize};
use crate::ui::kit::{Theme, icons, radius, size, space};
use crate::ui::transcript::pictures::Entry;
use crate::ui::{NARROW, State};

pub const KEY: &str = "picture-viewer";
pub const BODY_KEY: &str = "picture-viewer-body";
pub const IMAGE_KEY: &str = "picture-viewer-image";
pub const CONTROLS_KEY: &str = "picture-viewer-controls";
pub const ZOOM_OUT_KEY: &str = "picture-viewer-zoom-out";
pub const ZOOM_LEVEL_KEY: &str = "picture-viewer-zoom-level";
pub const ZOOM_IN_KEY: &str = "picture-viewer-zoom-in";
pub const RESET_KEY: &str = "picture-viewer-reset";
pub const CLOSE_KEY: &str = "picture-viewer-close";
pub const CAPTION_KEY: &str = "picture-viewer-caption";
pub const COUNTER_KEY: &str = "picture-viewer-counter";

const SWIPE_MIN_DX: f32 = 48.0;
const SWIPE_AXIS_RATIO: f32 = 1.5;

/// One picture in a message's gallery, used for Left/Right and swipe navigation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewerItem {
    pub key: PictureKey,
    pub caption: String,
    pub name: String,
    pub opener_key: String,
}

/// Open image viewer state held on `State::viewer`.
pub struct Viewer {
    pub key: PictureKey,
    pub caption: String,
    pub name: String,
    pub opener_key: String,
    pub neighbours: Vec<ViewerItem>,
    pub index: usize,
    pub zoom: ImageZoom,
    swipe_start: Option<[f32; 2]>,
}

impl Viewer {
    fn new(neighbours: Vec<ViewerItem>, index: usize) -> Self {
        let item = &neighbours[index];
        Self {
            key: item.key.clone(),
            caption: item.caption.clone(),
            name: item.name.clone(),
            opener_key: item.opener_key.clone(),
            neighbours,
            index,
            zoom: ImageZoom::new(),
            swipe_start: None,
        }
    }
}

/// Opens the viewer on `items[index]` and requests `PictureSize::Full` through the store.
pub fn open(s: &mut State, items: Vec<ViewerItem>, index: usize) {
    if items.is_empty() {
        return;
    }
    let idx = index.min(items.len() - 1);
    let next_key = items[idx].key.clone();
    if let Some(prev) = s.viewer.take()
        && prev.key != next_key
    {
        s.pictures.drop_full(&prev.key);
    }
    s.pictures.ensure_requested(&next_key, PictureSize::Full);
    s.viewer = Some(Viewer::new(items, idx));
}

/// Closes the viewer and drops its full-resolution picture from the cache.
pub fn close(s: &mut State) {
    if let Some(prev) = s.viewer.take() {
        s.pictures.drop_full(&prev.key);
    }
}

/// Steps to the previous (`-1`) or next (`+1`) picture in the same message.
pub fn step(s: &mut State, delta: isize) {
    let Some(v) = s.viewer.as_ref() else {
        return;
    };
    if v.neighbours.len() <= 1 {
        return;
    }
    let next_idx = v
        .index
        .saturating_add_signed(delta)
        .min(v.neighbours.len() - 1);
    if next_idx == v.index {
        return;
    }
    let old_key = v.key.clone();
    let item = v.neighbours[next_idx].clone();
    s.pictures.drop_full(&old_key);
    s.pictures.ensure_requested(&item.key, PictureSize::Full);
    if let Some(v) = s.viewer.as_mut() {
        v.index = next_idx;
        v.key = item.key;
        v.caption = item.caption;
        v.name = item.name;
        v.opener_key = item.opener_key;
        v.zoom.reset();
        v.swipe_start = None;
    }
}

/// Advances any active zoom glide; returns `false` immediately at rest (0 frames).
pub fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let Some(v) = s.viewer.as_mut() else {
        return false;
    };
    if !v.zoom.gliding() {
        return false;
    }
    v.zoom.poll(clock, tx)
}

struct ReadyImage<'a> {
    image: &'a Image,
    save_bytes: Option<&'a Arc<[u8]>>,
}

fn ready_image<'a>(s: &'a State, key: &PictureKey) -> Option<ReadyImage<'a>> {
    for sz in [PictureSize::Full, PictureSize::Preview] {
        if let Some(Entry::Ready {
            image, save_bytes, ..
        }) = s.pictures.get(key, sz)
            && image.is_ready()
            && image.error().is_none()
        {
            return Some(ReadyImage {
                image,
                save_bytes: save_bytes.as_ref(),
            });
        }
    }
    None
}

fn natural_dims(s: &State, key: &PictureKey) -> [f32; 2] {
    for sz in [PictureSize::Full, PictureSize::Preview] {
        if let Some(Entry::Ready { dims, .. }) = s.pictures.get(key, sz)
            && dims[0] > 0
            && dims[1] > 0
        {
            return [dims[0] as f32, dims[1] as f32];
        }
    }
    [1.0, 1.0]
}

/// A notched mouse wheel zooms on its own, as on the web. A trackpad's two fingers keep panning:
/// there a pinch zooms.
fn wheel_zooms(mut ev: WheelEvent) -> WheelEvent {
    if !ev.precise && !ev.touch && !ev.mods.shift && !ev.mods.alt {
        ev.mods.ctrl = true;
    }
    ev
}

fn handle_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(v) = s.viewer.as_mut() else {
        return false;
    };
    let m = ev.mods;
    let bare = !m.cmd && !m.ctrl && !m.alt && !m.logo;
    match &ev.key {
        Key::Left if bare && !v.zoom.zoomed() => {
            step(s, -1);
            return true;
        }
        Key::Right if bare && !v.zoom.zoomed() => {
            step(s, 1);
            return true;
        }
        Key::Text(t) if bare && (t == "+" || t == "=") => {
            v.zoom.zoom_in(tx);
            return true;
        }
        Key::Text(t) if bare && (t == "-" || t == "_") => {
            v.zoom.zoom_out(tx);
            return true;
        }
        Key::Text(t) if bare && t == "0" => {
            v.zoom.fit(tx);
            return true;
        }
        _ => {}
    }
    match v.zoom.key(ev, tx) {
        Some(true) => {
            close(s);
            true
        }
        Some(false) => true,
        None => false,
    }
}

fn handle_drag(s: &mut State, d: &mut Drag, on_body: bool, tx: &mut Tx) {
    let Some(v) = s.viewer.as_mut() else {
        return;
    };
    if on_body && !v.zoom.zoomed() && v.neighbours.len() > 1 {
        match d.phase {
            Phase::Down => {
                v.swipe_start = Some([d.x, d.y]);
            }
            Phase::Up if !d.cancelled() => {
                if let Some([sx, sy]) = v.swipe_start.take() {
                    let dx = d.x - sx;
                    let dy = d.y - sy;
                    if dx.abs() >= SWIPE_MIN_DX && dx.abs() >= dy.abs() * SWIPE_AXIS_RATIO {
                        if dx < 0.0 {
                            step(s, 1);
                        } else {
                            step(s, -1);
                        }
                        return;
                    }
                }
            }
            Phase::Up => {
                v.swipe_start = None;
            }
            Phase::Move => {}
        }
    } else {
        v.swipe_start = None;
    }
    if v.zoom.press(d, on_body, tx) {
        close(s);
    }
}

#[derive(Clone, Copy)]
struct Chrome {
    scrim: Color,
    pill_fill: Color,
    pill_border: Color,
    fg: Color,
    muted: Color,
    hover: Color,
    accent: Color,
}

impl Chrome {
    fn from_theme(theme: &Theme) -> Self {
        if theme.dark {
            Self {
                scrim: Color::srgb_u8(10, 11, 14).alpha(0.90),
                pill_fill: Color::srgb_u8(24, 26, 32).alpha(0.84),
                pill_border: Color::srgb_u8(255, 255, 255).alpha(0.14),
                fg: Color::srgb_u8(245, 246, 248),
                muted: Color::srgb_u8(245, 246, 248).alpha(0.40),
                hover: Color::srgb_u8(255, 255, 255).alpha(0.12),
                accent: theme.accent,
            }
        } else {
            Self {
                scrim: Color::srgb_u8(242, 244, 247).alpha(0.94),
                pill_fill: Color::srgb_u8(255, 255, 255).alpha(0.92),
                pill_border: theme.border,
                fg: theme.fg,
                muted: theme.faint,
                hover: Color::srgb_u8(0, 0, 0).alpha(0.06),
                accent: theme.accent,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn icon_btn(
    chrome: Chrome,
    key: &'static str,
    icon: &'static rune::Icon,
    label: &'static str,
    btn_size: f32,
    enabled: bool,
    autofocus: bool,
    on_press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let icon_color = if enabled { chrome.fg } else { chrome.muted };
    let mut b = el()
        .key(key)
        .size(btn_size, btn_size)
        .radius(radius::PILL)
        .center()
        .role("button")
        .label(label)
        .help(label)
        .focusable(enabled)
        .focus_ring(2.0, 2.0, chrome.accent)
        .child(rune::icon(icon, 16.0).color(icon_color));
    if enabled {
        b = b.hover_fill(chrome.hover).on_press(on_press);
    } else {
        b = b.disabled(true);
    }
    if autofocus {
        b = b.autofocus();
    }
    b
}

/// Renders the full-window image viewer when `s.viewer` is `Some`.
pub fn view(
    s: &State,
    theme: &Theme,
    width: f32,
    height: f32,
    safe_area: [f32; 4],
    reduced_motion: bool,
) -> Option<El> {
    let v = s.viewer.as_ref()?;
    v.zoom.set_reduced_motion(reduced_motion);
    let chrome = Chrome::from_theme(theme);
    let narrow = width < NARROW;
    let [top, right, bottom, left] = safe_area;
    let btn_size = if narrow { 44.0 } else { 36.0 };
    let inset = if narrow {
        [top, right, bottom, left]
    } else {
        [top + 12.0, right + 16.0, bottom + 12.0, left + 16.0]
    };

    let natural = natural_dims(s, &v.key);
    let (body, fitted) = v.zoom.measure_in([width, height], inset, natural);
    let [ix, iy, iw, ih] = v.zoom.image_base_rect(body, fitted);

    let mut image_el = el()
        .key(IMAGE_KEY)
        .absolute(ix, iy)
        .size(iw, ih)
        .live_offset(v.zoom.pan_live())
        .instant_changes()
        .role("image")
        .label(v.name.clone());
    if !narrow {
        image_el = image_el.radius(radius::M);
    }
    if let Some(ready) = ready_image(s, &v.key) {
        let mut menu = ImageMenu::new(ready.image).file_name(v.name.clone());
        if let Some(bytes) = ready.save_bytes {
            menu = menu.save_bytes(bytes.clone());
        }
        image_el = image_el
            .pixels_fit(ready.image.pixels(), SurfaceFit::Fit)
            .image_menu(menu);
    }

    let mut body_el = el()
        .key(BODY_KEY)
        .absolute(body[0], body[1])
        .size(body[2], body[3])
        .touch_drags_at_once()
        .on_drag(|st: &mut State, d: &mut Drag, tx: &mut Tx| handle_drag(st, d, true, tx))
        .on_wheel(|st: &mut State, ev, tx| {
            st.viewer
                .as_mut()
                .is_some_and(|v| v.zoom.wheel(wheel_zooms(ev), tx))
        })
        .on_magnify(|st: &mut State, ev, tx| {
            st.viewer.as_mut().is_some_and(|v| v.zoom.magnify(ev, tx))
        })
        .child(image_el);
    if v.zoom.zoomed() {
        body_el = body_el.cursor(if v.zoom.dragging() {
            Cursor::Grabbing
        } else {
            Cursor::Grab
        });
    }

    let can_in = v.zoom.can_zoom_in();
    let can_out = v.zoom.can_zoom_out();
    let level_label = format!("{}%", v.zoom.level());

    let level_btn = el()
        .key(ZOOM_LEVEL_KEY)
        .h(btn_size)
        .min_w(if narrow { 52.0 } else { 56.0 })
        .px(space::XS)
        .radius(radius::PILL)
        .center()
        .role("button")
        .label("Zoom level")
        .help("Reset zoom (0)")
        .focusable(true)
        .focus_ring(2.0, 2.0, chrome.accent)
        .hover_fill(chrome.hover)
        .on_press(|st: &mut State, tx: &mut Tx| {
            if let Some(v) = st.viewer.as_mut() {
                v.zoom.fit(tx);
            }
        })
        .child(
            text(level_label)
                .font(theme.text(size::SMALL, 500.0))
                .font_features([(*b"tnum", 1)])
                .color(chrome.fg),
        );

    let bar_top = top.max(if narrow { 8.0 } else { 12.0 });
    let bar_right = right.max(if narrow { 8.0 } else { 12.0 });
    let controls = row()
        .key(CONTROLS_KEY)
        .pin(None, Some(bar_top), Some(bar_right), None)
        .gap(2.0)
        .padding(2.0)
        .center_y()
        .radius(radius::PILL)
        .fill(chrome.pill_fill)
        .border(1.0, chrome.pill_border)
        .no_window_drag()
        .child(icon_btn(
            chrome,
            ZOOM_OUT_KEY,
            &icons::MINUS,
            "Zoom out",
            btn_size,
            can_out,
            false,
            |st, tx| {
                if let Some(v) = st.viewer.as_mut() {
                    v.zoom.zoom_out(tx);
                }
            },
        ))
        .child(level_btn)
        .child(icon_btn(
            chrome,
            ZOOM_IN_KEY,
            &icons::PLUS,
            "Zoom in",
            btn_size,
            can_in,
            false,
            |st, tx| {
                if let Some(v) = st.viewer.as_mut() {
                    v.zoom.zoom_in(tx);
                }
            },
        ))
        .child(icon_btn(
            chrome,
            RESET_KEY,
            &icons::REFRESH,
            "Reset zoom",
            btn_size,
            can_out,
            false,
            |st, tx| {
                if let Some(v) = st.viewer.as_mut() {
                    v.zoom.fit(tx);
                }
            },
        ))
        .child(icon_btn(
            chrome,
            CLOSE_KEY,
            &icons::CLOSE,
            "Close image",
            btn_size,
            true,
            true,
            |st, _| close(st),
        ));

    let mut root = el()
        .key(KEY)
        .role("dialog")
        .label("Image viewer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(chrome.scrim)
        .focusable(true)
        .no_focus_ring()
        .focus_return(v.opener_key.clone())
        .modal_tx(true, |st: &mut State, tx: &mut Tx| {
            if let Some(v) = st.viewer.as_mut() {
                if v.zoom.owns_escape() {
                    v.zoom.fit(tx);
                } else {
                    close(st);
                }
            }
        })
        .on_drag(|st: &mut State, d: &mut Drag, tx: &mut Tx| handle_drag(st, d, false, tx))
        .on_wheel(|_: &mut State, _, _: &mut Tx| true)
        .on_key(handle_key)
        .child(body_el)
        .child(controls);

    if !v.caption.is_empty() || v.neighbours.len() > 1 {
        let foot_bottom = bottom.max(if narrow { 10.0 } else { 14.0 });
        let mut foot = row()
            .gap(space::S)
            .px(space::M)
            .py(space::XS)
            .radius(radius::PILL)
            .fill(chrome.pill_fill)
            .border(1.0, chrome.pill_border)
            .center_y()
            .no_window_drag();
        if v.neighbours.len() > 1 {
            foot = foot.child(
                text(format!("{} / {}", v.index + 1, v.neighbours.len()))
                    .key(COUNTER_KEY)
                    .font(theme.text(size::SMALL, 500.0))
                    .font_features([(*b"tnum", 1)])
                    .color(chrome.fg),
            );
        }
        if !v.caption.is_empty() {
            foot = foot.child(
                text(v.caption.clone())
                    .key(CAPTION_KEY)
                    .font(theme.text(size::SMALL, 400.0))
                    .color(chrome.fg)
                    .truncate(),
            );
        }
        root = root.child(
            col()
                .pin(
                    Some(left.max(12.0)),
                    None,
                    Some(right.max(12.0)),
                    Some(foot_bottom),
                )
                .items_center()
                .child(foot),
        );
    }

    Some(root)
}
