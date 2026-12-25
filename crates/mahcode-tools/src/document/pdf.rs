//! PDF text, page by page.

use super::Sink;

const MAX_PAGES: usize = 500;

pub(super) fn extract(bytes: &[u8], sink: &mut Sink) -> Result<(), String> {
    if !bytes.starts_with(b"%PDF") {
        return Err("it is not a PDF file".into());
    }
    let pages = pdf_extract::extract_text_from_mem_by_pages(bytes).map_err(|error| {
        let text = format!("{error:?}").to_ascii_lowercase();
        if text.contains("encrypt") || text.contains("password") || text.contains("decrypt") {
            "it is password protected".to_string()
        } else {
            "it is damaged and could not be read".to_string()
        }
    })?;
    if pages.iter().all(|page| page.trim().is_empty()) {
        return Err(format!(
            "it has {} page(s) but no text layer (probably a scan), so there is no text to read",
            pages.len()
        ));
    }
    let total = pages.len();
    for (n, page) in pages.into_iter().take(MAX_PAGES).enumerate() {
        sink.line();
        sink.push(&format!("--- Page {} of {total} ---\n", n + 1));
        let mut blank = true;
        for line in page.lines() {
            // At most one empty line in a row.
            let empty = line.trim().is_empty();
            if !(empty && blank) {
                sink.push(line.trim_end());
                sink.push("\n");
            }
            blank = empty;
        }
        if sink.full() {
            break;
        }
    }
    if total > MAX_PAGES {
        sink.line();
        sink.push(&format!("[Only the first {MAX_PAGES} of {total} pages were read.]"));
    }
    Ok(())
}
