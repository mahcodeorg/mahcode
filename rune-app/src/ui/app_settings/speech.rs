//! Speech recognition settings page, matching `SpeechRecognitionSection.tsx`.

use rune::{El, TextEdit, Tx, col, el, row, text, text_input};

use crate::model::app_prefs::SettingsSection;
use crate::model::settings::speech::{SpeechAction, SpeechSettings, SpeechStatus, SpeechTest};
use crate::model::settings::types::{Command, Reply};
use crate::ui::State;
use crate::ui::kit::{self, Confirm, Look, Segment, Theme, Tone, radius, size, space};

const POLL_FAST_SECS: f64 = 1.0;
const POLL_SLOW_SECS: f64 = 10.0;
const POLL_WAKE_KEY: rune::WakeKey = rune::WakeKey::new(0x7370_6565_6368_0001_u64);

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpeechEngine {
    Parakeet,
    Server,
}

impl SpeechEngine {
    fn from_str(s: &str) -> Self {
        if s == "server" {
            Self::Server
        } else {
            Self::Parakeet
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Parakeet => "parakeet",
            Self::Server => "server",
        }
    }
}

#[derive(Default)]
pub struct SpeechSettingsState {
    pub status: Option<SpeechStatus>,
    pub loading: bool,
    pub busy: bool,
    pub testing: bool,
    pub failure: Option<String>,
    pub failure_from_action: bool,
    pub test: Option<SpeechTest>,
    pub engine_draft: Option<String>,
    pub path_input: TextEdit,
    pub server_url_input: TextEdit,
    pub server_model_input: TextEdit,
    pub server_url_dirty: bool,
    pub server_model_dirty: bool,
    pub seq: u64,
    pub next_poll_at: f64,
    pub confirm_delete: bool,
}

impl State {
    pub fn load_speech_settings(&mut self) {
        let sp = &mut self.app_settings.speech;
        sp.loading = true;
        sp.busy = false;
        sp.testing = false;
        sp.failure = None;
        sp.failure_from_action = false;
        sp.seq = sp.seq.wrapping_add(1);
        sp.next_poll_at = 0.0;
        let seq = sp.seq;
        self.preferences
            .send_global(Command::LoadSpeechStatus { seq });
    }

    pub fn invalidate_speech_requests(&mut self) {
        let sp = &mut self.app_settings.speech;
        sp.seq = sp.seq.wrapping_add(1);
        sp.busy = false;
        sp.loading = false;
        sp.testing = false;
        sp.confirm_delete = false;
        sp.engine_draft = None;
        sp.path_input = TextEdit::default();
        sp.server_url_input = TextEdit::default();
        sp.server_model_input = TextEdit::default();
        sp.server_url_dirty = false;
        sp.server_model_dirty = false;
        sp.test = None;
    }

    pub(super) fn run_speech_action(&mut self, action: SpeechAction) {
        let sp = &mut self.app_settings.speech;
        sp.seq = sp.seq.wrapping_add(1);
        let seq = sp.seq;
        sp.busy = true;
        sp.loading = false;
        sp.testing = false;
        sp.failure = None;
        sp.failure_from_action = false;
        sp.test = None;
        sp.confirm_delete = false;
        self.preferences
            .send_global(Command::RunSpeechAction { seq, action });
    }

    pub(super) fn run_speech_test(&mut self) {
        let sp = &mut self.app_settings.speech;
        sp.seq = sp.seq.wrapping_add(1);
        let seq = sp.seq;
        sp.busy = true;
        sp.loading = false;
        sp.testing = true;
        sp.failure = None;
        sp.failure_from_action = false;
        sp.test = None;
        self.preferences.send_global(Command::RunSpeechTest { seq });
    }

    pub fn poll_speech_settings(&mut self, clock: f64, tx: &mut Tx) -> bool {
        if !self.app_settings.open || self.app_settings.section != SettingsSection::Speech {
            return false;
        }
        let sp = &mut self.app_settings.speech;
        let interval = if sp.status.as_ref().is_some_and(|s| s.state == "downloading") {
            POLL_FAST_SECS
        } else {
            POLL_SLOW_SECS
        };
        if sp.next_poll_at == 0.0 {
            sp.next_poll_at = clock + interval;
        }
        if clock >= sp.next_poll_at {
            sp.next_poll_at = clock + interval;
            if !sp.busy && !sp.loading {
                let seq = sp.seq;
                self.preferences
                    .send_global(Command::LoadSpeechStatus { seq });
            }
        }
        if !sp.busy && !sp.loading {
            tx.wake_at_key(POLL_WAKE_KEY, sp.next_poll_at);
        }
        false
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{} MB", (bytes + 500_000) / 1_000_000)
}

fn state_hint(status: &SpeechStatus, chosen: &str) -> &'static str {
    if chosen != status.engine {
        return "Not saved yet.";
    }
    if status.state == "off" && chosen == "server" {
        return "Off. Enter the address and model name of your server.";
    }
    match status.state.as_str() {
        "off" => "Off. Download the model or choose a file to switch it on.",
        "downloading" => "Downloading the model…",
        "ready" => "Ready. Audio is turned into text on this computer and then deleted.",
        "missing" => "The model file is missing.",
        "failed" => "The download failed.",
        "unsupported" => {
            "This build or processor cannot run the built-in model. A local server still works."
        }
        _ => "",
    }
}

fn submit_path(s: &mut State) {
    let sp = &s.app_settings.speech;
    if sp.busy {
        return;
    }
    let path = sp.path_input.text.trim().to_owned();
    if path.is_empty() {
        return;
    }
    if let Some(status) = &sp.status {
        let mut settings = status.settings();
        settings.file = Some(path);
        s.run_speech_action(SpeechAction::Save(settings));
    }
}

fn submit_server(s: &mut State) {
    let sp = &s.app_settings.speech;
    if sp.busy {
        return;
    }
    if let Some(status) = &sp.status {
        let settings = SpeechSettings {
            engine: "server".to_owned(),
            file: status.file.clone(),
            server_url: if sp.server_url_dirty {
                sp.server_url_input.text.clone()
            } else {
                status.server_url.clone()
            },
            server_model: if sp.server_model_dirty {
                sp.server_model_input.text.clone()
            } else {
                status.server_model.clone()
            },
        };
        s.run_speech_action(SpeechAction::Save(settings));
    }
}

struct InputBox<'a> {
    key: &'a str,
    label: &'a str,
    placeholder: &'a str,
    value: &'a TextEdit,
    disabled: bool,
    edit: fn(&mut State) -> &mut TextEdit,
    submit: fn(&mut State),
}

fn input_box(theme: &Theme, spec: InputBox<'_>) -> El {
    let mut input = text_input(spec.value, theme.text(size::UI, 400.0))
        .key(spec.key.to_owned())
        .placeholder(spec.placeholder, theme.faint)
        .color(if spec.disabled { theme.muted } else { theme.fg })
        .label(spec.label.to_owned())
        .grow(1.0)
        .min_w(0.0);
    if !spec.disabled {
        let submit = spec.submit;
        input = input
            .on_edit(spec.edit)
            .on_submit(move |s: &mut State, _: &mut Tx| submit(s));
    }
    row()
        .w_full()
        .min_h(38.0)
        .px(space::M)
        .center_y()
        .radius(radius::S)
        .fill(theme.canvas)
        .border(
            1.0,
            if spec.value.focused && !spec.disabled {
                theme.accent
            } else {
                theme.border
            },
        )
        .child(input)
}

fn progress_bar(theme: &Theme, downloaded: u64, total: u64) -> El {
    let frac = if total > 0 {
        (downloaded as f32 / total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let width = 128.0;
    el().key("app-settings-speech-progress")
        .w(width)
        .h(8.0)
        .radius(radius::PILL)
        .fill(theme.fg.alpha(0.12))
        .child(
            el().w(width * frac)
                .h(8.0)
                .radius(radius::PILL)
                .fill(theme.accent),
        )
}

pub fn view(s: &State, theme: &Theme, phone: bool) -> El {
    let sp = &s.app_settings.speech;
    let mut page = col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "Speech recognition",
            Some("Turns speech into text on this computer, for voice messages from Telegram. Recordings of up to 5 minutes."),
            !phone,
        ));

    let Some(status) = sp.status.as_ref().filter(|st| !st.state.is_empty()) else {
        if let Some(err) = sp.failure.as_deref() {
            let retry = kit::button(
                theme,
                "app-settings-speech-retry",
                "Retry",
                |s: &mut State| {
                    s.load_speech_settings();
                },
            );
            return page
                .child(kit::notice(
                    theme,
                    "app-settings-speech-error",
                    Tone::Danger,
                    err.to_owned(),
                ))
                .child(
                    row()
                        .key("app-settings-speech-retry-row")
                        .items_start()
                        .child(retry),
                );
        }
        return page.child(
            row()
                .key("app-settings-speech-loading")
                .gap(space::S)
                .center_y()
                .child(kit::spinner_ring(
                    theme,
                    14.0,
                    theme.muted,
                    !theme.avatar_motion,
                ))
                .child(
                    text("Loading…")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted),
                ),
        );
    };

    if let Some(err) = sp.failure.as_deref() {
        page = page.child(kit::notice(
            theme,
            "app-settings-speech-failure",
            Tone::Danger,
            err.to_owned(),
        ));
    }
    if let Some(err) = status.error.as_deref().filter(|e| !e.is_empty()) {
        page = page.child(kit::notice(
            theme,
            "app-settings-speech-status-error",
            Tone::Danger,
            err.to_owned(),
        ));
    }

    let manage = status.can_manage;
    let chosen_str = sp.engine_draft.as_deref().unwrap_or(status.engine.as_str());
    let chosen_enum = SpeechEngine::from_str(chosen_str);
    let chosen = chosen_enum.as_str();
    let engine_options = [
        Segment::new(SpeechEngine::Parakeet, "Parakeet v3"),
        Segment::new(SpeechEngine::Server, "Local server"),
    ];
    let engine_control = if sp.busy || !manage {
        let label = if chosen == "server" {
            "Local server"
        } else {
            "Parakeet v3"
        };
        super::disabled_small_button(theme, "app-settings-speech-engine-disabled", None, label)
            .h(32.0)
    } else {
        kit::segmented(
            theme,
            "app-settings-speech-engine",
            "Speech model",
            &engine_options,
            chosen_enum,
            |s: &mut State, next: SpeechEngine| {
                s.app_settings.speech.engine_draft = Some(next.as_str().to_owned());
                if next == SpeechEngine::Parakeet
                    && let Some(st) = &s.app_settings.speech.status
                {
                    let mut settings = st.settings();
                    settings.engine = "parakeet".to_owned();
                    s.run_speech_action(SpeechAction::Save(settings));
                }
            },
        )
    };
    let engine_row = if phone {
        col()
            .w_full()
            .px(space::L)
            .py(space::M + 2.0)
            .gap(space::S)
            .child(
                col()
                    .w_full()
                    .gap(space::HAIR)
                    .child(
                        text("Speech model")
                            .font(theme.text(size::CARD, 500.0))
                            .color(theme.fg),
                    )
                    .child(
                        text(state_hint(status, chosen))
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted)
                            .wrap()
                            .w_full(),
                    ),
            )
            .child(col().w_full().child(engine_control))
    } else {
        kit::setting_row(
            theme,
            "Speech model",
            Some(state_hint(status, chosen)),
            Some(col().w(216.0).child(engine_control)),
        )
    };

    let mut items = vec![engine_row.key("app-settings-speech-engine-row")];

    if chosen == "parakeet" {
        if status.state == "downloading" {
            let hint = format!(
                "{} of {}",
                megabytes(status.downloaded_bytes),
                megabytes(status.size_bytes)
            );
            let cancel_btn = if sp.busy {
                super::disabled_small_button(theme, "app-settings-speech-cancel-dl", None, "Cancel")
            } else {
                kit::button(
                    theme,
                    "app-settings-speech-cancel-dl",
                    "Cancel",
                    |s: &mut State| {
                        s.run_speech_action(SpeechAction::Remove);
                    },
                )
            };
            items.push(
                kit::setting_row(
                    theme,
                    "Downloading",
                    Some(&hint),
                    Some(
                        row()
                            .gap(space::M)
                            .center_y()
                            .child(progress_bar(
                                theme,
                                status.downloaded_bytes,
                                status.size_bytes,
                            ))
                            .child(cancel_btn),
                    ),
                )
                .key("app-settings-speech-downloading-row"),
            );
        }

        if status.disk_bytes > 0 {
            let hint = format!("{} on disk", megabytes(status.disk_bytes));
            let mut btns = row().gap(space::S).center_y();
            if status.file.is_some() && manage {
                let use_btn = if sp.busy {
                    super::disabled_small_button(
                        theme,
                        "app-settings-speech-use-dl",
                        None,
                        "Use it",
                    )
                } else {
                    kit::button(
                        theme,
                        "app-settings-speech-use-dl",
                        "Use it",
                        |s: &mut State| {
                            if let Some(st) = &s.app_settings.speech.status {
                                let mut settings = st.settings();
                                settings.file = None;
                                s.run_speech_action(SpeechAction::Save(settings));
                            }
                        },
                    )
                };
                btns = btns.child(use_btn);
            }
            let del_btn = if sp.busy {
                super::disabled_small_button(theme, "app-settings-speech-delete", None, "Delete")
            } else {
                kit::small_button(
                    theme,
                    "app-settings-speech-delete",
                    None,
                    "Delete",
                    Look::Danger,
                    |s: &mut State| {
                        s.app_settings.speech.confirm_delete = true;
                    },
                )
            };
            btns = btns.child(del_btn);
            items.push(
                kit::setting_row(theme, "Downloaded model", Some(&hint), Some(btns))
                    .key("app-settings-speech-downloaded-row"),
            );
        }

        if let Some(file) = status.file.as_deref() {
            let stop_btn = manage.then(|| {
                if sp.busy {
                    super::disabled_small_button(
                        theme,
                        "app-settings-speech-stop-file",
                        None,
                        "Stop using it",
                    )
                } else {
                    kit::button(
                        theme,
                        "app-settings-speech-stop-file",
                        "Stop using it",
                        |s: &mut State| {
                            if let Some(st) = &s.app_settings.speech.status {
                                let mut settings = st.settings();
                                settings.file = None;
                                s.run_speech_action(SpeechAction::Save(settings));
                            }
                        },
                    )
                }
            });
            items.push(
                kit::setting_row(theme, "File on this computer", Some(file), stop_btn)
                    .key("app-settings-speech-file-row"),
            );
        }

        if manage {
            for (i, found) in status.found.iter().enumerate() {
                let title = format!("Model found ({})", megabytes(found.size_bytes));
                let hint = format!(
                    "{}. Using it downloads nothing; the file is only read.",
                    found.path
                );
                let path = found.path.clone();
                let btn = if sp.busy {
                    super::disabled_small_button(
                        theme,
                        &format!("app-settings-speech-found-{i}"),
                        None,
                        "Use this file",
                    )
                } else {
                    kit::button(
                        theme,
                        &format!("app-settings-speech-found-{i}"),
                        "Use this file",
                        move |s: &mut State| {
                            if let Some(st) = &s.app_settings.speech.status {
                                let mut settings = st.settings();
                                settings.file = Some(path.clone());
                                s.run_speech_action(SpeechAction::Save(settings));
                            }
                        },
                    )
                };
                items.push(
                    kit::setting_row(theme, &title, Some(&hint), Some(btn))
                        .key(format!("app-settings-speech-found-row-{i}")),
                );
            }
        }

        if status.can_download && status.state != "downloading" {
            let hint = format!(
                "{}, from Hugging Face, checked after download.",
                megabytes(status.size_bytes)
            );
            let dl_btn = if sp.busy {
                super::disabled_small_button(
                    theme,
                    "app-settings-speech-download",
                    None,
                    "Download",
                )
            } else {
                kit::small_button(
                    theme,
                    "app-settings-speech-download",
                    None,
                    "Download",
                    Look::Accent,
                    |s: &mut State| s.run_speech_action(SpeechAction::Download),
                )
            };
            items.push(
                kit::setting_row(theme, "Download the model", Some(&hint), Some(dl_btn))
                    .key("app-settings-speech-download-row"),
            );
        }

        if manage && status.state != "unsupported" {
            let empty = sp.path_input.text.trim().is_empty();
            let field = input_box(
                theme,
                InputBox {
                    key: "app-settings-speech-path-input",
                    label: "Path of a model file",
                    placeholder: "Full path to a model file",
                    value: &sp.path_input,
                    disabled: false,
                    edit: |s: &mut State| &mut s.app_settings.speech.path_input,
                    submit: submit_path,
                },
            );
            let use_btn = if sp.busy || empty {
                super::disabled_small_button(
                    theme,
                    "app-settings-speech-use-path",
                    None,
                    "Use file",
                )
                .h(38.0)
                .px(space::L)
            } else {
                kit::button(
                    theme,
                    "app-settings-speech-use-path",
                    "Use file",
                    submit_path,
                )
                .h(38.0)
                .px(space::L)
            };
            let form = if phone {
                col()
                    .key("app-settings-speech-path-form")
                    .w_full()
                    .px(space::L)
                    .py(space::M + 2.0)
                    .gap(space::M)
                    .child(field)
                    .child(row().items_start().child(use_btn))
            } else {
                row()
                    .key("app-settings-speech-path-form")
                    .w_full()
                    .px(space::L)
                    .py(space::M + 2.0)
                    .gap(space::M)
                    .center_y()
                    .child(col().grow(1.0).min_w(0.0).child(field))
                    .child(row().shrink_by(0.0).child(use_btn))
            };
            items.push(form);
        }
    } else if chosen == "server" {
        let mut form = col()
            .key("app-settings-speech-server-form")
            .w_full()
            .px(space::L)
            .py(space::M + 2.0)
            .gap(space::M)
            .child(
                text("An OpenAI-compatible transcription server on this computer. mahcode refuses other addresses; what your server does with the audio is up to it.")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .wrap()
                    .w_full(),
            )
            .child(input_box(
                theme,
                InputBox {
                    key: "app-settings-speech-server-url",
                    label: "Server address",
                    placeholder: "http://127.0.0.1:8000",
                    value: &sp.server_url_input,
                    disabled: !manage,
                    edit: |s: &mut State| {
                        s.app_settings.speech.server_url_dirty = true;
                        &mut s.app_settings.speech.server_url_input
                    },
                    submit: submit_server,
                },
            ))
            .child(input_box(
                theme,
                InputBox {
                    key: "app-settings-speech-server-model",
                    label: "Model name",
                    placeholder: "Model name",
                    value: &sp.server_model_input,
                    disabled: !manage,
                    edit: |s: &mut State| {
                        s.app_settings.speech.server_model_dirty = true;
                        &mut s.app_settings.speech.server_model_input
                    },
                    submit: submit_server,
                },
            ));
        if manage {
            let save_btn = if sp.busy {
                super::disabled_small_button(theme, "app-settings-speech-server-save", None, "Save")
            } else {
                kit::small_button(
                    theme,
                    "app-settings-speech-server-save",
                    None,
                    "Save",
                    Look::Accent,
                    submit_server,
                )
            };
            form = form.child(row().items_start().child(save_btn));
        }
        items.push(form);
    }

    if status.state == "ready" && chosen == status.engine {
        let hint = sp.test.as_ref().map_or_else(
            || "Transcribes a short Russian sentence that comes with mahcode.".to_owned(),
            |t| format!("“{}” in {:.1} s", t.text, t.millis as f64 / 1000.0),
        );
        let test_btn = if sp.busy {
            row()
                .key("app-settings-speech-test")
                .h(26.0)
                .px(space::M)
                .gap(space::XS)
                .shrink_by(0.0)
                .radius(radius::S)
                .center()
                .role("button")
                .label("Test")
                .disabled(true)
                .fill(theme.canvas)
                .border(1.0, theme.border.alpha(0.35))
                .children(
                    sp.testing
                        .then(|| kit::spinner_ring(theme, 12.0, theme.muted, !theme.avatar_motion)),
                )
                .child(
                    text("Test")
                        .font(theme.text(size::SMALL, 550.0))
                        .color(theme.fg.alpha(0.35)),
                )
        } else {
            kit::button(
                theme,
                "app-settings-speech-test",
                "Test",
                |s: &mut State| {
                    s.run_speech_test();
                },
            )
        };
        items.push(
            kit::setting_row(theme, "Test", Some(&hint), Some(test_btn))
                .key("app-settings-speech-test-row"),
        );
    }

    if !manage {
        items.push(
            text("To change the model, open these settings on the computer running mahcode or over a direct connection.")
                .key("app-settings-speech-readonly")
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full()
                .px(space::L)
                .py(space::M + 2.0),
        );
    }

    page.child(kit::settings_group(theme, "Model", None, items).key("app-settings-speech-group"))
}

pub fn overlays(s: &State, theme: &Theme) -> Vec<El> {
    if !s.app_settings.speech.confirm_delete {
        return Vec::new();
    }
    vec![kit::confirm(
        theme,
        Confirm {
            key: "app-settings-speech-confirm-delete",
            title: "Delete speech model?",
            message: "Delete the downloaded speech model?".to_owned(),
            confirm: "Delete",
            busy: s.app_settings.speech.busy,
            error: None,
        },
        |s: &mut State| s.app_settings.speech.confirm_delete = false,
        |s: &mut State| s.run_speech_action(SpeechAction::Remove),
    )]
}

pub(in crate::ui) fn apply_reply(s: &mut State, reply: Reply) -> Option<Reply> {
    match reply {
        Reply::SpeechStatusLoaded { seq, result } => {
            let sp = &mut s.app_settings.speech;
            if seq != sp.seq || !s.app_settings.open {
                return None;
            }
            sp.loading = false;
            match result {
                Ok(status) => {
                    if !sp.server_url_dirty {
                        sp.server_url_input.text = status.server_url.clone();
                    }
                    if !sp.server_model_dirty {
                        sp.server_model_input.text = status.server_model.clone();
                    }
                    sp.status = Some(status);
                    if !sp.failure_from_action {
                        sp.failure = None;
                    }
                }
                Err(err) => {
                    sp.failure = Some(err.message);
                    sp.failure_from_action = false;
                }
            }
            None
        }
        Reply::SpeechActionFinished { seq, result } => {
            let sp = &mut s.app_settings.speech;
            if seq != sp.seq {
                return None;
            }
            sp.busy = false;
            sp.testing = false;
            sp.seq = sp.seq.wrapping_add(1);
            match result {
                Ok(status) => {
                    sp.engine_draft = Some(status.engine.clone());
                    sp.server_url_input.text = status.server_url.clone();
                    sp.server_model_input.text = status.server_model.clone();
                    sp.server_url_dirty = false;
                    sp.server_model_dirty = false;
                    sp.status = Some(status);
                    sp.failure = None;
                    sp.failure_from_action = false;
                }
                Err(err) => {
                    sp.failure = Some(err.message);
                    sp.failure_from_action = true;
                }
            }
            None
        }
        Reply::SpeechTestFinished { seq, result } => {
            let sp = &mut s.app_settings.speech;
            if seq != sp.seq {
                return None;
            }
            sp.busy = false;
            sp.testing = false;
            sp.seq = sp.seq.wrapping_add(1);
            match result {
                Ok(test) => {
                    sp.test = Some(test);
                    sp.failure = None;
                    sp.failure_from_action = false;
                }
                Err(err) => {
                    sp.failure = Some(err.message);
                    sp.failure_from_action = true;
                }
            }
            None
        }
        other => Some(other),
    }
}
