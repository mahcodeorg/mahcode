//! Visual styling presets for the person's own message bubbles.

use rune::{Color, El, TextStyle, col};
use rune_kit::{Markdown, MarkdownStyle};

use crate::model::app_prefs::UserBubbleStyle;
use crate::ui::kit::{self, Prose, Theme, Tone, radius, size, space};

/// Surface, border, and foreground colors for a user message bubble.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BubbleColors {
    pub fill: Color,
    pub border: Color,
    pub fg: Color,
}

/// Resolves the bubble fill, border, and foreground ink for `style` under `theme`.
pub fn user_colors(theme: &Theme, style: UserBubbleStyle) -> BubbleColors {
    match style {
        UserBubbleStyle::Neutral => BubbleColors {
            fill: theme.user_surface,
            border: theme.user_border,
            fg: theme.fg,
        },
        UserBubbleStyle::Tinted => {
            let shades = theme.shades(Tone::Accent);
            BubbleColors {
                fill: shades.pill,
                border: shades.pill_border,
                fg: theme.fg,
            }
        }
        UserBubbleStyle::Accent => BubbleColors {
            fill: theme.accent,
            border: theme.accent,
            fg: theme.accent_fg,
        },
        UserBubbleStyle::Outline => BubbleColors {
            fill: Color::TRANSPARENT,
            border: theme.border,
            fg: theme.fg,
        },
    }
}

/// Builds a high-contrast [`MarkdownStyle`] matching `theme.accent_fg` on solid `theme.accent`.
fn accent_markdown_style(theme: &Theme) -> MarkdownStyle {
    let fg = theme.accent_fg;
    let scale = theme.font_scale;
    let body = size::BODY * scale;
    let line = (23.0 * scale).round();
    let heading = |sz: f32| TextStyle::new(sz, 600.0).lh((sz * 1.35).round());

    let mut kit = theme.kit.clone();
    kit.c.text_base = fg;
    kit.c.text_strong = fg;
    kit.c.text_muted = fg.alpha(0.82);
    kit.c.text_faint = fg.alpha(0.75);
    kit.c.text_accent = fg;
    kit.c.border_base = fg.alpha(0.28);
    kit.c.border_muted = fg.alpha(0.22);
    kit.c.layer_01 = fg.alpha(0.12);
    kit.c.layer_03 = fg.alpha(0.42);
    kit.roles.code = Some(fg);
    kit.ty.body = TextStyle::new(body, 400.0).lh(line);

    MarkdownStyle::from_kit(&kit)
        .code_block(fg.alpha(0.12), fg.alpha(0.24))
        .code_block_radius(radius::M)
        .code_block_padding(space::M, space::M)
        .quote(fg.alpha(0.45), 3.0, space::L, fg.alpha(0.88))
        .link(fg)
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
}

/// Renders user message markdown with high-contrast colors appropriate for `style`.
pub fn user_markdown<S: 'static>(
    theme: &Theme,
    key: &str,
    source: &str,
    style: UserBubbleStyle,
) -> El {
    if style != UserBubbleStyle::Accent {
        return kit::markdown::<S>(
            theme,
            key,
            source,
            Prose {
                breaks: true,
                ..Prose::default()
            },
        );
    }
    let md = accent_markdown_style(theme);
    let document = Markdown::new(source)
        .selectable(true)
        .hard_breaks(true)
        .on_link_tx(|_: &mut S, url, tx| {
            if ["http://", "https://", "mailto:"]
                .iter()
                .any(|scheme| url.starts_with(scheme))
            {
                let _ = tx.open_url(url);
            }
        });
    let body = document
        .render(&md)
        .key(format!("md-{key}"))
        .selection_group(false)
        .w_full()
        .min_w(0.0);
    col().w_full().min_w(0.0).child(body)
}
