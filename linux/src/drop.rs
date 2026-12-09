use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::prelude::*;
use webkit2gtk::{WebView, WebViewExt};

const MAX_DROP_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedImage {
    pub name: String,
    pub mime: &'static str,
    pub base64: String,
}

pub fn image_mime_for_path(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

pub fn decode_file_uri(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'');
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("file://") {
        let path_part = if let Some(after_local) = rest.strip_prefix("localhost/") {
            format!("/{after_local}")
        } else if rest.starts_with('/') {
            rest.to_string()
        } else {
            return None;
        };
        return Some(PathBuf::from(percent_decode(&path_part)));
    }
    if trimmed.starts_with('/') {
        return Some(PathBuf::from(trimmed));
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn parse_dropped_image_paths(uris: &[String], text: Option<&str>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for uri in uris {
        if let Some(path) = decode_file_uri(uri) {
            candidates.push(path);
        }
    }
    if candidates.is_empty()
        && let Some(raw_text) = text
    {
        for line in raw_text.lines() {
            if let Some(path) = decode_file_uri(line) {
                candidates.push(path);
            }
        }
    }

    candidates
        .into_iter()
        .filter(|path| image_mime_for_path(path).is_some() && path.is_file())
        .collect()
}

pub fn encode_base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub fn load_dropped_images(paths: &[PathBuf]) -> Vec<DroppedImage> {
    let mut images = Vec::new();
    for path in paths {
        let Some(mime) = image_mime_for_path(path) else {
            continue;
        };
        let Ok(meta) = fs::metadata(path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_DROP_BYTES {
            continue;
        }
        let Ok(bytes) = fs::read(path) else {
            continue;
        };
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image")
            .to_string();
        images.push(DroppedImage {
            name,
            mime,
            base64: encode_base64(&bytes),
        });
    }
    images
}

pub fn build_drop_script(images: &[DroppedImage]) -> String {
    let mut items = String::new();
    for (idx, img) in images.iter().enumerate() {
        if idx > 0 {
            items.push(',');
        }
        items.push_str(&format!(
            "{{name:{},mime:{},b64:{}}}",
            js_string(&img.name),
            js_string(img.mime),
            js_string(&img.base64),
        ));
    }
    format!(
        "(function(){{\
         var items=[{items}];\
         var dt=new DataTransfer();\
         for(var i=0;i<items.length;i++){{\
           var bin=atob(items[i].b64);\
           var bytes=new Uint8Array(bin.length);\
           for(var j=0;j<bin.length;j++)bytes[j]=bin.charCodeAt(j);\
           dt.items.add(new File([bytes],items[i].name,{{type:items[i].mime}}));\
         }}\
         window.dispatchEvent(new DragEvent('drop',{{bubbles:true,cancelable:true,dataTransfer:dt}}));\
         }})();"
    )
}

fn js_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn inject_dropped_images(webview: &WebView, paths: &[PathBuf]) {
    let images = load_dropped_images(paths);
    if images.is_empty() {
        return;
    }
    let script = build_drop_script(&images);
    webview.run_javascript(&script, gtk::gio::Cancellable::NONE, |_| {});
}

/// Intercept file URI / image path drops on WebKitGTK and deliver them to the
/// web page as real `File` objects inside a synthetic `drop` `DragEvent`.
pub fn wire_image_drop(webview: &WebView) {
    let cached_paths: Rc<RefCell<Vec<PathBuf>>> = Rc::new(RefCell::new(Vec::new()));
    let pending_drop = Rc::new(Cell::new(false));

    let paths_rx = cached_paths.clone();
    let pending_rx = pending_drop.clone();
    webview.connect_drag_data_received(move |wv, ctx, _x, _y, sel, _info, time| {
        let uris: Vec<String> = sel.uris().into_iter().map(|s| s.to_string()).collect();
        let text = sel.text().map(|s| s.to_string());
        let found = parse_dropped_image_paths(&uris, text.as_deref());

        if !found.is_empty() {
            *paths_rx.borrow_mut() = found.clone();
        }

        if pending_rx.get() {
            pending_rx.set(false);
            if !found.is_empty() {
                wv.stop_signal_emission_by_name("drag-data-received");
                ctx.drag_finish(true, false, time);
                paths_rx.borrow_mut().clear();
                inject_dropped_images(wv, &found);
            }
        }
    });

    let paths_drop = cached_paths.clone();
    let pending_drop_flag = pending_drop.clone();
    webview.connect_drag_drop(move |wv, ctx, _x, _y, time| {
        let found = paths_drop.borrow().clone();
        if !found.is_empty() {
            paths_drop.borrow_mut().clear();
            pending_drop_flag.set(false);
            wv.stop_signal_emission_by_name("drag-drop");
            ctx.drag_finish(true, false, time);
            inject_dropped_images(wv, &found);
            return true;
        }
        pending_drop_flag.set(true);
        false
    });

    let paths_leave = cached_paths;
    let pending_leave = pending_drop;
    webview.connect_drag_leave(move |_wv, _ctx, _time| {
        let paths = paths_leave.clone();
        let pending = pending_leave.clone();
        // GTK3 emits `drag-leave` immediately before `drag-drop`; defer
        // clearing until the next idle tick if no drop materialized.
        gtk::glib::idle_add_local_once(move || {
            if !pending.get() {
                paths.borrow_mut().clear();
            }
        });
    });
}
