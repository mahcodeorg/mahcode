//! Which WebKit renderer the app starts with.
//!
//! WebKitGTK's DMA-BUF renderer is also what lets it paint with the GPU. With it
//! off, the whole page is painted on one CPU core and copied through shared
//! memory, so the frame rate falls as the window grows (AMD iGPU, 3800x1400:
//! 24 fps scrolling and streaming, against 61 and 54 with it on). So it stays on,
//! except where the NVIDIA driver may be the one rendering: WebKitGTK apps are
//! widely reported to show blank or broken windows with DMA-BUF there.

use std::fs;
use std::path::Path;

/// WebKit's own switch; a value the user sets always wins.
pub const DMABUF_SWITCH: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";

/// Where the kernel lists loaded modules.
pub const SYS_MODULE: &str = "/sys/module";

/// Where the kernel lists GPUs and their display connectors.
pub const SYS_DRM: &str = "/sys/class/drm";

/// Drivers that are known not to be NVIDIA's. Anything else (including a
/// firmware framebuffer) does not prove where rendering happens.
const OTHER_GPU_DRIVERS: [&str; 4] = ["amdgpu", "i915", "radeon", "xe"];

/// The NVIDIA kernel module (proprietary or open) is loaded.
pub fn has_nvidia_module(sys_module: &Path) -> bool {
    sys_module.join("nvidia").is_dir()
}

/// Every connected display hangs off an Intel or AMD GPU, as on a hybrid laptop
/// whose NVIDIA chip is only the second one. False when nothing can be read.
pub fn displays_on_other_gpu(sys_drm: &Path) -> bool {
    let Ok(entries) = fs::read_dir(sys_drm) else {
        return false;
    };
    let mut connected = 0;
    for entry in entries.flatten() {
        // Connectors are named `card1-HDMI-A-1`; the GPU itself is `card1`.
        let name = entry.file_name();
        let Some((card, _)) = name.to_str().and_then(|n| n.split_once('-')) else {
            continue;
        };
        let status = fs::read_to_string(entry.path().join("status")).unwrap_or_default();
        if status.trim() != "connected" {
            continue;
        }
        let driver = fs::read_link(sys_drm.join(card).join("device/driver"));
        let known = driver.ok().is_some_and(|link| {
            let driver = link.file_name().and_then(|n| n.to_str());
            driver.is_some_and(|d| OTHER_GPU_DRIVERS.contains(&d))
        });
        if !known {
            return false;
        }
        connected += 1;
    }
    connected > 0
}

/// A Wayland session with no request to render on the NVIDIA GPU. Under X11 a
/// hybrid laptop can render on NVIDIA while the screen is wired to the other
/// chip, so the connectors say nothing there.
pub fn plain_wayland(env: impl Fn(&str) -> Option<String>) -> bool {
    let wayland = env("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        && env("GDK_BACKEND").is_none_or(|v| v.starts_with("wayland"));
    let offload = env("__NV_PRIME_RENDER_OFFLOAD").is_some_and(|v| v == "1")
        || env("__GLX_VENDOR_LIBRARY_NAME").is_some_and(|v| v == "nvidia")
        || env("GBM_BACKEND").is_some_and(|v| v.starts_with("nvidia"));
    wayland && !offload
}

/// The value to give [`DMABUF_SWITCH`], or `None` to leave the environment alone.
pub fn dmabuf_override(
    user_set: bool,
    nvidia_loaded: bool,
    nvidia_idle: bool,
) -> Option<&'static str> {
    (!user_set && nvidia_loaded && !nvidia_idle).then_some("1")
}
