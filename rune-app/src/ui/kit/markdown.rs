//! Markdown in the app's style: selectable, links open in the browser.

use rune::{Color, El, TextStyle, col, row, text};
use rune_kit::Markdown;

use super::theme::{radius, size, space};
use super::{Theme, icons};

#[derive(Clone, Copy, Debug, Default)]
pub struct Prose {
    /// The smaller, softer text of a card.
    pub card: bool,
    /// A single newline breaks the line, as typed messages expect.
    pub breaks: bool,
}

/// What stands in for a picture, which the app does not load.
fn image(border: Color, ink: Color, style: TextStyle, alt: &str) -> El {
    row()
        .self_start()
        .h(28.0)
        .px(space::M)
        .gap(space::S)
        .radius(radius::S)
        .center_y()
        .border(1.0, border)
        .child(icons::view(&icons::IMAGE, 14.0, ink))
        .child(
            text(if alt.is_empty() { "Image" } else { alt }.to_owned())
                .font(style)
                .color(ink)
                .truncate(),
        )
}

pub fn markdown<S: 'static>(theme: &Theme, key: &str, source: &str, prose: Prose) -> El {
    markdown_with_images::<S>(theme, key, source, prose, alt_text(theme))
}

/// What a picture becomes where none is loaded.
pub fn alt_text(theme: &Theme) -> impl Fn(&str, &str) -> Option<El> + use<> + 'static {
    let (border, ink) = (theme.border, theme.faint);
    let caption = theme.text(size::SMALL, 400.0);
    move |_, alt| Some(image(border, ink, caption, alt))
}

pub fn markdown_with_images<S: 'static>(
    theme: &Theme,
    key: &str,
    source: &str,
    prose: Prose,
    image_fn: impl Fn(&str, &str) -> Option<El> + 'static,
) -> El {
    markdown_decorated::<S>(theme, key, source, prose, image_fn, |document| document)
}

/// [`markdown_with_images`] with a last say on the document, such as buttons on its code blocks.
pub fn markdown_decorated<S: 'static>(
    theme: &Theme,
    key: &str,
    source: &str,
    prose: Prose,
    image_fn: impl Fn(&str, &str) -> Option<El> + 'static,
    decorate: impl FnOnce(Markdown) -> Markdown,
) -> El {
    let style = if prose.card {
        &theme.card_markdown
    } else {
        &theme.markdown
    };
    let document = Markdown::new(source)
        .selectable(true)
        .hard_breaks(prose.breaks)
        .image_fallback(image_fn)
        .on_link_tx(|_: &mut S, url, tx| {
            // Only web and mail links open; anything else in a chat stays text.
            if ["http://", "https://", "mailto:"]
                .iter()
                .any(|scheme| url.starts_with(scheme))
            {
                let _ = tx.open_url(url);
            }
        });
    let body = decorate(document)
        .render(style)
        .key(format!("md-{key}"))
        // Join the transcript's outer selection group so drags cross messages.
        .selection_group(false)
        .w_full()
        .min_w(0.0);
    col().w_full().min_w(0.0).child(body)
}
