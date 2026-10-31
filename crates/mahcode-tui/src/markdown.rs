//! Terminal Markdown rendering with Syntect syntax highlighting.
//!
//! [`MarkdownRenderer`] converts CommonMark Markdown into Ratatui [`Text`]
//! for rendering inside the TUI. Fenced code blocks are syntax-highlighted
//! with Syntect and marked with a subtle language label and left accent.

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use std::sync::OnceLock;
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Style as SyntectStyle, Theme, ThemeSet};
use syntect::parsing::SyntaxSet;

use crate::theme::TuiTheme;

const BORDER_VERTICAL: &str = "│ ";
const CODE_MARKER: &str = "▎ ";
const CODE_MARKER_WIDTH: usize = 2;

/// One segment of inline text with a single [`Style`].
#[derive(Debug, Clone)]
struct Inline {
    text: String,
    style: Style,
}

/// One open list while rendering block-level events.
#[derive(Debug, Clone, Copy)]
struct ListFrame {
    /// `true` for ordered lists (`1.`, `2.`, ...), `false` for unordered lists (`-`).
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
            2 // "- "
        }
    }

    /// The marker text for the next item in this list.
    fn marker(&self) -> String {
        if self.ordered {
            format!("{}. ", self.next)
        } else {
            "- ".to_string()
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
        self.syntax_set
            .get_or_init(SyntaxSet::load_defaults_newlines)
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
        let mut events = Parser::new_ext(
            markdown,
            Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH,
        )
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
            // Tight list items yield bare inline events without a paragraph
            // wrapper; consume the full inline run without dropping the opening
            // `Strong` / `Emphasis` / `Code` / `Link` event.
            if matches!(
                event,
                Event::Text(_)
                    | Event::Code(_)
                    | Event::Start(
                        Tag::Strong
                            | Tag::Emphasis
                            | Tag::Strikethrough
                            | Tag::Link { .. }
                            | Tag::Image { .. }
                    )
            ) {
                let mut inlines = Vec::new();
                self.render_inlines(events, TagEnd::Paragraph, &mut inlines);
                self.render_paragraph(&inlines);
                continue;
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
                    self.render_heading(&inlines);
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    self.separate_block();
                    self.bq_depth += 1;
                    self.render_blocks(events);
                    if let Some(Event::End(TagEnd::BlockQuote(_))) = events.next() {}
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
                    if let Some(Event::End(TagEnd::CodeBlock)) = events.next() {}
                    self.render_code_block(&lang, &code);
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
    /// as modifier pops. Only `stop` ends the scan; any other block-level tag
    /// is left unconsumed for the block layer.
    fn render_inlines(
        &mut self,
        events: &mut std::iter::Peekable<Parser<'_>>,
        stop: TagEnd,
        out: &mut Vec<Inline>,
    ) {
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
                    let Some(Event::Text(text)) = events.next() else {
                        break;
                    };
                    let style = self.inline_style();
                    self.push_inline(out, text.to_string(), style);
                }
                Event::Code(_) => {
                    let Some(Event::Code(text)) = events.next() else {
                        break;
                    };
                    // Inline code uses the success green on a subtle surface.
                    self.push_inline(
                        out,
                        text.to_string(),
                        Style::default()
                            .bg(self.theme.surface)
                            .fg(self.theme.success),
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
            Style::default()
                .bg(self.theme.surface)
                .fg(self.theme.text_primary)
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

        // Flatten inlines into hard-break lines of styled tokens so adjacent
        // inline segments without whitespace (e.g. `` `depth < n`, ``) stay
        // glued together and spaces outside inline code keep the normal background.
        let mut hard_lines: Vec<Vec<(String, Style)>> = vec![Vec::new()];
        for inline in inlines {
            for (idx, chunk) in inline.text.split('\n').enumerate() {
                if idx > 0 {
                    hard_lines.push(Vec::new());
                }
                if !chunk.is_empty() {
                    hard_lines
                        .last_mut()
                        .expect("at least one hard line")
                        .push((chunk.to_string(), inline.style));
                }
            }
        }

        for (line_idx, segments) in hard_lines.iter().enumerate() {
            if line_idx > 0 {
                let prefix = prefix_of(is_first);
                self.flush_line(prefix, &mut cur, &mut cur_len, &mut lines);
                is_first = false;
            }
            // Group into compound words separated by whitespace, keeping the
            // style of the whitespace preceding each word.
            type StyledWord = (Option<Style>, Vec<(String, Style)>);
            let mut words: Vec<StyledWord> = Vec::new();
            let mut pending_space: Option<Style> = None;
            let mut current_word: Vec<(String, Style)> = Vec::new();
            for (text, style) in segments {
                let mut buf = String::new();
                for ch in text.chars() {
                    if ch.is_ascii_whitespace() {
                        if !buf.is_empty() {
                            current_word.push((std::mem::take(&mut buf), *style));
                        }
                        if !current_word.is_empty() {
                            words.push((pending_space.take(), std::mem::take(&mut current_word)));
                        }
                        if pending_space.is_none() {
                            pending_space = Some(*style);
                        }
                    } else {
                        buf.push(ch);
                    }
                }
                if !buf.is_empty() {
                    current_word.push((buf, *style));
                }
            }
            if !current_word.is_empty() {
                words.push((pending_space.take(), current_word));
            }

            for (space_style, word_parts) in words {
                let word_len: usize = word_parts
                    .iter()
                    .map(|(s, _)| Span::raw(s.as_str()).width())
                    .sum();
                let separator = if cur_len > 0 { 1 } else { 0 };
                if cur_len + separator + word_len > avail && cur_len > 0 {
                    let prefix = prefix_of(is_first);
                    self.flush_line(prefix, &mut cur, &mut cur_len, &mut lines);
                    is_first = false;
                }
                if word_len > avail && avail > 0 {
                    for (part_text, part_style) in word_parts {
                        let mut remaining = part_text.as_str();
                        while !remaining.is_empty() {
                            let cut = remaining
                                .char_indices()
                                .nth(avail)
                                .map_or_else(|| remaining.len(), |(byte_idx, _)| byte_idx);
                            cur.push((remaining[..cut].to_string(), part_style));
                            let prefix = prefix_of(is_first);
                            self.flush_line(prefix, &mut cur, &mut cur_len, &mut lines);
                            is_first = false;
                            remaining = &remaining[cut..];
                        }
                    }
                } else {
                    if cur_len > 0 {
                        let sp_style = space_style.unwrap_or_else(|| self.inline_style());
                        cur.push((" ".to_string(), sp_style));
                        cur_len += 1;
                    }
                    for (part_text, part_style) in word_parts {
                        cur.push((part_text, part_style));
                    }
                    cur_len += word_len;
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
            Style::default().fg(if last.ordered {
                self.theme.accent
            } else {
                Color::Rgb(249, 115, 22)
            }),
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

    fn render_heading(&mut self, inlines: &[Inline]) {
        if inlines.is_empty() {
            return;
        }
        let line_prefix = self.block_indent_spans();
        let inlines: Vec<Inline> = inlines
            .iter()
            .map(|inline| Inline {
                text: inline.text.clone(),
                style: inline.style.add_modifier(Modifier::BOLD),
            })
            .collect();
        let mut lines = self.wrap_inlines(&inlines, &line_prefix, None);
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
        let prefix_width: usize = line_prefix.iter().map(Span::width).sum();
        let avail = self.width.saturating_sub(prefix_width);
        let inner = avail.saturating_sub(CODE_MARKER_WIDTH).max(1);
        let marker_style = Style::default().fg(self.theme.accent).bg(self.theme.bg);
        let code_style = Style::default()
            .fg(self.theme.text_primary)
            .bg(self.theme.bg);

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

        let mut lines: Vec<Line<'static>> = Vec::new();
        let label = if lang.is_empty() { "text" } else { lang };
        let label = label.chars().take(inner).collect::<String>();
        lines.push(Line::from(
            line_prefix
                .iter()
                .cloned()
                .chain([
                    Span::styled(CODE_MARKER, marker_style),
                    Span::styled(
                        label,
                        Style::default().fg(self.theme.text_muted).bg(self.theme.bg),
                    ),
                ])
                .collect::<Vec<_>>(),
        ));

        let mut code_lines: Vec<&str> = code.split('\n').collect();
        while code_lines.last().is_some_and(|line| line.is_empty()) {
            code_lines.pop();
        }

        // Each wrapped code line gets the same slim accent marker; the code
        // itself keeps the terminal's dark background without a boxed fill.
        let mut pending: Vec<Span<'static>> = Vec::new();
        let mut col = 0usize;
        let emit =
            |pending: &mut Vec<Span<'static>>, col: &mut usize, lines: &mut Vec<Line<'static>>| {
                let spans = line_prefix
                    .iter()
                    .cloned()
                    .chain(std::iter::once(Span::styled(CODE_MARKER, marker_style)))
                    .chain(std::mem::take(pending));
                lines.push(Line::from(spans.collect::<Vec<_>>()));
                *col = 0;
            };

        if code_lines.is_empty() {
            emit(&mut pending, &mut col, &mut lines);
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
                    emit(&mut pending, &mut col, &mut lines);
                } else {
                    while !remaining.is_empty() {
                        if col + remaining.len() > inner {
                            if col == 0 {
                                // Single fragment longer than the line: truncate.
                                let piece = remaining.chars().take(inner).collect::<String>();
                                pending.push(Span::styled(piece, code_style));
                                emit(&mut pending, &mut col, &mut lines);
                                break;
                            }
                            emit(&mut pending, &mut col, &mut lines);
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
                            .unwrap_or((code_style, &remaining));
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
                        emit(&mut pending, &mut col, &mut lines);
                    }
                }
            }
        }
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

    /// Render a table block: accumulate the header and body cells (with full
    /// inline styling), compute per-column display widths from the widest cell
    /// in each column, and draw a full dim-bordered table (`┌───┬───┐`,
    /// `├───┼───┤`, `└───┴───┘`) with bold header cells.
    fn render_table(&mut self, events: &mut std::iter::Peekable<Parser<'_>>) {
        let mut header: Option<Vec<Vec<Inline>>> = None;
        let mut rows: Vec<Vec<Vec<Inline>>> = Vec::new();
        let mut current_row: Option<Vec<Vec<Inline>>> = None;
        let mut in_head = false;

        while let Some(event) = events.next() {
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
                Event::Start(Tag::TableCell) => {
                    let mut cell_inlines = Vec::new();
                    self.render_inlines(events, TagEnd::TableCell, &mut cell_inlines);
                    current_row
                        .as_mut()
                        .expect("table cell outside of a row")
                        .push(cell_inlines);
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
                _ => {}
            }
        }

        let Some(header) = header else { return };
        let cell_width = |cell: &[Inline]| -> usize {
            // Measure the complete cell as a string. Summing each styled
            // segment separately can over-count a combining mark or a joined
            // emoji when a style boundary splits a grapheme cluster.
            let content = cell
                .iter()
                .map(|inline| inline.text.as_str())
                .collect::<String>();
            Span::raw(content).width()
        };
        let ncols = header
            .len()
            .max(rows.iter().map(Vec::len).max().unwrap_or(0));
        let mut widths: Vec<usize> = header.iter().map(|c| cell_width(c)).collect();
        widths.resize(ncols, 0);
        for row in &rows {
            for (index, cell) in row.iter().enumerate() {
                let width = cell_width(cell);
                if let Some(column) = widths.get_mut(index) {
                    *column = (*column).max(width);
                } else {
                    widths.push(width);
                }
            }
        }

        let border_style = Style::default().fg(Color::Rgb(82, 82, 91));
        let cell_pad_style = Style::default().fg(self.theme.text_primary);
        let line_prefix = self.block_indent_spans();
        let prefix_width = line_prefix.iter().map(Span::width).sum::<usize>();
        let available = self.width.saturating_sub(prefix_width);

        // Every table character except cell content is fixed width: the
        // vertical rails, separators, and padding. Measure against the actual
        // remaining line width after quote/list indentation.
        let fixed_width = ncols.saturating_mul(3).saturating_add(1);
        let total_width = widths.iter().sum::<usize>().saturating_add(fixed_width);
        if total_width > available {
            let compact_cell_text = |cell: &[Inline]| {
                cell.iter()
                    .map(|inline| inline.text.as_str())
                    .collect::<String>()
            };
            let wrap_field = |field: &str| {
                let mut lines = Vec::new();
                let mut current = String::new();
                let mut used = 0usize;
                for ch in field.chars() {
                    let char_width = Span::raw(ch.to_string()).width();
                    if used > 0 && used + char_width > available {
                        lines.push(Line::from(
                            line_prefix
                                .iter()
                                .cloned()
                                .chain(std::iter::once(Span::raw(std::mem::take(&mut current))))
                                .collect::<Vec<_>>(),
                        ));
                        used = 0;
                    }
                    if char_width <= available {
                        current.push(ch);
                        used += char_width;
                    }
                }
                if !current.is_empty() || lines.is_empty() {
                    lines.push(Line::from(
                        line_prefix
                            .iter()
                            .cloned()
                            .chain(std::iter::once(Span::raw(current)))
                            .collect::<Vec<_>>(),
                    ));
                }
                lines
            };
            let data_rows: Vec<Option<&Vec<Vec<Inline>>>> = if rows.is_empty() {
                vec![None]
            } else {
                rows.iter().map(Some).collect()
            };
            for (row_index, row) in data_rows.iter().enumerate() {
                if row_index > 0 {
                    self.text.lines.push(Line::from(line_prefix.clone()));
                }
                for column in 0..ncols {
                    let header_text = header
                        .get(column)
                        .map(|cell| compact_cell_text(cell))
                        .filter(|text| !text.is_empty())
                        .unwrap_or_else(|| format!("Column {}", column + 1));
                    let value = row
                        .and_then(|row| row.get(column))
                        .map(|cell| compact_cell_text(cell))
                        .unwrap_or_default();
                    let field = if row.is_some() {
                        format!("{header_text}: {value}")
                    } else {
                        format!("{header_text}:")
                    };
                    self.text.lines.extend(wrap_field(&field));
                }
            }
            return;
        }

        let hrule = |left: char, mid: char, right: char| -> Line<'static> {
            let mut s = String::from(left);
            for (index, width) in widths.iter().enumerate() {
                if index > 0 {
                    s.push(mid);
                }
                s.push_str(&"─".repeat(width + 2));
            }
            s.push(right);
            Line::from(
                line_prefix
                    .iter()
                    .cloned()
                    .chain(std::iter::once(Span::styled(s, border_style)))
                    .collect::<Vec<_>>(),
            )
        };

        let row_line = |row: &[Vec<Inline>], is_header: bool| -> Line<'static> {
            let mut spans: Vec<Span<'static>> = line_prefix.clone();
            spans.push(Span::styled("│ ", border_style));
            for (index, col_width) in widths.iter().copied().enumerate() {
                if index > 0 {
                    spans.push(Span::styled(" │ ", border_style));
                }
                let mut used = 0usize;
                if let Some(cell) = row.get(index) {
                    for inline in cell {
                        if used >= col_width {
                            break;
                        }
                        let inline_width = Span::raw(inline.text.as_str()).width();
                        if inline_width <= col_width - used {
                            if !inline.text.is_empty() {
                                let style = if is_header {
                                    inline.style.add_modifier(Modifier::BOLD)
                                } else {
                                    inline.style
                                };
                                spans.push(Span::styled(inline.text.clone(), style));
                                used += inline_width;
                            }
                            continue;
                        }
                        let mut piece = String::new();
                        for ch in inline.text.chars() {
                            let cw = Span::raw(ch.to_string()).width();
                            if used + cw > col_width {
                                break;
                            }
                            piece.push(ch);
                            used += cw;
                        }
                        if !piece.is_empty() {
                            let style = if is_header {
                                inline.style.add_modifier(Modifier::BOLD)
                            } else {
                                inline.style
                            };
                            spans.push(Span::styled(piece, style));
                        }
                    }
                }
                let pad = col_width.saturating_sub(used);
                if pad > 0 {
                    spans.push(Span::styled(" ".repeat(pad), cell_pad_style));
                }
            }
            spans.push(Span::styled(" │", border_style));
            Line::from(spans)
        };

        self.text.lines.push(hrule('┌', '┬', '┐'));
        self.text.lines.push(row_line(&header, true));
        self.text.lines.push(hrule('├', '┼', '┤'));
        for row in &rows {
            self.text.lines.push(row_line(row, false));
        }
        self.text.lines.push(hrule('└', '┴', '┘'));
    }

    /// Pushes a blank line between consecutive blocks unless the output is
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
        .fg(Color::Rgb(
            style.foreground.r,
            style.foreground.g,
            style.foreground.b,
        ))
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
