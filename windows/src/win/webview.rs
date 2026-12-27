//! Native Windows 10/11 WebView2 window for mahcode with an integrated custom
//! title bar (frameless window + Windows 11 DWM rounded corners and drop shadow).

use std::path::Path;
use std::time::{Duration, Instant};

use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::WindowExtWindows;
use tao::window::WindowBuilder;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute, DWMWCP_ROUND,
};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetPropW, GetWindowThreadProcessId, IsIconic, PostMessageW, RemovePropW,
    SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow, SetPropW, ShowWindow, WM_CLOSE,
};
use wry::{PageLoadEvent, WebContext, WebViewBuilder};

use super::data_dir;
use super::system::{Lock, Process};
use crate::origin::same_origin;

const WINDOW_TITLE: &str = "mahcode";
/// Window property that marks our own window. Its title alone does not: an
/// Explorer window of a folder named `mahcode` or a browser tab can have it too.
const WINDOW_MARK: &str = "mahcode.launcher.window";
/// Held for as long as our window lives. Without it two quick clicks both
/// create a WebView2, and one of them fails.
const WINDOW_LOCK: &str = "Local\\mahcode-window";
/// How long another click's window may take to appear.
const WINDOW_WAIT: Duration = Duration::from_secs(15);
/// How long a window that was asked to close may take to end its process.
const CLOSE_WAIT: Duration = Duration::from_secs(20);
const DEFAULT_WIDTH: f64 = 1540.0;
const DEFAULT_HEIGHT: f64 = 920.0;
const MIN_WIDTH: f64 = 720.0;
const MIN_HEIGHT: f64 = 480.0;
const MAX_SAVED_WIDTH: f64 = 3840.0;
const MAX_SAVED_HEIGHT: f64 = 2160.0;

#[derive(Debug, Clone, Copy)]
struct WindowState {
    width: f64,
    height: f64,
    maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            maximized: false,
        }
    }
}

fn state_file() -> std::path::PathBuf {
    data_dir().join("window-state.json")
}

fn load_window_state() -> WindowState {
    let Ok(raw) = std::fs::read_to_string(state_file()) else {
        return WindowState::default();
    };
    let mut state = WindowState::default();
    for part in raw.trim().trim_matches(|c| c == '{' || c == '}').split(',') {
        let Some((k, v)) = part.split_once(':') else {
            continue;
        };
        let key = k.trim().trim_matches('"');
        let val = v.trim();
        match key {
            "width" => {
                if let Ok(n) = val.parse::<f64>()
                    && n.is_finite()
                {
                    state.width = n.clamp(MIN_WIDTH, MAX_SAVED_WIDTH);
                }
            }
            "height" => {
                if let Ok(n) = val.parse::<f64>()
                    && n.is_finite()
                {
                    state.height = n.clamp(MIN_HEIGHT, MAX_SAVED_HEIGHT);
                }
            }
            "maximized" => state.maximized = val == "true",
            _ => {}
        }
    }
    state
}

fn save_window_state(state: WindowState) {
    let path = state_file();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let json = format!(
        "{{\"width\":{},\"height\":{},\"maximized\":{}}}\n",
        state.width.round() as u32,
        state.height.round() as u32,
        state.maximized
    );
    let _ = std::fs::write(path, json);
}

#[derive(Debug)]
enum UserEvent {
    Ready,
    Drag,
    Minimize,
    ToggleMaximize,
    Close,
    OpenExternal(String),
}

const INIT_SCRIPT: &str = r#"
(function() {
  if (window.__mahcodeWindow) return;
  var post = function(msg) {
    try {
      if (window.ipc && window.ipc.postMessage) window.ipc.postMessage(msg);
      else if (window.chrome && window.chrome.webview) window.chrome.webview.postMessage(msg);
    } catch (_) {}
  };
  window.__mahcodeWindow = {
    platform: 'windows',
    maximized: false,
    drag: function() { post('drag'); },
    minimize: function() { post('minimize'); },
    toggleMaximize: function() { post('toggleMaximize'); },
    close: function() { post('close'); },
    openExternal: function(url) { post('openExternal:' + url); }
  };
  var mark = function() {
    if (document.documentElement) document.documentElement.dataset.winApp = '1';
  };
  mark();
  document.addEventListener('DOMContentLoaded', mark);
})();
"#;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The top-level windows titled `mahcode` that carry our mark.
fn own_windows() -> Vec<HWND> {
    let mut found = Vec::new();
    let title = wide(WINDOW_TITLE);
    let mark = wide(WINDOW_MARK);
    let mut hwnd: HWND = std::ptr::null_mut();
    loop {
        // SAFETY: `title` is null-terminated UTF-16; `hwnd` is null or the last match.
        hwnd = unsafe { FindWindowExW(std::ptr::null_mut(), hwnd, std::ptr::null(), title.as_ptr()) };
        if hwnd.is_null() {
            return found;
        }
        // SAFETY: a window that is gone by now just has no property.
        if !unsafe { GetPropW(hwnd, mark.as_ptr()) }.is_null() {
            found.push(hwnd);
        }
    }
}

fn process_id(hwnd: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: `pid` is writable; a window that is gone by now leaves it 0.
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid
}

/// The processes that show a window of ours.
pub fn window_processes() -> Vec<u32> {
    own_windows().into_iter().map(process_id).collect()
}

/// Close our window when the launcher in `dir` shows it, as its close button
/// would, and wait until that process has ended and let go of its file.
pub fn close(dir: &Path) -> Result<(), String> {
    let launcher = dir.join("mahcode-launcher.exe");
    for hwnd in own_windows() {
        let Some(process) = Process::running(process_id(hwnd), &launcher) else {
            continue;
        };
        // SAFETY: posting to a window that is gone by now only fails.
        unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
        if !process.wait(CLOSE_WAIT) {
            return Err(format!(
                "The mahcode window did not close within {} seconds.",
                CLOSE_WAIT.as_secs()
            ));
        }
    }
    Ok(())
}

/// If a mahcode WebView2 window is already open, restore and focus it.
fn focus_existing_window() -> bool {
    let Some(&hwnd) = own_windows().first() else {
        return false;
    };
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd);
    }
    true
}

/// Sets or removes the mark; the value only has to be non-null.
fn mark_window(hwnd: HWND, on: bool) {
    let mark = wide(WINDOW_MARK);
    // SAFETY: our own live window and a null-terminated name.
    unsafe {
        if on {
            SetPropW(hwnd, mark.as_ptr(), std::ptr::without_provenance_mut(1));
        } else {
            RemovePropW(hwnd, mark.as_ptr());
        }
    }
}

/// The right to open the window, or `None` when another launcher has it, whose
/// window is then in front.
fn claim_window() -> Result<Option<Lock>, String> {
    let started = Instant::now();
    loop {
        if let Ok(lock) = Lock::take(WINDOW_LOCK, Duration::ZERO) {
            return Ok(Some(lock));
        }
        if focus_existing_window() {
            return Ok(None);
        }
        if started.elapsed() > WINDOW_WAIT {
            return Err("an earlier click has not opened its window".to_string());
        }
        // The other one is still building it, or failed and lets go.
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn apply_dwm_styling(hwnd: HWND) {
    let dark: u32 = 1;
    let corner: u32 = DWMWCP_ROUND as u32;
    let margins = MARGINS {
        cxLeftWidth: 1,
        cxRightWidth: 1,
        cyTopHeight: 1,
        cyBottomHeight: 1,
    };
    // SAFETY: valid HWND and properly sized attribute structs; failures on
    // Windows 10 (where corner preference is unsupported) are harmlessly ignored.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const dark).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const corner).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
    }
}

fn open_external_url(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:")) {
        return;
    }
    let op = wide("open");
    let target = wide(url);
    // SAFETY: both strings are null-terminated UTF-16.
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Opens mahcode in a native frameless WebView2 window and runs its event loop
/// until the user closes the window.
pub fn open(url: &str) -> Result<(), String> {
    let Some(_window_lock) = claim_window()? else {
        return Ok(());
    };

    let saved = load_window_state();
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title(WINDOW_TITLE)
        .with_decorations(false)
        .with_visible(false)
        .with_inner_size(LogicalSize::new(saved.width, saved.height))
        .with_min_inner_size(LogicalSize::new(MIN_WIDTH, MIN_HEIGHT))
        .with_maximized(saved.maximized)
        .build(&event_loop)
        .map_err(|e| format!("Could not create window: {e}"))?;

    let hwnd = window.hwnd() as HWND;
    apply_dwm_styling(hwnd);
    mark_window(hwnd, true);

    let webview_dir = data_dir().join("webview2");
    let _ = std::fs::create_dir_all(&webview_dir);
    let mut web_context = WebContext::new(Some(webview_dir));

    let ipc_proxy = proxy.clone();
    let load_proxy = proxy.clone();
    let fallback_proxy = proxy.clone();
    let own = url.to_string();
    let webview = WebViewBuilder::with_web_context(&mut web_context)
        .with_background_color((7, 7, 9, 255))
        .with_url(url)
        .with_initialization_script(INIT_SCRIPT)
        .with_on_page_load_handler(move |event, _| {
            if matches!(event, PageLoadEvent::Finished) {
                let _ = load_proxy.send_event(UserEvent::Ready);
            }
        })
        .with_ipc_handler(move |req| {
            let body = req.body();
            let event = match body.as_str() {
                "drag" => Some(UserEvent::Drag),
                "minimize" => Some(UserEvent::Minimize),
                "toggleMaximize" => Some(UserEvent::ToggleMaximize),
                "close" => Some(UserEvent::Close),
                other => other
                    .strip_prefix("openExternal:")
                    .map(|u| UserEvent::OpenExternal(u.to_string())),
            };
            if let Some(ev) = event {
                let _ = ipc_proxy.send_event(ev);
            }
        })
        .with_new_window_req_handler(move |target_url| {
            if same_origin(&target_url, &own) {
                true
            } else {
                open_external_url(&target_url);
                false
            }
        })
        .build(&window)
        .map_err(|e| format!("Could not create WebView2: {e}"))?;

    // Guarantee the window becomes visible even if the initial load is slow.
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(600));
        let _ = fallback_proxy.send_event(UserEvent::Ready);
    });

    let mut shown = false;
    let mut current_state = saved;
    let mut last_maximized = window.is_maximized();
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if matches!(event, Event::LoopDestroyed) {
            mark_window(hwnd, false);
        }
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                save_window_state(current_state);
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(size),
                ..
            } => {
                let max = window.is_maximized();
                if !max && !window.is_minimized() {
                    let logical: LogicalSize<f64> = size.to_logical(window.scale_factor());
                    if logical.width >= MIN_WIDTH && logical.height >= MIN_HEIGHT {
                        current_state.width = logical.width;
                        current_state.height = logical.height;
                    }
                }
                current_state.maximized = max;
                if max != last_maximized {
                    last_maximized = max;
                    let js = format!(
                        "if(window.__mahcodeWindow){{window.__mahcodeWindow.maximized={max};window.dispatchEvent(new CustomEvent('mahcode:window-state',{{detail:{{maximized:{max}}}}}));}}"
                    );
                    let _ = webview.evaluate_script(&js);
                }
            }
            Event::UserEvent(user_event) => match user_event {
                UserEvent::Ready => {
                    if !shown {
                        shown = true;
                        window.set_visible(true);
                        window.set_focus();
                    }
                }
                UserEvent::Drag => {
                    let _ = window.drag_window();
                }
                UserEvent::Minimize => window.set_minimized(true),
                UserEvent::ToggleMaximize => {
                    let next = !window.is_maximized();
                    window.set_maximized(next);
                    last_maximized = next;
                    current_state.maximized = next;
                    let js = format!(
                        "if(window.__mahcodeWindow){{window.__mahcodeWindow.maximized={next};window.dispatchEvent(new CustomEvent('mahcode:window-state',{{detail:{{maximized:{next}}}}}));}}"
                    );
                    let _ = webview.evaluate_script(&js);
                }
                UserEvent::Close => {
                    save_window_state(current_state);
                    *control_flow = ControlFlow::Exit;
                }
                UserEvent::OpenExternal(target) => open_external_url(&target),
            },
            _ => {}
        }
    });
}
