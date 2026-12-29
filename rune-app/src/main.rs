//! `mahcode-app [--url <daemon>] [--fixtures <dir>] [--bot <name>]`, plus Rune's headless flags
//! (`--snap`, `--tree`, `--script`, `--size`, `--theme`); `--gallery` shows the components.

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::connection::{self, StartOptions};
use mahcode_app::model::api::Client;
use mahcode_app::model::app_prefs::SettingsSection;
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, State, gallery};
use rune::{App, AppSpec, Cx, El};

const DEFAULT_URL: &str = "http://127.0.0.1:4040";

struct Options {
    source: Source,
    bot: Option<String>,
    settings: bool,
    settings_section: Option<SettingsSection>,
}

fn parse_settings_section(name: &str) -> Option<SettingsSection> {
    match name.trim().to_ascii_lowercase().as_str() {
        "general" => Some(SettingsSection::General),
        "appearance" => Some(SettingsSection::Appearance),
        "keyboard" => Some(SettingsSection::Keyboard),
        "models" => Some(SettingsSection::Models),
        "utility" => Some(SettingsSection::Utility),
        "speech" => Some(SettingsSection::Speech),
        "permissions" => Some(SettingsSection::Permissions),
        "automations" => Some(SettingsSection::Automations),
        "mcp" => Some(SettingsSection::Mcp),
        "telegram" => Some(SettingsSection::Telegram),
        "server" => Some(SettingsSection::Server),
        "devices" => Some(SettingsSection::Devices),
        "quota" => Some(SettingsSection::Quota),
        "about" => Some(SettingsSection::About),
        _ => None,
    }
}

fn options(args: &[String], env_url: Option<String>) -> Options {
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let source = match value("--fixtures") {
        Some(dir) => Source::Fixtures(PathBuf::from(dir)),
        None => {
            let url = value("--url")
                .or(env_url)
                .unwrap_or_else(|| DEFAULT_URL.into());
            Source::Daemon(Client::new(&url))
        }
    };
    let settings_section = value("--settings-section").and_then(|s| parse_settings_section(&s));
    Options {
        source,
        bot: value("--bot"),
        settings: settings_section.is_some() || args.iter().any(|a| a == "--settings"),
        settings_section,
    }
}

fn spec<S: 'static>(title: &'static str, view: fn(&S, &mut Cx<S>) -> El) -> AppSpec<S> {
    let mut spec = AppSpec::without_init(title, (1200.0, 820.0), view);
    spec.min_size = Some((360.0, 480.0));
    spec
}

fn main() {
    // Scrolled content moves by whole pixels, as in a browser: between two pixels, thin card borders
    // flicker on an ordinary screen. Macs have fine enough screens to glide.
    if cfg!(not(target_os = "macos")) && std::env::var_os("RUNE_SCROLL_PIXEL_SNAP").is_none() {
        // SAFETY: nothing else runs yet; Rune reads the variable later.
        unsafe { std::env::set_var("RUNE_SCROLL_PIXEL_SNAP", "1") };
    }
    let args = rune::extra_args();
    if args.iter().any(|a| a == "--gallery") {
        App::new(spec("mahcode gallery", gallery::view))
            .init(gallery::Gallery::new)
            .app_id("mahcode-app-gallery")
            .run();
        return;
    }
    if args.iter().any(|a| a == "--diffs") {
        App::new(spec("mahcode diffs", gallery::diffs::standalone_view))
            .init(gallery::diffs::DiffsSamples::new)
            .app_id("mahcode-app-diffs")
            .run();
        return;
    }
    let Options {
        source,
        bot,
        settings,
        settings_section,
    } = options(args, std::env::var("MAHCODE_URL").ok());
    // Without a window nobody is looking: nothing is marked read and nothing is kept.
    // Not from `args`: Rune takes its own flags out of them.
    let headless = rune::is_headless();

    let (send, _unused_rx) = mpsc::channel();
    let mut state = State::new(source.name(), send);

    let mut app_spec = spec("mahcode", ui::view);
    app_spec.poll = Some(ui::poll);
    let app = App::new(app_spec).chrome(rune::Chrome {
        drag_regions: true,
        ..rune::Chrome::DEFAULT
    });

    // Local-only wake hooks and image preparation live for the whole app lifetime.
    let diff_handle = app.handle();
    state.diff_ui.connect_wake(move || {
        diff_handle.update(|state: &mut State, _| {
            state.diff_ui.cache.borrow_mut().drain();
        });
    });
    let pic_handle = app.handle();
    state.pictures.connect_wake(move || {
        pic_handle.update(|_: &mut State, _| {});
    });
    let thumb_handle = app.handle();
    state.composer_thumbs.connect_wake(move || {
        thumb_handle.update(|_: &mut State, _| {});
    });
    let (prep_tx, prep_rx) = mpsc::channel();
    state.connect_prepare(prep_tx);
    let prep_handle = app.handle();
    std::thread::spawn(move || {
        mahcode_app::model::composer_prepare::run(prep_rx, move |ev| {
            prep_handle.update(move |state: &mut State, _| {
                state.apply_prepare(ev);
            });
        });
    });

    let conn = connection::start_with_options(
        app.handle(),
        &mut state,
        source,
        None,
        0,
        StartOptions {
            bot,
            settings,
            settings_section,
            headless,
        },
    );
    state.connection = Some(conn);

    app.init(move || state).app_id("mahcode-app").run();
}
