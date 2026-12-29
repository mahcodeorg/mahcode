//! Full-page automation editor: What to run, Schedule (shared builder), Run settings, and
//! Advanced options.

use rune::{El, TextEdit, col, row, text};

use super::actions::navigate;
use super::editor_options::{advanced_section, footer_bar, picker_data, picker_host, run_section};
use super::editor_what::{project_options, what_section};
use super::{AutomationRoute, pane_header};
use crate::model::overview::types::Automation;
use crate::model::settings::schedule::SCHEDULE_NAME_MAX;
use crate::model::settings::types::{Command, FullAutomationInput};
use crate::model::settings::zoned;
use crate::ui::State;
use crate::ui::kit::{self, Theme, picker, radius, size, space};
use crate::ui::preferences::schedules::{
    ScheduleFields, ScheduleTarget, TtlFieldState, builder_box, builder_menu, ttl_menu,
};

const FORM_MAX: f32 = 672.0;

const SCHEDULE_TARGET: ScheduleTarget = ScheduleTarget {
    fields_mut: |s| s.automations.editor.as_mut().map(|ed| &mut ed.schedule),
    sync_and_preview,
};

pub(super) fn ttl_target(s: &mut State) -> Option<&mut TtlFieldState> {
    s.automations.editor.as_mut().map(|ed| &mut ed.ttl)
}

pub struct AutomationEditorState {
    pub editing_id: Option<String>,
    pub title_name: String,
    pub name: TextEdit,
    pub project_id: String,
    pub project_menu_open: bool,
    pub prompt: TextEdit,
    pub schedule: ScheduleFields,
    pub model: Option<String>,
    pub model_picker: picker::PickerState,
    pub ttl: TtlFieldState,
    pub enabled: bool,
    pub advanced_open: bool,
    pub overlap: String,
    pub catch_up: String,
    pub active_from: TextEdit,
    pub active_until: TextEdit,
    pub agent: TextEdit,
    pub submitted: bool,
    pub schedule_error: Option<String>,
    pub form_error: Option<String>,
}

impl AutomationEditorState {
    fn new(source: Option<&Automation>, editing: bool, default_project_id: String) -> Self {
        let zone = zoned::local_zone();
        let (name, project_id, prompt, model, ttl_secs, enabled, overlap, catch_up, agent) =
            match source {
                Some(a) => {
                    let n = if editing {
                        a.name.clone()
                    } else {
                        let copy = format!("{} (copy)", a.name);
                        copy.chars().take(SCHEDULE_NAME_MAX).collect()
                    };
                    (
                        n,
                        a.project_id.clone(),
                        a.prompt.clone(),
                        a.model.clone(),
                        a.session_ttl_seconds,
                        if editing { a.enabled } else { false },
                        if a.overlap == "allow" {
                            "allow".to_owned()
                        } else {
                            "skip".to_owned()
                        },
                        if a.catch_up == "run_once" {
                            "run_once".to_owned()
                        } else {
                            "skip".to_owned()
                        },
                        a.agent.clone().unwrap_or_default(),
                    )
                }
                None => (
                    String::new(),
                    default_project_id,
                    String::new(),
                    None,
                    None,
                    true,
                    "skip".to_owned(),
                    "skip".to_owned(),
                    String::new(),
                ),
            };
        let schedule = ScheduleFields::new(source.map(|a| &a.schedule), &zone);
        let active_from_str = schedule.builder.active_from.clone();
        let active_until_str = schedule.builder.active_until.clone();
        let advanced_open = !active_from_str.is_empty()
            || !active_until_str.is_empty()
            || !agent.is_empty()
            || overlap != "skip"
            || catch_up != "skip";

        Self {
            editing_id: editing.then(|| source.map(|a| a.id.clone())).flatten(),
            title_name: source.map(|a| a.name.clone()).unwrap_or_default(),
            name: TextEdit::new(name),
            project_id,
            project_menu_open: false,
            prompt: TextEdit::new(prompt),
            schedule,
            model,
            model_picker: picker::PickerState::default(),
            ttl: TtlFieldState::new(ttl_secs),
            enabled,
            advanced_open,
            overlap,
            catch_up,
            active_from: TextEdit::new(active_from_str),
            active_until: TextEdit::new(active_until_str),
            agent: TextEdit::new(agent),
            submitted: false,
            schedule_error: None,
            form_error: None,
        }
    }
}

pub fn open(s: &mut State, source: Option<&Automation>, editing: bool) {
    let default_project_id = if s.automations.projects.len() == 1 {
        s.automations.projects[0].id.clone()
    } else {
        String::new()
    };
    s.automations.editor = Some(AutomationEditorState::new(
        source,
        editing,
        default_project_id,
    ));
    sync_and_preview(s);
}

pub fn sync_and_preview(s: &mut State) {
    let Some(ed) = s.automations.editor.as_mut() else {
        return;
    };
    ed.schedule.builder.active_from = ed.active_from.text.trim().to_owned();
    ed.schedule.builder.active_until = ed.active_until.text.trim().to_owned();
    ed.schedule_error = None;
    ed.form_error = None;
    ed.schedule.preview_seq += 1;
    ed.schedule.preview_refused = false;
    ed.schedule.preview_error = None;
    match ed.schedule.current().build() {
        Ok(schedule) => {
            let seq = ed.schedule.preview_seq;
            ed.schedule.preview_loading = true;
            if ed.schedule.preview.as_ref().is_some_and(|p| !p.valid) {
                ed.schedule.preview = None;
            }
            s.preferences
                .send_global(Command::PreviewAutomationSchedule { seq, schedule });
        }
        Err(_) => {
            ed.schedule.preview = None;
            ed.schedule.preview_loading = false;
        }
    }
}

pub(super) fn ed_mut(s: &mut State) -> &mut AutomationEditorState {
    s.automations
        .editor
        .as_mut()
        .expect("automation editor must be open")
}

pub(super) fn cancel(s: &mut State) {
    if s.automations
        .editor
        .as_ref()
        .is_some_and(|ed| ed.schedule.saving)
    {
        return;
    }
    let back = match s
        .automations
        .editor
        .as_ref()
        .and_then(|e| e.editing_id.clone())
    {
        Some(id) => AutomationRoute::Detail { id },
        None => AutomationRoute::List,
    };
    navigate(s, back);
}

pub(super) fn save(s: &mut State) {
    let Some(ed) = s.automations.editor.as_mut() else {
        return;
    };
    if ed.schedule.saving {
        return;
    }
    ed.submitted = true;
    ed.form_error = None;
    ed.schedule_error = None;
    ed.schedule.builder.active_from = ed.active_from.text.trim().to_owned();
    ed.schedule.builder.active_until = ed.active_until.text.trim().to_owned();

    let name = ed.name.text.trim().to_owned();
    let project_id = ed.project_id.clone();
    let prompt = ed.prompt.text.clone();
    let ttl_err = ed.ttl.validation_error();
    let built = ed.schedule.current().build();
    let refused = ed.schedule.refused();

    if name.is_empty()
        || project_id.is_empty()
        || prompt.trim().is_empty()
        || ttl_err.is_some()
        || built.is_err()
        || refused
    {
        return;
    }

    let Ok(schedule) = built else {
        return;
    };
    let agent = ed.agent.text.trim();
    let input = FullAutomationInput {
        name,
        project_id,
        prompt,
        schedule,
        enabled: ed.enabled,
        model: ed.model.clone(),
        agent: (!agent.is_empty()).then(|| agent.to_owned()),
        session_ttl_seconds: ed.ttl.effective_seconds(),
        overlap: ed.overlap.clone(),
        catch_up: ed.catch_up.clone(),
    };
    ed.schedule.saving = true;
    let cmd = match ed.editing_id.clone() {
        Some(id) => Command::UpdateAutomation { id, input },
        None => Command::CreateAutomation { input },
    };
    s.preferences.send_global(cmd);
}

pub fn view(s: &State, theme: &Theme, narrow: bool) -> El {
    let Some(ed) = s.automations.editor.as_ref() else {
        return super::detail::view(s, "", theme, narrow);
    };

    let title = if ed.editing_id.is_some() {
        format!("Edit {}", ed.title_name)
    } else {
        "New automation".to_owned()
    };
    let header = pane_header(theme, &title, None, true, None, FORM_MAX, narrow);

    let name_err =
        (ed.submitted && ed.name.text.trim().is_empty()).then_some("Give the automation a name");
    let proj_err = (ed.submitted && ed.project_id.is_empty()).then_some("Pick a project");
    let prompt_err = (ed.submitted && ed.prompt.text.trim().is_empty())
        .then_some("Write the prompt each run sends");
    let ttl_err = ed.submitted.then(|| ed.ttl.validation_error()).flatten();
    let has_form_errors =
        name_err.is_some() || proj_err.is_some() || prompt_err.is_some() || ttl_err.is_some();

    let current_builder = ed.schedule.current();
    let mut sched_children = vec![builder_box(
        &ed.schedule,
        &current_builder,
        theme,
        SCHEDULE_TARGET,
    )];
    if let Some(err) = &ed.schedule_error {
        sched_children.push(
            text(err.clone())
                .font(theme.text(size::SMALL, 450.0))
                .color(theme.danger)
                .wrap()
                .w_full(),
        );
    }

    let scroll_body = row().w_full().justify_center().child(
        col()
            .w_full()
            .max_w(FORM_MAX)
            .px(if narrow { space::L } else { space::XL })
            .py(space::L)
            .gap(space::L)
            .child(what_section(
                ed,
                &s.automations.projects,
                theme,
                name_err,
                proj_err,
                prompt_err,
            ))
            .child(section_card(theme, "Schedule", sched_children))
            .child(run_section(s, ed, theme, ttl_err))
            .child(advanced_section(ed, theme)),
    );

    let blocked = current_builder.build().is_err() || ed.schedule.refused();
    let footer = footer_bar(ed, theme, FORM_MAX, narrow, blocked, has_form_errors);

    col()
        .key("auto-editor-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(header)
        .child(
            col().w_full().grow(1.0).min_h(0.0).child(
                col()
                    .w_full()
                    .h_full()
                    .min_h(0.0)
                    .scroll(rune::ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(scroll_body),
            ),
        )
        .child(footer)
}

pub fn overlays(s: &State, theme: &Theme, width: f32, height: f32, narrow: bool) -> Vec<El> {
    let Some(ed) = s.automations.editor.as_ref() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if ed.project_menu_open {
        let opts = project_options(&s.automations.projects);
        out.push(kit::select_menu(
            theme,
            "auto-ed-project",
            &opts,
            &ed.project_id,
            260.0,
            move |st: &mut State, i| {
                let id = st
                    .automations
                    .projects
                    .get(i)
                    .map(|p| p.id.clone())
                    .unwrap_or_default();
                let ed = ed_mut(st);
                ed.project_id = id;
                ed.project_menu_open = false;
            },
            |st: &mut State| ed_mut(st).project_menu_open = false,
        ));
    }
    out.extend(builder_menu(&ed.schedule, theme, SCHEDULE_TARGET));
    out.extend(ttl_menu(&ed.ttl, theme, ttl_target));
    if ed.model_picker.open {
        out.push(kit::picker::view(
            theme,
            &ed.model_picker,
            picker_data(s),
            picker_host(),
            kit::picker::Frame {
                anchor: "auto-ed-model-btn",
                width: kit::picker::frame_width(width, narrow),
                window_height: height,
                sheet: narrow,
            },
        ));
    }
    out
}

pub(super) fn section_card(theme: &Theme, title: &str, children: Vec<El>) -> El {
    let mut body = col().w_full().gap(space::L);
    for child in children {
        body = body.child(child);
    }
    col()
        .w_full()
        .padding(space::L)
        .gap(space::M)
        .radius(radius::XL)
        .fill(theme.panel)
        .border(1.0, theme.hairline)
        .child(
            text(title.to_owned())
                .font(theme.text(size::UI, 600.0))
                .color(theme.fg),
        )
        .child(body)
}

pub(super) fn field_row(
    theme: &Theme,
    label: &str,
    hint: Option<&str>,
    error: Option<&str>,
    control: El,
) -> El {
    let mut out = col()
        .w_full()
        .gap(space::XS)
        .child(
            text(label.to_owned())
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.fg),
        )
        .child(control);
    if let Some(err) = error {
        out = out.child(
            text(err.to_owned())
                .font(theme.text(size::TINY, 450.0))
                .color(theme.danger),
        );
    } else if let Some(h) = hint {
        out = out.child(
            text(h.to_owned())
                .font(theme.text(size::TINY, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        );
    }
    out
}
