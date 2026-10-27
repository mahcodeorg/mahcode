//! Terminal Markdown rendering with Syntect syntax highlighting.
//!
//! [`MarkdownRenderer`] converts CommonMark Markdown into Ratatui [`Text`]
//! for rendering inside the TUI. Fenced code blocks are syntax-highlighted
//! with Syntect and drawn inside a bordered box with a language label.

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Style as SyntectStyle, Theme, ThemeSet};
use syntect::parsing::SyntaxSet;
use std::sync::OnceLock;

use crate::theme::TuiTheme;

/// Box-drawing characters for fenced code blocks.
const TOP_RIGHT: char = '┐';
const BOTTOM_LEFT: char = '└';
const BOTTOM_RIGHT: char = '┘';
const BORDER_VERTICAL: &str = "│ ";
const BORDER_HORIZONTAL: &str = "─";

/// One segment of inline text with a single [`Style`].
#[derive(Debug, Clone)]
struct Inline {
    text: String,
    style: Style,
}

/// One open list while rendering block-level events.
#[derive(Debug, Clone, Copy)]
struct ListFrame {
    /// `true` for ordered lists (`1.`, `2.`, ...), `false` for bullet lists (`•`).
    ordered: bool,
    /// The number assigned to the next item in this list.
    next: u32,
}

impl ListFrame {
    /// Width (in columns) of the continuation indent this frame contributes.
    fn continuation_width(&self) -> usize {
        if self.ordered {
            format!("{}. ", self.next).len()
        } else {
            2 // "• "
        }
    }

    /// The marker text for the next item in this list.
    fn marker(&self) -> String {
        if self.ordered {
            format!("{}. ", self.next)
        } else {
            "• ".to_string()
        }
    }
}

/// Renders Markdown into Ratatui [`Text`] with syntax-highlighted code blocks.
///
/// The [`SyntaxSet`] and [`ThemeSet`] are loaded lazily on first use and then
/// cached, so constructing a renderer is cheap and repeated renders reuse the
/// loaded syntax definitions and themes.
#[derive(Default)]
pub struct MarkdownRenderer {
    syntax_set: OnceLock<SyntaxSet>,
    theme_set: OnceLock<ThemeSet>,
}

impl MarkdownRenderer {
    /// Creates a new renderer. Syntax definitions and themes are loaded
    /// lazily the first time [`render`](Self::render) is called.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the lazily initialized default [`SyntaxSet`].
    fn syntax_set(&self) -> &SyntaxSet {
        self.syntax_set.get_or_init(SyntaxSet::load_defaults_newlines)
    }

    /// Returns the lazily initialized default [`ThemeSet`].
    fn theme_set(&self) -> &ThemeSet {
        self.theme_set.get_or_init(ThemeSet::load_defaults)
    }

    /// Renders `markdown` into [`Text`] using `theme` for block and inline
    /// styling, wrapping at `width` terminal columns.
    pub fn render(&self, markdown: &str, theme: &TuiTheme, width: u16) -> Text<'static> {
        let syntax_set = self.syntax_set();
        let theme_set = self.theme_set();
        let syn_theme = theme_set
            .themes
            .get("base16-ocean.dark")
            .or_else(|| theme_set.themes.values().next());
        let mut state = RenderState {
            theme,
            syntax_set,
            syn_theme,
            width: width as usize,
            text: Text::default(),
            mods: Modifier::empty(),
            code_span: false,
            bq_depth: 0,
            lists: Vec::new(),
        };
        let mut events =
            Parser::new_ext(markdown, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH)
                .peekable();
        state.render_blocks(&mut events);
        state.text
    }
}

struct RenderState<'a> {
    theme: &'a TuiTheme,
    /// Resolved syntax definitions (lazily loaded by the renderer).
    syntax_set: &'a SyntaxSet,
    /// Resolved editor theme for syntax highlighting, if any.
    syn_theme: Option<&'a Theme>,
    width: usize,
    text: Text<'static>,
    /// Active inline modifiers (bold/italic/strikethrough).
    mods: Modifier,
    /// Currently inside an inline code span.
    code_span: bool,
    /// Block quote nesting depth.
    bq_depth: u8,
    /// Open list frames, outermost first.
    lists: Vec<ListFrame>,
}

impl RenderState<'_> {
    // -----------------------------------------------------------------------
    // Block-level event consumption
    // -----------------------------------------------------------------------

    /// Consumes block events until the end of the current block context
    /// (an `Event::End` left unconsumed for the caller) or end of stream.
    fn render_blocks(&mut self, events: &mut std::iter::Peekable<Parser<'_>>) {
        while let Some(event) = events.peek().cloned() {
            if matches!(event, Event::End(_)) {
                break;
            }
            let Some(event) = events.next() else { break };
            match event {
                Event::Start(Tag::Paragraph) => {
                    let mut inlines = Vec::new();
                    self.render_inlines(events, TagEnd::Paragraph, &mut inlines);
                    // Blank lines can yield empty paragraphs; skip them so they
                    // do not introduce stray separator lines.
                    if inlines.iter().all(|inline| inline.text.trim().is_empty()) {
                        return;
                    }
                    self.render_paragraph(&inlines);
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    self.separate_block();
                    let mut inlines = Vec::new();
                    self.render_inlines(events, TagEnd::Heading(level), &mut inlines);
                    self.render_heading(level, &inlines);
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    self.separate_block();
                    self.bq_depth += 1;
                    self.render_blocks(events);
                    if let Some(Event::End(TagEnd::BlockQuote(_))) = events.next() {
                    }
                    self.bq_depth -= 1;
                }
                Event::Start(Tag::List(start)) => {
                    self.separate_block();
                    self.lists.push(ListFrame {
                        ordered: start.is_some(),
                        next: start.map_or(1, |n| u32::try_from(n).unwrap_or(1)),
                    });
                    loop {
                        match events.next() {
                            Some(Event::Start(Tag::Item)) => {
                                self.render_blocks(events);
                                if let Some(Event::End(TagEnd::Item)) = events.next() {
                                    if let Some(frame) = self.lists.last_mut() {
                                        if frame.ordered {
                                            frame.next += 1;
                                        }
                                    }
                                }
                            }
                            Some(Event::End(TagEnd::List(_))) => break,
                            Some(_) | None => break,
                        }
                    }
                    self.lists.pop();
                }
                Event::Start(Tag::CodeBlock(kind)) => {
                    self.separate_block();
                    let lang = match kind {
                        CodeBlockKind::Fenced(info) => info.trim().to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    let code = match events.next() {
                        Some(Event::Text(text)) => text.to_string(),
                        _ => String::new(),
                    };
                    if let Some(Event::End(TagEnd::CodeBlock)) = events.next() {
                    }
                    self.render_code_block(&lang, &code);
                }
                // Tight list items yield bare inline text without a paragraph
                // wrapper; treat it as an implicit paragraph.
                Event::Text(text) => {
                    let mut inlines = Vec::new();
                    self.push_inline(&mut inlines, text.to_string(), self.inline_style());
                    self.render_inlines(events, TagEnd::Paragraph, &mut inlines);
                    self.render_paragraph(&inlines);
                }
                Event::Rule => {
                    self.separate_block();
                    self.render_rule();
                }
                Event::Start(Tag::Table(_)) => {
                    self.separate_block();
                    self.render_table(events);
                }
                _ => {}
            }
        }
    }

    /// Consumes inline events until `stop`, pushing text segments onto `out`.
    ///
    /// Inline end tags (`Strong`, `Emphasis`, `Strikethrough`) are processed
    /// as modifier pops. Only `stop` ends the scan; any other block-level end
    /// tag is left unconsumed for the caller.
    /// Consumes inline events until `stop`, pushing text segments onto `out`.
    ///
    /// Inline end tags (`Strong`, `Emphasis`, `Strikethrough`) are processed
    /// as modifier pops. Only `stop` ends the scan; any other block-level tag
    /// is left unconsumed for the block layer.
    fn render_inlines(&mut self, events: &mut std::iter::Peekable<Parser<'_>>, stop: TagEnd, out: &mut Vec<Inline>) {
        while let Some(event) = events.peek().cloned() {
            match event {
                Event::End(end) if end == stop => {
                    events.next();
                    break;
                }
                // Inline end tags pop modifiers; they never end the scan.
                Event::End(TagEnd::Strong) => {
                    events.next();
                    self.mods.remove(Modifier::BOLD);
                }
                Event::End(TagEnd::Emphasis) => {
                    events.next();
                    self.mods.remove(Modifier::ITALIC);
                }
                Event::End(TagEnd::Strikethrough) => {
                    events.next();
                    self.mods.remove(Modifier::CROSSED_OUT);
                }
                Event::End(_) => break, // block-level end: leave it for the caller
                Event::Text(_) => {
                    let Some(Event::Text(text)) = events.next() else { break };
                    let style = self.inline_style();
                    self.push_inline(out, text.to_string(), style);
                }
                Event::Code(_) => {
                    let Some(Event::Code(text)) = events.next() else { break };
                    // Inline code: distinct surface background, no inline modifiers.
                    self.push_inline(
                        out,
                        text.to_string(),
                        Style::default()
                            .bg(self.theme.surface)
                            .fg(self.theme.text_primary),
                    );
                }
                Event::Start(Tag::Strong) => {
                    events.next();
                    self.mods.insert(Modifier::BOLD);
                }
                Event::Start(Tag::Emphasis) => {
                    events.next();
                    self.mods.insert(Modifier::ITALIC);
                }
                Event::Start(Tag::Strikethrough) => {
                    events.next();
                    self.mods.insert(Modifier::CROSSED_OUT);
                }
                Event::SoftBreak => {
                    events.next();
                    self.push_inline(out, " ".to_string(), self.inline_style());
                }
                Event::HardBreak => {
                    events.next();
                    self.push_inline(out, "\n".to_string(), self.inline_style());
                }
                Event::Start(Tag::Link { .. }) => {
                    events.next();
                    let mut skipped = Vec::new();
                    self.render_inlines(events, TagEnd::Link, &mut skipped);
                    for inline in skipped {
                        self.push_inline(out, inline.text, inline.style);
                    }
                }
                Event::Start(Tag::Image { .. }) => {
                    events.next();
                    let mut skipped = Vec::new();
                    self.render_inlines(events, TagEnd::Image, &mut skipped);
                }
                // Block-level tags inside an inline scan (e.g. a nested list
                // inside a list item) end the scan; leave them unconsumed for
                // the block layer.
                _ => break,
            }
        }
    }

    fn push_inline(&mut self, out: &mut Vec<Inline>, text: String, style: Style) {
        if text.is_empty() {
            return;
        }
        if let Some(last) = out.last_mut() {
            if last.style == style {
                last.text.push_str(&text);
                return;
            }
        }
        out.push(Inline { text, style });
    }

    /// Style applied to a run of ordinary inline text.
    fn inline_style(&self) -> Style {
        let base = Style::default()
            .fg(self.theme.text_primary)
            .bg(self.theme.bg)
            .add_modifier(self.mods);
        if self.code_span {
            // Inline code: distinct surface background.
            Style::default().bg(self.theme.surface).fg(self.theme.text_primary)
        } else {
            base
        }
    }

    // -----------------------------------------------------------------------
    // Line wrapping
    // -----------------------------------------------------------------------

    /// Wraps inline segments into lines. Every line is prefixed with
    /// `line_prefix`; when `first_prefix` is provided it is used for the
    /// first line instead (typically a list marker).
    fn wrap_inlines(
        &self,
        inlines: &[Inline],
        line_prefix: &[Span<'static>],
        first_prefix: Option<&[Span<'static>]>,
    ) -> Vec<Line<'static>> {
        if inlines.is_empty() {
            return Vec::new();
        }
        let prefix_width: usize = line_prefix.iter().map(|span| span.content.len()).sum();
        let avail = self.width.saturating_sub(prefix_width);
        let mut lines: Vec<Line<'static>> = Vec::new();
        let mut cur: Vec<(String, Style)> = Vec::new();
        let mut cur_len = 0usize;
        let mut is_first = true;

        // The first line uses `first_prefix` (e.g. a list marker); every line
        // after that uses `line_prefix`.
        let prefix_of = |is_first: bool| -> &[Span<'static>] {
            if is_first {
                first_prefix.unwrap_or(line_prefix)
            } else {
                line_prefix
            }
        };

        for inline in inlines {
            let chunks: Vec<&str> = inline.text.split('\n').collect();
            for (index, chunk) in chunks.iter().enumerate() {
                if index > 0 {
                    // Hard break: end the current line first.
                    let prefix = prefix_of(is_first);
                    self.flush_line(prefix, &mut cur, &mut cur_len, &mut lines);
                    is_first = false;
                }
                for word in chunk.split_ascii_whitespace() {
                    let separator = if cur_len > 0 { 1 } else { 0 };
                    let needed = cur_len + separator + word.len();
                    if needed > avail && cur_len > 0 {
                        let prefix = prefix_of(is_first);
                        self.flush_line(prefix, &mut cur, &mut cur_len, &mut lines);
                        is_first = false;
                    }
                    if word.len() > avail {
                        let mut remaining = word;
                        while !remaining.is_empty() {
                            // Cut at a char boundary: take at most `avail`
                            // characters so a multi-byte character is never
                            // split across lines.
                            let cut = remaining
                                .char_indices()
                                .nth(avail)
                                .map_or_else(|| remaining.len(), |(byte_idx, _)| byte_idx);
                            let piece = &remaining[..cut];
                            cur.push((piece.to_string(), inline.style));
                            let prefix = prefix_of(is_first);
                            self.flush_line(prefix, &mut cur, &mut cur_len, &mut lines);
                            is_first = false;
                            remaining = &remaining[cut..];
                        }
                    } else {
                        if cur_len > 0 {
                            cur.push((" ".to_string(), inline.style));
                            cur_len += 1;
                        }
                        cur.push((word.to_string(), inline.style));
                        cur_len += word.len();
                    }
                }
            }
        }
        let prefix = prefix_of(is_first);
        self.flush_line(prefix, &mut cur, &mut cur_len, &mut lines);
        lines
    }

    fn flush_line(
        &self,
        line_prefix: &[Span<'static>],
        cur: &mut Vec<(String, Style)>,
        cur_len: &mut usize,
        lines: &mut Vec<Line<'static>>,
    ) {
        if cur.is_empty() {
            *cur_len = 0;
            return;
        }
        let mut spans: Vec<Span<'static>> = line_prefix.to_vec();
        let mut merged: Option<(String, Style)> = None;
        for (text, style) in cur.drain(..) {
            match &mut merged {
                Some((acc, acc_style)) if *acc_style == style => acc.push_str(&text),
                slot => {
                    if let Some((acc, acc_style)) = slot.take() {
                        spans.push(Span::styled(acc, acc_style));
                    }
                    merged = Some((text, style));
                }
            }
        }
        if let Some((acc, acc_style)) = merged {
            spans.push(Span::styled(acc, acc_style));
        }
        *cur_len = 0;
        lines.push(Line::from(spans));
    }

    // -----------------------------------------------------------------------
    // Block rendering
    // -----------------------------------------------------------------------

    /// Spans shared by every line at the current nesting depth: blockquote
    /// borders plus list continuation indentation.
    fn block_indent_spans(&self) -> Vec<Span<'static>> {
        let mut spans: Vec<Span<'static>> = Vec::new();
        for _ in 0..self.bq_depth {
            spans.push(Span::styled(
                BORDER_VERTICAL,
                Style::default().fg(self.theme.text_muted),
            ));
        }
        // One span per list frame so a nested item's marker can replace just
        // its own frame's indent on the first line.
        for frame in &self.lists {
            spans.push(Span::raw(" ".repeat(frame.continuation_width())));
        }
        spans
    }

    /// Spans for the first line of the current list item: the item marker
    /// replaces that list frame's continuation indent.
    fn list_item_first_spans(&self) -> Option<Vec<Span<'static>>> {
        let last = self.lists.last()?;
        let mut base = self.block_indent_spans();
        // Drop this frame's continuation indent and write the marker instead.
        base.truncate(base.len().saturating_sub(1));
        base.push(Span::styled(
            last.marker(),
            Style::default().fg(self.theme.accent),
        ));
        Some(base)
    }

    fn render_paragraph(&mut self, inlines: &[Inline]) {
        if inlines.iter().all(|inline| inline.text.trim().is_empty()) {
            return;
        }
        let line_prefix = self.block_indent_spans();
        let first_prefix = self.list_item_first_spans();
        let mut lines = self.wrap_inlines(inlines, &line_prefix, first_prefix.as_deref());
        if lines.is_empty() {
            return;
        }
        self.separate_block();
        self.text.lines.append(&mut lines);
    }

    fn render_heading(&mut self, level: pulldown_cmark::HeadingLevel, inlines: &[Inline]) {
        if inlines.is_empty() {
            return;
        }
        let marker = match level {
            pulldown_cmark::HeadingLevel::H1 => "# ",
            pulldown_cmark::HeadingLevel::H2 => "## ",
            pulldown_cmark::HeadingLevel::H3 => "### ",
            pulldown_cmark::HeadingLevel::H4 => "#### ",
            pulldown_cmark::HeadingLevel::H5 => "##### ",
            pulldown_cmark::HeadingLevel::H6 => "###### ",
        };
        let mut line_prefix = self.block_indent_spans();
        line_prefix.push(Span::raw(" ".repeat(marker.len())));
        let mut first_prefix = self.block_indent_spans();
        first_prefix.push(Span::styled(
            marker.to_string(),
            Style::default()
                .bg(self.theme.bg)
                .fg(self.theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
        let inlines: Vec<Inline> = inlines
            .iter()
            .map(|inline| Inline {
                text: inline.text.clone(),
                style: inline.style.add_modifier(Modifier::BOLD),
            })
            .collect();
        let mut lines = self.wrap_inlines(&inlines, &line_prefix, Some(&first_prefix));
        if lines.is_empty() {
            return;
        }
        // `render_blocks` already inserted the single blank separator line
        // preceding this block; do not add a second one here.
        self.text.lines.append(&mut lines);
    }

    fn render_code_block(&mut self, lang: &str, code: &str) {
        // `render_blocks` already inserted the single blank separator line
        // preceding this block.
        let line_prefix = self.block_indent_spans();
        let prefix_width: usize = line_prefix.iter().map(|span| span.content.len()).sum();
        let avail = self.width.saturating_sub(prefix_width);
        let inner = avail.saturating_sub(4).max(1); // "│ " + " │"
        let border_style = Style::default().fg(self.theme.border);
        let code_bg = Style::default().bg(self.theme.surface).fg(self.theme.text_primary);

        let syntax = self
            .syntax_set
            .find_syntax_by_extension(lang)
            .or_else(|| self.syntax_set.find_syntax_by_name(lang))
            .or_else(|| {
                self.syntax_set
                    .syntaxes()
                    .iter()
                    .find(|syntax| syntax.name.eq_ignore_ascii_case(lang))
            });
        let plain_text = self.syntax_set.find_syntax_by_name("Plain Text");
        let syntax = syntax.or(plain_text);
        let syn_theme = self.syn_theme;

        let label = if lang.is_empty() { "text" } else { lang };
        let label = label.chars().take(avail.saturating_sub(6)).collect::<String>();
        let mut top = String::from("┌─ ");
        top.push_str(&label);
        top.push(' ');
        let fill = avail.saturating_sub(top.len() + 1);
        top.push_str(&"─".repeat(fill));
        top.push(TOP_RIGHT);

        let mut lines: Vec<Line<'static>> = Vec::new();
        lines.push(Line::from(
            line_prefix
                .iter()
                .cloned()
                .chain(std::iter::once(Span::styled(top, border_style)))
                .collect::<Vec<_>>(),
        ));

        let mut code_lines: Vec<&str> = code.split('\n').collect();
        while code_lines.last().is_some_and(|line| line.is_empty()) {
            code_lines.pop();
        }

        // Every content line opens with the border and closes with it; `pending`
        // is rebuilt from this prefix after each emitted line.
        let base_line: Vec<Span<'static>> = line_prefix
            .iter()
            .cloned()
            .chain(std::iter::once(Span::styled(BORDER_VERTICAL, border_style)))
            .collect();
        let mut pending = base_line.clone();
        let mut col = 0usize;
        let emit = |pending: &mut Vec<Span<'static>>, col: &mut usize, lines: &mut Vec<Line<'static>>, base_line: &[Span<'static>]| {
            let pad = inner.saturating_sub(*col);
            pending.push(Span::styled(" ".repeat(pad), code_bg));
            pending.push(Span::styled(" │", border_style));
            lines.push(Line::from(std::mem::take(pending)));
            *pending = base_line.to_vec();
            *col = 0;
        };

        if code_lines.is_empty() {
            // Empty code block: still draw one empty content line.
            emit(&mut pending, &mut col, &mut lines, &base_line);
        } else {
            for text_line in &code_lines {
                let ranges = match (syntax, syn_theme) {
                    (Some(syntax), Some(theme)) => {
                        let mut highlighter = HighlightLines::new(syntax, theme);
                        highlighter
                            .highlight_line(text_line, self.syntax_set)
                            .unwrap_or_default()
                    }
                    _ => Vec::new(),
                };
                let mut remaining: &str = text_line;
                if remaining.is_empty() {
                    // Blank line within the code block.
                    emit(&mut pending, &mut col, &mut lines, &base_line);
                } else {
                    while !remaining.is_empty() {
                        if col + remaining.len() > inner {
                            if col == 0 {
                                // Single fragment longer than the line: truncate.
                                let piece = remaining.chars().take(inner).collect::<String>();
                                pending.push(Span::styled(piece, code_bg));
                                emit(&mut pending, &mut col, &mut lines, &base_line);
                                break;
                            }
                            emit(&mut pending, &mut col, &mut lines, &base_line);
                            continue;
                        }
                        let (style, consumed) = ranges
                            .iter()
                            .find_map(|(syntect_style, fragment)| {
                                if remaining.starts_with(*fragment) {
                                    Some((to_ratatui_style(syntect_style), fragment))
                                } else {
                                    None
                                }
                            })
                            .unwrap_or((code_bg, &remaining));
                        if consumed.is_empty() {
                            // Avoid a spin on zero-width fragments.
                            remaining = "";
                        } else {
                            pending.push(Span::styled(consumed.to_string(), style));
                            col += consumed.len();
                            remaining = &remaining[consumed.len()..];
                        }
                    }
                    if col > 0 {
                        emit(&mut pending, &mut col, &mut lines, &base_line);
                    }
                }
            }
        }

        let bottom = format!(
            "{}{}{}",
            BOTTOM_LEFT,
            BORDER_HORIZONTAL.repeat(avail.saturating_sub(2)),
            BOTTOM_RIGHT
        );
        lines.push(Line::from(
            line_prefix
                .iter()
                .cloned()
                .chain(std::iter::once(Span::styled(bottom, border_style)))
                .collect::<Vec<_>>(),
        ));
        self.text.lines.append(&mut lines);
    }

    fn render_rule(&mut self) {
        let line_prefix = self.block_indent_spans();
        let prefix_width: usize = line_prefix.iter().map(|span| span.content.len()).sum();
        let avail = self.width.saturating_sub(prefix_width);
        self.text.lines.push(Line::from(
            line_prefix
                .iter()
                .cloned()
                .chain(std::iter::once(Span::styled(
                    "─".repeat(avail),
                    Style::default().fg(self.theme.border),
                )))
                .collect::<Vec<_>>(),
        ));
    }

    /// Render a table block: accumulate the header and body cells, compute
    /// per-column widths from the widest cell in each column, and draw
    /// aligned columns separated by `│` with a `┼` separator line under the
    /// header. The table is clamped to the available width so it never
    /// overflows or dumps raw pipe markup as plain text.
    fn render_table(&mut self, events: &mut std::iter::Peekable<Parser<'_>>) {
        let mut header: Option<Vec<String>> = None;
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut current_row: Option<Vec<String>> = None;
        let mut current_cell: Option<String> = None;
        let mut in_head = false;

        for event in events.by_ref() {
            match event {
                Event::Start(Tag::TableHead) => {
                    in_head = true;
                    current_row = Some(Vec::new());
                }
                Event::End(TagEnd::TableHead) => {
                    in_head = false;
                    if let Some(row) = current_row.take() {
                        header = Some(row);
                    }
                }
                Event::Start(Tag::TableRow) => current_row = Some(Vec::new()),
                Event::Start(Tag::TableCell) => current_cell = Some(String::new()),
                Event::Text(text) => {
                    if let Some(cell) = current_cell.as_mut() {
                        cell.push_str(&text);
                    }
                }
                Event::End(TagEnd::TableCell) => {
                    let cell = current_cell.take().unwrap_or_default();
                    current_row
                        .as_mut()
                        .expect("table cell outside of a row")
                        .push(cell);
                }
                Event::End(TagEnd::TableRow) => {
                    let row = current_row.take().expect("table row end without a row");
                    if in_head {
                        header = Some(row);
                    } else {
                        rows.push(row);
                    }
                }
                Event::End(TagEnd::Table) => break,
                Event::Start(_) | Event::End(_) => {}
                _ => {}
            }
        }

        let Some(header) = header else { return };
        let ncols = header
            .len()
            .max(rows.iter().map(Vec::len).max().unwrap_or(0));
        let mut widths: Vec<usize> = header.iter().map(|cell| cell.chars().count()).collect();
        widths.resize(ncols, 0);
        for row in &rows {
            for (index, cell) in row.iter().enumerate() {
                let width = cell.chars().count();
                if let Some(column) = widths.get_mut(index) {
                    *column = (*column).max(width);
                } else {
                    widths.push(width);
                }
            }
        }

        let total_width: usize = widths.iter().sum::<usize>() + 3 * ncols + 1;
        let available = self.width;
        if total_width > available && ncols > 0 {
            let scale = available as f64 / total_width as f64;
            widths = widths
                .iter()
                .map(|width| ((*width as f64) * scale).max(1.0) as usize)
                .collect();
            let mut total = widths.iter().sum::<usize>() + 3 * ncols + 1;
            while total > available {
                let Some(index) = widths
                    .iter()
                    .position(|width| *width == widths.iter().max().copied().unwrap_or(1))
                else {
                    break;
                };
                if widths[index] > 1 {
                    widths[index] -= 1;
                    total -= 1;
                } else {
                    break;
                }
            }
        }

        let border_style = Style::default().fg(self.theme.border);
        let header_style = Style::default()
            .fg(self.theme.text_primary)
            .add_modifier(Modifier::BOLD);
        let cell_style = Style::default().fg(self.theme.text_primary);
        let line_prefix = self.block_indent_spans();

        let row_line = |row: &[String], prefix: &[Span<'static>], widths: &[usize], style: Style| -> Line<'static>
        {
            let mut spans: Vec<Span<'static>> = prefix.to_vec();
            spans.push(Span::styled("│ ", border_style));
            for (index, cell) in row.iter().enumerate() {
                if index > 0 {
                    spans.push(Span::styled(" │ ", border_style));
                }
                let text = Self::truncate_to(cell, widths[index]);
                let padded = format!("{text:<width$}", width = widths[index]);
                spans.push(Span::styled(padded, style));
            }
            spans.push(Span::styled(" │", border_style));
            Line::from(spans)
        };

        self.text.lines.push(row_line(&header, &line_prefix, &widths, header_style));

        let mut separator = String::from("├");
        for (index, width) in widths.iter().enumerate() {
            if index > 0 {
                separator.push('┼');
            }
            separator.push_str(&"─".repeat(width + 2));
        }
        separator.push('┤');
        self.text.lines.push(Line::from(
            line_prefix
                .iter()
                .cloned()
                .chain(std::iter::once(Span::styled(separator, border_style)))
                .collect::<Vec<_>>(),
        ));

        for row in &rows {
            self.text.lines.push(row_line(row, &line_prefix, &widths, cell_style));
        }
    }

    /// Truncates `text` to at most `width` columns, cutting on a character
    /// boundary so multi-byte characters are never split.
    fn truncate_to(text: &str, width: usize) -> String {
        text.char_indices()
            .nth(width)
            .map_or_else(|| text.to_string(), |(byte, _)| text[..byte].to_string())
    }

    /// Pushes a blank line between consecutive blocks, unless the output is
    /// still empty.
    /// Pushes a blank line between consecutive blocks, unless the output is
    /// still empty or we are inside a list (tight lists stay compact). The
    /// blank line keeps the current blockquote/list indentation.
    fn separate_block(&mut self) {
        if self.text.lines.is_empty() || !self.lists.is_empty() {
            return;
        }
        self.text.lines.push(Line::from(self.block_indent_spans()));
    }
}

/// Converts a Syntect style into a Ratatui style.
fn to_ratatui_style(style: &SyntectStyle) -> Style {
    Style::default()
        .fg(Color::Rgb(style.foreground.r, style.foreground.g, style.foreground.b))
        .bg(Color::Rgb(style.background.r, style.background.g, style.background.b))
        .add_modifier(if style.font_style.contains(FontStyle::BOLD) {
            Modifier::BOLD
        } else {
            Modifier::empty()
        })
        .add_modifier(if style.font_style.contains(FontStyle::ITALIC) {
            Modifier::ITALIC
        } else {
            Modifier::empty()
        })
}

#[cfg(test)]
#[path = "markdown_tests.rs"]
mod markdown_tests;

