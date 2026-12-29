//! Avatars: the web app's picture strips, bundled into the binary, or a coloured badge.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Cursor;

use rune::{Color, El, Pixels, el, row, text};

pub mod motion;

pub use motion::{Ring, Snake, ring, snake};

use super::Theme;

macro_rules! strips {
    ($dir:literal: $($slug:literal),* $(,)?) => {
        &[$(($slug, include_bytes!(concat!("../../../../frontend/src/assets/", $dir, "/", $slug, ".webp")))),*]
    };
}

/// In the order of `BOT_ANIMATED_AVATARS`: position `n` is the stored icon `avatar:<200 + n>`.
pub const ROBOTS: &[(&str, &[u8])] = strips!["bot-animated":
    "lavender-antenna", "mint-cube", "coral-cat", "sky-sphere", "amber-industrial",
    "emerald-frog", "rose-bunny", "midnight-owl", "tangerine-tv", "pearl-minimal",
    "teal-astronaut", "arctic-fox", "red-panda", "shiba", "otter", "penguin", "tabby-kitten",
    "koala", "axolotl", "baby-dragon", "snow-owl", "panda-pod", "koi-diver", "bumble",
    "cosmic-violet", "retro-gameboy", "ladybird", "capybara", "hedgehog", "seal-pup", "raccoon",
    "quokka", "highland-calf", "hamster", "sloth", "deer-fawn", "white-wolf", "alpaca",
    "chameleon", "copper-lantern", "toucan", "sea-turtle", "moss-bot", "fruit-bat", "sakura-bot",
    "cassette-bot", "pufferfish", "matcha-cup", "sugar-glider", "cloud-bot", "boba-bot",
    "clockwork-bot", "prism-bot", "samurai-bot", "vinyl-bot", "terrarium-bot", "astro-cat-bot",
    "arcade-bot",
];

/// The robot strips that are animals: the web picker's two categories.
const ANIMALS: &[&str] = &[
    "arctic-fox",
    "red-panda",
    "shiba",
    "otter",
    "penguin",
    "tabby-kitten",
    "koala",
    "axolotl",
    "baby-dragon",
    "snow-owl",
    "capybara",
    "hedgehog",
    "seal-pup",
    "raccoon",
    "quokka",
    "highland-calf",
    "hamster",
    "sloth",
    "deer-fawn",
    "white-wolf",
    "alpaca",
    "chameleon",
    "toucan",
    "sea-turtle",
    "fruit-bat",
    "pufferfish",
    "sugar-glider",
];

pub fn is_animal(slug: &str) -> bool {
    ANIMALS.contains(&slug)
}

/// The stored icon value of the strip at position `index` of [`ROBOTS`].
pub fn robot_icon(index: usize) -> String {
    format!("avatar:{}", FIRST_ID + index)
}

pub const CHARACTERS: &[(&str, &[u8])] = strips!["avatars-3d": "haru", "iro", "miku"];

const FIRST_ID: usize = 200;
/// Retired ids below `FIRST_ID` spread over the first robots, as on the web.
const RETIRED_SPREAD: usize = 11;
/// Side of one frame in a strip.
const FRAME: usize = 256;
/// Side the frame is kept at.
const KEPT: usize = 128;

/// The picture an `icon` value stands for; `None` for the icon and backdrop tiles.
pub fn picture(icon: &str) -> Option<(&'static str, &'static [u8])> {
    let icon = icon.trim();
    if let Some(id) = icon.strip_prefix("3d:") {
        return CHARACTERS.iter().find(|(slug, _)| *slug == id).copied();
    }
    let index = avatar_index(icon)?;
    ROBOTS.get(index).or_else(|| ROBOTS.first()).copied()
}

/// Index into [`ROBOTS`] when `icon` is an animated 6-frame robot strip (`None` for `3d:`, `icon:`, `backdrop:`).
pub fn avatar_index(icon: &str) -> Option<usize> {
    let icon = icon.trim();
    if icon.starts_with("3d:") || icon.starts_with("icon:") || icon.starts_with("backdrop:") {
        return None;
    }
    let number: usize = icon
        .strip_prefix("avatar:")
        .unwrap_or(icon)
        .parse()
        .unwrap_or(FIRST_ID);
    let index = if number < FIRST_ID {
        number % RETIRED_SPREAD
    } else {
        number - FIRST_ID
    };
    Some(if index < ROBOTS.len() { index } else { 0 })
}

/// Which frame of the picture strip is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mood {
    #[default]
    Idle = 0,
    Thinking = 2,
    Happy = 3,
    Asking = 4,
    Sleepy = 5,
}

/// Whose picture: the stored icon and colour, the mood, and whether hover/focus drives it.
pub struct Face<'a> {
    pub name: &'a str,
    pub icon: &'a str,
    pub color: &'a str,
    pub mood: Mood,
    /// True only while the pointer or keyboard focus is on this bot; drives `Mood::Happy` at
    /// display rate with delay 0 instead of the staggered 30 fps unread bounce.
    pub lively: bool,
}

/// Decodes a strip once and caches all frames in it (`1..=6`) as [`KEPT`]×[`KEPT`] `Pixels`.
fn decode_strip(slug: &'static str, bytes: &[u8]) {
    let Ok(mut decoder) = image_webp::WebPDecoder::new(Cursor::new(bytes)) else {
        return;
    };
    let (width, height) = decoder.dimensions();
    let (width, height) = (width as usize, height as usize);
    let channels = if decoder.has_alpha() { 4 } else { 3 };
    let Some(buf_len) = decoder.output_buffer_size() else {
        return;
    };
    let mut data = vec![0; buf_len];
    if decoder.read_image(&mut data).is_err() || height < FRAME || width < FRAME {
        return;
    }
    let frame_count = (width / FRAME).max(1);
    let step = FRAME / KEPT;
    let corner_r = KEPT as f32 * 0.28;
    DECODED.with_borrow_mut(|cache| {
        for frame in 0..frame_count {
            let left = (frame * FRAME).min(width - FRAME);
            let mut out = Vec::with_capacity(KEPT * KEPT * 4);
            for y in 0..KEPT {
                for x in 0..KEPT {
                    let mut sum = [0u32; 4];
                    for dy in 0..step {
                        for dx in 0..step {
                            let at = ((y * step + dy) * width + left + x * step + dx) * channels;
                            for (c, total) in sum.iter_mut().enumerate() {
                                *total += u32::from(if c < channels { data[at + c] } else { 255 });
                            }
                        }
                    }
                    let mut rgba = sum.map(|v| (v / (step * step) as u32) as u8);
                    let mask = rounded_corner_alpha(x, y, KEPT, corner_r);
                    if mask < 1.0 {
                        rgba[3] = (f32::from(rgba[3]) * mask).round() as u8;
                    }
                    out.extend(rgba);
                }
            }
            cache.insert(
                (slug, frame),
                Some(Pixels::from_rgba(KEPT as u32, KEPT as u32, out)),
            );
        }
    });
}

fn rounded_corner_alpha(x: usize, y: usize, side: usize, radius: f32) -> f32 {
    let px = x as f32 + 0.5;
    let py = y as f32 + 0.5;
    let s = side as f32;
    let dx = (radius - px).max(px - (s - radius)).max(0.0);
    let dy = (radius - py).max(py - (s - radius)).max(0.0);
    if dx == 0.0 || dy == 0.0 {
        return 1.0;
    }
    let dist = (dx * dx + dy * dy).sqrt();
    (radius + 0.5 - dist).clamp(0.0, 1.0)
}

thread_local! {
    static DECODED: RefCell<HashMap<(&'static str, usize), Option<Pixels>>> =
        RefCell::new(HashMap::new());
}

pub(crate) fn pixels(slug: &'static str, bytes: &'static [u8], frame: usize) -> Option<Pixels> {
    let cached = DECODED.with_borrow(|cache| cache.get(&(slug, frame)).cloned());
    if let Some(found) = cached {
        return found;
    }
    decode_strip(slug, bytes);
    DECODED.with_borrow_mut(|cache| {
        let fallback = cache.get(&(slug, 0)).and_then(|p| p.clone());
        cache.entry((slug, frame)).or_insert(fallback).clone()
    })
}

fn badge_color(name: &str, dark: bool) -> Color {
    let hue = match name {
        "blue" => 255.0,
        "emerald" => 160.0,
        "amber" => 70.0,
        "rose" => 15.0,
        "slate" => return rune::oklch(if dark { 0.45 } else { 0.55 }, 0.02, 255.0),
        _ => 295.0,
    };
    rune::oklch(if dark { 0.55 } else { 0.6 }, 0.14, hue)
}

pub fn view(face: Face, size: f32, theme: &Theme) -> El {
    let radius = (size * 0.28).round();
    render(face, size, radius, theme, true, true)
}

/// Picker tile avatar: only the selected tile and a hovered tile move; `3d:`, `icon:` and
/// `backdrop:` stay still.
pub fn picker_view(face: Face, size: f32, selected: bool, theme: &Theme) -> El {
    let radius = (size * 0.28).round();
    if let Some(index) = avatar_index(face.icon)
        && let Some((slug, bytes)) = picture(face.icon)
    {
        return motion::picker(slug, bytes, index, size, radius, theme, selected);
    }
    render(face, size, radius, theme, false, false)
}

fn render(
    face: Face,
    size: f32,
    radius: f32,
    theme: &Theme,
    animate: bool,
    hover_happy: bool,
) -> El {
    if let Some((slug, bytes)) = picture(face.icon) {
        if let Some(index) = avatar_index(face.icon) {
            return motion::living(
                slug,
                bytes,
                index,
                face.mood,
                size,
                radius,
                theme,
                animate,
                hover_happy,
                face.lively,
            );
        }
        if let Some(picture) = pixels(slug, bytes, face.mood as usize) {
            return el().size(size, size).radius(radius).pixels(&picture);
        }
    }
    let initial: String = face
        .name
        .chars()
        .take(1)
        .flat_map(char::to_uppercase)
        .collect();
    row()
        .size(size, size)
        .radius(radius)
        .center()
        .fill(badge_color(face.color, theme.dark))
        .child(
            text(initial)
                .font(theme.text(size * 0.44, 600.0))
                .color(Color::WHITE),
        )
}

/// The picture in a frame; the frame lies over the picture so both share one edge.
pub fn tile(face: Face, size: f32, border: (f32, Color), theme: &Theme) -> El {
    let radius = (size * 0.23).round();
    el().size(size, size)
        .shrink_by(0.0)
        .child(render(face, size, radius, theme, true, true))
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(radius)
                .border(border.0, border.1)
                .inert(),
        )
}
