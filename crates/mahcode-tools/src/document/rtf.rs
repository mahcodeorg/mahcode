//! RTF: a flat walk over groups and control words.

use super::Sink;

const MAX_DEPTH: usize = 256;

/// Groups whose text is not the document's.
const SKIPPED: [&str; 12] = [
    "fonttbl", "colortbl", "stylesheet", "info", "pict", "object", "themedata", "datastore",
    "listtable", "listoverridetable", "generator", "fldinst",
];

#[derive(Clone, Copy)]
struct Group {
    skip: bool,
    /// Bytes that follow a `\u` character for old readers.
    fallback: u32,
}

/// Windows-1252 for `\'hh`.
fn cp1252(byte: u8) -> char {
    const HIGH: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    match byte {
        0x80..=0x9f => HIGH.chars().nth(usize::from(byte - 0x80)).unwrap_or(' '),
        _ => char::from(byte),
    }
}

pub(super) fn extract(bytes: &[u8], sink: &mut Sink) -> Result<(), String> {
    if !bytes.starts_with(b"{\\rtf") {
        return Err("it is not an RTF file".into());
    }
    let mut stack = Vec::new();
    let mut group = Group { skip: false, fallback: 1 };
    let (mut at, mut owed, mut high) = (0usize, 0u32, None::<u32>);
    let emit = |sink: &mut Sink, group: Group, owed: &mut u32, c: char| {
        if *owed > 0 {
            *owed -= 1;
        } else if !group.skip {
            sink.push(c.encode_utf8(&mut [0; 4]));
        }
    };
    while at < bytes.len() && !sink.full() {
        let byte = bytes[at];
        at += 1;
        match byte {
            b'{' => {
                if stack.len() >= MAX_DEPTH {
                    return Err("it is nested too deeply".into());
                }
                stack.push(group);
                owed = 0;
            }
            b'}' => {
                group = stack.pop().unwrap_or(group);
                owed = 0;
            }
            b'\r' | b'\n' => {}
            b'\\' => {
                let Some(&next) = bytes.get(at) else { break };
                if !next.is_ascii_alphabetic() {
                    at += 1;
                    match next {
                        b'\'' => {
                            let hex = bytes.get(at..at + 2).and_then(|h| std::str::from_utf8(h).ok());
                            if let Some(code) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                                emit(sink, group, &mut owed, cp1252(code));
                                at += 2;
                            }
                        }
                        b'*' => group.skip = true,
                        b'~' => emit(sink, group, &mut owed, ' '),
                        b'\\' | b'{' | b'}' => emit(sink, group, &mut owed, char::from(next)),
                        b'\r' | b'\n' => emit(sink, group, &mut owed, '\n'),
                        _ => {}
                    }
                    continue;
                }
                let start = at;
                while bytes.get(at).is_some_and(u8::is_ascii_alphabetic) {
                    at += 1;
                }
                let word = std::str::from_utf8(&bytes[start..at]).unwrap_or_default();
                let start = at;
                if bytes.get(at) == Some(&b'-') {
                    at += 1;
                }
                while bytes.get(at).is_some_and(u8::is_ascii_digit) {
                    at += 1;
                }
                let number: Option<i64> =
                    std::str::from_utf8(&bytes[start..at]).ok().and_then(|n| n.parse().ok());
                if bytes.get(at) == Some(&b' ') {
                    at += 1;
                }
                match word {
                    "par" | "line" | "row" | "sect" | "page" => emit(sink, group, &mut owed, '\n'),
                    "tab" | "cell" => emit(sink, group, &mut owed, '\t'),
                    "emdash" => emit(sink, group, &mut owed, '—'),
                    "endash" => emit(sink, group, &mut owed, '–'),
                    "bullet" => emit(sink, group, &mut owed, '•'),
                    "lquote" | "rquote" => emit(sink, group, &mut owed, '\''),
                    "ldblquote" | "rdblquote" => emit(sink, group, &mut owed, '"'),
                    "uc" => group.fallback = number.unwrap_or(1).clamp(0, 16) as u32,
                    "u" => {
                        // Signed 16-bit; a pair of them for one character.
                        let unit = (number.unwrap_or(0) as u16) as u32;
                        owed = 0;
                        match (high.take(), unit) {
                            (_, 0xD800..=0xDBFF) => high = Some(unit),
                            (Some(h), 0xDC00..=0xDFFF) => {
                                let code = 0x10000 + ((h - 0xD800) << 10) + (unit - 0xDC00);
                                if let Some(c) = char::from_u32(code) {
                                    emit(sink, group, &mut owed, c);
                                }
                            }
                            _ => {
                                if let Some(c) = char::from_u32(unit) {
                                    emit(sink, group, &mut owed, c);
                                }
                            }
                        }
                        owed = group.fallback;
                    }
                    "bin" => {
                        let skip = number.unwrap_or(0).max(0) as usize;
                        at = at.saturating_add(skip).min(bytes.len());
                    }
                    word if SKIPPED.contains(&word) => group.skip = true,
                    _ => {}
                }
            }
            _ => emit(sink, group, &mut owed, cp1252(byte)),
        }
    }
    Ok(())
}
