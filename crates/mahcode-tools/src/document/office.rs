//! Office and OpenDocument files: zip archives of XML.
//!
//! Parts are read in memory under one shared budget; nothing is unpacked to
//! disk. The XML reader resolves no external or custom entities.

use std::io::{Cursor, Read};

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use zip::ZipArchive;

use super::{Kind, MAX_UNPACKED_BYTES, Sink};

const MAX_ENTRIES: usize = 10_000;
const MAX_DEPTH: usize = 256;
const MAX_COLUMNS: usize = 512;
const MAX_STRINGS: usize = 500_000;
const DAMAGED: &str = "it is damaged and could not be read";

struct Archive {
    zip: ZipArchive<Cursor<Vec<u8>>>,
    budget: u64,
}

impl Archive {
    fn open(bytes: Vec<u8>) -> Result<Self, String> {
        let zip = ZipArchive::new(Cursor::new(bytes))
            .map_err(|_| "it is damaged or password protected".to_string())?;
        if zip.len() > MAX_ENTRIES {
            return Err("it holds too many parts".into());
        }
        Ok(Self { zip, budget: MAX_UNPACKED_BYTES })
    }

    /// The part `name`, or `None` when there is none.
    fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let Ok(entry) = self.zip.by_name(name) else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        // The size the archive claims is not believed.
        entry.take(self.budget + 1).read_to_end(&mut bytes).map_err(|_| DAMAGED.to_string())?;
        if bytes.len() as u64 > self.budget {
            return Err(format!(
                "it unpacks to more than {} MB",
                MAX_UNPACKED_BYTES / (1024 * 1024)
            ));
        }
        self.budget -= bytes.len() as u64;
        Ok(Some(bytes))
    }

    /// Parts named `<prefix><number>.xml`, in number order.
    fn numbered(&self, prefix: &str) -> Vec<(u32, String)> {
        let mut found: Vec<(u32, String)> = self
            .zip
            .file_names()
            .filter_map(|name| {
                let number = name.strip_prefix(prefix)?.strip_suffix(".xml")?.parse().ok()?;
                Some((number, name.to_string()))
            })
            .collect();
        found.sort();
        found
    }
}

enum Token<'a> {
    Open(&'a BytesStart<'a>),
    Close(&'a [u8]),
    Text(&'a str),
}

/// Walk `xml`; names are given with their prefix.
fn walk(xml: &[u8], mut on: impl FnMut(Token<'_>) -> bool) -> Result<(), String> {
    let mut reader = Reader::from_reader(xml);
    let mut buffer = Vec::new();
    let mut depth = 0usize;
    loop {
        let go_on = match reader.read_event_into(&mut buffer).map_err(|_| DAMAGED.to_string())? {
            Event::Start(start) => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err("it is nested too deeply".into());
                }
                on(Token::Open(&start))
            }
            Event::Empty(start) => {
                on(Token::Open(&start)) && on(Token::Close(start.name().as_ref()))
            }
            Event::End(end) => {
                depth = depth.saturating_sub(1);
                on(Token::Close(end.name().as_ref()))
            }
            Event::Text(text) => on(Token::Text(&String::from_utf8_lossy(&text))),
            Event::CData(text) => on(Token::Text(&String::from_utf8_lossy(&text))),
            Event::GeneralRef(name) => {
                let name = String::from_utf8_lossy(&name);
                let known = match &*name {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    other => other.strip_prefix('#').and_then(|number| {
                        let code = match number.strip_prefix(['x', 'X']) {
                            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                            None => number.parse().ok()?,
                        };
                        char::from_u32(code)
                    }),
                };
                match known {
                    Some(c) => on(Token::Text(c.encode_utf8(&mut [0; 4]))),
                    None => true,
                }
            }
            Event::Eof => return Ok(()),
            _ => true,
        };
        if !go_on {
            return Ok(());
        }
        buffer.clear();
    }
}

fn attr(start: &BytesStart<'_>, name: &[u8]) -> Option<String> {
    start.attributes().flatten().find(|a| a.key.as_ref() == name).map(|a| {
        let raw = String::from_utf8_lossy(&a.value);
        quick_xml::escape::unescape(&raw).map_or_else(|_| raw.to_string(), |v| v.into_owned())
    })
}

pub(super) fn extract(bytes: Vec<u8>, kind: Kind, sink: &mut Sink) -> Result<(), String> {
    let mut archive = Archive::open(bytes)?;
    match kind {
        Kind::Docx => docx(&mut archive, sink),
        Kind::Xlsx => xlsx(&mut archive, sink),
        Kind::Pptx => pptx(&mut archive, sink),
        _ => open_document(&mut archive, sink),
    }
}

/// WordprocessingML and DrawingML: text sits in `t` elements.
fn runs(xml: &[u8], prefix: &str, sink: &mut Sink) -> Result<(), String> {
    let name = |local: &str| format!("{prefix}:{local}").into_bytes();
    let (t, p, tab, br, tr, tc) =
        (name("t"), name("p"), name("tab"), name("br"), name("tr"), name("tc"));
    let (mut in_text, mut cells) = (false, 0usize);
    walk(xml, |token| {
        match token {
            Token::Open(start) => {
                let tag = start.name();
                let tag = tag.as_ref();
                if tag == t {
                    in_text = true;
                } else if tag == tc {
                    cells += 1;
                } else if tag == tab && start.attributes().next().is_none() {
                    // A `tab` with attributes defines a tab stop.
                    sink.push("\t");
                } else if tag == br {
                    sink.push("\n");
                }
            }
            Token::Close(tag) => {
                if tag == t {
                    in_text = false;
                } else if tag == tc {
                    cells = cells.saturating_sub(1);
                    sink.push("\t");
                } else if tag == tr {
                    sink.line();
                } else if tag == p {
                    if cells == 0 { sink.push("\n") } else { sink.push(" ") }
                }
            }
            Token::Text(text) if in_text => sink.push(text),
            Token::Text(_) => {}
        }
        !sink.full()
    })
}

fn docx(archive: &mut Archive, sink: &mut Sink) -> Result<(), String> {
    let body = archive.read("word/document.xml")?.ok_or(DAMAGED)?;
    runs(&body, "w", sink)?;
    let extra = [("word/footnotes.xml", "Footnotes"), ("word/comments.xml", "Comments")];
    let mut parts: Vec<(String, &str)> =
        archive.numbered("word/header").into_iter().map(|(_, n)| (n, "Header")).collect();
    parts.extend(archive.numbered("word/footer").into_iter().map(|(_, n)| (n, "Footer")));
    parts.extend(extra.map(|(n, title)| (n.to_string(), title)));
    for (name, title) in parts {
        let Some(xml) = archive.read(&name)? else { continue };
        let mut part = Sink::default();
        runs(&xml, "w", &mut part)?;
        if !part.text.trim().is_empty() {
            sink.line();
            sink.push(&format!("--- {title} ---\n{}", part.text.trim()));
        }
    }
    Ok(())
}

fn pptx(archive: &mut Archive, sink: &mut Sink) -> Result<(), String> {
    let slides = archive.numbered("ppt/slides/slide");
    if slides.is_empty() {
        return Err(DAMAGED.into());
    }
    for (number, name) in slides {
        let Some(xml) = archive.read(&name)? else { continue };
        sink.line();
        sink.push(&format!("--- Slide {number} ---\n"));
        runs(&xml, "a", sink)?;
        if let Some(notes) = archive.read(&format!("ppt/notesSlides/notesSlide{number}.xml"))? {
            let mut part = Sink::default();
            runs(&notes, "a", &mut part)?;
            if !part.text.trim().is_empty() {
                sink.line();
                sink.push(&format!("Notes: {}", part.text.trim()));
            }
        }
    }
    Ok(())
}

fn shared_strings(archive: &mut Archive) -> Result<Vec<String>, String> {
    let Some(xml) = archive.read("xl/sharedStrings.xml")? else {
        return Ok(Vec::new());
    };
    let mut strings = Vec::new();
    let (mut current, mut in_text) = (String::new(), false);
    walk(&xml, |token| {
        match token {
            Token::Open(start) if start.name().as_ref() == b"t" => in_text = true,
            Token::Close(b"t") => in_text = false,
            Token::Close(b"si") => strings.push(std::mem::take(&mut current)),
            Token::Text(text) if in_text => current.push_str(text),
            _ => {}
        }
        strings.len() < MAX_STRINGS
    })?;
    Ok(strings)
}

/// Sheet names with their part, in workbook order.
fn sheets(archive: &mut Archive) -> Result<Vec<(String, String)>, String> {
    let mut targets = std::collections::HashMap::new();
    if let Some(xml) = archive.read("xl/_rels/workbook.xml.rels")? {
        walk(&xml, |token| {
            if let Token::Open(start) = token
                && let (Some(id), Some(target)) = (attr(start, b"Id"), attr(start, b"Target"))
            {
                let path = match target.strip_prefix('/') {
                    Some(absolute) => absolute.to_string(),
                    None => format!("xl/{target}"),
                };
                targets.insert(id, path);
            }
            true
        })?;
    }
    let workbook = archive.read("xl/workbook.xml")?.ok_or(DAMAGED)?;
    let mut found = Vec::new();
    walk(&workbook, |token| {
        if let Token::Open(start) = token
            && start.name().as_ref() == b"sheet"
            && let Some(part) = attr(start, b"r:id").and_then(|id| targets.get(&id).cloned())
        {
            found.push((attr(start, b"name").unwrap_or_default(), part));
        }
        true
    })?;
    Ok(found)
}

/// The zero-based column of a reference like `BC12`.
fn column(reference: &str) -> Option<usize> {
    let letters = reference.bytes().take_while(u8::is_ascii_uppercase).take(4);
    letters
        .fold(0usize, |n, c| n * 26 + usize::from(c - b'A' + 1))
        .checked_sub(1)
}

/// Each row as `number: cell<TAB>cell`, empty cells kept up to the last value.
fn xlsx(archive: &mut Archive, sink: &mut Sink) -> Result<(), String> {
    let strings = shared_strings(archive)?;
    for (name, part) in sheets(archive)? {
        let Some(xml) = archive.read(&part)? else { continue };
        sink.line();
        sink.push(&format!("--- Sheet: {name} ---\n"));
        let (mut row, mut next, mut cell) = (0u64, 0usize, 0usize);
        let (mut kind, mut value, mut in_value) = (String::new(), String::new(), false);
        let mut cells: Vec<(usize, String)> = Vec::new();
        walk(&xml, |token| {
            match token {
                Token::Open(start) => match start.name().as_ref() {
                    b"row" => {
                        row = attr(start, b"r").and_then(|r| r.parse().ok()).unwrap_or(row + 1);
                        next = 0;
                        cells.clear();
                    }
                    b"c" => {
                        cell = attr(start, b"r").and_then(|r| column(&r)).unwrap_or(next);
                        next = cell + 1;
                        kind = attr(start, b"t").unwrap_or_default();
                        value.clear();
                    }
                    b"v" | b"t" => in_value = true,
                    _ => {}
                },
                Token::Close(b"v" | b"t") => in_value = false,
                Token::Close(b"c") => {
                    let shown = match kind.as_str() {
                        "s" => value.trim().parse().ok().and_then(|i: usize| strings.get(i).cloned()),
                        "b" => Some(if value.trim() == "1" { "TRUE" } else { "FALSE" }.into()),
                        _ => Some(value.clone()),
                    };
                    if let Some(shown) = shown.filter(|s| !s.is_empty())
                        && cell < MAX_COLUMNS
                        && !value.is_empty()
                    {
                        cells.push((cell, shown.replace(['\n', '\t'], " ")));
                    }
                }
                Token::Close(b"row") if !cells.is_empty() => {
                    sink.push(&format!("{row}: "));
                    let mut at = 0;
                    for (column, shown) in cells.drain(..) {
                        for _ in at..column {
                            sink.push("\t");
                        }
                        at = column;
                        sink.push(&shown);
                    }
                    sink.push("\n");
                }
                Token::Text(text) if in_value => value.push_str(text),
                _ => {}
            }
            !sink.full()
        })?;
    }
    Ok(())
}

fn open_document(archive: &mut Archive, sink: &mut Sink) -> Result<(), String> {
    let xml = archive.read("content.xml")?.ok_or(DAMAGED)?;
    let (mut paragraphs, mut cells, mut slide) = (0usize, 0usize, 0usize);
    walk(&xml, |token| {
        match token {
            Token::Open(start) => match start.name().as_ref() {
                b"text:p" | b"text:h" => paragraphs += 1,
                b"text:tab" => sink.push("\t"),
                b"text:line-break" => sink.push("\n"),
                b"text:s" => {
                    let count = attr(start, b"text:c").and_then(|c| c.parse().ok()).unwrap_or(1);
                    sink.push(&" ".repeat(usize::min(count, 100)));
                }
                b"table:table-cell" => cells += 1,
                b"table:table" => {
                    sink.line();
                    let name = attr(start, b"table:name").unwrap_or_default();
                    sink.push(&format!("--- Table: {name} ---\n"));
                }
                b"draw:page" => {
                    slide += 1;
                    sink.line();
                    sink.push(&format!("--- Slide {slide} ---\n"));
                }
                _ => {}
            },
            Token::Close(b"text:p" | b"text:h") => {
                paragraphs = paragraphs.saturating_sub(1);
                if cells == 0 { sink.push("\n") } else { sink.push(" ") }
            }
            Token::Close(b"table:table-cell") => {
                cells = cells.saturating_sub(1);
                if sink.text.ends_with(' ') {
                    sink.text.pop();
                }
                sink.push("\t");
            }
            Token::Close(b"table:table-row") => {
                // Trailing empty cells say nothing.
                let kept = sink.text.trim_end_matches(['\t', ' ']).len();
                sink.text.truncate(kept);
                sink.line();
            }
            Token::Text(text) if paragraphs > 0 => sink.push(text),
            _ => {}
        }
        !sink.full()
    })
}
