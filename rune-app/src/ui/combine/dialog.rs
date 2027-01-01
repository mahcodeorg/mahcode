use std::collections::BTreeSet;

use rune::{El, ScrollSpec, Tx, col, row, text_input};

use super::{State, view::line};
use crate::ui::kit::{self, Look, Theme, icons, radius, size, space};

pub(in crate::ui) fn dialog(s: &State, theme: &Theme, narrow: bool) -> Option<El> {
    let dialog = s.combine.dialog.as_ref()?;
    let count = dialog.ids.len();
    let pending = dialog.pending.is_some();
    let eligibility = s.combine_sources(&dialog.ids);
    // While the start is in flight the job's own lock is expected, not an error. Too few
    // sources outranks what the daemon said about an earlier try.
    let blocked = eligibility.as_ref().err().copied().filter(|_| !pending);
    let error = match dialog.error.as_deref() {
        Some(error) if count >= 2 => Some(error),
        _ => blocked,
    };
    let heading = format!("Combine {count} sessions");
    let placeholder = format!("Combined session ({count} sessions)");
    let sessions: Vec<_> = dialog
        .ids
        .iter()
        .filter_map(|id| s.overview.store.session(id))
        .collect();
    let across = sessions
        .iter()
        .map(|session| &session.workspace_id)
        .collect::<BTreeSet<_>>()
        .len()
        > 1;
    let mut list = col()
        .w_full()
        .gap(space::XS)
        .padding(space::S)
        .radius(radius::M)
        .fill(theme.canvas)
        .child(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .child(line(theme, format!("Selected sessions ({count})"), theme.muted).grow(1.0))
                .children(across.then(|| line(theme, "Across worktrees", theme.faint))),
        );
    let mut titles = col().w_full().gap(space::XS);
    for session in sessions {
        let workspace = across
            .then(|| {
                s.sidebar
                    .store
                    .workspaces_for(&session.project_id)
                    .iter()
                    .find(|ws| Some(&ws.id) == session.workspace_id.as_ref())
                    .map(|ws| ws.display_name.as_deref().unwrap_or(&ws.name))
            })
            .flatten();
        titles = titles.child(
            row()
                .w_full()
                .gap(space::XS)
                .center_y()
                .children(
                    session
                        .private
                        .then(|| icons::view(&icons::LOCK, 12.0, theme.muted)),
                )
                .child(
                    line(theme, session.label(), theme.fg)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .children(
                    workspace.map(|name| line(theme, name, theme.muted).truncate().max_w(120.0)),
                ),
        );
    }
    list = list.child(
        col()
            .w_full()
            .min_h(0.0)
            .max_h(108.0)
            .scroll(ScrollSpec::default())
            .child(titles),
    );
    let input = text_input(&dialog.title, theme.text(size::UI, 400.0))
        .key("combine-title")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .label("Title (optional)")
        .placeholder(kit::placeholder(&placeholder), theme.faint)
        .color(theme.fg)
        .caret_color(theme.accent)
        .read_only(pending)
        .on_edit(|s: &mut State| &mut s.combine.dialog.as_mut().unwrap().title)
        .on_submit(|s: &mut State, _: &mut Tx| s.start_combine());
    let body = col()
        .w_full()
        .gap(space::S)
        .child(
            col()
                .w_full()
                .px(space::L)
                .gap(space::S)
                .child(list)
                .child(line(theme, "Title (optional)", theme.muted))
                .child(
                    row()
                        .w_full()
                        .min_h(36.0)
                        .px(space::M)
                        .center_y()
                        .radius(radius::M)
                        .fill(theme.canvas)
                        .child(input),
                ),
        )
        .child(kit::checkbox_row(
            theme,
            "combine-delete",
            "Delete source sessions after combining",
            Some("Uncheck to archive them instead."),
            dialog.delete_sources,
            pending,
            |s: &mut State| {
                if let Some(dialog) = &mut s.combine.dialog {
                    dialog.delete_sources = !dialog.delete_sources;
                }
            },
        ))
        .child(kit::checkbox_row(
            theme,
            "combine-memory",
            "Also save lasting knowledge to Memory",
            Some("Extracts key preferences and conventions into project memory."),
            dialog.save_memory,
            pending,
            |s: &mut State| {
                if let Some(dialog) = &mut s.combine.dialog {
                    dialog.save_memory = !dialog.save_memory;
                }
            },
        ))
        .children(error.map(|error| {
            let mut notice = col()
                .w_full()
                .px(space::L)
                .gap(space::XS)
                .child(line(theme, error, theme.danger).role("alert"));
            if error.contains("Choose a utility model first") {
                notice = notice.child(kit::link_button(
                    theme,
                    "combine-settings",
                    "Open Settings",
                    |s: &mut State| {
                        s.close_combine_dialog();
                        s.open_app_settings(Some(
                            crate::model::app_prefs::SettingsSection::Utility,
                        ));
                    },
                ));
            }
            notice
        }));
    let footer = row()
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::S)
        .justify_end()
        .child(
            kit::small_button(
                theme,
                "combine-dismiss",
                None,
                "Cancel",
                Look::Quiet,
                State::close_combine_dialog,
            )
            .disabled(pending),
        )
        .child(
            kit::small_button(
                theme,
                "combine-confirm",
                None,
                if pending { "Starting…" } else { &heading },
                Look::Accent,
                State::start_combine,
            )
            .disabled(pending || eligibility.is_err()),
        );
    Some(kit::sheet_dialog_tx(
        theme,
        kit::Dialog {
            key: "combine-dialog",
            title: &heading,
            subtitle: Some(
                "Summarizes and cross-references these sessions into a single fresh thread.".into(),
            ),
            width: 460.0,
            body: col()
                .w_full()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(body),
            footer: Some(footer),
        },
        narrow,
        |s: &mut State, _: &mut Tx| s.close_combine_dialog(),
    ))
}
