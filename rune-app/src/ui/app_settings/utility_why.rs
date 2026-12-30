//! "Why it matters" (`WhyItMatters.tsx`), above the two utility cards.

use rune::{El, Icon, Span, col, el, row, text};

use crate::ui::kit::{Theme, icons, radius, size, space};

const WHY_CLOSE: &str = "A weak model can lose or garble details, and your bot then works from those. A good one keeps what matters.";
const WHY_POINTS: &[(&str, &str, &Icon)] = &[
    (
        "Long chats keep going.",
        "It shortens them.",
        &icons::MESSAGES_SQUARE,
    ),
    (
        "Your bot remembers.",
        "It writes the bot\u{2019}s notes.",
        &icons::BRAIN,
    ),
    (
        "You pick up where you left off.",
        "It writes the handoff to a fresh chat or another model.",
        &icons::ARROW_RIGHT_LEFT,
    ),
];

/// The lead and its words: under each other in columns, one flowing paragraph on a phone.
fn point(theme: &Theme, lead: &str, rest: &str, phone: bool) -> El {
    let strong = theme.text(size::SMALL, 600.0);
    let plain = theme.text(size::SMALL, 400.0);
    if phone {
        let line = format!("{lead} {rest}");
        let spans = vec![
            Span::new(0, lead.len()).weight(600.0).color(theme.fg),
            Span::new(lead.len(), line.len()).color(theme.muted),
        ];
        return rune::rich(line, spans)
            .font(plain)
            .wrap()
            .grow(1.0)
            .min_w(0.0);
    }
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::HAIR)
        .child(
            text(lead.to_owned())
                .font(strong)
                .color(theme.fg)
                .wrap()
                .w_full(),
        )
        .child(
            text(rest.to_owned())
                .font(plain)
                .color(theme.muted)
                .wrap()
                .w_full(),
        )
}

pub(crate) fn why_it_matters(theme: &Theme, phone: bool) -> El {
    let mut points = if phone {
        col().w_full().gap(6.0)
    } else {
        row().w_full().gap(space::M)
    };
    for &(lead, rest, icon) in WHY_POINTS {
        let item = row()
            .gap(space::S)
            .items_start()
            .child(icons::view(icon, 16.0, theme.accent))
            .child(point(theme, lead, rest, phone));
        points = points.child(if phone {
            item.w_full()
        } else {
            item.grow(1.0).min_w(0.0)
        });
    }

    col()
        .key("app-settings-utility-why")
        .w_full()
        .gap(space::S)
        .padding(space::M)
        .radius(radius::XL)
        .fill(theme.accent.alpha(0.06))
        .border(1.0, theme.accent.alpha(0.25))
        .child(
            text("Why it matters")
                .font(theme.text(size::UI, 600.0))
                .color(theme.fg),
        )
        .child(points)
        .child(el().w_full().h(1.0).fill(theme.accent.alpha(0.15)))
        .child(
            text(WHY_CLOSE)
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        )
}
