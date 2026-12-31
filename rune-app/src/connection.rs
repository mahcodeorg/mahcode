//! Per-server connection lifecycle: owns the WebSocket handle and every worker channel sender.
//!
//! Dropping [`Connection`] stops the socket and every worker loop so nothing from the old server
//! can keep polling or deliver late replies into the new connection's state.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};

use rune::{AppHandle, Tx};

use crate::loader;
use crate::model::actions;
use crate::model::app_prefs::SettingsSection;
use crate::model::auth::AuthGate;
use crate::model::context;
use crate::model::onboarding::{draft as setup_draft, worker as setup_worker};
use crate::model::overview::worker as overview_worker;
use crate::model::pictures;
use crate::model::relay::RelayChannel;
use crate::model::servers::Server;
use crate::model::settings::types as settings_types;
use crate::model::settings::worker as settings_worker;
use crate::model::sidebar::worker as sidebar_worker;
use crate::model::socket::Socket;
use crate::model::source::Source;
use crate::model::store;
use crate::model::uploads;
use crate::ui::{self, Request, State};

/// Queues a mutation onto the UI state (backed by [`AppHandle`] in the app, or a channel in tests).
type UpdateFn = Box<dyn FnOnce(&mut State, Option<&mut Tx>) + Send>;
type UpdateIfFn = Box<dyn FnOnce(&mut State, Option<&mut Tx>) -> bool + Send>;

#[derive(Clone)]
pub struct Updater {
    apply: Arc<dyn Fn(UpdateFn) + Send + Sync>,
    apply_if: Arc<dyn Fn(UpdateIfFn) + Send + Sync>,
}

impl Updater {
    pub fn from_handle(handle: AppHandle<State>) -> Self {
        let h_if = handle.clone();
        Self {
            apply: Arc::new(move |f| {
                handle.update(move |state: &mut State, tx| f(state, Some(tx)));
            }),
            apply_if: Arc::new(move |f| {
                h_if.update_if(move |state: &mut State, tx| f(state, Some(tx)));
            }),
        }
    }

    pub fn from_fn(f: impl Fn(UpdateFn) + Send + Sync + 'static) -> Self {
        let apply = Arc::new(f);
        let apply_if_inner = Arc::clone(&apply);
        Self {
            apply,
            apply_if: Arc::new(move |cond| {
                apply_if_inner(Box::new(move |state, tx| {
                    let _ = cond(state, tx);
                }));
            }),
        }
    }

    pub fn update(&self, f: impl FnOnce(&mut State, Option<&mut Tx>) + Send + 'static) {
        (self.apply)(Box::new(f));
    }

    pub fn update_if(&self, f: impl FnOnce(&mut State, Option<&mut Tx>) -> bool + Send + 'static) {
        (self.apply_if)(Box::new(f));
    }
}

/// Optional startup actions used by `main.rs` for CLI flags and fixture snapshots.
#[derive(Default)]
pub struct StartOptions {
    pub bot: Option<String>,
    /// A session to open over the bot's chat at start (snapshots of a worker session).
    pub open_session: Option<String>,
    pub settings: bool,
    pub settings_section: Option<SettingsSection>,
    pub headless: bool,
    /// Reconnecting to the same server: keep in-memory drafts, outbox and attachments.
    pub reconnect: bool,
}

/// Active per-server connection. Dropping it stops the socket and all worker threads.
pub struct Connection {
    relay_channel: Option<Arc<RelayChannel>>,
    gate: Option<Arc<AuthGate>>,
    stop_loader: Arc<AtomicBool>,
    socket: Option<Arc<Socket>>,
    requests_tx: Option<Sender<Request>>,
    overview_tx: Option<Sender<overview_worker::Command>>,
    context_tx: Option<Sender<context::StampedContextCommand>>,
    prefs_tx: Option<Sender<settings_types::StampedCommand>>,
    sidebar_tx: Option<Sender<sidebar_worker::Command>>,
    pictures_tx: Option<Sender<pictures::Command>>,
    uploads_tx: Option<Sender<uploads::UploadCommand>>,
}

impl Connection {
    /// A second client on the connected relay channel.
    pub(crate) fn relay_client(&self, base: &str) -> Option<crate::model::api::Client> {
        Some(crate::model::api::Client::through_relay(
            base,
            Arc::clone(self.relay_channel.as_ref()?),
            Arc::clone(self.gate.as_ref()?),
        ))
    }

    /// No token can be had: nothing is sent, and the app says so.
    pub fn reject_token(&self) {
        if let Some(gate) = &self.gate {
            gate.reject();
        }
    }

    /// The loader writes no more drafts; the caller makes the last save itself.
    pub fn stop_saving(&self) {
        self.stop_loader.store(true, Ordering::Release);
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.stop_loader.store(true, Ordering::Release);
        // Close the relay channel first so blocked HTTP calls unwind before dropping workers.
        if let Some(channel) = self.relay_channel.take() {
            channel.close();
        }
        if let Some(gate) = &self.gate {
            gate.close();
        }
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

/// Starts a connection using an explicit [`Updater`] (used by headless switch tests).
pub fn start_with_updater(
    updater: Updater,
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
        Source::Daemon(client) => Some((
            client.base().to_owned(),
            client.token().cloned(),
            Arc::clone(client.auth_gate()),
            client.relay_channel().cloned(),
            client.is_relay(),
        )),
        Source::Fixtures(_) => None,
    };

    let persist = state.persist_in_headless || !opts.headless;
    if let (Some((url, _, _, _, _)), true) = (&daemon, persist) {
        state.marks_read = !opts.headless;
        saved = store::path(url);
        state.saved_path = saved.clone();
        if let Some(path) = &saved {
            if !opts.reconnect {
                state.restore(store::load(path));
                state.restore_history(crate::model::prompt_history::load_file(
                    &crate::model::prompt_history::history_path(path),
                ));
            }
            state.persists = true;
        }
    } else {
        state.marks_read = false;
        state.persists = false;
        state.saved_path = None;
    }

    let (pic_tx, pic_rx) = mpsc::channel();
    state.pictures.connect(pic_tx.clone());
    if matches!(source, Source::Fixtures(_)) {
        state.pictures.connect_fixtures(source.clone());
    }

    let mut socket_arc = None;
    state.link = None;
    state.permission_picker.preview = opts.headless && matches!(source, Source::Fixtures(_));
    if let Some((url, token, gate, relay_channel, is_relay)) = &daemon {
        let auth_updater = updater.clone();
        gate.set_on_change(move |new_auth| {
            auth_updater.update(move |state: &mut State, _| {
                if state.generation == generation {
                    state.auth = new_auth;
                }
            });
        });
        if opts.settings {
            state.open_app_settings(opts.settings_section);
        }
        let ws_updater = updater.clone();
        let socket = match (relay_channel, *is_relay) {
            (Some(ch), _) => Some(Socket::start_through_relay(
                Arc::clone(ch),
                Arc::clone(gate),
                move |incoming| {
                    ws_updater.update_if(move |state: &mut State, _| {
                        state.generation == generation && state.live_changed(incoming)
                    });
                },
            )),
            // Held relay client (secrets still loading or unreadable): never open a direct WS.
            (None, true) => None,
            (None, false) => Some(Socket::start_with_gate(
                url,
                token.clone(),
                Arc::clone(gate),
                move |incoming| {
                    ws_updater.update_if(move |state: &mut State, _| {
                        state.generation == generation && state.live_changed(incoming)
                    });
                },
            )),
        };
        if let Some(socket) = socket {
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
    }

    let (overview_tx, overview_rx) = mpsc::channel();
    state.overview.connect(overview_tx.clone());
    let (ctx_tx, ctx_rx) = mpsc::channel();
    state.overview.connect_context(ctx_tx.clone());
    let (pref_tx, pref_rx) = mpsc::channel();
    state.preferences.connect(pref_tx.clone());

    let (setup_tx, setup_rx) = mpsc::channel();
    state.onboarding.connect(setup_tx);
    let setup_id = server
        .map(|s| s.id.clone())
        .or_else(|| daemon.as_ref().map(|d| d.0.clone()));
    state.onboarding.draft_path = persist
        .then(store::state_dir)
        .flatten()
        .zip(setup_id)
        .filter(|_| daemon.is_some())
        .map(|(dir, id)| setup_draft::path_in(&dir, &id));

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
        if daemon.is_none() {
            // The progress, then what the guide loads when it opens.
            ui::onboarding::serve_pending(state, &setup_rx, &source);
        }
        if matches!(source, Source::Fixtures(_)) {
            sidebar_worker::fetch_all_sync(&source, |want, result| {
                state.apply_sidebar(&want, result);
            });
            if let Ok(overview) = crate::model::settings::api::load_usage_overview(&source) {
                state.app_settings.usage_overview = Some(overview);
            }
            if let Ok(relay) = crate::model::settings::api::load_relay_status(&source) {
                state.status_bar.relay = (relay.state != "disabled").then_some(relay);
            }
        }
        if matches!(source, Source::Fixtures(_))
            && let Some(id) = state.selected_bot_id().map(str::to_owned)
        {
            state.overview_shown(&id);
            ui::overview::serve_pending(state, &overview_rx, &source);
            if let Some(session_id) = &opts.open_session {
                state.open_managed(session_id);
                loader::serve_pending(state, &requests_rx, &source);
                ui::overview::serve_pending(state, &overview_rx, &source);
            }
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

    let ctx_updater = updater.clone();
    let ctx_source = source.clone();
    std::thread::spawn(move || {
        context::run(ctx_source, ctx_rx, move |stamped| {
            ctx_updater.update(move |state: &mut State, _| {
                if state.generation == generation {
                    state.apply_context_reply(stamped.generation, stamped.reply);
                }
            });
        });
    });

    let setup_updater = updater.clone();
    let setup_source = source.clone();
    std::thread::spawn(move || {
        setup_worker::run(setup_source, setup_rx, move |answered| {
            setup_updater.update(move |state: &mut State, _| {
                if state.generation == generation {
                    state.apply_onboarding(answered);
                }
            });
        });
    });

    let prefs_updater = updater.clone();
    let prefs_source = source.clone();
    std::thread::spawn(move || {
        settings_worker::run(prefs_source, pref_rx, move |reply| {
            prefs_updater.update(move |state: &mut State, _| {
                if state.generation == generation {
                    state.apply_preferences(reply);
                }
            });
        });
    });

    let overview_updater = updater.clone();
    let overview_source = source.clone();
    std::thread::spawn(move || {
        overview_worker::run(overview_source, overview_rx, move |message| {
            overview_updater.update(move |state: &mut State, _| {
                if state.generation == generation {
                    state.apply_overview(message);
                }
            });
        });
    });

    let pic_updater = updater.clone();
    let pic_source = source.clone();
    let pic_tx_worker = pic_tx.clone();
    std::thread::spawn(move || {
        pictures::run(pic_source, pic_rx, pic_tx_worker, move |batch| {
            pic_updater.update(move |state: &mut State, _| {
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
        let up_updater = updater.clone();
        std::thread::spawn(move || {
            uploads::run(up_client, up_rx, move |ev| {
                up_updater.update(move |state: &mut State, tx| {
                    if state.generation == generation {
                        state.apply_upload_with_tx(ev, tx);
                    }
                });
            });
        });
        Some(up_tx)
    } else {
        state.clear_uploads();
        None
    };

    if let Source::Daemon(client) = &source {
        let (action_tx, action_rx) = mpsc::channel();
        state.connect_actions(action_tx);
        let action_client = client.clone();
        let action_updater = updater.clone();
        std::thread::spawn(move || {
            actions::run(action_client, action_rx, move |outcome| {
                action_updater.update(move |state: &mut State, _| {
                    if state.generation == generation {
                        state.apply_action(outcome);
                    }
                });
            });
        });
    }

    let (sidebar_tx, sidebar_rx) = mpsc::channel();
    state.sidebar.connect(sidebar_tx.clone());
    let _ = sidebar_tx.send(sidebar_worker::Command::RefreshAll);
    if !matches!(source, Source::Fixtures(_)) {
        state.load_status_bar_data();
    }
    let sidebar_updater = updater.clone();
    let sidebar_source = source.clone();
    let sidebar_tx_worker = sidebar_tx.clone();
    std::thread::spawn(move || {
        sidebar_worker::run(
            sidebar_source,
            sidebar_rx,
            sidebar_tx_worker,
            sidebar_worker::POLL,
            move |message| {
                sidebar_updater.update(move |state: &mut State, _| {
                    if state.generation == generation {
                        state.apply_sidebar_observed(
                            &message.want,
                            message.result,
                            message.started,
                        );
                    }
                });
            },
        );
    });

    let stop_loader = Arc::new(AtomicBool::new(false));
    let loader_stop = Arc::clone(&stop_loader);
    let loader_updater = updater;
    std::thread::spawn(move || {
        loader::run_with_stop(source, requests_rx, saved, loader_stop, move |reply| {
            loader_updater.update(move |state: &mut State, _| {
                if state.generation == generation {
                    state.apply(reply);
                }
            });
        });
    });

    Connection {
        relay_channel: daemon.as_ref().and_then(|(_, _, _, ch, _)| ch.clone()),
        gate: daemon.map(|(_, _, gate, _, _)| gate),
        stop_loader,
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

/// Starts a connection with optional CLI startup flags (`--bot`, `--settings`, headless mode).
pub fn start_with_options(
    handle: AppHandle<State>,
    state: &mut State,
    source: Source,
    server: Option<&Server>,
    generation: u64,
    opts: StartOptions,
) -> Connection {
    start_with_updater(
        Updater::from_handle(handle),
        state,
        source,
        server,
        generation,
        opts,
    )
}
