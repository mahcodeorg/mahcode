//! A reply split at its images: text messages and pictures, in order.
//!
//! The Markdown parser decides what is an image, so one in a code block or in
//! inline code stays text.

use pulldown_cmark::{Event, Tag, TagEnd};

use super::{LIMIT, MAX_PARTS, Part, Run, cut_notice, parse, part, split, utf16_len};

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Image {
    pub url: String,
    pub alt: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Block {
    Text(Part),
    Image(Image),
}

/// Collects the text inside an image, which is its caption.
#[derive(Default)]
pub(super) struct Alt {
    depth: usize,
    ended: bool,
}

impl Alt {
    /// Whether `event` belongs to an image; the image is added to `found`.
    pub(super) fn take(&mut self, event: &Event<'_>, found: &mut Vec<Image>) -> bool {
        self.ended = false;
        match event {
            Event::Start(Tag::Image { dest_url, .. }) => {
                if self.depth == 0 {
                    found.push(Image {
                        url: dest_url.to_string(),
                        alt: String::new(),
                    });
                }
                self.depth += 1;
                return true;
            }
            _ if self.depth == 0 => return false,
            Event::End(TagEnd::Image) => {
                self.depth -= 1;
                self.ended = self.depth == 0;
            }
            Event::Text(text) | Event::Code(text) | Event::InlineHtml(text) => {
                if let Some(image) = found.last_mut() {
                    image.alt.push_str(text);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(image) = found.last_mut() {
                    image.alt.push(' ');
                }
            }
            _ => {}
        }
        true
    }

    /// Whether the last taken event closed an image.
    pub(super) fn ended(&self) -> bool {
        self.ended
    }
}

/// Whether nothing but list bullets and table lines is left around an image.
fn bare(runs: &[Run]) -> bool {
    let text: String = runs.iter().map(|r| r.text.as_str()).collect();
    text.split_whitespace().all(|word| {
        matches!(word, "•" | "|")
            || word
                .strip_suffix('.')
                .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// Drop the empty space an image leaves at the edges of the text around it.
fn trim(runs: &mut Vec<Run>) {
    while let Some(first) = runs.first_mut() {
        let text = first.text.trim_start_matches('\n');
        let text = if first.style.pre {
            text
        } else {
            text.trim_start()
        };
        first.text = text.to_string();
        if !first.text.is_empty() {
            break;
        }
        runs.remove(0);
    }
    while let Some(last) = runs.last_mut() {
        last.text.truncate(last.text.trim_end().len());
        if !last.text.is_empty() {
            break;
        }
        runs.pop();
    }
}

/// Markdown reads `\.` as `.`, which drops a separator from a Windows path
/// such as `C:\me\.cache\a.png`: the destination as it was written.
fn drive_path_as_written(markdown: &str, url: &str) -> Option<String> {
    let mut start = url.chars();
    let drive = start.next().is_some_and(|c| c.is_ascii_alphabetic()) && start.next() == Some(':');
    if !drive {
        return None;
    }
    let unescaped = |raw: &str| {
        let mut out = String::with_capacity(raw.len());
        let mut chars = raw.chars().peekable();
        while let Some(c) = chars.next() {
            if !(c == '\\' && chars.peek().is_some_and(char::is_ascii_punctuation)) {
                out.push(c);
            } else {
                out.extend(chars.next());
            }
        }
        out
    };
    markdown
        .split("](")
        .skip(1)
        .filter_map(|rest| rest.split_once(')'))
        .map(|(raw, _)| raw.trim().trim_start_matches('<').trim_end_matches('>'))
        .find(|raw| unescaped(raw) == url)
        .map(str::to_string)
}

/// The text and images of `markdown` in order; `None` when it has no image.
/// Text parts carry the given headers and share the usual limit of parts.
pub(crate) fn blocks(header: Option<(&str, &str)>, markdown: &str) -> Option<Vec<Block>> {
    let mut images = Vec::new();
    let runs = parse(markdown, Some(&mut images));
    if images.is_empty() {
        return None;
    }
    let (header_plain, header_html) = match header {
        Some((emoji, name)) => (
            format!("{emoji} {name}\n"),
            format!("{} <b>{}</b>\n", super::escape(emoji), super::escape(name)),
        ),
        None => Default::default(),
    };
    let budget = LIMIT - utf16_len(&header_plain) - utf16_len(super::CUT_NOTICE);
    if cfg!(windows) {
        for image in &mut images {
            if let Some(written) = drive_path_as_written(markdown, &image.url) {
                image.url = written;
            }
        }
    }
    let mut segments: Vec<(Vec<Run>, Option<Image>)> = Vec::new();
    let mut current = Vec::new();
    let mut images = images.into_iter();
    for run in runs {
        if run.style.image.is_some() {
            segments.push((std::mem::take(&mut current), images.next()));
        } else {
            current.push(run);
        }
    }
    segments.push((current, None));

    let mut blocks = Vec::new();
    let mut texts = 0;
    for (mut runs, image) in segments {
        trim(&mut runs);
        if !bare(&runs) {
            for chunk in split(runs, budget) {
                if texts == MAX_PARTS {
                    // The rest stays in mahcode, images included.
                    if let Some(Block::Text(last)) =
                        blocks.iter_mut().rfind(|b| matches!(b, Block::Text(_)))
                    {
                        cut_notice(last);
                    }
                    return Some(blocks);
                }
                texts += 1;
                blocks.push(Block::Text(part(&header_plain, &header_html, &chunk)));
            }
        }
        blocks.extend(image.map(Block::Image));
    }
    Some(blocks)
}

#[cfg(test)]
#[path = "format_images_tests.rs"]
mod tests;
