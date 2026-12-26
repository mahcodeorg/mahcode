mod config;
mod drop;
mod policy;
mod theme;

#[cfg(test)]
mod config_tests;
#[cfg(test)]
mod drop_tests;
#[cfg(test)]
mod policy_tests;
#[cfg(test)]
mod theme_tests;

use std::cell::RefCell;
use std::fs;
use std::process;
use std::rc::Rc;
use std::time::Instant;

use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use webkit2gtk::{
    HardwareAccelerationPolicy, LoadEvent, NavigationPolicyDecision, NavigationPolicyDecisionExt,
    NetworkError, PermissionRequestExt, PolicyDecisionExt, PolicyDecisionType, SettingsExt,
    URIRequestExt, UserContentManager, WebContext, WebContextExt, WebInspectorExt, WebView,
    WebViewExt, WebsiteDataManager,
};

use crate::config::{APP_VERSION, help_text, icon_candidate_paths, load_config, webkit_data_dir};
use crate::policy::{
    CrashTracker, NavigationDecision, classify_navigation, crash_html, is_trusted_origin,
    offline_html, should_show_offline_page,
};

const APP_ID: &str = "dev.mahcode.app";

/// WebKit's DMA-BUF renderer drops about half the frames on some Wayland/Mesa
/// setups (measured on an AMD iGPU under Hyprland: ~37 fps scrolling vs 59
/// without it, the same as Chrome). Turned off unless the user sets the
/// variable themselves.
fn tune_webkit_env() {
    const DMABUF: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
    if std::env::var_os(DMABUF).is_none() {
        // SAFETY: called first thing in `main`, before GTK/WebKit or any other
        // thread starts, so nothing reads the environment concurrently.
        unsafe { std::env::set_var(DMABUF, "1") };
    }
}

fn main() {
    tune_webkit_env();
    let cfg = match load_config() {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("error: {err}");
            process::exit(2);
        }
    };

    if cfg.show_help {
        print!("{}", help_text());
        return;
    }
    if cfg.show_version {
        println!("mahcode-gui {APP_VERSION}");
        return;
    }

    glib::set_prgname(Some(APP_ID));
    glib::set_application_name("mahcode");

    let flags = if cfg.new_window {
        gio::ApplicationFlags::NON_UNIQUE
    } else {
        gio::ApplicationFlags::FLAGS_NONE
    };
    let app = gtk::Application::new(Some(APP_ID), flags);
    let url = cfg.url.clone();
    let inspector = cfg.inspector;

    app.connect_activate(move |app| {
        if let Some(existing) = app.active_window() {
            existing.present();
            return;
        }
        build_window(app, &url, inspector);
    });

    let empty_args: [&str; 0] = [];
    let code = app.run_with_args(&empty_args);
    process::exit(code.into());
}

fn build_window(app: &gtk::Application, target_url: &str, inspector: bool) {
    let window = gtk::ApplicationWindow::new(app);
    window.set_title("mahcode");
    window.set_default_size(1200, 800);
    window.set_size_request(420, 480);

    for path in icon_candidate_paths() {
        if path.is_file() && window.set_icon_from_file(&path).is_ok() {
            break;
        }
    }

    let web_context = build_web_context();
    let content_manager = UserContentManager::new();
    let webview = WebView::builder()
        .web_context(&web_context)
        .user_content_manager(&content_manager)
        .build();

    theme::init_and_watch_theme(&webview);

    configure_settings(&webview, inspector);
    wire_navigation(&webview, target_url);
    drop::wire_image_drop(&webview);
    wire_shortcuts(&window, &webview, app, inspector);

    let win_title = window.clone();
    webview.connect_title_notify(move |wv| {
        if let Some(title) = wv.title() {
            let trimmed = title.trim();
            if !trimmed.is_empty() {
                win_title.set_title(trimmed);
            }
        }
    });

    window.add(&webview);
    webview.load_uri(target_url);
    window.show_all();
}

fn build_web_context() -> WebContext {
    let base = webkit_data_dir();
    let local_storage = base.join("local-storage");
    let indexeddb = base.join("indexeddb");
    let cache = base.join("cache");
    for dir in [&base, &local_storage, &indexeddb, &cache] {
        let _ = fs::create_dir_all(dir);
    }

    let data_manager = WebsiteDataManager::builder()
        .base_data_directory(base.to_string_lossy().as_ref())
        .local_storage_directory(local_storage.to_string_lossy().as_ref())
        .indexeddb_directory(indexeddb.to_string_lossy().as_ref())
        .disk_cache_directory(cache.to_string_lossy().as_ref())
        .build();

    let context = WebContext::with_website_data_manager(&data_manager);
    if let Some(cookies) = context.cookie_manager() {
        let cookie_path = base.join("cookies.sqlite");
        use webkit2gtk::{CookieManagerExt, CookiePersistentStorage};
        cookies.set_persistent_storage(
            cookie_path.to_string_lossy().as_ref(),
            CookiePersistentStorage::Sqlite,
        );
    }
    context
}

fn configure_settings(webview: &WebView, inspector: bool) {
    let Some(settings) = WebViewExt::settings(webview) else {
        return;
    };
    settings.set_enable_javascript(true);
    settings.set_javascript_can_open_windows_automatically(false);
    settings.set_enable_developer_extras(inspector);
    settings.set_enable_smooth_scrolling(true);
    settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Always);
    settings.set_enable_back_forward_navigation_gestures(false);
}

fn wire_navigation(webview: &WebView, target_url: &str) {
    let app_url = target_url.to_string();
    webview.connect_decide_policy(move |_wv, decision, decision_type| {
        if decision_type != PolicyDecisionType::NavigationAction
            && decision_type != PolicyDecisionType::NewWindowAction
        {
            return false;
        }
        let Ok(nav) = decision.clone().downcast::<NavigationPolicyDecision>() else {
            return false;
        };
        let Some(action) = nav.navigation_action() else {
            return false;
        };
        let Some(req) = action.request() else {
            return false;
        };
        let Some(uri) = req.uri() else {
            return false;
        };
        let is_new_window = decision_type == PolicyDecisionType::NewWindowAction;
        match classify_navigation(uri.as_str(), &app_url, !is_new_window) {
            NavigationDecision::AllowInApp if !is_new_window => false,
            NavigationDecision::AllowInApp | NavigationDecision::OpenExternal => {
                open_external(uri.as_str());
                decision.ignore();
                true
            }
            NavigationDecision::Deny => {
                decision.ignore();
                true
            }
        }
    });

    webview.connect_create(|_wv, action| {
        if let Some(req) = action.request()
            && let Some(uri) = req.uri()
        {
            open_external(uri.as_str());
        }
        None
    });

    let perm_url = target_url.to_string();
    webview.connect_permission_request(move |wv, req| {
        let current = wv.uri().map(|u| u.to_string()).unwrap_or_default();
        if is_trusted_origin(&current, &perm_url) {
            req.allow();
        } else {
            req.deny();
        }
        true
    });

    let retry_url = target_url.to_string();
    webview.connect_load_failed(move |wv, _event, failed_uri, err| {
        let is_cancelled = err.matches(NetworkError::Cancelled);
        if !should_show_offline_page(failed_uri, &retry_url, is_cancelled) {
            return false;
        }
        let html = offline_html(&retry_url, &err.to_string());
        wv.load_alternate_html(&html, &retry_url, Some(&retry_url));
        true
    });

    let crashes = Rc::new(RefCell::new(CrashTracker::default()));
    let recover_url = target_url.to_string();
    let crashes_term = Rc::clone(&crashes);
    webview.connect_web_process_terminated(move |wv, _reason| {
        if crashes_term.borrow_mut().record_and_should_reload(Instant::now()) {
            wv.load_uri(&recover_url);
        } else {
            let html = crash_html(&recover_url);
            wv.load_alternate_html(&html, &recover_url, Some(&recover_url));
        }
    });

    // Reset crash backoff once a page finishes loading normally.
    webview.connect_load_changed(move |_wv, event| {
        if matches!(event, LoadEvent::Finished) {
            crashes.borrow_mut().reset();
        }
    });
}

fn wire_shortcuts(
    window: &gtk::ApplicationWindow,
    webview: &WebView,
    app: &gtk::Application,
    inspector: bool,
) {
    let wv = webview.clone();
    let app = app.clone();
    window.connect_key_press_event(move |_win, event| {
        let key = event.keyval();
        let state = event.state();
        let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
        let shift = state.contains(gdk::ModifierType::SHIFT_MASK);

        if key == gdk::keys::constants::F5
            || (ctrl && (key == gdk::keys::constants::r || key == gdk::keys::constants::R))
        {
            if shift {
                wv.reload_bypass_cache();
            } else {
                wv.reload();
            }
            return glib::Propagation::Stop;
        }
        if ctrl
            && (key == gdk::keys::constants::plus
                || key == gdk::keys::constants::equal
                || key == gdk::keys::constants::KP_Add)
        {
            wv.set_zoom_level((wv.zoom_level() + 0.1).min(3.0));
            return glib::Propagation::Stop;
        }
        if ctrl
            && (key == gdk::keys::constants::minus || key == gdk::keys::constants::KP_Subtract)
        {
            wv.set_zoom_level((wv.zoom_level() - 0.1).max(0.5));
            return glib::Propagation::Stop;
        }
        if ctrl && (key == gdk::keys::constants::_0 || key == gdk::keys::constants::KP_0) {
            wv.set_zoom_level(1.0);
            return glib::Propagation::Stop;
        }
        if inspector
            && (key == gdk::keys::constants::F12
                || (ctrl && shift && key == gdk::keys::constants::I))
        {
            if let Some(insp) = wv.inspector() {
                insp.show();
            }
            return glib::Propagation::Stop;
        }
        if ctrl && (key == gdk::keys::constants::q || key == gdk::keys::constants::Q) {
            app.quit();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
}

fn open_external(uri: &str) {
    if !(uri.starts_with("http://") || uri.starts_with("https://")) {
        return;
    }
    if gio::AppInfo::launch_default_for_uri(uri, gio::AppLaunchContext::NONE).is_err() {
        let _ = process::Command::new("xdg-open").arg(uri).spawn();
    }
}
