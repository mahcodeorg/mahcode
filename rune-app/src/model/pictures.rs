//! Off-UI-thread picture loading from the daemon or fixtures, with streaming size limits,
//! header dimension checks, request deduplication, concurrency cap, and failure memory.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use super::source::Source;

/// Largest encoded picture file accepted from the daemon (30 MB).
pub const MAX_FILE_BYTES: usize = 30 * 1024 * 1024;
/// Largest image pixel count (`width * height`) allowed before decoding (40 million pixels).
pub const MAX_IMAGE_PIXELS: u64 = 40_000_000;
/// Longest side of a preview image shown in the chat transcript.
pub const MAX_PREVIEW_SIDE: u32 = 1024;
/// Maximum decoded pixel bytes kept in the LRU cache (256 MB).
pub const MAX_CACHE_BYTES: usize = 256 * 1024 * 1024;
/// Maximum picture downloads/reads running at the same time.
pub const MAX_CONCURRENT_LOADS: usize = 3;

/// Window during which completed picture results are coalesced into one UI state update.
const BATCH_WINDOW: Duration = Duration::from_millis(8);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PictureKey {
    /// A picture uploaded to a session (`GET /api/sessions/{id}/attachments/{name}`).
    Attachment { session_id: String, name: String },
    /// A picture at an absolute path referenced by a message (`GET /api/sessions/{id}/image?path=`).
    File { session_id: String, path: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PictureSize {
    Preview,
    Full,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedPicture {
    pub key: PictureKey,
    pub size: PictureSize,
    pub width: u32,
    pub height: u32,
    pub bytes: Arc<[u8]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PictureError {
    pub key: PictureKey,
    pub size: PictureSize,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PictureMessage {
    Ready(LoadedPicture),
    Failed(PictureError),
}

#[derive(Debug)]
pub enum Command {
    /// Queue a picture load. Ignored if already loaded, running, queued, or failed unless `retry`.
    Fetch {
        key: PictureKey,
        size: PictureSize,
        retry: bool,
    },
    /// Internal completion sent by load threads back to the worker loop.
    Done {
        key: PictureKey,
        size: PictureSize,
        result: Result<([u32; 2], Vec<u8>), String>,
    },
    /// Flush any pending deliveries and exit the worker loop.
    Stop,
}

/// True for a single safe filename with no path separators or traversal.
pub fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
}

/// Extracts a safe basename from a local absolute path for fixtures lookup.
pub fn safe_image_basename(path: &str) -> Option<&str> {
    let base = path.rsplit(['/', '\\']).next()?;
    is_safe_name(base).then_some(base)
}

/// True for local absolute POSIX (`/…`) or Windows (`C:\…` / `C:/…`) paths.
/// Rejects `http(s)://`, `data:`, UNC `//…`, relative paths, and empty strings.
pub fn is_absolute_local_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return false;
    }
    if trimmed.starts_with('/') {
        return !trimmed.starts_with("//");
    }
    let bytes = trimmed.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

/// Target dimensions for a preview, keeping aspect ratio and never enlarging small pictures.
pub fn preview_size(width: u32, height: u32, max_side: u32) -> [u32; 2] {
    if width == 0 || height == 0 || max_side == 0 {
        return [0, 0];
    }
    let longest = width.max(height);
    if longest <= max_side {
        return [width, height];
    }
    let scale = f64::from(max_side) / f64::from(longest);
    let w = (f64::from(width) * scale).round().max(1.0) as u32;
    let h = (f64::from(height) * scale).round().max(1.0) as u32;
    [w, h]
}

/// Reads all bytes from `reader` up to `max_bytes`, failing while reading if the stream is
/// larger or empty.
pub fn read_limited<R: Read>(reader: R, max_bytes: usize) -> Result<Vec<u8>, String> {
    let cap = u64::try_from(max_bytes)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let mut buf = Vec::new();
    reader
        .take(cap)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Could not read picture: {e}"))?;
    if buf.is_empty() {
        return Err("Picture file is empty".to_owned());
    }
    if buf.len() > max_bytes {
        return Err(format!(
            "Picture exceeds {} MB limit",
            max_bytes / (1024 * 1024)
        ));
    }
    Ok(buf)
}

/// Validates dimensions from image headers (PNG, JPEG, GIF, WebP) without decoding pixels.
/// Refuses empty, truncated, unsupported, zero-sized, or > [`MAX_IMAGE_PIXELS`] images.
pub fn probe_header(bytes: &[u8]) -> Result<[u32; 2], String> {
    if bytes.is_empty() {
        return Err("Picture file is empty".to_owned());
    }
    let [w, h] = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        probe_png(bytes)?
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        probe_jpeg(bytes)?
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        probe_gif(bytes)?
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        probe_webp(bytes)?
    } else {
        return Err("Unsupported picture format".to_owned());
    };
    if w == 0 || h == 0 {
        return Err("Picture has zero dimensions".to_owned());
    }
    let pixels = u64::from(w).saturating_mul(u64::from(h));
    if pixels > MAX_IMAGE_PIXELS {
        return Err(format!(
            "Picture is too large ({w}x{h}, over {} million pixels)",
            MAX_IMAGE_PIXELS / 1_000_000
        ));
    }
    Ok([w, h])
}

fn probe_png(bytes: &[u8]) -> Result<[u32; 2], String> {
    if bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
        return Err("Truncated or invalid PNG header".to_owned());
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Ok([w, h])
}

fn probe_gif(bytes: &[u8]) -> Result<[u32; 2], String> {
    if bytes.len() < 10 {
        return Err("Truncated GIF header".to_owned());
    }
    let w = u32::from(u16::from_le_bytes([bytes[6], bytes[7]]));
    let h = u32::from(u16::from_le_bytes([bytes[8], bytes[9]]));
    Ok([w, h])
}

fn probe_jpeg(bytes: &[u8]) -> Result<[u32; 2], String> {
    let mut i = 2usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        if i + 2 > bytes.len() {
            return Err("Truncated JPEG segment".to_owned());
        }
        let len = usize::from(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
        if len < 2 || i + len > bytes.len() {
            return Err("Truncated JPEG segment".to_owned());
        }
        let is_sof = matches!(
            marker,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
        );
        if is_sof {
            if len < 7 || i + 7 > bytes.len() {
                return Err("Truncated JPEG frame header".to_owned());
            }
            let h = u32::from(u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]));
            let w = u32::from(u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]));
            return Ok([w, h]);
        }
        i += len;
    }
    Err("Missing JPEG frame header".to_owned())
}

fn probe_webp(bytes: &[u8]) -> Result<[u32; 2], String> {
    if bytes.len() < 21 {
        return Err("Truncated WebP header".to_owned());
    }
    let chunk = &bytes[12..16];
    let payload = &bytes[20..];
    match chunk {
        b"VP8X" => {
            if payload.len() < 10 {
                return Err("Truncated WebP VP8X header".to_owned());
            }
            let w = 1
                + (u32::from(payload[4])
                    | (u32::from(payload[5]) << 8)
                    | (u32::from(payload[6]) << 16));
            let h = 1
                + (u32::from(payload[7])
                    | (u32::from(payload[8]) << 8)
                    | (u32::from(payload[9]) << 16));
            Ok([w, h])
        }
        b"VP8L" => {
            if payload.len() < 5 || payload[0] != 0x2F {
                return Err("Invalid WebP VP8L header".to_owned());
            }
            let bits = u32::from_le_bytes([payload[1], payload[2], payload[3], payload[4]]);
            let w = (bits & 0x3FFF) + 1;
            let h = ((bits >> 14) & 0x3FFF) + 1;
            Ok([w, h])
        }
        b"VP8 " => {
            if payload.len() < 10 || payload[3] != 0x9D || payload[4] != 0x01 || payload[5] != 0x2A
            {
                return Err("Invalid WebP VP8 header".to_owned());
            }
            let w = u32::from(u16::from_le_bytes([payload[6], payload[7]]) & 0x3FFF);
            let h = u32::from(u16::from_le_bytes([payload[8], payload[9]]) & 0x3FFF);
            Ok([w, h])
        }
        _ => Err("Unsupported WebP chunk".to_owned()),
    }
}

/// Fetches and validates one picture off the UI thread.
pub fn fetch(source: &Source, key: &PictureKey) -> Result<([u32; 2], Vec<u8>), String> {
    let bytes = match key {
        PictureKey::Attachment { session_id, name } => {
            source.attachment(session_id, name, MAX_FILE_BYTES)?
        }
        PictureKey::File { session_id, path } => source.image(session_id, path, MAX_FILE_BYTES)?,
    };
    let dims = probe_header(&bytes)?;
    Ok((dims, bytes))
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<(PictureKey, PictureSize)>,
    running: HashSet<(PictureKey, PictureSize)>,
    loaded: HashSet<(PictureKey, PictureSize)>,
    failed: HashMap<(PictureKey, PictureSize), String>,
}

impl Queue {
    fn request(&mut self, key: PictureKey, size: PictureSize, retry: bool) {
        let id = (key, size);
        if self.running.contains(&id) || self.waiting.contains(&id) {
            return;
        }
        if retry {
            self.failed.remove(&id);
            self.loaded.remove(&id);
        } else if self.loaded.contains(&id) || self.failed.contains_key(&id) {
            return;
        }
        self.waiting.push_back(id);
    }

    fn next(&mut self) -> Option<(PictureKey, PictureSize)> {
        if self.running.len() >= MAX_CONCURRENT_LOADS {
            return None;
        }
        let next = self.waiting.pop_front()?;
        self.running.insert(next.clone());
        Some(next)
    }

    fn done(
        &mut self,
        key: PictureKey,
        size: PictureSize,
        result: Result<([u32; 2], Vec<u8>), String>,
    ) -> PictureMessage {
        let id = (key.clone(), size);
        self.running.remove(&id);
        match result {
            Ok(([width, height], bytes)) => {
                self.failed.remove(&id);
                self.loaded.insert(id);
                PictureMessage::Ready(LoadedPicture {
                    key,
                    size,
                    width,
                    height,
                    bytes: Arc::from(bytes),
                })
            }
            Err(message) => {
                self.failed.insert(id, message.clone());
                PictureMessage::Failed(PictureError { key, size, message })
            }
        }
    }
}

/// Runs the picture loader worker thread until `commands` disconnects.
///
/// At most [`MAX_CONCURRENT_LOADS`] requests run in parallel. Completed results arriving within a
/// short window are coalesced into a single `deliver(batch)` call so the UI rebuilds once.
pub fn run(
    source: Source,
    commands: Receiver<Command>,
    me: Sender<Command>,
    deliver: impl Fn(Vec<PictureMessage>),
) {
    let mut queue = Queue::default();
    let mut pending: Vec<PictureMessage> = Vec::new();
    let mut flush_at: Option<std::time::Instant> = None;

    loop {
        while let Some((key, size)) = queue.next() {
            let (source, me) = (source.clone(), me.clone());
            std::thread::spawn(move || {
                let result = fetch(&source, &key);
                let _ = me.send(Command::Done { key, size, result });
            });
        }

        let cmd = match flush_at {
            Some(at) => {
                commands.recv_timeout(at.saturating_duration_since(std::time::Instant::now()))
            }
            None => commands.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };

        match cmd {
            Ok(Command::Fetch { key, size, retry }) => queue.request(key, size, retry),
            Ok(Command::Done { key, size, result }) => {
                pending.push(queue.done(key, size, result));
                if flush_at.is_none() {
                    flush_at = Some(std::time::Instant::now() + BATCH_WINDOW);
                }
            }
            Ok(Command::Stop) => {
                if !pending.is_empty() {
                    deliver(std::mem::take(&mut pending));
                }
                return;
            }
            Err(RecvTimeoutError::Timeout) => {
                if !pending.is_empty() {
                    deliver(std::mem::take(&mut pending));
                }
                flush_at = None;
            }
            Err(RecvTimeoutError::Disconnected) => {
                if !pending.is_empty() {
                    deliver(std::mem::take(&mut pending));
                }
                return;
            }
        }
    }
}

#[cfg(test)]
#[path = "pictures_tests.rs"]
mod tests;
