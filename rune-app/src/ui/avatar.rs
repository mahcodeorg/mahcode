//! Bot avatars: the web app's picture strips, bundled into the binary, or a coloured badge.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Cursor;

use rune::{Color, El, Pixels, el, row, text};

use super::Theme;
use crate::model::types::Bot;

macro_rules! strips {
    ($dir:literal: $($slug:literal),* $(,)?) => {
        &[$(($slug, include_bytes!(concat!("../../../frontend/src/assets/", $dir, "/", $slug, ".webp")))),*]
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

const CHARACTERS: &[(&str, &[u8])] = strips!["avatars-3d": "haru", "iro", "miku"];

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
    if icon.starts_with("icon:") || icon.starts_with("backdrop:") {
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
    ROBOTS.get(index).or_else(|| ROBOTS.first()).copied()
}

/// The strip frame for a bot's state: idle, thinking, happy, question or sleepy.
fn mood(bot: &Bot) -> usize {
    if bot.compacting {
        5
    } else if bot.attention.is_some() {
        4
    } else if bot.running() {
        2
    } else if bot.unread {
        3
    } else {
        0
    }
}

/// One frame of a strip, box-filtered down to [`KEPT`] pixels.
fn decode(bytes: &[u8], frame: usize) -> Option<Pixels> {
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(bytes)).ok()?;
    let (width, height) = decoder.dimensions();
    let (width, height) = (width as usize, height as usize);
    let channels = if decoder.has_alpha() { 4 } else { 3 };
    let mut data = vec![0; decoder.output_buffer_size()?];
    decoder.read_image(&mut data).ok()?;
    if height < FRAME || width < FRAME {
        return None;
    }
    let left = (frame * FRAME).min(width - FRAME);
    let step = FRAME / KEPT;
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
            out.extend(sum.map(|v| (v / (step * step) as u32) as u8));
        }
    }
    Some(Pixels::from_rgba(KEPT as u32, KEPT as u32, out))
}

thread_local! {
    static DECODED: RefCell<HashMap<(&'static str, usize), Option<Pixels>>> =
        RefCell::new(HashMap::new());
}

fn pixels(slug: &'static str, bytes: &'static [u8], frame: usize) -> Option<Pixels> {
    DECODED.with_borrow_mut(|cache| {
        cache
            .entry((slug, frame))
            .or_insert_with(|| decode(bytes, frame))
            .clone()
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

pub fn view(bot: &Bot, size: f32, theme: &Theme) -> El {
    let radius = (size * 0.28).round();
    let tile = el().size(size, size).radius(radius);
    match picture(&bot.icon).and_then(|(slug, bytes)| pixels(slug, bytes, mood(bot))) {
        Some(picture) => tile.pixels(&picture),
        None => {
            let initial: String = bot
                .name
                .chars()
                .take(1)
                .flat_map(char::to_uppercase)
                .collect();
            row()
                .size(size, size)
                .radius(radius)
                .center()
                .fill(badge_color(&bot.color, theme.dark))
                .child(
                    text(initial)
                        .font(theme.text(size * 0.44, 600.0))
                        .color(Color::WHITE),
                )
        }
    }
}
