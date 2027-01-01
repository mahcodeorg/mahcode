//! Shared application entry point for desktop, iOS, and Android (`cdylib`).

use std::path::PathBuf;
use std::sync::{Arc, mpsc};

use crate::connection::{self, StartOptions};
use crate::model::api::Client;
use crate::model::app_id;
use crate::model::app_prefs::SettingsSection;
use crate::model::servers::{self, KeychainVault, MemoryVault, Server, ServerList, TokenVault};
use crate::model::source::Source;
use crate::ui::{self, State, gallery};
use rune::{App, AppSpec, Cx, El};

struct Options {
    source: Source,
    server: Option<Server>,
    active_server_id: Option<String>,
    servers: ServerList,
    servers_path: Option<PathBuf>,
    token_vault: Arc<dyn TokenVault>,
    bot: Option<String>,
    open_session: Option<String>,
    settings: bool,
    settings_section: Option<SettingsSection>,
    page_memories: bool,
    memories_tab: Option<ui::memories::MemorySubTab>,
    memories_add: bool,
}

fn parse_settings_section(name: &str) -> Option<SettingsSection> {
    match name.trim().to_ascii_lowercase().as_str() {
        "general" => Some(SettingsSection::General),
        "appearance" => Some(SettingsSection::Appearance),
        "notifications" => Some(SettingsSection::Notifications),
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

/// Whether `os` (as in `std::env::consts::OS`) is a phone or tablet system.
pub fn is_phone_os(os: &str) -> bool {
    matches!(os, "android" | "ios")
}

/// On a phone, `127.0.0.1:4040` has no local daemon, so first start shows the welcome screen
/// and opens pairing when no non-local server has been configured yet.
pub fn should_open_pairing_on_start(is_phone: bool, server_list: &ServerList) -> bool {
    is_phone
        && server_list
            .servers
            .iter()
            .all(|s| s.id == servers::DEFAULT_SERVER_ID)
}

fn options(args: &[String], env_url: Option<String>, headless: bool) -> Options {
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let servers_path = if headless { None } else { servers::path() };
    if value("--fixtures").is_none()
        && let Some(path) = servers_path.as_deref()
    {
        crate::legacy_servers::import(path);
    }
    let server_list = servers_path
        .as_deref()
        .map(servers::load)
        .unwrap_or_default();
    let token_vault: Arc<dyn TokenVault> = if headless {
        Arc::new(MemoryVault::new())
    } else {
        Arc::new(KeychainVault::system())
    };
    let url_override = value("--url").or(env_url);
    let (source, server, active_server_id) = match value("--fixtures") {
        Some(dir) => (Source::Fixtures(PathBuf::from(dir)), None, None),
        None => {
            if let Some(url) = url_override {
                let normalized = servers::normalize_base_url(&url);
                let ephemeral = Server {
                    id: String::new(),
                    name: servers::host_label(&normalized),
                    base_url: normalized.clone(),
                    has_token: false,
                    remember_token: false,
                    extra: Default::default(),
                };
                (
                    Source::Daemon(Client::new(&normalized)),
                    Some(ephemeral),
                    None,
                )
            } else {
                let selected = server_list
                    .selected_server()
                    .cloned()
                    .unwrap_or_else(Server::local);
                let id = selected.id.clone();
                // Its token is added below, where the keychain can be read in the background.
                let client = Client::new(&selected.base_url);
                (Source::Daemon(client), Some(selected), Some(id))
            }
        }
    };
    let settings_section = value("--settings-section").and_then(|s| parse_settings_section(&s));
    let page_memories = value("--page").is_some_and(|p| p.eq_ignore_ascii_case("memories"));
    let memories_tab =
        value("--memories-tab").and_then(|t| match t.to_ascii_lowercase().as_str() {
            "reflection" => Some(ui::memories::MemorySubTab::Reflection),
            "memories" => Some(ui::memories::MemorySubTab::Memories),
            _ => None,
        });
    let memories_add = args.iter().any(|a| a == "--memories-add");
    Options {
        source,
        server,
        active_server_id,
        servers: server_list,
        servers_path,
        token_vault,
        bot: value("--bot"),
        open_session: value("--open-session"),
        settings: settings_section.is_some() || args.iter().any(|a| a == "--settings"),
        settings_section,
        page_memories,
        memories_tab,
        memories_add,
    }
}

fn spec<S: 'static>(title: &'static str, view: fn(&S, &mut Cx<S>) -> El) -> AppSpec<S> {
    let mut spec = AppSpec::without_init(title, (1200.0, 820.0), view);
    spec.min_size = Some((360.0, 480.0));
    spec
}

/// Notifications of the phone and Mac apps. Before the app has launched, so that the tap
/// which started it is heard.
#[cfg(any(target_os = "ios", target_os = "macos"))]
fn start_push(state: &mut State, handle: rune::AppHandle<State>) {
    use crate::model::push::{PUSH_FILE, worker};

    let Some(updater) = state.updater.clone() else {
        return;
    };
    let path = state
        .servers_path
        .as_deref()
        .map(|p| p.with_file_name(PUSH_FILE));
    let native = Arc::new(ui::push_apple::AppleNative::new(updater));
    let vault = Arc::clone(&state.token_vault);
    let tx = state.connect_push(native, vault, path, move |outcome| {
        handle.update(move |state: &mut State, _| {
            if matches!(outcome, worker::Outcome::Tap { .. }) {
                #[cfg(target_os = "macos")]
                rune_notify::bring_to_front();
            }
            state.apply_push(outcome);
        });
    });
    ui::push_apple::listen_for_taps(move |fields| {
        if let Some(target) = crate::model::push::parse_tap(&fields) {
            let _ = tx.send(worker::Command::Tap(target));
        }
    });
}

/// Starts the Rune UI application.
pub fn run() {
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
    // Without a window nobody is looking: nothing is marked read and nothing is kept.
    // Not from `args`: Rune takes its own flags out of them.
    let headless = rune::is_headless();
    let Options {
        source,
        server,
        active_server_id,
        servers,
        servers_path,
        token_vault,
        bot,
        open_session,
        settings,
        settings_section,
        page_memories,
        memories_tab,
        memories_add,
    } = options(args, std::env::var("MAHCODE_URL").ok(), headless);

    let (send, _unused_rx) = mpsc::channel();
    let mut state = State::new(source.name(), send);
    state.headless = headless;
    let open_pairing =
        !headless && should_open_pairing_on_start(is_phone_os(std::env::consts::OS), &servers);
    state.servers = servers;
    state.servers_path = servers_path;
    state.active_server_id = active_server_id;
    state.token_vault = token_vault;

    let mut app_spec = spec(app_id::display_name(), ui::view);
    app_spec.poll = Some(ui::poll);
    let app = App::new(app_spec).chrome(rune::Chrome {
        drag_regions: true,
        ..rune::Chrome::DEFAULT
    });
    state.updater = Some(connection::Updater::from_handle(app.handle()));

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
        crate::model::composer_prepare::run(prep_rx, move |ev| {
            prep_handle.update(move |state: &mut State, _| {
                state.apply_prepare(ev);
            });
        });
    });

    if !headless {
        let probe_handle = app.handle();
        state.probe_worker = Some(crate::model::probes::ProbeWorker::start(
            move |id, result| {
                probe_handle.update(move |state: &mut State, _| {
                    state.apply_probe(id, result);
                });
            },
        ));
        state.sync_probes();
    }

    let saved_server = server.clone().filter(|_| state.active_server_id.is_some());
    let source = match &saved_server {
        Some(server) => Source::Daemon(state.client_for(server)),
        None => source,
    };
    let conn = connection::start_with_options(
        app.handle(),
        &mut state,
        source,
        server.as_ref(),
        0,
        StartOptions {
            bot,
            open_session,
            settings,
            settings_section,
            headless,
            reconnect: false,
        },
    );
    state.connection = Some(conn);
    if page_memories {
        state.open_memories_page();
        if let Some(tab) = memories_tab {
            state.set_memories_sub_tab(tab);
        }
        if memories_add {
            state.memories.adding = true;
        }
    }
    if let Some(server) = &saved_server {
        state.fetch_active_token(server);
    }
    if open_pairing {
        state.open_pairing(None);
    }

    if let Some(pos) = args.iter().position(|a| a == "--font-size")
        && args.get(pos + 1).is_some_and(|v| v == "large")
    {
        state.app_prefs.font_size = crate::model::app_prefs::FontSizePref::Large;
    }
    if args.iter().any(|a| a == "--automations") {
        ui::automations::open_automations_page(&mut state);
    } else if let Some(pos) = args.iter().position(|a| a == "--automations-detail")
        && let Some(id) = args.get(pos + 1)
    {
        ui::automations::open_automations_page(&mut state);
        ui::automations::actions::navigate(
            &mut state,
            ui::automations::AutomationRoute::Detail { id: id.clone() },
        );
    } else if args.iter().any(|a| a == "--automations-editor") {
        ui::automations::open_automations_page(&mut state);
        ui::automations::actions::navigate(
            &mut state,
            ui::automations::AutomationRoute::New { from: None },
        );
    }

    #[cfg(target_os = "ios")]
    {
        state.qr_scanner = Some(Arc::new(ui::qr_scanner_ios::IosScanner));
    }

    #[cfg(any(target_os = "ios", target_os = "macos"))]
    if !headless {
        start_push(&mut state, app.handle());
    }

    // State already holds the saved servers when Rune drains its cold-launch URL inbox.
    app.on_open_url(|state, url, _| {
        let handled = state.open_pairing_url(url);
        #[cfg(target_os = "macos")]
        if handled && !state.headless {
            rune_notify::bring_to_front();
        }
        let _ = handled;
    })
    .on_remote_notification_token(|state: &mut State, token, _| state.push_token(token))
    .init(move || state)
    .app_id(app_id::app_id())
    .run();
}
