use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use crate::renderer::{dmabuf_override, displays_on_other_gpu, has_nvidia_module, plain_wayland};

fn unique_temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mahcode_gui_{name}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn gpu(drm: &Path, card: &str, driver: &str, connectors: &[(&str, &str)]) {
    let device = drm.join(card).join("device");
    fs::create_dir_all(&device).unwrap();
    symlink(format!("/drivers/{driver}"), device.join("driver")).unwrap();
    for (connector, status) in connectors {
        let dir = drm.join(format!("{card}-{connector}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("status"), format!("{status}\n")).unwrap();
    }
}

#[test]
fn keeps_webkit_default_without_nvidia() {
    assert_eq!(dmabuf_override(false, false, false), None);
}

#[test]
fn turns_dmabuf_off_when_nvidia_may_render() {
    assert_eq!(dmabuf_override(false, true, false), Some("1"));
    assert_eq!(dmabuf_override(false, true, true), None);
}

#[test]
fn never_overrides_the_user() {
    assert_eq!(dmabuf_override(true, true, false), None);
    assert_eq!(dmabuf_override(true, false, false), None);
}

#[test]
fn finds_the_nvidia_module_but_not_nouveau() {
    let dir = unique_temp_dir("renderer_module");
    fs::create_dir_all(dir.join("nouveau")).unwrap();
    assert!(!has_nvidia_module(&dir));
    fs::create_dir_all(dir.join("nvidia")).unwrap();
    assert!(has_nvidia_module(&dir));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn hybrid_laptop_with_the_panel_on_the_other_gpu() {
    let dir = unique_temp_dir("renderer_hybrid");
    gpu(&dir, "card0", "nvidia", &[("HDMI-A-1", "disconnected")]);
    gpu(&dir, "card1", "i915", &[("eDP-1", "connected")]);
    assert!(displays_on_other_gpu(&dir));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn any_screen_on_nvidia_or_an_unknown_driver_is_not_enough() {
    for driver in ["nvidia", "simple-framebuffer"] {
        let dir = unique_temp_dir("renderer_mixed");
        gpu(&dir, "card0", driver, &[("DP-1", "connected")]);
        gpu(&dir, "card1", "amdgpu", &[("eDP-1", "connected")]);
        assert!(!displays_on_other_gpu(&dir), "{driver}");
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn no_readable_screen_proves_nothing() {
    let dir = unique_temp_dir("renderer_none");
    assert!(!displays_on_other_gpu(&dir));
    assert!(!displays_on_other_gpu(&dir.join("missing")));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn only_a_wayland_session_without_offload_counts() {
    let env = |pairs: &'static [(&str, &str)]| {
        move |key: &str| {
            let found = pairs.iter().find(|(k, _)| *k == key);
            found.map(|(_, v)| v.to_string())
        }
    };
    assert!(plain_wayland(env(&[("WAYLAND_DISPLAY", "wayland-1")])));
    assert!(!plain_wayland(env(&[("DISPLAY", ":0")])));
    assert!(!plain_wayland(env(&[
        ("WAYLAND_DISPLAY", "wayland-1"),
        ("GDK_BACKEND", "x11")
    ])));
    assert!(!plain_wayland(env(&[
        ("WAYLAND_DISPLAY", "wayland-1"),
        ("__NV_PRIME_RENDER_OFFLOAD", "1")
    ])));
}
