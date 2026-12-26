//! Text of PDF, Office, OpenDocument and RTF files.
//!
//! The files are untrusted. Size, unpacked size, nesting, pages and output are
//! bounded, and a daemon that registered a worker ([`worker::set_program`])
//! parses them in a short-lived copy of itself, so that a crash, a runaway
//! loop or a huge allocation ends that process and not the daemon.

mod office;
mod pdf;
mod rtf;
pub mod worker;

use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Largest document read.
pub(crate) const MAX_INPUT_BYTES: u64 = 50 * 1024 * 1024;
/// Most that one archive may unpack to.
pub(crate) const MAX_UNPACKED_BYTES: u64 = 96 * 1024 * 1024;
/// Most text taken from one document.
pub(crate) const MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;
/// Longer lines are wrapped, so that paging by line loses nothing.
const WRAP_CHARS: usize = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pdf,
    Docx,
    Xlsx,
    Pptx,
    Odt,
    Ods,
    Odp,
    Rtf,
}

impl Kind {
    pub fn of(path: &Path) -> Option<Self> {
        Self::from_extension(path.extension()?.to_str()?)
    }

    fn from_extension(ext: &str) -> Option<Self> {
        Some(match ext.to_ascii_lowercase().as_str() {
            "pdf" => Self::Pdf,
            "docx" | "docm" => Self::Docx,
            "xlsx" | "xlsm" => Self::Xlsx,
            "pptx" | "pptm" => Self::Pptx,
            "odt" => Self::Odt,
            "ods" => Self::Ods,
            "odp" => Self::Odp,
            "rtf" => Self::Rtf,
            _ => return None,
        })
    }

    /// The extension that names this kind to the worker.
    fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Xlsx => "xlsx",
            Self::Pptx => "pptx",
            Self::Odt => "odt",
            Self::Ods => "ods",
            Self::Odp => "odp",
            Self::Rtf => "rtf",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Docx => "Word document",
            Self::Xlsx => "Excel workbook",
            Self::Pptx => "PowerPoint presentation",
            Self::Odt => "OpenDocument text",
            Self::Ods => "OpenDocument spreadsheet",
            Self::Odp => "OpenDocument presentation",
            Self::Rtf => "RTF document",
        }
    }
}

/// Text collected from a document, cut off at [`MAX_TEXT_BYTES`].
#[derive(Default)]
pub(crate) struct Sink {
    text: String,
    full: bool,
}

impl Sink {
    pub(crate) fn push(&mut self, piece: &str) {
        if self.full {
            return;
        }
        let room = MAX_TEXT_BYTES - self.text.len();
        if piece.len() <= room {
            self.text.push_str(piece);
            return;
        }
        let mut end = room;
        while !piece.is_char_boundary(end) {
            end -= 1;
        }
        self.text.push_str(&piece[..end]);
        self.full = true;
    }

    /// Start a new line, without leaving empty ones behind.
    pub(crate) fn line(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.push("\n");
        }
    }

    pub(crate) fn full(&self) -> bool {
        self.full
    }

    fn finish(self) -> String {
        let mut out = wrap(self.text.trim_end());
        if self.full {
            out.push_str("\n[The document is longer; the rest was left out.]");
        }
        out
    }
}

/// Break over-long lines at a space.
fn wrap(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        let mut rest = line.trim_end();
        while let Some((cut, _)) = rest.char_indices().nth(WRAP_CHARS) {
            let at = rest[..cut].rfind([' ', '\t']).filter(|at| *at > cut / 2).map_or(cut, |a| a + 1);
            out.push_str(rest[..at].trim_end());
            out.push('\n');
            rest = &rest[at..];
        }
        out.push_str(rest);
    }
    out
}

/// The bytes of the document. Read by the caller's thread, so that whatever
/// confines it (a locked bot's sandbox) decides what may be opened.
fn load(path: &Path) -> Result<Vec<u8>, String> {
    let unreadable = |_| "the file could not be read".to_string();
    let file = File::open(path).map_err(unreadable)?;
    let meta = file.metadata().map_err(unreadable)?;
    if !meta.is_file() {
        return Err("it is not a regular file".into());
    }
    let too_big = || format!("it is larger than {} MB", MAX_INPUT_BYTES / (1024 * 1024));
    if meta.len() > MAX_INPUT_BYTES {
        return Err(too_big());
    }
    let mut bytes = Vec::new();
    file.take(MAX_INPUT_BYTES + 1).read_to_end(&mut bytes).map_err(unreadable)?;
    if bytes.len() as u64 > MAX_INPUT_BYTES {
        return Err(too_big());
    }
    Ok(bytes)
}

/// Parse in this process. Errors are sentences for the reader.
pub(crate) fn parse(bytes: Vec<u8>, kind: Kind) -> Result<String, String> {
    let mut sink = Sink::default();
    match kind {
        Kind::Pdf => pdf::extract(&bytes, &mut sink)?,
        Kind::Rtf => rtf::extract(&bytes, &mut sink)?,
        _ => office::extract(bytes, kind, &mut sink)?,
    }
    let text = sink.finish();
    if text.trim().is_empty() {
        return Err("it holds no text".into());
    }
    Ok(text)
}

/// The text of the document at `path`, parsed in the worker when there is one.
pub fn extract(path: &Path, kind: Kind) -> Result<String, String> {
    let bytes = load(path)?;
    if worker::enabled() {
        return worker::run(bytes, kind);
    }
    std::panic::catch_unwind(|| parse(bytes, kind))
        .unwrap_or_else(|_| Err("it is damaged and could not be read".into()))
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
