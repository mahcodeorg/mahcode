//! Add-memory form and filter bar of the Memories list (`MemoriesSection.tsx`).

use rune::{El, col, el, row};

use super::super::State;
use super::super::kit::{self, Look, Search, Select, SelectOption, TextArea, Theme, radius, space};
use super::{MemoriesDropdown, disabled_button};
use crate::model::settings::memory::{MemoryKind, MemoryScope};

/// Inline form for a new memory.
pub(super) fn add_form(s: &State, theme: &Theme) -> El {
    let mem = &s.memories;
    let projects = &s.sidebar.store.projects;
    let new_project_label = projects
        .iter()
        .find(|p| p.id == mem.new_project_id)
        .map(|p| p.name.as_str())
        .unwrap_or("Project");
    let new_scope_opts = [
        SelectOption {
            value: "global",
            label: "Global",
        },
        SelectOption {
            value: "project",
            label: "Project",
        },
    ];
    let save_disabled = mem.new_content.text.trim().is_empty()
        || mem.submitting
        || (mem.new_scope == MemoryScope::Project && mem.new_project_id.is_empty());
    let save_btn = if save_disabled {
        disabled_button(theme, "memories-new-save", "Save memory")
    } else {
        kit::small_button(
            theme,
            "memories-new-save",
            None,
            if mem.submitting {
                "Saving…"
            } else {
                "Save memory"
            },
            Look::Accent,
            State::submit_new_memory,
        )
        .h(34.0)
        .px(space::M)
    };

    let mut controls = row()
        .w_full()
        .gap(space::S)
        .center_y()
        .child(kit::select(
            theme,
            Select {
                key: MemoriesDropdown::NewKind.anchor_key(),
                label: "Kind",
                current: mem.new_kind.as_str(),
                options: &[SelectOption {
                    value: mem.new_kind.as_str(),
                    label: mem.new_kind.label(),
                }],
                open: mem.open_dropdown == Some(MemoriesDropdown::NewKind),
                error: false,
                disabled: false,
            },
            |st: &mut State| st.toggle_memories_dropdown(MemoriesDropdown::NewKind),
        ))
        .child(kit::select(
            theme,
            Select {
                key: MemoriesDropdown::NewScope.anchor_key(),
                label: "Scope",
                current: mem.new_scope.as_str(),
                options: &new_scope_opts,
                open: mem.open_dropdown == Some(MemoriesDropdown::NewScope),
                error: false,
                disabled: false,
            },
            |st: &mut State| st.toggle_memories_dropdown(MemoriesDropdown::NewScope),
        ));

    if mem.new_scope == MemoryScope::Project {
        controls = controls.child(kit::select(
            theme,
            Select {
                key: MemoriesDropdown::NewProject.anchor_key(),
                label: "Project",
                current: mem.new_project_id.as_str(),
                options: &[SelectOption {
                    value: mem.new_project_id.as_str(),
                    label: new_project_label,
                }],
                open: mem.open_dropdown == Some(MemoriesDropdown::NewProject),
                error: false,
                disabled: projects.is_empty(),
            },
            |st: &mut State| st.toggle_memories_dropdown(MemoriesDropdown::NewProject),
        ));
    }
    controls = controls.child(el().grow(1.0).min_w(0.0)).child(save_btn);

    col()
        .key("memories-add-form")
        .w_full()
        .padding(space::L)
        .gap(space::M)
        .radius(radius::XL)
        .fill(theme.fg.alpha(0.025))
        .border(1.0, theme.hairline)
        .child(kit::text_area(
            theme,
            TextArea {
                key: "memories-new-content",
                label: None,
                value: &mem.new_content,
                placeholder: "e.g. Always run cargo clippy before committing...",
                hint: None,
                error: None,
                min_h: 56.0,
                max_h: 120.0,
                mono: false,
                disabled: mem.submitting,
                edit: |st: &mut State| &mut st.memories.new_content,
                changed: |_, _| {},
            },
        ))
        .child(controls)
}

/// Search field and scope / project / kind / status selects.
pub(super) fn filter_bar(s: &State, theme: &Theme, narrow: bool) -> El {
    let mem = &s.memories;
    let projects = &s.sidebar.store.projects;
    let scope_value = mem.filter.scope.map_or("all", MemoryScope::as_str);
    let scope_label = mem.filter.scope.map_or("All scopes", MemoryScope::label);
    let kind_value = mem.filter.kind.map_or("all", MemoryKind::as_str);
    let kind_label = mem.filter.kind.map_or("All kinds", MemoryKind::label);
    let status_value = mem.filter.status.as_str();
    let status_label = mem.filter.status.label();

    let search_el = kit::search_field(
        theme,
        Search {
            key: "memories-search",
            value: &mem.search_edit,
            placeholder: "Search memories…",
            autofocus: false,
        },
        |st: &mut State| &mut st.memories.search_edit,
        |st: &mut State, _| st.on_memories_search_change(),
    );

    let scope_select = kit::select(
        theme,
        Select {
            key: MemoriesDropdown::FilterScope.anchor_key(),
            label: "Scope",
            current: scope_value,
            options: &[SelectOption {
                value: scope_value,
                label: scope_label,
            }],
            open: mem.open_dropdown == Some(MemoriesDropdown::FilterScope),
            error: false,
            disabled: false,
        },
        |st: &mut State| st.toggle_memories_dropdown(MemoriesDropdown::FilterScope),
    );

    let project_select = (mem.filter.scope == Some(MemoryScope::Project) && !projects.is_empty())
        .then(|| {
            let proj_label = if mem.filter.project_id.is_empty() {
                "All projects"
            } else {
                projects
                    .iter()
                    .find(|p| p.id == mem.filter.project_id)
                    .map(|p| p.name.as_str())
                    .unwrap_or("All projects")
            };
            kit::select(
                theme,
                Select {
                    key: MemoriesDropdown::FilterProject.anchor_key(),
                    label: "Project",
                    current: mem.filter.project_id.as_str(),
                    options: &[SelectOption {
                        value: mem.filter.project_id.as_str(),
                        label: proj_label,
                    }],
                    open: mem.open_dropdown == Some(MemoriesDropdown::FilterProject),
                    error: false,
                    disabled: false,
                },
                |st: &mut State| st.toggle_memories_dropdown(MemoriesDropdown::FilterProject),
            )
        });

    let kind_select = kit::select(
        theme,
        Select {
            key: MemoriesDropdown::FilterKind.anchor_key(),
            label: "Kind",
            current: kind_value,
            options: &[SelectOption {
                value: kind_value,
                label: kind_label,
            }],
            open: mem.open_dropdown == Some(MemoriesDropdown::FilterKind),
            error: false,
            disabled: false,
        },
        |st: &mut State| st.toggle_memories_dropdown(MemoriesDropdown::FilterKind),
    );

    let status_select = kit::select(
        theme,
        Select {
            key: MemoriesDropdown::FilterStatus.anchor_key(),
            label: "Status",
            current: status_value,
            options: &[SelectOption {
                value: status_value,
                label: status_label,
            }],
            open: mem.open_dropdown == Some(MemoriesDropdown::FilterStatus),
            error: false,
            disabled: false,
        },
        |st: &mut State| st.toggle_memories_dropdown(MemoriesDropdown::FilterStatus),
    );

    if narrow {
        let mut row1 = row()
            .w_full()
            .gap(space::S)
            .child(col().grow(1.0).min_w(0.0).child(scope_select))
            .child(col().grow(1.0).min_w(0.0).child(kind_select));
        let mut row2 = row()
            .w_full()
            .gap(space::S)
            .child(col().grow(1.0).min_w(0.0).child(status_select));
        if let Some(ps) = project_select {
            row2 = row2.child(col().grow(1.0).min_w(0.0).child(ps));
        }
        let _ = &mut row1;
        col()
            .key("memories-filter-bar")
            .w_full()
            .gap(space::S)
            .child(col().w_full().child(search_el))
            .child(row1)
            .child(row2)
    } else {
        let mut selects_row = row().gap(space::S).center_y().child(scope_select);
        if let Some(ps) = project_select {
            selects_row = selects_row.child(ps);
        }
        selects_row = selects_row.child(kind_select).child(status_select);
        row()
            .key("memories-filter-bar")
            .w_full()
            .gap(space::S)
            .center_y()
            .child(col().grow(1.0).min_w(160.0).child(search_el))
            .child(selects_row)
    }
}
