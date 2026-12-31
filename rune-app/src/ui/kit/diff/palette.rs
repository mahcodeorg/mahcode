//! Exact diff and syntax-highlight colours for dark and light themes,
//! taken from `frontend/src/components/session/tools/diff.css` and `frontend/src/index.css`.

use std::sync::OnceLock;

use rune::Color;
use rune_kit::syntax::Syntax;

use super::super::Theme;

/// How strongly the diff of a failed call shows (`.diff-dimmed .diff-scroll` on the web).
pub const DIMMED_ALPHA: f32 = 0.55;

/// `color` shown `factor` as strongly. `Color::alpha` would replace the alpha, which turns a
/// faint row tint into a solid one.
pub fn dim_color(color: Color, factor: f32) -> Color {
    Color {
        a: color.a * factor,
        ..color
    }
}

/// Palette for one theme polarity (dark or light).
#[derive(Clone, Copy, Debug)]
pub struct DiffPalette {
    pub add_bg: Color,
    pub add_gutter: Color,
    pub add_word: Color,
    pub add_fg: Color,
    pub del_bg: Color,
    pub del_gutter: Color,
    pub del_word: Color,
    pub del_fg: Color,
    pub hljs_keyword: Color,
    pub hljs_string: Color,
    pub hljs_number: Color,
    pub hljs_title: Color,
    pub hljs_attr: Color,
    pub hljs_meta: Color,
    pub hljs_comment: Color,
}

static DARK_PALETTE: OnceLock<DiffPalette> = OnceLock::new();
static LIGHT_PALETTE: OnceLock<DiffPalette> = OnceLock::new();

impl DiffPalette {
    /// Returns the shared static palette for dark or light mode without constructing a `Theme`.
    pub fn for_dark(dark: bool) -> &'static DiffPalette {
        if dark {
            DARK_PALETTE.get_or_init(|| DiffPalette {
                add_bg: Color::srgb_u8(74, 222, 128).alpha(0.12),
                add_gutter: Color::srgb_u8(74, 222, 128).alpha(0.16),
                add_word: Color::srgb_u8(74, 222, 128).alpha(0.24),
                add_fg: Color::srgb_u8(134, 239, 172),
                del_bg: Color::srgb_u8(248, 113, 113).alpha(0.12),
                del_gutter: Color::srgb_u8(248, 113, 113).alpha(0.16),
                del_word: Color::srgb_u8(248, 113, 113).alpha(0.24),
                del_fg: Color::srgb_u8(252, 165, 165),
                hljs_keyword: Color::srgb_u8(0xd1, 0x9b, 0xf7),
                hljs_string: Color::srgb_u8(0x9f, 0xd3, 0x8a),
                hljs_number: Color::srgb_u8(0xf2, 0xb0, 0x72),
                hljs_title: Color::srgb_u8(0x7f, 0xb3, 0xff),
                hljs_attr: Color::srgb_u8(0xf5, 0x9e, 0x7a),
                hljs_meta: Color::srgb_u8(0x67, 0xd4, 0xe8),
                hljs_comment: Color::srgb_u8(128, 132, 142),
            })
        } else {
            LIGHT_PALETTE.get_or_init(|| DiffPalette {
                add_bg: Color::srgb_u8(22, 163, 74).alpha(0.11),
                add_gutter: Color::srgb_u8(22, 163, 74).alpha(0.16),
                add_word: Color::srgb_u8(22, 163, 74).alpha(0.22),
                add_fg: Color::srgb_u8(20, 110, 52),
                del_bg: Color::srgb_u8(220, 38, 38).alpha(0.10),
                del_gutter: Color::srgb_u8(220, 38, 38).alpha(0.15),
                del_word: Color::srgb_u8(220, 38, 38).alpha(0.22),
                del_fg: Color::srgb_u8(185, 28, 28),
                hljs_keyword: Color::srgb_u8(0xa6, 0x26, 0xa4),
                hljs_string: Color::srgb_u8(0x3f, 0x8a, 0x2e),
                hljs_number: Color::srgb_u8(0xb4, 0x5f, 0x06),
                hljs_title: Color::srgb_u8(0x2f, 0x6f, 0xdd),
                hljs_attr: Color::srgb_u8(0xc2, 0x41, 0x0c),
                hljs_meta: Color::srgb_u8(0x0e, 0x74, 0x90),
                hljs_comment: Color::srgb_u8(110, 110, 110),
            })
        }
    }

    pub fn for_theme(theme: &Theme) -> DiffPalette {
        *Self::for_dark(theme.dark)
    }

    /// Every colour shown `factor` as strongly.
    pub fn dimmed(&self, factor: f32) -> DiffPalette {
        let d = |c| dim_color(c, factor);
        DiffPalette {
            add_bg: d(self.add_bg),
            add_gutter: d(self.add_gutter),
            add_word: d(self.add_word),
            add_fg: d(self.add_fg),
            del_bg: d(self.del_bg),
            del_gutter: d(self.del_gutter),
            del_word: d(self.del_word),
            del_fg: d(self.del_fg),
            hljs_keyword: d(self.hljs_keyword),
            hljs_string: d(self.hljs_string),
            hljs_number: d(self.hljs_number),
            hljs_title: d(self.hljs_title),
            hljs_attr: d(self.hljs_attr),
            hljs_meta: d(self.hljs_meta),
            hljs_comment: d(self.hljs_comment),
        }
    }

    /// Maps a `rune_kit::syntax::Syntax` token kind to the exact `--hljs-*` colour and italic flag.
    pub fn syntax_style(&self, kind: Syntax) -> (Option<Color>, bool) {
        match kind {
            Syntax::Comment => (Some(self.hljs_comment), true),
            Syntax::Keyword | Syntax::Type => (Some(self.hljs_keyword), false),
            Syntax::String | Syntax::Regex | Syntax::Inserted => (Some(self.hljs_string), false),
            Syntax::Number => (Some(self.hljs_number), false),
            Syntax::Function | Syntax::Heading | Syntax::Link => (Some(self.hljs_title), false),
            Syntax::Property | Syntax::Attribute | Syntax::Variable | Syntax::Parameter => {
                (Some(self.hljs_attr), false)
            }
            Syntax::Deleted => (Some(self.del_fg), false),
            Syntax::Punctuation | Syntax::Operator => (None, false),
            _ => (Some(self.hljs_meta), false),
        }
    }
}

/// The colours one diff view draws with.
#[derive(Clone, Copy, Debug)]
pub struct DiffInk {
    pub panel: Color,
    pub fg: Color,
    pub faint: Color,
    pub muted: Color,
    pub palette: DiffPalette,
}

impl DiffInk {
    pub fn new(theme: &Theme, dimmed: bool) -> DiffInk {
        let factor = if dimmed { DIMMED_ALPHA } else { 1.0 };
        let palette = DiffPalette::for_theme(theme);
        DiffInk {
            panel: dim_color(theme.panel, factor),
            fg: dim_color(theme.fg, factor),
            faint: dim_color(theme.faint, factor),
            muted: dim_color(theme.muted, factor),
            palette: if dimmed {
                palette.dimmed(factor)
            } else {
                palette
            },
        }
    }
}
