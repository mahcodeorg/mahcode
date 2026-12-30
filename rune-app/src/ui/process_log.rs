//! Modal / bottom-sheet live log viewer for a background process.

use std::borrow::Cow;

use chrono::Utc;
use rune::{El, ScrollPos, ScrollSpec, Tx, col, el, row, text};

use super::kit::{self, Look, Theme, icons, size, space};
use super::{Request, State};
use crate::model::api_processes::{LOG_TAIL_BYTES, ProcessLogResponse};
use crate::model::processes::{
    ProcessTone, clean_log, command_label, elapsed_ms, engine_label, format_duration, is_running,
    status_text, tone, upsert,
};
use crate::model::wire::BackgroundProcessWire;

/// Below 640 px the viewer renders as a bottom sheet (same breakpoint as `compaction_live.rs`).
const SHEET_BREAK: f32 = 640.0;
/// Minimum interval between automatic log refetches while output streams in.
pub const REFRESH_SECS: f64 = 1.0;
/// Distance from the bottom within which new output keeps scrolling down.
const STICK_THRESHOLD: f32 = 48.0;
/// How long the Copy button shows "Copied".
const COPIED_SECS: f64 = 1.5;

/// Wake key for the throttled log refresh timer and copy-reset timer.
const PROCESS_LOG_WAKE: rune::WakeKey = rune::WakeKey::new(0x7072_6f63_6c6f_6731_u64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KillPhase {
    #[default]
    Idle,
    Confirm,
    Killing,
}

/// State of the open background process log viewer.
#[derive(Clone, Debug)]
pub struct ProcessLog {
    pub session_id: String,
    pub process_id: String,
    pub opener: Option<String>,
    pub text: String,
    pub lines: Vec<String>,
    pub truncated: bool,
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub kill_phase: KillPhase,
    pub kill_error: Option<String>,
    pub copied_until: Option<f64>,
    pub copied_pending: bool,
    pub stick_bottom: bool,
    pub last_fetch_at: Option<f64>,
    pub want_refetch: bool,
    pub content_version: u64,
}

impl ProcessLog {
    pub fn new(session_id: String, process_id: String, opener: Option<String>) -> Self {
        Self {
            session_id,
            process_id,
            opener,
            text: String::new(),
            lines: Vec::new(),
            truncated: false,
            loaded: false,
            loading: true,
            error: None,
            kill_phase: KillPhase::Idle,
            kill_error: None,
            copied_until: None,
            copied_pending: false,
            stick_bottom: true,
            last_fetch_at: None,
            want_refetch: false,
            content_version: 0,
        }
    }

    pub fn apply_response(&mut self, resp: ProcessLogResponse) {
        let cleaned = clean_log(&resp.text);
        let lines: Vec<String> = if cleaned.is_empty() {
            Vec::new()
        } else {
            cleaned.split('\n').map(str::to_owned).collect()
        };
        if lines != self.lines {
            self.lines = lines;
            self.content_version = self.content_version.wrapping_add(1);
        }
        self.text = cleaned;
        self.truncated = resp.truncated;
        self.loaded = true;
        self.loading = false;
        self.error = None;
    }

    pub fn request_refetch(&mut self) {
        self.want_refetch = true;
    }
}

/// Time-driven hook called from `ui::poll`: throttles refetches to once a second and clears the
/// "Copied" label after 1.5 s.
pub fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let mut dirty = false;
    let mut fetch_id: Option<String> = None;
    let mut next_wake: Option<f64> = None;

    if let Some(log) = s.process_log.as_mut() {
        if log.copied_pending {
            log.copied_pending = false;
            let due = clock + COPIED_SECS;
            log.copied_until = Some(due);
            next_wake = Some(next_wake.map_or(due, |n| n.min(due)));
            dirty = true;
        } else if let Some(due) = log.copied_until {
            if clock >= due {
                log.copied_until = None;
                dirty = true;
            } else {
                next_wake = Some(next_wake.map_or(due, |n| n.min(due)));
            }
        }
        if log.loading && log.last_fetch_at.is_none() {
            log.last_fetch_at = Some(clock);
        } else if !log.loading && log.want_refetch {
            let elapsed = log
                .last_fetch_at
                .map_or(REFRESH_SECS, |last| (clock - last).max(0.0));
            if elapsed >= REFRESH_SECS {
                log.want_refetch = false;
                log.loading = true;
                log.last_fetch_at = Some(clock);
                fetch_id = Some(log.process_id.clone());
                dirty = true;
            } else {
                let due = log.last_fetch_at.unwrap_or(clock) + REFRESH_SECS;
                next_wake = Some(next_wake.map_or(due, |n| n.min(due)));
            }
        }
    }

    if let Some(process_id) = fetch_id {
        s.ask(Request::ProcessLog {
            process_id,
            tail_bytes: LOG_TAIL_BYTES,
        });
    }
    if let Some(due) = next_wake {
        tx.wake_at_key(PROCESS_LOG_WAKE, due);
    }
    dirty
}

impl State {
    pub fn open_process_log(&mut self, session_id: &str, process_id: &str, opener: Option<String>) {
        self.process_log = Some(ProcessLog::new(
            session_id.to_owned(),
            process_id.to_owned(),
            opener,
        ));
        self.ask(Request::ProcessLog {
            process_id: process_id.to_owned(),
            tail_bytes: LOG_TAIL_BYTES,
        });
    }

    pub fn close_process_log(&mut self) {
        self.process_log = None;
    }

    pub fn close_process_log_tx(&mut self, tx: &mut Tx) {
        let opener = self.process_log.take().and_then(|l| l.opener);
        if let Some(target) = opener {
            tx.focus(target, true);
        }
    }

    pub(in crate::ui) fn process_log_loaded(
        &mut self,
        process_id: &str,
        result: Result<ProcessLogResponse, String>,
    ) {
        let Some(log) = self.process_log.as_mut() else {
            return;
        };
        if log.process_id != process_id {
            return;
        }
        match result {
            Ok(resp) => log.apply_response(resp),
            Err(err) => {
                log.loading = false;
                log.error = Some(err);
            }
        }
    }

    pub(in crate::ui) fn process_log_killed(
        &mut self,
        process_id: &str,
        result: Result<BackgroundProcessWire, String>,
    ) {
        let session_id = self
            .process_log
            .as_ref()
            .filter(|l| l.process_id == process_id)
            .map(|l| l.session_id.clone());
        match result {
            Ok(record) => {
                if let Some(sid) = session_id
                    && let Some(chat) = self.chats.get_mut(&sid)
                {
                    chat.record_process(
                        record.tool_call_id.as_deref(),
                        &record.status,
                        record.exit_code,
                    );
                    chat.background_processes.retain(|p| p.id != record.id);
                    if is_running(&record) {
                        chat.background_processes.insert(
                            0,
                            crate::model::activity::BackgroundProcess::from_wire(&record),
                        );
                    }
                    upsert(&mut chat.processes, record);
                }
                if let Some(log) = self.process_log.as_mut()
                    && log.process_id == process_id
                {
                    log.kill_phase = KillPhase::Idle;
                    log.kill_error = None;
                    log.request_refetch();
                }
            }
            Err(err) => {
                if let Some(log) = self.process_log.as_mut()
                    && log.process_id == process_id
                {
                    log.kill_phase = KillPhase::Idle;
                    log.kill_error = Some(err);
                }
            }
        }
    }

    pub(in crate::ui) fn note_process_log_changed(&mut self, session_id: &str, process_id: &str) {
        if let Some(log) = self.process_log.as_mut()
            && log.session_id == session_id
            && log.process_id == process_id
        {
            log.request_refetch();
        }
    }

    pub(in crate::ui) fn retry_process_log(&mut self) {
        let Some(log) = self.process_log.as_mut() else {
            return;
        };
        if log.loading {
            return;
        }
        let pid = log.process_id.clone();
        log.loading = true;
        log.error = None;
        log.want_refetch = false;
        log.last_fetch_at = None;
        self.ask(Request::ProcessLog {
            process_id: pid,
            tail_bytes: LOG_TAIL_BYTES,
        });
    }

    pub(in crate::ui) fn confirm_kill_process(&mut self) {
        let Some(log) = self.process_log.as_mut() else {
            return;
        };
        if log.kill_phase == KillPhase::Killing {
            return;
        }
        let pid = log.process_id.clone();
        log.kill_phase = KillPhase::Killing;
        log.kill_error = None;
        self.ask(Request::ProcessKill { process_id: pid });
    }
}

fn on_log_scroll(s: &mut State, pos: ScrollPos) {
    if let Some(log) = s.process_log.as_mut() {
        let dist = (pos.max[1] - pos.offset[1]).max(0.0);
        log.stick_bottom = dist < STICK_THRESHOLD;
    }
}

fn subtitle(process: &BackgroundProcessWire, now_ms: i64) -> String {
    let mut parts = vec![status_text(process)];
    if let Some(ms) = elapsed_ms(process, now_ms) {
        parts.push(format_duration(ms));
    }
    if let Some(engine) = engine_label(&process.engine) {
        parts.push(engine.to_owned());
    }
    if let Some(pid) = process.pid {
        parts.push(format!("pid {pid}"));
    }
    if let Some(cwd) = process.cwd.as_deref().filter(|c| !c.is_empty()) {
        parts.push(cwd.to_owned());
    }
    parts.join(" · ")
}

fn kill_controls(theme: &Theme, phase: KillPhase) -> El {
    match phase {
        KillPhase::Idle => kit::small_button(
            theme,
            "process-log-kill",
            Some(&icons::STOP),
            "Kill",
            Look::Danger,
            |s: &mut State| {
                if let Some(log) = s.process_log.as_mut() {
                    log.kill_phase = KillPhase::Confirm;
                    log.kill_error = None;
                }
            },
        ),
        KillPhase::Confirm | KillPhase::Killing => {
            let killing = phase == KillPhase::Killing;
            let confirm = kit::small_button(
                theme,
                "process-log-kill-confirm",
                Some(&icons::STOP),
                if killing {
                    "Killing…"
                } else {
                    "Kill process"
                },
                Look::Danger,
                State::confirm_kill_process,
            )
            .disabled(killing);
            let cancel = kit::small_button(
                theme,
                "process-log-kill-cancel",
                None,
                "Cancel",
                Look::Quiet,
                |s: &mut State| {
                    if let Some(log) = s.process_log.as_mut()
                        && log.kill_phase != KillPhase::Killing
                    {
                        log.kill_phase = KillPhase::Idle;
                    }
                },
            )
            .disabled(killing);
            row()
                .gap(space::XS)
                .center_y()
                .shrink_by(0.0)
                .child(
                    text("Stop this process?")
                        .font(theme.text(size::TINY, 450.0))
                        .color(theme.muted)
                        .shrink_by(0.0),
                )
                .child(confirm)
                .child(cancel)
        }
    }
}

pub fn dialog(
    s: &State,
    theme: &Theme,
    width: f32,
    height: f32,
    reduced_motion: bool,
) -> Option<El> {
    let log = s.process_log.as_ref()?;
    let process = s
        .chats
        .get(&log.session_id)
        .and_then(|c| c.processes.list.iter().find(|p| p.id == log.process_id))
        .cloned()
        .unwrap_or_else(|| BackgroundProcessWire {
            id: log.process_id.clone(),
            session_id: log.session_id.clone(),
            command: log.process_id.clone(),
            status: "lost".to_owned(),
            ..Default::default()
        });

    let now_ms = Utc::now().timestamp_millis();
    let sheet = width < SHEET_BREAK;
    let modal_w = if sheet {
        width
    } else {
        760.0_f32.min((width - 32.0).max(280.0))
    };
    let avail_h = if sheet {
        (height - theme.insets.top - theme.insets.bottom_or_keyboard()).max(200.0)
    } else {
        height
    };
    let modal_h = avail_h * if sheet { 0.90 } else { 0.80 };

    let title = command_label(&process.command);
    let sub = subtitle(&process, now_ms);
    let can_kill = process.killable && is_running(&process);
    let copied = log.copied_pending || log.copied_until.is_some();
    let has_text = !log.text.is_empty();

    let copy_btn = kit::small_button(
        theme,
        "process-log-copy",
        Some(if copied { &icons::TICK } else { &icons::COPY }),
        if copied { "Copied" } else { "Copy" },
        Look::Quiet,
        |s: &mut State, tx: &mut Tx| {
            if let Some(log) = s.process_log.as_mut()
                && !log.text.is_empty()
            {
                tx.copy(log.text.clone());
                log.copied_pending = true;
                log.copied_until = None;
            }
        },
    )
    .disabled(!has_text);

    let mut action_bar = row()
        .w_full()
        .h(36.0)
        .shrink_by(0.0)
        .px(space::M)
        .gap(space::S)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
        .child(copy_btn);

    if log.loading && log.loaded {
        action_bar = action_bar.child(kit::spinner_ring(theme, 12.0, theme.faint, reduced_motion));
    }
    action_bar = action_bar.child(el().grow(1.0));
    if can_kill {
        action_bar = action_bar.child(kill_controls(theme, log.kill_phase));
    }

    let mut body = col()
        .key("process-log-body")
        .w_full()
        .h((modal_h - 110.0).max(160.0))
        .min_h(0.0)
        .child(action_bar);

    if let Some(err) = &log.kill_error {
        body = body.child(
            row()
                .key("process-log-kill-error")
                .w_full()
                .px(16.0)
                .py(6.0)
                .fill(theme.danger.alpha(0.08))
                .border_sides([0.0, 0.0, 1.0, 0.0], theme.danger.alpha(0.25))
                .child(
                    text(format!("Kill failed: {err}"))
                        .font(theme.text(size::TINY, 500.0))
                        .color(theme.danger)
                        .wrap()
                        .w_full(),
                ),
        );
    }

    if log.truncated {
        body = body.child(
            row()
                .key("process-log-truncated")
                .w_full()
                .px(16.0)
                .py(4.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
                .child(
                    text("Showing the last 64 KB of output.")
                        .font(theme.text(11.0, 400.0))
                        .color(theme.faint),
                ),
        );
    }

    // Refresh error above older text keeps the existing output visible.
    if log.loaded
        && let Some(err) = &log.error
    {
        body = body.child(
            row()
                .key("process-log-refresh-error")
                .w_full()
                .px(16.0)
                .py(6.0)
                .fill(theme.danger.alpha(0.08))
                .border_sides([0.0, 0.0, 1.0, 0.0], theme.danger.alpha(0.25))
                .child(
                    text(format!("Couldn't refresh log: {err}"))
                        .font(theme.text(size::TINY, 500.0))
                        .color(theme.danger)
                        .wrap()
                        .w_full(),
                ),
        );
    }

    let content = if !log.loaded {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .fill(theme.canvas)
            .child(if let Some(err) = &log.error {
                row()
                    .gap(space::S)
                    .center_y()
                    .child(
                        text(format!("Couldn't load the log: {err}"))
                            .font(theme.text(size::SMALL, 450.0))
                            .color(theme.danger),
                    )
                    .child(kit::small_button(
                        theme,
                        "process-log-retry",
                        None,
                        "Retry",
                        Look::Quiet,
                        State::retry_process_log,
                    ))
            } else {
                kit::spinner_ring(theme, 20.0, theme.accent, reduced_motion)
            })
    } else if log.lines.is_empty() {
        let mut mono_style = theme.mono(12.0);
        mono_style.line_height = 18.0;
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .px(16.0)
            .py(12.0)
            .fill(theme.canvas)
            .child(text("(no output yet)").font(mono_style).color(theme.faint))
    } else {
        let count = log.lines.len();
        let version = log.content_version;
        let line_color = if tone(&process) == ProcessTone::Lost {
            theme.muted
        } else {
            theme.fg
        };
        let mut mono_style = theme.mono(12.0);
        mono_style.line_height = 18.0;
        let stick = log.stick_bottom;
        let vrows = col()
            .key("process-log-vrows")
            .w_full()
            .virtual_rows_version(version)
            .virtual_rows(
                count,
                18.0,
                |_, i| Cow::Owned(format!("log-line-{i}")),
                move |s: &State, i| {
                    let line = s
                        .process_log
                        .as_ref()
                        .and_then(|l| l.lines.get(i))
                        .map(String::as_str)
                        .unwrap_or("");
                    let shown = if line.is_empty() { " " } else { line };
                    row().w_full().min_w(0.0).min_h(18.0).child(
                        text(shown.to_owned())
                            .font(mono_style)
                            .color(line_color)
                            .wrap()
                            .w_full()
                            .selectable(true),
                    )
                },
            );
        col()
            .key("process-log-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .px(16.0)
            .py(12.0)
            .fill(theme.canvas)
            .scroll(ScrollSpec {
                stick_bottom: stick,
            })
            .on_scroll_offset_state(|s: &mut State, pos, _| on_log_scroll(s, pos))
            .label("Process output")
            .child(vrows)
    };
    body = body.child(content);

    let foot_text = if process.log_path.is_empty() {
        process.id.clone()
    } else {
        format!("{} · {}", process.id, process.log_path)
    };
    let footer = row()
        .key("process-log-footer")
        .w_full()
        .px(16.0)
        .py(8.0)
        .shrink_by(0.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
        .child(
            text(foot_text)
                .font(theme.mono(11.0))
                .color(theme.faint)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );

    Some(kit::sheet_dialog_tx(
        theme,
        kit::Dialog {
            key: "process-log-dialog",
            title: &title,
            subtitle: Some(sub),
            width: modal_w,
            body,
            footer: Some(footer),
        },
        sheet,
        State::close_process_log_tx,
    ))
}
