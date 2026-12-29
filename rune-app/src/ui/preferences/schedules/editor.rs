//! The schedule editor, as the web's `BotScheduleModal.tsx`: its state, what it sends and the
//! dialog with its floating menus.

use chrono::Local;
use rune::{El, TextEdit, col, row, text};

use super::builder;
use crate::model::overview::types::Automation;
use crate::model::settings::schedule::{BuilderState, SCHEDULE_NAME_MAX, parse_time};
use crate::model::settings::types::{AutomationInput, AutomationPatch, Command, SchedulePreview};
use crate::model::settings::zoned;
use crate::ui::State;
use crate::ui::kit::{self, Dialog, Look, TextFieldCb, Theme, Tone, radius, size, space};
use crate::ui::preferences::OpenSession;

/// The open menu of the editor. One at a time, floating over the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleMenu {
    Unit,
    Weekday,
    WindowStart,
    WindowEnd,
    Zone,
    Calendar,
}

pub struct ScheduleEditor {
    pub editing_id: Option<String>,
    pub name: TextEdit,
    pub prompt: TextEdit,
    pub enabled: bool,
    /// Everything not typed; [`ScheduleEditor::current`] adds what is.
    pub builder: BuilderState,
    /// The schedule as it was opened, to leave an untouched one alone.
    original: Option<BuilderState>,
    pub every: TextEdit,
    pub times: Vec<TextEdit>,
    pub time: TextEdit,
    pub month_day: TextEdit,
    pub once_time: TextEdit,
    /// `YYYY-MM-DD`, picked from the calendar.
    pub once_date: String,
    pub cron_expr: TextEdit,
    pub tz_query: TextEdit,
    pub menu: Option<ScheduleMenu>,
    pub cal_year: i32,
    pub cal_month: u32,
    pub submitted: bool,
    pub saving: bool,
    pub error: Option<String>,
    pub preview_seq: u64,
    pub preview_loading: bool,
    pub preview: Option<SchedulePreview>,
    pub preview_error: Option<String>,
    /// The daemon rejected the schedule itself.
    pub preview_refused: bool,
}

pub(super) fn parse_ymd(s: &str) -> Option<(i32, u32, u32)> {
    let mut parts = s.split('-');
    let y = parts.next()?.parse().ok()?;
    let m = parts.next()?.parse().ok()?;
    let d = parts.next()?.parse().ok()?;
    Some((y, m, d))
}

impl ScheduleEditor {
    fn new(editing: Option<&Automation>, zone: &str) -> ScheduleEditor {
        let now = Local::now();
        let builder = match editing {
            Some(a) => BuilderState::from_schedule(&a.schedule, zone, now),
            None => BuilderState::new(zone, now),
        };
        let (date, time) = builder
            .once_at
            .split_once('T')
            .unwrap_or((&builder.once_at, "09:00"));
        let (cal_year, cal_month, _) = parse_ymd(date).unwrap_or((2027, 1, 1));
        ScheduleEditor {
            editing_id: editing.map(|a| a.id.clone()),
            name: TextEdit::new(editing.map(|a| a.name.clone()).unwrap_or_default()),
            prompt: TextEdit::new(editing.map(|a| a.prompt.clone()).unwrap_or_default()),
            enabled: editing.is_none_or(|a| a.enabled),
            original: editing.map(|_| builder.clone()),
            every: TextEdit::new(builder.every.clone()),
            times: builder
                .times
                .iter()
                .map(|t| TextEdit::new(t.clone()))
                .collect(),
            time: TextEdit::new(builder.time.clone()),
            month_day: TextEdit::new(builder.month_day.clone()),
            once_time: TextEdit::new(time.to_owned()),
            once_date: date.to_owned(),
            cron_expr: TextEdit::new(builder.cron_expr.clone()),
            tz_query: TextEdit::default(),
            menu: None,
            cal_year,
            cal_month,
            submitted: false,
            saving: false,
            error: None,
            preview_seq: 0,
            preview_loading: false,
            preview: None,
            preview_error: None,
            preview_refused: false,
            builder,
        }
    }

    /// The builder with what is typed in the fields.
    pub fn current(&self) -> BuilderState {
        let mut out = self.builder.clone();
        out.every = self.every.text.clone();
        out.times = self.times.iter().map(|t| t.text.clone()).collect();
        out.time = self.time.text.clone();
        out.month_day = self.month_day.text.clone();
        let time = match parse_time(&self.once_time.text) {
            Some((h, m)) => format!("{h:02}:{m:02}"),
            None => self.once_time.text.clone(),
        };
        out.once_at = format!("{}T{time}", self.once_date);
        out.cron_expr = self.cron_expr.text.clone();
        out
    }

    /// True when the daemon says the schedule cannot be saved.
    pub fn refused(&self) -> bool {
        self.preview_refused || self.preview.as_ref().is_some_and(|p| !p.valid)
    }
}

pub(super) fn with_editor(s: &mut State, change: impl FnOnce(&mut ScheduleEditor)) {
    if let Some(ed) = s
        .preferences
        .session
        .as_mut()
        .and_then(|ses| ses.schedules.editor.as_mut())
    {
        change(ed);
    }
}

pub(super) fn editor_mut(s: &mut State) -> &mut ScheduleEditor {
    let session = s.preferences.session.as_mut();
    let editor = session.and_then(|ses| ses.schedules.editor.as_mut());
    editor.expect("the editor's fields only exist while it is open")
}

pub(in crate::ui) fn open(s: &mut State, editing: Option<&Automation>) {
    if let Some(ses) = s.preferences.session.as_mut() {
        ses.schedules.editor = Some(ScheduleEditor::new(editing, &zoned::local_zone()));
    }
    sync_and_preview(s);
}

/// Asks the daemon for the next runs of what is now in the fields.
pub(super) fn sync_and_preview(s: &mut State) {
    let Some(ses) = s.preferences.session.as_mut() else {
        return;
    };
    let Some(ed) = ses.schedules.editor.as_mut() else {
        return;
    };
    ed.error = None;
    ed.preview_seq += 1;
    ed.preview_refused = false;
    ed.preview_error = None;
    match ed.current().build() {
        Ok(schedule) => {
            let seq = ed.preview_seq;
            ed.preview_loading = true;
            // The last answer stays while the new one is on the way, unless it was a refusal.
            if ed.preview.as_ref().is_some_and(|p| !p.valid) {
                ed.preview = None;
            }
            s.preferences
                .send(Command::PreviewSchedule { seq, schedule });
        }
        Err(_) => {
            ed.preview = None;
            ed.preview_loading = false;
        }
    }
}

fn close(s: &mut State) {
    if let Some(ses) = s.preferences.session.as_mut()
        && !ses.schedules.editor.as_ref().is_some_and(|ed| ed.saving)
    {
        ses.schedules.editor = None;
    }
}

fn save(s: &mut State) {
    let Some(bot_id) = s.preferences.session.as_ref().map(|ses| ses.bot_id.clone()) else {
        return;
    };
    let project_id = s
        .bots
        .iter()
        .find(|b| b.id == bot_id)
        .map(|b| b.details.project_id.clone())
        .unwrap_or_default();
    let Some(ed) = s
        .preferences
        .session
        .as_mut()
        .and_then(|ses| ses.schedules.editor.as_mut())
    else {
        return;
    };
    if ed.saving {
        return;
    }
    ed.submitted = true;
    ed.error = None;
    let name = ed.name.text.trim().to_owned();
    let prompt = ed.prompt.text.trim().to_owned();
    let current = ed.current();
    let Ok(schedule) = current.build() else {
        return;
    };
    if name.is_empty() || prompt.is_empty() || ed.refused() {
        return;
    }
    let command = if let Some(id) = ed.editing_id.clone() {
        // A schedule nobody touched is not sent: rebuilding it could rewrite it.
        let unchanged = ed
            .original
            .as_ref()
            .is_some_and(|original| original.build().as_ref() == Ok(&schedule));
        Command::UpdateSchedule {
            bot_id,
            id,
            patch: AutomationPatch {
                name: Some(name),
                prompt: Some(prompt),
                schedule: (!unchanged).then_some(schedule),
                enabled: Some(ed.enabled),
            },
        }
    } else {
        Command::CreateSchedule {
            bot_id: bot_id.clone(),
            input: AutomationInput {
                name,
                project_id,
                prompt,
                schedule,
                enabled: ed.enabled,
                target_bot_id: bot_id,
            },
        }
    };
    ed.saving = true;
    s.preferences.send(command);
}

fn labelled(theme: &Theme, label: &str, control: El, error: Option<&str>) -> El {
    col()
        .w_full()
        .gap(space::XS)
        .child(
            text(label.to_owned())
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.fg),
        )
        .child(control)
        .children(error.map(|e| {
            text(e.to_owned())
                .font(theme.text(size::TINY, 450.0))
                .color(theme.danger)
        }))
}

fn dialog(ed: &ScheduleEditor, theme: &Theme) -> El {
    let title = if ed.editing_id.is_some() {
        "Edit schedule"
    } else {
        "New schedule"
    };
    let name_error =
        (ed.submitted && ed.name.text.trim().is_empty()).then_some("Give the schedule a name.");
    let prompt_error = (ed.submitted && ed.prompt.text.trim().is_empty())
        .then_some("Write the prompt to send to the bot.");
    let current = ed.current();
    let blocked = current.build().is_err() || ed.refused();

    let mut body = col()
        .key("sched-ed-body")
        .w_full()
        .px(space::L)
        .pb(space::M)
        .gap(space::M)
        .min_h(0.0)
        .shrink_by(1.0)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        });
    if let Some(err) = &ed.error {
        body = body.child(kit::notice(
            theme,
            "sched-ed-error",
            Tone::Danger,
            err.clone(),
        ));
    }
    let name = kit::text_field_cb(
        theme,
        TextFieldCb {
            key: "sched-ed-name",
            value: &ed.name,
            placeholder: "Morning status check",
            label: "Name",
            mono: false,
            disabled: ed.saving,
            error: name_error.is_some(),
            max_len: Some(SCHEDULE_NAME_MAX),
        },
        |s: &mut State| &mut editor_mut(s).name,
        |_, _| {},
    );
    let enabled = row()
        .h(38.0)
        .shrink_by(0.0)
        .px(space::M)
        .gap(space::S)
        .center_y()
        .radius(radius::L)
        .fill(theme.fg.alpha(0.03))
        .border(1.0, theme.hairline)
        .child(
            text("Enabled")
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.fg),
        )
        .child(kit::switch(
            theme,
            "sched-ed-enabled",
            "Enabled",
            ed.enabled,
            ed.saving,
            |s: &mut State| with_editor(s, |ed| ed.enabled = !ed.enabled),
        ));
    let prompt = row()
        .w_full()
        .px(space::M)
        .py(space::S)
        .radius(radius::L)
        .fill(theme.fg.alpha(0.04))
        .border(
            1.0,
            if prompt_error.is_some() {
                theme.danger.alpha(0.75)
            } else {
                theme.border
            },
        )
        .child(
            rune::text_input(&ed.prompt, theme.mono(size::SMALL + 0.5))
                .key("sched-ed-prompt")
                .return_inserts_newline(true)
                .indent_with_tab(false)
                .placeholder(
                    "\u{2009}Write the full instructions to send on every run…",
                    theme.faint,
                )
                .color(theme.fg)
                .caret_color(theme.accent)
                .label("Prompt")
                .w_full()
                .min_h(100.0)
                .max_h(180.0)
                .on_edit(|s: &mut State| &mut editor_mut(s).prompt),
        );
    let body = body
        .child(
            row()
                .w_full()
                .shrink_by(0.0)
                .gap(space::M)
                .items_end()
                .flex_wrap()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(200.0)
                        .child(labelled(theme, "Name", name, name_error)),
                )
                .child(enabled),
        )
        .child(builder::builder_box(ed, &current, theme))
        .child(labelled(theme, "Prompt", prompt, prompt_error).shrink_by(0.0));

    let save_label = if ed.saving {
        "Saving…"
    } else if ed.editing_id.is_some() {
        "Save changes"
    } else {
        "Create schedule"
    };
    let off = ed.saving || blocked;
    let footer = row()
        .w_full()
        .shrink_by(0.0)
        .px(space::L)
        .py(space::M)
        .gap(space::S)
        .justify_end()
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
        .child(
            kit::small_button(theme, "sched-ed-cancel", None, "Cancel", Look::Quiet, close)
                .h(32.0)
                .disabled(ed.saving),
        )
        .child(
            kit::small_button(theme, "sched-ed-save", None, save_label, Look::Accent, save)
                .h(32.0)
                .disabled(off)
                .opacity(if off { 0.5 } else { 1.0 }),
        );

    kit::dialog(
        theme,
        Dialog {
            key: "sched-ed",
            title,
            subtitle: Some("Configure when this bot runs and the exact prompt it receives.".into()),
            width: 640.0,
            body,
            footer: Some(footer),
        },
        close,
    )
}

/// The delete question, or the editor with its open menu above it.
pub fn overlays(ses: &OpenSession, theme: &Theme) -> Vec<El> {
    if let Some(del_id) = &ses.schedules.deleting_id {
        return vec![super::delete_confirm(ses, del_id, theme)];
    }
    let Some(ed) = ses.schedules.editor.as_ref() else {
        return Vec::new();
    };
    let mut out = vec![dialog(ed, theme)];
    out.extend(builder::menu(ed, theme));
    out
}
