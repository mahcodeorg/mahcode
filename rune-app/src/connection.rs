//! Per-server connection lifecycle: owns the WebSocket handle and every worker channel sender.
//!
//! Dropping [`Connection`] stops the socket and every worker loop so nothing from the old server
//! can keep polling or deliver late replies into the new connection's state.

use std::sync::mpsc::{self, Sender};
use std::sync::Arc;

use rune::AppHandle;

use crate::loader;
use crate::model::app_prefs::SettingsSection;
use crate::model::context;
use crate::model::overview::worker as overview_worker;
use crate::model::pictures;
use crate::model::servers::Server;
use crate::model::settings::types as settings_types;
use crate::model::settings::worker as settings_worker;
use crate::model::sidebar::worker as sidebar_worker;
use crate::model::socket::Socket;
use crate::model::source::Source;
use crate::model::store;
use crate::model::uploads;
use crate::ui::{self, Request, State};

/// Optional startup actions used by `main.rs` for CLI flags and fixture snapshots.
#[derive(Default)]
pub struct StartOptions {
    pub bot: Option<String>,
    pub settings: bool,
    pub settings_section: Option<SettingsSection>,
    pub headless: bool,
}

/// Active per-server connection. Dropping it stops the socket and all worker threads.
pub struct Connection {
    socket: Option<Arc<Socket>>,
    requests_tx: Option<Sender<Request>>,
    overview_tx: Option<Sender<overview_worker::Command>>,
    context_tx: Option<Sender<context::StampedContextCommand>>,
    prefs_tx: Option<Sender<settings_types::StampedCommand>>,
    sidebar_tx: Option<Sender<sidebar_worker::Command>>,
    pictures_tx: Option<Sender<pictures::Command>>,
    uploads_tx: Option<Sender<uploads::UploadCommand>>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        // Explicit Stop wakes workers that keep a clone of their own sender for Done messages.
        if let Some(tx) = self.sidebar_tx.take() {
            let _ = tx.send(sidebar_worker::Command::Stop);
        }
        if let Some(tx) = self.pictures_tx.take() {
            let _ = tx.send(pictures::Command::Stop);
        }
        if let Some(tx) = self.uploads_tx.take() {
            let _ = tx.send(uploads::UploadCommand::Stop);
        }
        self.requests_tx.take();
        self.overview_tx.take();
        self.context_tx.take();
        self.prefs_tx.take();
        self.socket.take();
    }
}

/// Starts all workers and the live socket for `source` tagged with `generation`.
/// Every `handle.update` checks `state.generation == generation` before mutating state.
pub fn start(
    handle: AppHandle<State>,
    state: &mut State,
    source: Source,
    server: Option<&Server>,
    generation: u64,
) -> Connection {
    start_with_options(
        handle,
        state,
        source,
        server,
        generation,
        StartOptions {
            headless: rune::is_headless(),
            ..StartOptions::default()
        },
    )
}

/// Starts a connection with optional CLI startup flags (`--bot`, `--settings`, headless mode).
pub fn start_with_options(
    handle: AppHandle<State>,
    state: &mut State,
    source: Source,
    server: Option<&Server>,
    generation: u64,
    opts: StartOptions,
) -> Connection {
    state.generation = generation;
    state.source_name = server
        .map(|s| s.name.clone())
        .unwrap_or_else(|| source.name());

    let (requests_tx, requests_rx) = mpsc::channel();
    state.set_requests(requests_tx.clone());

    let mut saved = None;
    let daemon = match &source {
        Source::Daemon(client) => Some((client.base().to_owned(), client.token().cloned())),
        Source::Fixtures(_) => None,
    };

    if let (Some((url, _)), false) = (&daemon, opts.headless) {
        state.marks_read = true;
        saved = store::path(url);
        if let Some(path) = &saved {
            state.restore(store::load(path));
            state.persists = true;
        }
    } else {
        state.marks_read = false;
        state.persists = false;
    }

    let (pic_tx, pic_rx) = mpsc::channel();
    state.pictures.connect(pic_tx.clone());
    if matches!(source, Source::Fixtures(_)) {
        state.pictures.connect_fixtures(source.clone());
    }

    let mut socket_arc = None;
    state.link = None;
    if let Some((url, token)) = &daemon {
        if opts.settings {
            state.open_app_settings(opts.settings_section);
        }
        let ws_handle = handle.clone();
        let socket = Socket::start_with_token(url, token.clone(), move |incoming| {
            ws_handle.update(move |state: &mut State, _| {
                if state.generation == generation {
                    state.live(incoming);
                }
            });
        });
        match socket {
            Ok(socket) => {
                let socket = Arc::new(socket);
                let weak = Arc::downgrade(&socket);
                state.link = Some(Box::new(move |command| {
                    if let Some(s) = weak.upgrade() {
                        s.send(command);
                    }
                }));
                socket_arc = Some(socket);
            }
            Err(error) => eprintln!("no live connection: {error}"),
        }
    }

    let (overview_tx, overview_rx) = mpsc::channel();
    state.overview.connect(overview_tx.clone());
    let (ctx_tx, ctx_rx) = mpsc::channel();
    state.overview.connect_context(ctx_tx.clone());
    let (pref_tx, pref_rx) = mpsc::channel();
    state.preferences.connect(pref_tx.clone());

    // Saved responses and an asked-for chat are read before the first frame, so a headless
    // snapshot shows them.
    if daemon.is_none() || opts.bot.is_some() {
        state.retry();
        loader::serve_pending(state, &requests_rx, &source);
        if let Some(wanted) = &opts.bot {
            let id = state
                .bots
                .iter()
                .find(|b| &b.name == wanted || &b.id == wanted)
                .map(|b| b.id.clone());
            if let Some(id) = id {
                state.select(&id);
            }
        }
        loader::serve_pending(state, &requests_rx, &source);
        if matches!(source, Source::Fixtures(_)) {
            sidebar_worker::fetch_all_sync(&source, |want, result| {
                state.apply_sidebar(&want, result);
            });
        }
        if matches!(source, Source::Fixtures(_))
            && let Some(id) = state.selected.clone()
        {
            state.overview_shown(&id);
            ui::overview::serve_pending(state, &overview_rx, &source);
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

    if opts.settings {
        state.open_app_settings(opts.settings_section);
        if daemon.is_none() {
            loader::serve_pending(state, &requests_rx, &source);
        }
    }

    let ctx_handle = handle.clone();
    let ctx_source = source.clone();
    std::thread::spawn(move || {
        context::run(ctx_source, ctx_rx, move |stamped| {
            ctx_handle.update(move |state: &mut State, _| {
                if state.generation == generation {
                    state.apply_context_reply(stamped.generation, stamped.reply);
                }
            });
        });
    });

    let prefs_handle = handle.clone();
    let prefs_source = source.clone();
    std::thread::spawn(move || {
        settings_worker::run(prefs_source, pref_rx, move |reply| {
            prefs_handle.update(move |state: &mut State, _| {
                if state.generation == generation {
                    state.apply_preferences(reply);
                }
            });
        });
    });

    let overview_handle = handle.clone();
    let overview_source = source.clone();
    std::thread::spawn(move || {
        overview_worker::run(overview_source, overview_rx, move |message| {
            overview_handle.update(move |state: &mut State, _| {
                if state.generation == generation {
                    state.apply_overview(message);
                }
            });
        });
    });

    let pic_worker_handle = handle.clone();
    let pic_source = source.clone();
    let pic_tx_worker = pic_tx.clone();
    std::thread::spawn(move || {
        pictures::run(pic_source, pic_rx, pic_tx_worker, move |batch| {
            pic_worker_handle.update(move |state: &mut State, _| {
                if state.generation == generation {
                    state.pictures.apply_batch(batch);
                }
            });
        });
    });

    let uploads_tx = if let Source::Daemon(client) = &source {
        let (up_tx, up_rx) = mpsc::channel();
        state.connect_uploads(up_tx.clone());
        let up_client = client.clone();
        let up_handle = handle.clone();
        std::thread::spawn(move || {
            uploads::run(up_client, up_rx, move |ev| {
                up_handle.update(move |state: &mut State, tx| {
                    if state.generation == generation {
                        state.apply_upload_with_tx(ev, Some(tx));
                    }
                });
            });
        });
        Some(up_tx)
    } else {
        state.clear_uploads();
        None
    };

    let (sidebar_tx, sidebar_rx) = mpsc::channel();
    state.sidebar.connect(sidebar_tx.clone());
    let _ = sidebar_tx.send(sidebar_worker::Command::RefreshAll);
    let sidebar_handle = handle.clone();
    let sidebar_source = source.clone();
    let sidebar_tx_worker = sidebar_tx.clone();
    std::thread::spawn(move || {
        sidebar_worker::run(
            sidebar_source,
            sidebar_rx,
            sidebar_tx_worker,
            sidebar_worker::POLL,
            move |message| {
                sidebar_handle.update(move |state: &mut State, _| {
                    if state.generation == generation {
                        state.apply_sidebar(&message.want, message.result);
                    }
                });
            },
        );
    });

    let loader_handle = handle;
    std::thread::spawn(move || {
        loader::run(source, requests_rx, saved, move |reply| {
            loader_handle.update(move |state: &mut State, _| {
                if state.generation == generation {
                    state.apply(reply);
                }
            });
        });
    });

    Connection {
        socket: socket_arc,
        requests_tx: Some(requests_tx),
        overview_tx: Some(overview_tx),
        context_tx: Some(ctx_tx),
        prefs_tx: Some(pref_tx),
        sidebar_tx: Some(sidebar_tx),
        pictures_tx: Some(pic_tx),
        uploads_tx,
    }
}
