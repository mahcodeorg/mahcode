//! Wrapping helpers for long tool error diagnostics.

/// Wraps diagnostic text to a terminal width, breaking long unspaced tokens too.
pub(super) fn wrap_diagnostic_line(line: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut rows = Vec::new();
    let mut row = String::new();
    let mut row_width = 0usize;

    for word in line.split_whitespace() {
        let word_width = word.chars().count();
        if row_width > 0 && row_width + 1 + word_width > width {
            rows.push(std::mem::take(&mut row));
            row_width = 0;
        }
        if row_width > 0 {
            row.push(' ');
            row_width += 1;
        }
        if word_width <= width {
            row.push_str(word);
            row_width += word_width;
            continue;
        }

        let mut chunk = String::new();
        let mut chunk_width = 0usize;
        for ch in word.chars() {
            if chunk_width == width {
                rows.push(std::mem::take(&mut chunk));
                chunk_width = 0;
            }
            chunk.push(ch);
            chunk_width += 1;
        }
        row = chunk;
        row_width = chunk_width;
    }

    if !row.is_empty() || rows.is_empty() {
        rows.push(row);
    }
    rows
}
