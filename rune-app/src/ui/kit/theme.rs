//! Every colour, space, radius and type size the app draws with. The colours are the tokens of
//! `frontend/src/index.css`; views take all of these from here.

use rune::{Color, TextStyle};
use rune_kit::{Kit, MarkdownStyle};

use crate::model::app_prefs::FontSizePref;

/// Spacing scale, in points.
pub mod space {
    pub const HAIR: f32 = 2.0;
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 12.0;
    pub const L: f32 = 16.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 36.0;
}

pub mod radius {
    pub const S: f32 = 6.0;
    pub const M: f32 = 9.0;
    pub const L: f32 = 12.0;
    pub const XL: f32 = 16.0;
    pub const PILL: f32 = 999.0;
}

/// Type sizes.
pub mod size {
    pub const MICRO: f32 = 10.0;
    pub const TINY: f32 = 11.0;
    pub const SMALL: f32 = 12.0;
    pub const UI: f32 = 13.0;
    pub const CARD: f32 = 13.5;
    pub const BODY: f32 = 14.5;
    pub const TITLE: f32 = 16.0;
}

type Rgb = [u8; 3];

/// The web app's tokens for one colour scheme.
struct Tokens {
    panel: Rgb,
    canvas: Rgb,
    raised: Rgb,
    border: Rgb,
    fg: Rgb,
    muted: Rgb,
    faint: Rgb,
    accent: Rgb,
    accent_fg: Rgb,
    unread: Rgb,
    working: Rgb,
    success: Rgb,
    danger: Rgb,
    attention: Rgb,
    warn: Rgb,
    worker: Rgb,
    fam_claude: Rgb,
    fam_gemini: Rgb,
    fam_openai: Rgb,
    fam_deepseek: Rgb,
    fam_other: Rgb,
    fam_neutral: Rgb,
}

const DARK: Tokens = Tokens {
    panel: [9, 9, 11],
    canvas: [18, 19, 22],
    raised: [30, 32, 37],
    border: [46, 48, 55],
    fg: [244, 245, 248],
    muted: [180, 184, 194],
    faint: [128, 132, 142],
    accent: [139, 128, 255],
    accent_fg: [14, 12, 36],
    unread: [96, 165, 250],
    working: [250, 204, 21],
    success: [134, 239, 172],
    danger: [255, 101, 104],
    attention: [249, 115, 22],
    warn: [234, 179, 8],
    worker: [214, 188, 136],
    fam_claude: [253, 186, 116],
    fam_gemini: [147, 197, 253],
    fam_openai: [134, 239, 172],
    fam_deepseek: [165, 180, 252],
    fam_other: [94, 234, 212],
    fam_neutral: [180, 184, 194],
};

const LIGHT: Tokens = Tokens {
    panel: [245, 245, 245],
    canvas: [255, 255, 255],
    raised: [234, 234, 236],
    border: [216, 216, 216],
    fg: [10, 10, 10],
    muted: [88, 88, 88],
    faint: [110, 110, 110],
    accent: [99, 87, 240],
    accent_fg: [255, 255, 255],
    unread: [59, 130, 246],
    working: [180, 83, 9],
    success: [20, 118, 56],
    danger: [228, 0, 20],
    attention: [234, 88, 12],
    warn: [161, 98, 7],
    worker: [120, 90, 32],
    fam_claude: [154, 52, 18],
    fam_gemini: [29, 78, 216],
    fam_openai: [22, 101, 52],
    fam_deepseek: [67, 56, 202],
    fam_other: [17, 94, 89],
    fam_neutral: [88, 88, 88],
};

/// CSS `color-mix(in srgb, a share%, b)`.
fn mix(a: Rgb, share: f32, b: Rgb) -> Color {
    let lane = |i: usize| (f32::from(a[i]) * share + f32::from(b[i]) * (1.0 - share)).round() as u8;
    Color::srgb_u8(lane(0), lane(1), lane(2))
}

fn solid(c: Rgb) -> Color {
    Color::srgb_u8(c[0], c[1], c[2])
}

/// The colour family of a card or badge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Another session or bot.
    Accent,
    /// Scheduled and mailed things.
    Unread,
    Worker,
    Warn,
    Success,
    Danger,
    Attention,
    Working,
    Neutral,
}

/// The shades of one [`Tone`] on a card.
#[derive(Clone, Copy)]
pub struct Shades {
    pub ink: Color,
    pub border: Color,
    pub header: Color,
    pub rule: Color,
    pub pill: Color,
    pub pill_border: Color,
    pub footer: Color,
    pub footer_hover: Color,
    /// A whole card washed in the tone.
    pub wash: Color,
    pub wash_border: Color,
}

/// Platform safe-area and software-keyboard insets in logical view points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    /// Full-window top safe area (for overlays starting at `y = 0`).
    pub top: f32,
    /// Phone top safe-area inset remaining below any native titlebar strip (always 0 on macOS
    /// where `safe_area()` is `[0; 4]`, and guarded for any platform that reports both).
    pub strip_top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
    pub keyboard: f32,
}

impl Insets {
    /// Bottom clearance: the larger of the hardware safe-area inset and the on-screen keyboard.
    pub fn bottom_or_keyboard(self) -> f32 {
        self.bottom.max(self.keyboard)
    }
}

#[derive(Clone)]
pub struct Theme {
    pub kit: Kit,
    pub dark: bool,
    pub canvas: Color,
    pub panel: Color,
    pub raised: Color,
    pub hover: Color,
    pub border: Color,
    pub hairline: Color,
    pub fg: Color,
    pub chat_fg: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub accent_fg: Color,
    pub unread: Color,
    pub working: Color,
    pub success: Color,
    pub danger: Color,
    pub attention: Color,
    pub warn: Color,
    pub sidebar_card: Color,
    pub sidebar_card_border: Color,
    pub selected_wash: Color,
    /// Accent at 30% alpha: the one selection highlight shared by text, code and diffs.
    pub selection: Color,
    pub user_surface: Color,
    pub user_border: Color,
    pub markdown: MarkdownStyle,
    /// The same, for text inside cards: a little smaller and softer.
    pub card_markdown: MarkdownStyle,
    /// Whether living avatar loops are active (false under Reduce Motion or unfocused window).
    pub avatar_motion: bool,
    /// Scale multiplier from [`FontSizePref`] applied to `text()` and `mono()`.
    pub font_scale: f32,
    /// Hardware safe-area and on-screen keyboard insets (zero on desktop).
    pub insets: Insets,
    tokens: &'static Tokens,
}

impl Theme {
    pub fn new(dark: bool) -> Theme {
        Self::with_font_size(dark, FontSizePref::Default)
    }

    pub fn with_font_size(dark: bool, font_size: FontSizePref) -> Theme {
        Self::with_font_scale(dark, font_size, 1.0)
    }

    pub fn with_font_scale(dark: bool, font_size: FontSizePref, system_scale: f32) -> Theme {
        let sys = if system_scale.is_finite() && system_scale > 0.0 {
            system_scale.clamp(0.5, 3.0)
        } else {
            1.0
        };
        let scale = font_size.scale() * sys;
        let t: &'static Tokens = if dark { &DARK } else { &LIGHT };
        let raise = if dark { 0.06 } else { 0.04 };
        let hairline = mix(t.border, 0.6, t.canvas);
        let chat_fg = mix(t.fg, 0.88, t.canvas);
        let code_surface = mix(t.fg, raise, t.canvas);

        let mut kit = Kit::neutral(dark);
        let c = &mut kit.c;
        c.page = solid(t.canvas);
        c.bg_base = solid(t.canvas);
        c.bg_deep = solid(t.panel);
        c.layer_01 = code_surface;
        c.layer_02 = solid(t.raised);
        c.layer_03 = solid(t.border);
        c.text_base = chat_fg;
        c.text_strong = solid(t.fg);
        c.text_muted = solid(t.muted);
        c.text_faint = solid(t.faint);
        c.text_accent = solid(t.accent);
        c.bg_accent = solid(t.accent);
        c.border_base = solid(t.border);
        c.border_muted = hairline;
        c.border_focus = solid(t.accent);
        kit.ty.body = TextStyle::new(size::BODY * scale, 400.0).lh((23.0 * scale).round());
        kit.ty.mono = TextStyle::new(12.5 * scale, 400.0)
            .mono()
            .lh((19.0 * scale).round());

        let prose = |body: f32, line: f32| {
            let heading = |size: f32| TextStyle::new(size, 600.0).lh((size * 1.35).round());
            let mut kit = kit.clone();
            kit.ty.body = TextStyle::new(body, 400.0).lh(line);
            MarkdownStyle::from_kit(&kit)
                .code_block(code_surface, hairline)
                .code_block_radius(radius::M)
                .code_block_padding(space::M, space::M)
                .quote(solid(t.border), 3.0, space::L, solid(t.muted))
                .link(solid(t.accent))
                .paragraph_margin(0.0, space::M)
                .code_margin(space::S, space::M)
                .list_margin(space::XS, space::M)
                .quote_margin(space::S, space::M)
                .rule_margin(space::L, space::L)
                .heading_font(1, heading(body + 5.0))
                .heading_font(2, heading(body + 3.0))
                .heading_font(3, heading(body + 1.0))
                .heading_margin(1, space::XL, space::M)
                .heading_margin(2, space::L, space::S)
                .heading_margin(3, space::L, space::S)
                .list(space::XL, space::XS)
        };
        let card_markdown = prose(size::CARD * scale, (21.0 * scale).round());
        let markdown = prose(size::BODY * scale, (23.0 * scale).round());

        Theme {
            dark,
            canvas: solid(t.canvas),
            panel: solid(t.panel),
            raised: solid(t.raised),
            hover: mix(t.fg, raise, t.panel),
            border: solid(t.border),
            hairline,
            fg: solid(t.fg),
            chat_fg,
            muted: solid(t.muted),
            faint: solid(t.faint),
            accent: solid(t.accent),
            accent_fg: solid(t.accent_fg),
            unread: solid(t.unread),
            working: solid(t.working),
            success: solid(t.success),
            danger: solid(t.danger),
            attention: solid(t.attention),
            warn: solid(t.warn),
            sidebar_card: mix(
                t.fg,
                if dark { 0.045 } else { 0.0 },
                if dark { t.panel } else { t.canvas },
            ),
            sidebar_card_border: mix(
                t.fg,
                if dark { 0.14 } else { 0.11 },
                if dark { t.panel } else { t.canvas },
            ),
            selected_wash: solid(t.accent).alpha(if dark { 0.13 } else { 0.10 }),
            selection: kit.selection(),
            user_surface: code_surface,
            user_border: mix(t.fg, if dark { 0.10 } else { 0.08 }, t.canvas),
            markdown,
            card_markdown,
            avatar_motion: true,
            font_scale: scale,
            insets: Insets::default(),
            kit,
            tokens: t,
        }
    }

    pub fn shades(&self, tone: Tone) -> Shades {
        let t = self.tokens;
        let c = match tone {
            Tone::Accent => t.accent,
            Tone::Unread => t.unread,
            Tone::Worker => t.worker,
            Tone::Warn => t.warn,
            Tone::Success => t.success,
            Tone::Danger => t.danger,
            Tone::Attention => t.attention,
            Tone::Working => t.working,
            Tone::Neutral => t.muted,
        };
        Shades {
            ink: solid(c),
            border: mix(c, 0.30, t.panel),
            header: mix(c, 0.06, t.panel),
            rule: mix(c, 0.18, t.panel),
            pill: mix(c, 0.14, t.panel),
            pill_border: mix(c, 0.30, t.panel),
            footer: mix(c, 0.04, t.panel),
            footer_hover: mix(c, 0.10, t.panel),
            wash: mix(c, 0.06, t.canvas),
            wash_border: mix(c, 0.40, t.canvas),
        }
    }

    pub fn model_color(&self, family: &str) -> Color {
        let t = self.tokens;
        solid(match family {
            "claude" => t.fam_claude,
            "gemini" => t.fam_gemini,
            "openai" => t.fam_openai,
            "deepseek" => t.fam_deepseek,
            "other" => t.fam_other,
            _ => t.fam_neutral,
        })
    }

    pub fn text(&self, size: f32, weight: f32) -> TextStyle {
        let scaled = size * self.font_scale;
        TextStyle::new(scaled, weight).lh((scaled * 1.45).round())
    }

    pub fn mono(&self, size: f32) -> TextStyle {
        let scaled = size * self.font_scale;
        TextStyle::new(scaled, 400.0)
            .mono()
            .lh((scaled * 1.5).round())
    }
}
