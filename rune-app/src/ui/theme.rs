//! mahcode's colours (the tokens of `frontend/src/index.css`) on rune-kit's neutral kit.

use rune::{Color, TextStyle};
use rune_kit::{Kit, MarkdownStyle};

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
};

/// CSS `color-mix(in srgb, a share%, b)`.
fn mix(a: Rgb, share: f32, b: Rgb) -> Color {
    let lane = |i: usize| (f32::from(a[i]) * share + f32::from(b[i]) * (1.0 - share)).round() as u8;
    Color::srgb_u8(lane(0), lane(1), lane(2))
}

fn solid(c: Rgb) -> Color {
    Color::srgb_u8(c[0], c[1], c[2])
}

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
    pub accent_soft: Color,
    pub unread: Color,
    pub working: Color,
    pub success: Color,
    pub danger: Color,
    pub attention: Color,
    pub user_surface: Color,
    pub user_border: Color,
    pub code_surface: Color,
    pub markdown: MarkdownStyle,
}

impl Theme {
    pub fn new(dark: bool) -> Theme {
        let t = if dark { &DARK } else { &LIGHT };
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
        c.text_base = chat_fg;
        c.text_strong = solid(t.fg);
        c.text_muted = solid(t.muted);
        c.text_faint = solid(t.faint);
        c.text_accent = solid(t.accent);
        c.bg_accent = solid(t.accent);
        c.border_base = solid(t.border);
        c.border_muted = hairline;
        c.border_focus = solid(t.accent);
        kit.ty.body = TextStyle::new(14.5, 400.0).lh(22.0);
        kit.ty.mono = TextStyle::new(12.5, 400.0).mono().lh(19.0);

        let markdown = MarkdownStyle::from_kit(&kit)
            .code_block(code_surface, hairline)
            .code_block_radius(10.0);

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
            accent_soft: mix(t.accent, 0.12, t.canvas),
            unread: solid(t.unread),
            working: solid(t.working),
            success: solid(t.success),
            danger: solid(t.danger),
            attention: solid(t.attention),
            user_surface: code_surface,
            user_border: mix(t.fg, if dark { 0.10 } else { 0.08 }, t.canvas),
            code_surface,
            markdown,
            kit,
        }
    }

    pub fn text(&self, size: f32, weight: f32) -> TextStyle {
        TextStyle::new(size, weight).lh((size * 1.45).round())
    }

    pub fn mono(&self, size: f32) -> TextStyle {
        TextStyle::new(size, 400.0).mono().lh((size * 1.5).round())
    }
}
