use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;
use webkit2gtk::{WebView, WebViewExt};

/// The composer's limits; it says why anything else was not attached.
const MAX_DROP_BYTES: u64 = 30 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 50 * 1024 * 1024;
const MAX_DROP_FILES: usize = 20;
const PENDING_DROP_TIMEOUT: Duration = Duration::from_millis(500);

static NEXT_WEBVIEW_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static DROP_WEBVIEWS: RefCell<HashMap<u64, glib::WeakRef<WebView>>> = RefCell::new(HashMap::new());
}

fn debug_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        env::var("MAHCODE_DROP_DEBUG")
            .map(|v| !v.is_empty() && v != "0")
            .unwrap_or(false)
    })
}

fn debug_log(msg: &str) {
    if debug_enabled() {
        eprintln!("[mahcode-gui drop] {msg}");
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedFile {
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

/// What a drag holds. Dragged files arrive as URIs; plain dragged text only
/// counts when it names pictures, so that dragging a path attaches nothing.
pub fn parse_dropped_paths(uris: &[String], text: Option<&str>) -> Vec<PathBuf> {
    let from_uris: Vec<PathBuf> = uris
        .iter()
        .filter_map(|uri| decode_file_uri(uri))
        .filter(|path| path.exists())
        .collect();
    if !from_uris.is_empty() {
        return from_uris;
    }
    text.unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let path = decode_file_uri(line)?;
            let asked = line.trim().starts_with("file://") || image_mime_for_path(&path).is_some();
            (asked && path.exists()).then_some(path)
        })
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

/// A dropped thing that is not passed on, and why the page should know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected {
    pub name: String,
    pub size: u64,
    pub folder: bool,
}

pub fn load_dropped_files(paths: &[PathBuf]) -> (Vec<DroppedFile>, Vec<Rejected>) {
    let (mut files, mut rejected) = (Vec::new(), Vec::new());
    let mut total_bytes: u64 = 0;
    for path in paths {
        let Ok(meta) = fs::metadata(path) else {
            continue;
        };
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        if !meta.is_file()
            || meta.len() > MAX_DROP_BYTES
            || total_bytes.saturating_add(meta.len()) > MAX_TOTAL_BYTES
            || files.len() >= MAX_DROP_FILES
        {
            rejected.push(Rejected { name, size: meta.len(), folder: meta.is_dir() });
            continue;
        }
        let Ok(bytes) = fs::read(path) else {
            continue;
        };
        total_bytes = total_bytes.saturating_add(bytes.len() as u64);
        files.push(DroppedFile {
            name,
            mime: image_mime_for_path(path).unwrap_or("application/octet-stream"),
            base64: encode_base64(&bytes),
        });
    }
    (files, rejected)
}

pub fn build_drop_rejected_script(rejected: &[Rejected]) -> String {
    let items: Vec<String> = rejected
        .iter()
        .map(|r| {
            format!("{{name:{},size:{},folder:{}}}", js_string(&r.name), r.size, r.folder)
        })
        .collect();
    format!(
        "window.dispatchEvent(new CustomEvent('mahcode:drop-rejected',{{detail:{{files:[{}]}}}}));",
        items.join(",")
    )
}

pub fn build_drop_pending_script(drop_id: u64, count: usize) -> String {
    format!(
        "window.dispatchEvent(new CustomEvent('mahcode:drop-pending',{{detail:{{id:{drop_id},count:{count}}}}}));"
    )
}

pub fn build_drop_settled_script(drop_id: u64) -> String {
    format!(
        "window.dispatchEvent(new CustomEvent('mahcode:drop-settled',{{detail:{{id:{drop_id}}}}}));"
    )
}

pub fn build_drop_script(images: &[DroppedFile], drop_id: Option<u64>) -> String {
    let total_b64: usize = images.iter().map(|img| img.base64.len()).sum();
    let mut items = String::with_capacity(total_b64 + images.len() * 96);
    for (idx, img) in images.iter().enumerate() {
        if idx > 0 {
            items.push(',');
        }
        items.push_str("{name:");
        items.push_str(&js_string(&img.name));
        items.push_str(",mime:");
        items.push_str(&js_string(img.mime));
        // Base64 uses only ASCII [A-Za-z0-9+/=], so no escaping is needed.
        items.push_str(",b64:\"");
        items.push_str(&img.base64);
        items.push_str("\"}");
    }
    let settle = drop_id
        .map(build_drop_settled_script)
        .unwrap_or_default();
    format!(
        "(function(){{\
         try{{\
           var items=[{items}];\
           var dt=new DataTransfer();\
           for(var i=0;i<items.length;i++){{\
             var bin=atob(items[i].b64);\
             var bytes=new Uint8Array(bin.length);\
             for(var j=0;j<bin.length;j++)bytes[j]=bin.charCodeAt(j);\
             dt.items.add(new File([bytes],items[i].name,{{type:items[i].mime}}));\
           }}\
           window.dispatchEvent(new DragEvent('drop',{{bubbles:true,cancelable:true,dataTransfer:dt}}));\
         }}finally{{{settle}}}\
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

fn lookup_webview(webview_id: u64) -> Option<WebView> {
    DROP_WEBVIEWS.with(|map| {
        let mut map = map.borrow_mut();
        match map.get(&webview_id).and_then(glib::WeakRef::upgrade) {
            Some(wv) => Some(wv),
            None => {
                map.remove(&webview_id);
                None
            }
        }
    })
}

fn inject_dropped_images_async(
    webview: &WebView,
    webview_id: u64,
    paths: Vec<PathBuf>,
    next_id: &Cell<u64>,
) {
    if paths.is_empty() {
        return;
    }
    let drop_id = next_id.get().wrapping_add(1);
    next_id.set(drop_id);
    let count = paths.len();

    // Immediately notify the web UI so the composer shows a spinner without
    // waiting on disk I/O, base64 encoding, or large IPC transfer.
    let pending_script = build_drop_pending_script(drop_id, count);
    webview.run_javascript(&pending_script, gtk::gio::Cancellable::NONE, |_| {});
    debug_log(&format!(
        "drop #{drop_id}: dispatched pending intent ({count} file(s))"
    ));

    thread::spawn(move || {
        let started = Instant::now();
        let (images, rejected) = load_dropped_files(&paths);
        let image_count = images.len();
        let mut script = if images.is_empty() {
            build_drop_settled_script(drop_id)
        } else {
            build_drop_script(&images, Some(drop_id))
        };
        if !rejected.is_empty() {
            script.push_str(&build_drop_rejected_script(&rejected));
        }
        let bg_ms = started.elapsed().as_millis();

        glib::MainContext::default().invoke(move || {
            let Some(wv) = lookup_webview(webview_id) else {
                return;
            };
            let ipc_started = Instant::now();
            debug_log(&format!(
                "drop #{drop_id}: bg ready ({image_count} file(s)) in {bg_ms}ms, sending {} bytes to WebView",
                script.len()
            ));
            wv.run_javascript(&script, gtk::gio::Cancellable::NONE, move |_| {
                debug_log(&format!(
                    "drop #{drop_id}: run_javascript finished in {}ms",
                    ipc_started.elapsed().as_millis()
                ));
            });
        });
    });
}

/// Intercept file URI / image path drops on WebKitGTK and deliver them to the
/// web page as real `File` objects inside a synthetic `drop` `DragEvent`.
/// File reading and base64 encoding run on a background thread while the web UI
/// immediately displays a pending spinner.
pub fn wire_image_drop(webview: &WebView) {
    let webview_id = NEXT_WEBVIEW_ID.fetch_add(1, Ordering::Relaxed);
    DROP_WEBVIEWS.with(|map| {
        map.borrow_mut().insert(webview_id, webview.downgrade());
    });

    let cached_paths: Rc<RefCell<Vec<PathBuf>>> = Rc::new(RefCell::new(Vec::new()));
    let pending_drop = Rc::new(Cell::new(false));
    let pending_gen = Rc::new(Cell::new(0u64));
    let next_drop_id = Rc::new(Cell::new(0u64));

    let paths_rx = cached_paths.clone();
    let pending_rx = pending_drop.clone();
    let id_rx = next_drop_id.clone();
    webview.connect_drag_data_received(move |wv, ctx, _x, _y, sel, _info, time| {
        let uris: Vec<String> = sel.uris().into_iter().map(|s| s.to_string()).collect();
        let text = sel.text().map(|s| s.to_string());
        let found = parse_dropped_paths(&uris, text.as_deref());

        if !found.is_empty() {
            *paths_rx.borrow_mut() = found.clone();
        }

        if pending_rx.get() && !found.is_empty() {
            pending_rx.set(false);
            wv.stop_signal_emission_by_name("drag-data-received");
            ctx.drag_finish(true, false, time);
            paths_rx.borrow_mut().clear();
            debug_log(&format!(
                "drag-data-received (pending drop): {} path(s)",
                found.len()
            ));
            inject_dropped_images_async(wv, webview_id, found, &id_rx);
        }
    });

    let paths_drop = cached_paths.clone();
    let pending_drop_flag = pending_drop.clone();
    let pending_drop_gen = pending_gen;
    let id_drop = next_drop_id;
    webview.connect_drag_drop(move |wv, ctx, _x, _y, time| {
        let found = paths_drop.borrow().clone();
        if !found.is_empty() {
            paths_drop.borrow_mut().clear();
            pending_drop_flag.set(false);
            wv.stop_signal_emission_by_name("drag-drop");
            ctx.drag_finish(true, false, time);
            debug_log(&format!("drag-drop (cached): {} path(s)", found.len()));
            inject_dropped_images_async(wv, webview_id, found, &id_drop);
            return true;
        }
        let generation = pending_drop_gen.get().wrapping_add(1);
        pending_drop_gen.set(generation);
        pending_drop_flag.set(true);
        debug_log("drag-drop (uncached): waiting for drag-data-received");
        let flag = pending_drop_flag.clone();
        let gen_ref = pending_drop_gen.clone();
        glib::timeout_add_local_once(PENDING_DROP_TIMEOUT, move || {
            if gen_ref.get() == generation {
                flag.set(false);
            }
        });
        false
    });

    let paths_leave = cached_paths;
    let pending_leave = pending_drop;
    webview.connect_drag_leave(move |_wv, _ctx, _time| {
        let paths = paths_leave.clone();
        let pending = pending_leave.clone();
        // GTK3 emits `drag-leave` immediately before `drag-drop`; defer
        // clearing until the next idle tick if no drop materialized.
        glib::idle_add_local_once(move || {
            if !pending.get() {
                paths.borrow_mut().clear();
            }
        });
    });
}
