//! "What to run" section of the automation editor: Name, Project picker, and Prompt.

use rune::{El, row, text};

use super::editor::{AutomationEditorState, ed_mut, field_row, section_card};
use crate::model::overview::types::ProjectRecord;
use crate::model::settings::schedule::SCHEDULE_NAME_MAX;
use crate::ui::State;
use crate::ui::kit::{
    self, SelectOption, TextFieldCb, Theme, focusable, icons, radius, size, space,
};

pub(super) fn project_options<'a>(projects: &'a [ProjectRecord]) -> Vec<SelectOption<'a>> {
    projects
        .iter()
        .map(|p| SelectOption {
            value: p.id.as_str(),
            label: if p.name.is_empty() {
                p.id.as_str()
            } else {
                p.name.as_str()
            },
        })
        .collect()
}

pub(super) fn what_section(
    ed: &AutomationEditorState,
    projects: &[ProjectRecord],
    theme: &Theme,
    name_err: Option<&str>,
    proj_err: Option<&str>,
    prompt_err: Option<&str>,
) -> El {
    let project_opts = project_options(projects);
    let selected_project = project_opts
        .iter()
        .find(|o| o.value == ed.project_id)
        .map(|o| o.label);
    let project_label = selected_project.unwrap_or("Choose a project…");
    let project_border = if proj_err.is_some() {
        theme.danger.alpha(0.75)
    } else if ed.project_menu_open && !ed.schedule.saving {
        theme.accent.alpha(0.65)
    } else {
        theme.border
    };
    let project_select = focusable(row(), theme)
        .key("auto-ed-project")
        .w_full()
        .h(36.0)
        .px(space::M)
        .gap(space::S)
        .center_y()
        .radius(radius::L)
        .fill(theme.fg.alpha(0.045))
        .border(1.0, project_border)
        .hover_fill(theme.fg.alpha(0.07))
        .role("combobox")
        .label(format!("Project: {project_label}"))
        .disabled(ed.schedule.saving)
        .on_press(|st: &mut State| {
            let open = ed_mut(st).project_menu_open;
            ed_mut(st).project_menu_open = !open;
        })
        .child(
            text(project_label.to_owned())
                .font(theme.text(size::UI, 450.0))
                .color(if selected_project.is_some() {
                    theme.fg
                } else {
                    theme.faint
                })
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(icons::view(
            if ed.project_menu_open {
                &icons::CHEVRON_UP
            } else {
                &icons::CHEVRON_DOWN
            },
            13.0,
            theme.muted,
        ));

    let prompt_box = row()
        .w_full()
        .px(space::M)
        .py(space::S)
        .radius(radius::L)
        .fill(theme.fg.alpha(0.04))
        .border(
            1.0,
            if prompt_err.is_some() {
                theme.danger.alpha(0.75)
            } else {
                theme.border
            },
        )
        .child(
            rune::text_input(&ed.prompt, theme.mono(size::SMALL + 0.5))
                .key("auto-ed-prompt")
                .return_inserts_newline(true)
                .indent_with_tab(false)
                .placeholder(
                    "Summarize new GitHub issues and failing CI runs since yesterday.",
                    theme.faint,
                )
                .color(theme.fg)
                .caret_color(theme.accent)
                .label("Prompt")
                .w_full()
                .min_h(100.0)
                .max_h(220.0)
                .on_edit(|st: &mut State| &mut ed_mut(st).prompt),
        );

    section_card(
        theme,
        "What to run",
        vec![
            field_row(
                theme,
                "Name",
                None,
                name_err,
                kit::text_field_cb(
                    theme,
                    TextFieldCb {
                        key: "auto-ed-name",
                        value: &ed.name,
                        placeholder: "Morning triage",
                        label: "Name",
                        mono: false,
                        disabled: ed.schedule.saving,
                        error: name_err.is_some(),
                        max_len: Some(SCHEDULE_NAME_MAX),
                    },
                    |st: &mut State| &mut ed_mut(st).name,
                    |_, _| {},
                ),
            ),
            field_row(
                theme,
                "Project",
                Some("Each run starts a new session in this project."),
                proj_err,
                project_select,
            ),
            field_row(
                theme,
                "Prompt",
                Some("Sent as the first message of every run."),
                prompt_err,
                prompt_box,
            ),
        ],
    )
}
