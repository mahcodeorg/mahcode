//! `mahcode-app [--url <daemon>] [--fixtures <dir>] [--bot <name>]`, plus Rune's headless flags
//! (`--snap`, `--tree`, `--script`, `--size`, `--theme`); `--gallery` shows the components.

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::app_prefs::SettingsSection;
use mahcode_app::model::overview::worker;
use mahcode_app::model::sidebar::worker as sidebar_worker;
use mahcode_app::model::socket::Socket;
use mahcode_app::model::source::Source;
use mahcode_app::model::store;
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

    let (send, requests) = mpsc::channel();
    let mut state = State::new(source.name(), send);
    let mut saved = None;
    let daemon = match &source {
        Source::Daemon(client) => Some(client.base().to_owned()),
        Source::Fixtures(_) => None,
    };
    if let (Some(url), false) = (&daemon, headless) {
        state.marks_read = true;
        saved = store::path(url);
        if let Some(path) = &saved {
            state.restore(store::load(path));
            state.persists = true;
        }
    }
    let mut app_spec = spec("mahcode", ui::view);
    app_spec.poll = Some(ui::poll);
    let app = App::new(app_spec).chrome(rune::Chrome {
        drag_regions: true,
        ..rune::Chrome::DEFAULT
    });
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
    let (pic_tx, pic_rx) = mpsc::channel();
    state.pictures.connect(pic_tx.clone());
    if matches!(source, Source::Fixtures(_)) {
        state.pictures.connect_fixtures(source.clone());
    }
    if let Some(url) = &daemon {
        if settings {
            state.open_app_settings(settings_section);
        }
        let handle = app.handle();
        let socket = Socket::start(url, move |incoming| {
            handle.update(move |state: &mut State, _| state.live(incoming));
        });
        match socket {
            Ok(socket) => state.link = Some(Box::new(move |command| socket.send(command))),
            Err(error) => eprintln!("no live connection: {error}"),
        }
    }

    let (command, commands) = mpsc::channel();
    state.overview.connect(command);
    let (ctx_tx, ctx_rx) = mpsc::channel();
    state.overview.connect_context(ctx_tx);
    let (pref_tx, pref_rx) = mpsc::channel();
    state.preferences.connect(pref_tx);
    // Saved responses and an asked-for chat are read before the first frame, so a headless
    // snapshot shows them.
    if daemon.is_none() || bot.is_some() {
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        if let Some(wanted) = &bot {
            let id = state
                .bots
                .iter()
                .find(|b| &b.name == wanted || &b.id == wanted)
                .map(|b| b.id.clone());
            if let Some(id) = id {
                state.select(&id);
            }
        }
        loader::serve_pending(&mut state, &requests, &source);
        if matches!(source, Source::Fixtures(_)) {
            sidebar_worker::fetch_all_sync(&source, |want, result| {
                state.apply_sidebar(&want, result);
            });
        }
        if matches!(source, Source::Fixtures(_))
            && let Some(id) = state.selected.clone()
        {
            state.overview_shown(&id);
            ui::overview::serve_pending(&mut state, &commands, &source);
            if let Some(session_id) = state.chat_id() {
                let messages = state
                    .chats
                    .get(&session_id)
                    .map(|c| c.transcript.messages.clone())
                    .unwrap_or_default();
                state.pictures.preload_fixtures(&session_id, &messages);
            }
        }
    } else {
        state.retry();
    }

    if settings {
        state.open_app_settings(settings_section);
        if daemon.is_none() {
            loader::serve_pending(&mut state, &requests, &source);
        }
    }
    let handle = app.handle();
    let (panel, overview_source) = (app.handle(), source.clone());
    let (prefs_handle, prefs_source) = (app.handle(), source.clone());
    let (ctx_handle, ctx_source) = (app.handle(), source.clone());
    std::thread::spawn(move || {
        mahcode_app::model::context::run(ctx_source, ctx_rx, move |stamped| {
            ctx_handle.update(move |state: &mut State, _| {
                state.apply_context_reply(stamped.generation, stamped.reply);
            });
        });
    });
    std::thread::spawn(move || {
        mahcode_app::model::settings::worker::run(prefs_source, pref_rx, move |reply| {
            prefs_handle.update(move |state: &mut State, _| state.apply_preferences(reply));
        });
    });
    std::thread::spawn(move || {
        worker::run(overview_source, commands, move |message| {
            panel.update(move |state: &mut State, _| state.apply_overview(message));
        });
    });
    let (sidebar_handle, sidebar_source) = (app.handle(), source.clone());
    let (pic_worker_handle, pic_source) = (app.handle(), source.clone());
    std::thread::spawn(move || {
        mahcode_app::model::pictures::run(pic_source, pic_rx, pic_tx, move |batch| {
            pic_worker_handle.update(move |state: &mut State, _| {
                state.pictures.apply_batch(batch);
            });
        });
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
    if let Source::Daemon(client) = &source {
        let (up_tx, up_rx) = mpsc::channel();
        state.connect_uploads(up_tx);
        let up_client = client.clone();
        let up_handle = app.handle();
        std::thread::spawn(move || {
            mahcode_app::model::uploads::run(up_client, up_rx, move |ev| {
                up_handle.update(move |state: &mut State, tx| {
                    state.apply_upload_with_tx(ev, Some(tx));
                });
            });
        });
    }
    let (sidebar_send, sidebar_commands) = mpsc::channel();
    state.sidebar.connect(sidebar_send.clone());
    let _ = sidebar_send.send(sidebar_worker::Command::RefreshAll);
    std::thread::spawn(move || {
        sidebar_worker::run(
            sidebar_source,
            sidebar_commands,
            sidebar_send,
            sidebar_worker::POLL,
            move |message| {
                sidebar_handle.update(move |state: &mut State, _| {
                    state.apply_sidebar(&message.want, message.result);
                });
            },
        );
    });
    std::thread::spawn(move || {
        loader::run(source, requests, saved, move |reply| {
            handle.update(move |state: &mut State, _| state.apply(reply));
        });
    });
    app.init(move || state).app_id("mahcode-app").run();
}
