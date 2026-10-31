//! Sanitizing untrusted strings before they are written into terminal cells.

/// Removes ANSI CSI/OSC sequences and non-printing control characters.
pub(crate) fn strip_terminal_controls(text: &str) -> String {
    let mut chars = text.chars().peekable();
    let mut visible = String::with_capacity(text.len());
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            match chars.next() {
                Some('[') => {
                    // CSI: consume parameters/intermediates through its final byte.
                    for csi in chars.by_ref() {
                        if ('@'..='~').contains(&csi) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    // OSC: consume through BEL or the ESC backslash terminator.
                    while let Some(osc) = chars.next() {
                        if osc == '\u{7}' {
                            break;
                        }
                        if osc == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) | None => {}
            }
            continue;
        }
        if !ch.is_control() {
            visible.push(ch);
        }
    }
    visible
}

/// Flattens a command into a safe, single-line summary for collapsed cards.
pub(crate) fn single_line(text: &str) -> String {
    let flattened = text
        .chars()
        .map(|ch| {
            if matches!(ch, '\n' | '\r' | '\t') {
                ' '
            } else {
                ch
            }
        })
        .collect::<String>();
    strip_terminal_controls(&flattened)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
