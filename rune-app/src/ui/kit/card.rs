//! The frame every card shares: a header of badges and titles, a body that may be clamped with a
//! fade, and a footer that opens it.

use rune::{Color, El, IntoPressHandler, col, el, row, text};

use super::theme::{radius, size, space};
use super::{Theme, Tone, focusable, icons};

/// Height a clamped body is cut to: about three lines and a half.
const CLAMP: f32 = 84.0;
const FADE: f32 = 40.0;

#[derive(Default)]
pub struct Card {
    lead: Vec<El>,
    trail: Vec<El>,
    body: Option<El>,
    footer: Option<El>,
    washed: bool,
}

impl Card {
    pub fn new() -> Card {
        Card::default()
    }

    /// Washed in its tone all over, with no edge or header band: a letter rather than a notice.
    pub fn washed(mut self) -> Card {
        self.washed = true;
        self
    }

    /// Next item at the header's start.
    pub fn lead(mut self, item: El) -> Card {
        self.lead.push(item);
        self
    }

    /// Next item at the header's end.
    pub fn trail(mut self, item: El) -> Card {
        self.trail.push(item);
        self
    }

    pub fn body(mut self, body: El) -> Card {
        self.body = Some(body);
        self
    }

    pub fn footer(mut self, footer: El) -> Card {
        self.footer = Some(footer);
        self
    }

    /// The fill behind the body, which a fade has to end in.
    pub fn surface(theme: &Theme, tone: Tone, washed: bool) -> Color {
        if washed {
            theme.shades(tone).wash
        } else {
            theme.panel
        }
    }

    pub fn build(self, theme: &Theme, tone: Tone) -> El {
        let shades = theme.shades(tone);
        let washed = self.washed;
        let mut header = row()
            .w_full()
            .px(space::M)
            .py(space::S)
            .gap(space::S)
            .center_y();
        if !washed {
            header = header.fill(shades.header);
            if self.body.is_some() || self.footer.is_some() {
                header = header.border_sides([0.0, 0.0, 1.0, 0.0], shades.rule);
            }
        }
        let mut lead = row()
            .grow(1.0)
            .min_w(0.0)
            .flex_wrap()
            .gap(space::S)
            .center_y();
        for item in self.lead {
            lead = lead.child(item);
        }
        header = header.child(lead);
        for item in self.trail {
            header = header.child(item);
        }
        let mut inner = col().grow(1.0).min_w(0.0).child(header);
        if let Some(body) = self.body {
            let mut holder = col().w_full().px(space::L).pt(space::M).pb(space::M);
            if washed {
                holder = holder.pt(0.0);
            }
            inner = inner.child(holder.child(body));
        }
        if let Some(footer) = self.footer {
            inner = inner.child(footer);
        }
        let frame = row()
            .w_full()
            .radius(radius::L)
            .clip_rounded(radius::L)
            .items_stretch();
        if washed {
            frame
                .fill(shades.wash)
                .border(1.0, shades.wash_border)
                .child(inner)
        } else {
            frame
                .fill(theme.panel)
                .border(1.0, shades.border)
                .child(el().w(3.0).shrink_by(0.0).fill(shades.ink))
                .child(inner)
        }
    }
}

pub fn card_title(theme: &Theme, title: &str) -> El {
    text(title.to_owned())
        .font(theme.text(size::UI, 600.0))
        .color(theme.fg)
        .min_w(0.0)
        .truncate()
}

/// A time or other quiet figure in a header.
pub fn stamp(theme: &Theme, label: &str) -> El {
    text(label.to_owned())
        .font(theme.text(size::TINY, 400.0))
        .color(theme.faint)
        .shrink_by(0.0)
}

/// `content` cut short, fading into `surface`.
pub fn clamped(content: El, surface: Color) -> El {
    col()
        .w_full()
        .max_h(CLAMP)
        .clip_rounded(0.0)
        .child(content)
        .child(
            el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(FADE)
                .gradient(surface.alpha(0.0), surface),
        )
}

/// The strip under a card that opens and closes it.
pub fn footer<M>(
    theme: &Theme,
    tone: Tone,
    key: &str,
    label: &str,
    open: bool,
    on_press: impl IntoPressHandler<M>,
) -> El {
    let shades = theme.shades(tone);
    let chevron = if open {
        &icons::CHEVRON_UP
    } else {
        &icons::CHEVRON_DOWN
    };
    focusable(row(), theme)
        .key(key.to_owned())
        .w_full()
        .h(30.0)
        .px(space::M)
        .center_y()
        .role("button")
        .label(label.to_owned())
        .fill(shades.footer)
        .hover_fill(shades.footer_hover)
        .border_sides([1.0, 0.0, 0.0, 0.0], shades.rule)
        .on_press(on_press)
        .child(
            text(label.to_owned())
                .font(theme.text(size::TINY, 550.0))
                .color(theme.muted)
                .grow(1.0),
        )
        .child(icons::view(chevron, 13.0, theme.muted))
}
