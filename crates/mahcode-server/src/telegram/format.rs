//! Markdown from models → Telegram HTML, split into messages.
//!
//! Text is first turned into styled runs, so a long message can be cut at any
//! point and every part gets balanced tags. Length is counted as Telegram
//! counts it (after parsing, in UTF-16 units, which is never less than its
//! count).

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

/// Telegram's limit for one message.
pub(crate) const LIMIT: usize = 4096;
/// Longer answers are cut; the rest stays in mahcode.
const MAX_PARTS: usize = 10;
const CUT_NOTICE: &str = "\n… the rest is in mahcode.";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Style {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    pre: bool,
    link: Option<String>,
    /// Marks where the image of this index stands; see [`images`].
    image: Option<usize>,
}

#[derive(Debug)]
struct Run {
    style: Style,
    text: String,
}

/// One message to send, in both forms.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub html: String,
    /// Sent instead when Telegram rejects the formatting.
    pub plain: String,
}

pub(crate) fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn push(runs: &mut Vec<Run>, style: &Style, text: &str) {
    if text.is_empty() {
        return;
    }
    match runs.last_mut() {
        Some(last) if last.style == *style => last.text.push_str(text),
        _ => runs.push(Run {
            style: style.clone(),
            text: text.to_string(),
        }),
    }
}

/// End the current block with `count` newlines in total.
fn newlines(runs: &mut Vec<Run>, count: usize) {
    let Some(last) = runs.last() else { return };
    let have = last.text.len() - last.text.trim_end_matches('\n').len();
    if have < count {
        push(runs, &Style::default(), &"\n".repeat(count - have));
    }
}

fn linkable(url: &str) -> bool {
    ["http://", "https://", "tg://", "mailto:"]
        .iter()
        .any(|scheme| url.starts_with(scheme))
}

/// The styled runs of `markdown`. With `images`, each image is collected there
/// and leaves a marker run; without, it reads as a link.
fn parse(markdown: &str, mut images: Option<&mut Vec<images::Image>>) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut style = Style::default();
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut hidden_link: Option<String> = None;
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let mut alt = images::Alt::default();
    for event in Parser::new_ext(markdown, options) {
        if let Some(found) = images.as_deref_mut()
            && alt.take(&event, found)
        {
            if alt.ended() {
                let marker = Style {
                    image: Some(found.len() - 1),
                    ..Style::default()
                };
                push(&mut runs, &marker, "\u{fffc}");
            }
            continue;
        }
        match event {
            Event::Start(Tag::Strong) => style.bold = true,
            Event::End(TagEnd::Strong) => style.bold = false,
            Event::Start(Tag::Emphasis) => style.italic = true,
            Event::End(TagEnd::Emphasis) => style.italic = false,
            Event::Start(Tag::Strikethrough) => style.strike = true,
            Event::End(TagEnd::Strikethrough) => style.strike = false,
            Event::Start(Tag::Heading { .. }) => style.bold = true,
            Event::End(TagEnd::Heading(_)) => {
                style.bold = false;
                newlines(&mut runs, 2);
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                if matches!(kind, CodeBlockKind::Fenced(_) | CodeBlockKind::Indented) {
                    newlines(&mut runs, 1);
                    style.pre = true;
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(last) = runs.last_mut()
                    && last.text.ends_with('\n')
                {
                    last.text.pop();
                }
                style.pre = false;
                newlines(&mut runs, 2);
            }
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                if linkable(&dest_url) {
                    style.link = Some(dest_url.to_string());
                } else if !dest_url.is_empty() {
                    hidden_link = Some(dest_url.to_string());
                }
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                style.link = None;
                // A link Telegram cannot open keeps its target readable.
                if let Some(target) = hidden_link.take() {
                    push(&mut runs, &style, &format!(" ({target})"));
                }
            }
            Event::Start(Tag::List(start)) => {
                newlines(&mut runs, 1);
                lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
                if lists.is_empty() {
                    newlines(&mut runs, 2);
                }
            }
            Event::Start(Tag::Item) => {
                newlines(&mut runs, 1);
                let indent = "  ".repeat(lists.len().saturating_sub(1));
                let marker = match lists.last_mut() {
                    Some(Some(n)) => {
                        let marker = format!("{n}. ");
                        *n += 1;
                        marker
                    }
                    _ => "• ".to_string(),
                };
                push(&mut runs, &Style::default(), &format!("{indent}{marker}"));
            }
            Event::End(TagEnd::Paragraph) => {
                newlines(&mut runs, if lists.is_empty() { 2 } else { 1 });
            }
            Event::End(TagEnd::TableCell) => push(&mut runs, &Style::default(), " | "),
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                if let Some(last) = runs.last_mut()
                    && let Some(cut) = last.text.strip_suffix(" | ")
                {
                    last.text = cut.to_string();
                }
                push(&mut runs, &Style::default(), "\n");
            }
            Event::End(TagEnd::Table) => newlines(&mut runs, 2),
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                push(&mut runs, &style, &text);
            }
            Event::Code(text) => {
                let code = Style {
                    code: true,
                    ..style.clone()
                };
                push(&mut runs, &code, &text);
            }
            Event::SoftBreak | Event::HardBreak => push(&mut runs, &style, "\n"),
            Event::Rule => {
                push(&mut runs, &Style::default(), "———");
                newlines(&mut runs, 2);
            }
            _ => {}
        }
    }
    if let Some(last) = runs.last_mut() {
        let keep = last.text.trim_end().len();
        last.text.truncate(keep);
    }
    runs
}

/// Byte length of the longest prefix of `text` within `budget` UTF-16 units,
/// ending after a newline or space when there is one.
fn cut(text: &str, budget: usize) -> usize {
    let mut used = 0;
    let mut end = text.len();
    for (at, c) in text.char_indices() {
        used += c.len_utf16();
        if used > budget {
            end = at;
            break;
        }
    }
    if end == text.len() {
        return end;
    }
    let head = &text[..end];
    let soft = head
        .rfind('\n')
        .or_else(|| head.rfind(' '))
        .map(|at| at + 1);
    // Do not leave most of a message empty to avoid cutting a long word.
    soft.filter(|at| *at > end / 2).unwrap_or(end)
}

fn split(runs: Vec<Run>, budget: usize) -> Vec<Vec<Run>> {
    let mut parts = Vec::new();
    let mut current: Vec<Run> = Vec::new();
    let mut used = 0;
    for run in runs {
        let mut rest = run.text.as_str();
        while !rest.is_empty() {
            let mut at = cut(rest, budget - used);
            let fits = at == rest.len();
            // A fresh message gives more room than a mid-word cut here.
            if !fits && used > budget / 2 && !rest[..at].ends_with([' ', '\n']) {
                at = 0;
            }
            if at > 0 {
                used += utf16_len(&rest[..at]);
                current.push(Run {
                    style: run.style.clone(),
                    text: rest[..at].to_string(),
                });
                rest = &rest[at..];
            }
            if !rest.is_empty() {
                parts.push(std::mem::take(&mut current));
                used = 0;
            }
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

fn html(run: &Run) -> String {
    let style = &run.style;
    let mut out = escape(&run.text);
    // `pre` and `code` cannot contain other formatting.
    if style.pre {
        return format!("<pre>{out}</pre>");
    }
    if style.code {
        return format!("<code>{out}</code>");
    }
    for (on, tag) in [(style.strike, "s"), (style.italic, "i"), (style.bold, "b")] {
        if on {
            out = format!("<{tag}>{out}</{tag}>");
        }
    }
    if let Some(url) = &style.link {
        out = format!("<a href=\"{}\">{out}</a>", escape(url));
    }
    out
}

/// The messages for `markdown`, each headed by the bot's emoji and bold name.
pub(crate) fn render(emoji: &str, name: &str, markdown: &str) -> Vec<Part> {
    let header_plain = format!("{emoji} {name}\n");
    let header_html = format!("{} <b>{}</b>\n", escape(emoji), escape(name));
    headed(&header_plain, &header_html, markdown)
}

/// The messages for `markdown` without a header, for a chat with one bot.
pub(crate) fn render_bare(markdown: &str) -> Vec<Part> {
    headed("", "", markdown)
}

fn headed(header_plain: &str, header_html: &str, markdown: &str) -> Vec<Part> {
    let budget = LIMIT - utf16_len(header_plain) - utf16_len(CUT_NOTICE);
    let mut runs = parse(markdown, None);
    if runs.iter().all(|r| r.text.trim().is_empty()) {
        runs = vec![Run {
            style: Style::default(),
            text: markdown.trim().to_string(),
        }];
    }
    let mut chunks = split(runs, budget);
    let cut_off = chunks.len() > MAX_PARTS;
    chunks.truncate(MAX_PARTS);
    let mut parts: Vec<Part> = chunks
        .iter()
        .map(|chunk| part(header_plain, header_html, chunk))
        .collect();
    if cut_off && let Some(last) = parts.last_mut() {
        cut_notice(last);
    }
    parts
}

fn part(header_plain: &str, header_html: &str, chunk: &[Run]) -> Part {
    Part {
        html: format!(
            "{header_html}{}",
            chunk.iter().map(html).collect::<String>()
        ),
        plain: format!(
            "{header_plain}{}",
            chunk.iter().map(|r| r.text.as_str()).collect::<String>()
        ),
    }
}

fn cut_notice(part: &mut Part) {
    part.html.push_str(CUT_NOTICE);
    part.plain.push_str(CUT_NOTICE);
}

#[path = "format_images.rs"]
pub(crate) mod images;

#[cfg(test)]
#[path = "format_tests.rs"]
mod tests;
