//! Off-UI-thread attachment preparation: metadata/size checks, image header probing,
//! EXIF-upright downscaling, and lossy/lossless re-encoding.
//! Mirrors `frontend/src/lib/imageResize.ts` and `useComposerAttachments.ts`.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use rune::image::{ImageLimits, downsample_rgba, probe_raster_with_format, raster_rgba_contain};

use super::composer_attachments::{
    AttachmentKind, ComposerAttachment, MAX_DIMENSION, MAX_FILE_BYTES, MAX_UPLOAD_BYTES,
    UploadPhase, folder_reason, is_accepted_image_ext, reject_reason, sniff_image_mime,
};
use super::pictures::MAX_IMAGE_PIXELS;

const JPEG_QUALITY: u8 = 85;
const MIN_JPEG_QUALITY: u8 = 60;
const MAX_ENCODE_ATTEMPTS: usize = 6;

/// Commands sent from the UI thread to the preparation worker.
#[derive(Debug)]
pub enum PrepareCommand {
    Path {
        session_id: String,
        attachment_id: String,
        path: PathBuf,
    },
    Handle {
        session_id: String,
        attachment_id: String,
        handle: rune::FileHandle,
    },
    PastedImage {
        session_id: String,
        attachment_id: String,
        png_bytes: Vec<u8>,
        dims: [u32; 2],
    },
    Stop,
}

/// Events delivered from the preparation worker back to the UI thread.
#[derive(Clone, Debug)]
pub enum PrepareEvent {
    Ready {
        session_id: String,
        attachment_id: String,
        attachment: Box<ComposerAttachment>,
    },
    Failed {
        session_id: String,
        attachment_id: String,
        error: String,
    },
}

fn has_transparency(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>().0.iter().any(|px| px[3] < 255)
}

fn flatten_rgba_to_rgb(rgba: &[u8]) -> Vec<u8> {
    let mut rgb = Vec::with_capacity((rgba.len() / 4) * 3);
    for px in rgba.as_chunks::<4>().0 {
        let a = px[3];
        if a == 255 {
            rgb.extend_from_slice(&px[..3]);
        } else if a == 0 {
            rgb.extend_from_slice(&[255, 255, 255]);
        } else {
            let alpha = u16::from(a);
            let inv = 255 - alpha;
            rgb.push(((u16::from(px[0]) * alpha + 255 * inv + 127) / 255) as u8);
            rgb.push(((u16::from(px[1]) * alpha + 255 * inv + 127) / 255) as u8);
            rgb.push(((u16::from(px[2]) * alpha + 255 * inv + 127) / 255) as u8);
        }
    }
    rgb
}

/// Scales and compresses an encoded picture if its upright dimensions exceed
/// [`MAX_DIMENSION`] or its byte size exceeds [`MAX_UPLOAD_BYTES`].
/// Applies EXIF orientation when decoding, preserves PNG for transparent non-JPEGs
/// when it fits, and otherwise encodes JPEG at quality 85 (stepping down up to 6 attempts).
pub fn prepare_image_bytes(
    bytes: Vec<u8>,
    orig_mime: &str,
) -> Result<(Vec<u8>, String, [u32; 2]), String> {
    let limits = ImageLimits::new()
        .with_max_encoded_bytes(MAX_FILE_BYTES)
        .with_max_source_side(16_384)
        .with_max_source_pixels(MAX_IMAGE_PIXELS)
        .with_first_frame_only(true);
    let (info, _) = probe_raster_with_format(&bytes, limits)
        .map_err(|e| format!("not a readable image: {}", e.0))?;
    let [uw, uh] = info.upright_size.unwrap_or(info.encoded_size);
    if uw == 0 || uh == 0 {
        return Err("Picture has zero dimensions".to_owned());
    }
    if u64::from(uw).saturating_mul(u64::from(uh)) > MAX_IMAGE_PIXELS {
        return Err(format!(
            "Picture is too large ({uw}x{uh}, over {} million pixels)",
            MAX_IMAGE_PIXELS / 1_000_000
        ));
    }

    if uw.max(uh) <= MAX_DIMENSION && bytes.len() <= MAX_UPLOAD_BYTES {
        return Ok((bytes, orig_mime.to_owned(), [uw, uh]));
    }

    let (mut w, mut h, mut rgba) =
        raster_rgba_contain(&bytes, MAX_DIMENSION, MAX_DIMENSION, limits)
            .map_err(|e| format!("not a readable image: {}", e.0))?;
    let mut keep_png = orig_mime != "image/jpeg" && has_transparency(&rgba);
    let mut quality = JPEG_QUALITY;

    for _ in 0..MAX_ENCODE_ATTEMPTS {
        if keep_png {
            let encoded = rune::encode_png_rgba8(w, h, &rgba).map_err(|e| e.0)?;
            if encoded.len() <= MAX_UPLOAD_BYTES {
                return Ok((encoded, "image/png".to_owned(), [w, h]));
            }
            // Lossless PNG ignores quality; fall back to JPEG instead of repeating slow PNG encodes.
            keep_png = false;
            continue;
        }
        let rgb = flatten_rgba_to_rgb(&rgba);
        let encoded = rune::encode_jpeg_rgb8(w, h, &rgb, quality).map_err(|e| e.0)?;
        if encoded.len() <= MAX_UPLOAD_BYTES {
            return Ok((encoded, "image/jpeg".to_owned(), [w, h]));
        }

        let nw = ((f64::from(w)) * 0.75).round().max(1.0) as u32;
        let nh = ((f64::from(h)) * 0.75).round().max(1.0) as u32;
        if (nw, nh) != (w, h) {
            rgba = downsample_rgba(w, h, &rgba, nw, nh).map_err(|e| e.0)?;
            w = nw;
            h = nh;
        }
        quality = quality.saturating_sub(10).max(MIN_JPEG_QUALITY);
    }

    Err("too large even after compression".to_owned())
}

/// Reads, validates, and (for accepted pictures) scales a single local file path.
pub fn prepare_path(id: String, path: &Path) -> Result<ComposerAttachment, String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file")
        .to_owned();
    let meta = std::fs::metadata(path).map_err(|e| format!("{name}: {e}"))?;
    if meta.is_dir() {
        return Err(folder_reason(&name));
    }
    let size = meta.len();
    if let Some(reason) = reject_reason(&name, size) {
        return Err(reason);
    }
    if is_accepted_image_ext(path) {
        let mut file =
            std::fs::File::open(path).map_err(|e| format!("{name}: could not be read: {e}"))?;
        let mut buf = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
        file.by_ref()
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|e| format!("{name}: could not be read: {e}"))?;
        let orig_mime = sniff_image_mime(&buf).unwrap_or("image/png");
        let (bytes, mime, dims) =
            prepare_image_bytes(buf, orig_mime).map_err(|err| format!("{name}: {err}"))?;
        Ok(ComposerAttachment {
            id,
            name,
            size: bytes.len() as u64,
            kind: AttachmentKind::Picture {
                bytes: Arc::from(bytes),
                mime,
                dims,
            },
            phase: UploadPhase::Ready,
            progress: 0.0,
            stored: None,
            upload_id: None,
        })
    } else {
        Ok(ComposerAttachment {
            id,
            name,
            size,
            kind: AttachmentKind::File {
                path: Some(path.to_path_buf()),
                bytes: None,
                mime: "application/octet-stream".to_owned(),
            },
            phase: UploadPhase::Ready,
            progress: 0.0,
            stored: None,
            upload_id: None,
        })
    }
}

/// Reads, validates, and (for accepted pictures) scales a platform-neutral [`rune::FileHandle`]
/// (used on Android SAF `content://` URIs and desktop file pickers).
pub fn prepare_handle(id: String, handle: &rune::FileHandle) -> Result<ComposerAttachment, String> {
    if let Some(path) = handle.path() {
        return prepare_path(id, path);
    }
    let raw_name = handle.name().trim();
    let name = if raw_name.is_empty() {
        "file".to_owned()
    } else {
        raw_name.to_owned()
    };
    if let Some(size) = handle.size()
        && let Some(reason) = reject_reason(&name, size)
    {
        return Err(reason);
    }
    let mut reader = handle
        .reader()
        .map_err(|e| format!("{name}: could not be read: {e}"))?;
    let mut buf = Vec::with_capacity(
        handle
            .size()
            .and_then(|s| usize::try_from(s).ok())
            .unwrap_or(0)
            .min(MAX_FILE_BYTES as usize),
    );
    reader
        .by_ref()
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("{name}: could not be read: {e}"))?;
    if let Some(reason) = reject_reason(&name, buf.len() as u64) {
        return Err(reason);
    }
    let mime_hint = handle.mime();
    let is_image = is_accepted_image_ext(Path::new(&name))
        || mime_hint
            .is_some_and(|m| matches!(m, "image/png" | "image/jpeg" | "image/gif" | "image/webp"))
        || sniff_image_mime(&buf).is_some();
    if is_image {
        let orig_mime = sniff_image_mime(&buf).or(mime_hint).unwrap_or("image/png");
        let (bytes, mime, dims) =
            prepare_image_bytes(buf, orig_mime).map_err(|err| format!("{name}: {err}"))?;
        Ok(ComposerAttachment {
            id,
            name,
            size: bytes.len() as u64,
            kind: AttachmentKind::Picture {
                bytes: Arc::from(bytes),
                mime,
                dims,
            },
            phase: UploadPhase::Ready,
            progress: 0.0,
            stored: None,
            upload_id: None,
        })
    } else {
        Ok(ComposerAttachment {
            id,
            name,
            size: buf.len() as u64,
            kind: AttachmentKind::File {
                path: None,
                bytes: Some(Arc::from(buf)),
                mime: mime_hint.unwrap_or("application/octet-stream").to_owned(),
            },
            phase: UploadPhase::Ready,
            progress: 0.0,
            stored: None,
            upload_id: None,
        })
    }
}

/// Validates and scales a pasted PNG image.
pub fn prepare_pasted(
    id: String,
    png_bytes: Vec<u8>,
    dims: [u32; 2],
) -> Result<ComposerAttachment, String> {
    let name = "pasted-image.png".to_owned();
    let size = png_bytes.len() as u64;
    if let Some(reason) = reject_reason(&name, size) {
        return Err(reason);
    }
    let (bytes, mime, final_dims) =
        if dims[0].max(dims[1]) <= MAX_DIMENSION && png_bytes.len() <= MAX_UPLOAD_BYTES {
            (png_bytes, "image/png".to_owned(), dims)
        } else {
            prepare_image_bytes(png_bytes, "image/png").map_err(|err| format!("{name}: {err}"))?
        };
    Ok(ComposerAttachment {
        id,
        name,
        size: bytes.len() as u64,
        kind: AttachmentKind::Picture {
            bytes: Arc::from(bytes),
            mime,
            dims: final_dims,
        },
        phase: UploadPhase::Ready,
        progress: 0.0,
        stored: None,
        upload_id: None,
    })
}

/// Runs the preparation worker loop until [`PrepareCommand::Stop`] or disconnect.
pub fn run(rx: Receiver<PrepareCommand>, deliver: impl Fn(PrepareEvent)) {
    while let Ok(cmd) = rx.recv() {
        match cmd {
            PrepareCommand::Stop => return,
            PrepareCommand::Path {
                session_id,
                attachment_id,
                path,
            } => match prepare_path(attachment_id.clone(), &path) {
                Ok(attachment) => deliver(PrepareEvent::Ready {
                    session_id,
                    attachment_id,
                    attachment: Box::new(attachment),
                }),
                Err(error) => deliver(PrepareEvent::Failed {
                    session_id,
                    attachment_id,
                    error,
                }),
            },
            PrepareCommand::Handle {
                session_id,
                attachment_id,
                handle,
            } => match prepare_handle(attachment_id.clone(), &handle) {
                Ok(attachment) => deliver(PrepareEvent::Ready {
                    session_id,
                    attachment_id,
                    attachment: Box::new(attachment),
                }),
                Err(error) => deliver(PrepareEvent::Failed {
                    session_id,
                    attachment_id,
                    error,
                }),
            },
            PrepareCommand::PastedImage {
                session_id,
                attachment_id,
                png_bytes,
                dims,
            } => match prepare_pasted(attachment_id.clone(), png_bytes, dims) {
                Ok(attachment) => deliver(PrepareEvent::Ready {
                    session_id,
                    attachment_id,
                    attachment: Box::new(attachment),
                }),
                Err(error) => deliver(PrepareEvent::Failed {
                    session_id,
                    attachment_id,
                    error,
                }),
            },
        }
    }
}
