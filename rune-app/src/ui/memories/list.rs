//! Memories list, search/filters, grouping, create, edit, pin, reject, delete,
//! and virtualized rows (`MemoriesSection.tsx`, `MemoryRow.tsx`).

use std::borrow::Cow;

use rune::{El, col, row, text};

use super::super::State;
use super::super::kit::{self, Look, Theme, Tone, icons, radius, size, space};
use super::list_forms;
use super::list_row::render_entry;
use crate::model::settings::memory::{
    GROUP_PREVIEW_COUNT, MemoryRecord, group_memories, visible_memories,
};
use crate::model::sidebar::types::Project;

#[derive(Clone, Debug)]
pub enum MemoryListEntry {
    GroupHeader {
        key: String,
        group_key: String,
        label: String,
        is_project: bool,
        count: usize,
        collapsed: bool,
        leading_gap: bool,
    },
    Row {
        key: String,
        memory: MemoryRecord,
        is_first: bool,
        is_last: bool,
        editing: bool,
        confirm_delete: bool,
        busy: bool,
    },
    GroupToggle {
        key: String,
        group_key: String,
        total: usize,
        expanded: bool,
    },
}

fn projects_hash(projects: &[Project]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    for p in projects {
        p.id.hash(&mut hasher);
        p.name.hash(&mut hasher);
    }
    hasher.finish()
}

/// Cached grouped + flattened entries for `.virtual_rows` so scrolling 1000+ memories stays O(viewport).
#[derive(Debug, Default)]
pub struct MemoriesListCache {
    pub initialized: bool,
    pub memories_rev: u64,
    /// Hash of the project ids and names, which label the groups.
    pub projects_key: u64,
    pub version: u64,
    pub rows: Vec<MemoryListEntry>,
}

impl MemoriesListCache {
    pub fn sync(&mut self, mem: &super::MemoriesPageState, projects: &[Project]) {
        let projects_key = projects_hash(projects);
        if self.initialized
            && self.memories_rev == mem.memories_rev
            && self.projects_key == projects_key
        {
            return;
        }
        self.initialized = true;
        self.memories_rev = mem.memories_rev;
        self.projects_key = projects_key;
        self.version = self.version.wrapping_add(1);
        self.rows.clear();

        let groups = group_memories(&mem.memories, projects);
        for (group_idx, group) in groups.into_iter().enumerate() {
            let is_collapsed = mem.collapsed_groups.contains(&group.key);
            let is_expanded = mem.expanded_groups.contains(&group.key);
            let count = group.memories.len();
            self.rows.push(MemoryListEntry::GroupHeader {
                key: format!("memories-group-{}", group.key),
                group_key: group.key.clone(),
                label: group.label.clone(),
                is_project: group.project_id.is_some(),
                count,
                collapsed: is_collapsed,
                leading_gap: group_idx > 0,
            });
            if is_collapsed {
                continue;
            }
            let has_toggle = count > GROUP_PREVIEW_COUNT;
            let visible = visible_memories(&group, is_expanded);
            let visible_len = visible.len();
            for (i, memory) in visible.iter().enumerate() {
                self.rows.push(MemoryListEntry::Row {
                    key: format!("memories-row-{}", memory.id),
                    memory: memory.clone(),
                    is_first: i == 0,
                    is_last: !has_toggle && i + 1 == visible_len,
                    editing: mem.editing_id.as_deref() == Some(memory.id.as_str()),
                    confirm_delete: mem.confirm_delete_id.as_deref() == Some(memory.id.as_str()),
                    busy: mem.busy_ids.contains(&memory.id),
                });
            }
            if has_toggle {
                self.rows.push(MemoryListEntry::GroupToggle {
                    key: format!("memories-group-toggle-{}", group.key),
                    group_key: group.key,
                    total: count,
                    expanded: is_expanded,
                });
            }
        }
    }
}

pub fn view(s: &State, theme: &Theme, narrow: bool) -> El {
    let mem = &s.memories;
    let projects = &s.sidebar.store.projects;

    let add_btn = kit::small_button(
        theme,
        "memories-add-toggle",
        Some(if mem.adding {
            &icons::CLOSE
        } else {
            &icons::PLUS
        }),
        if mem.adding { "Cancel" } else { "Add memory" },
        Look::Quiet,
        State::toggle_add_memory,
    )
    .h(32.0)
    .px(space::M);

    let mut header = row().w_full().gap(space::S).center_y().child(
        text("Memories")
            .font(theme.text(size::SMALL, 600.0))
            .color(theme.fg)
            .grow(1.0)
            .min_w(0.0),
    );
    if mem.memories_loading {
        header = header.child(kit::loading_line(
            theme,
            "memories-list-loading",
            "Loading…",
            !theme.avatar_motion,
        ));
    }
    header = header.child(add_btn);

    let mut section = col()
        .key("memories-list-section")
        .w_full()
        .gap(space::M)
        .child(header);

    if mem.adding {
        section = section.child(list_forms::add_form(s, theme));
    }

    section = section.child(list_forms::filter_bar(s, theme, narrow));

    if let Some(err) = mem.memories_error.as_deref() {
        section = section.child(kit::notice(
            theme,
            "memories-list-error",
            Tone::Danger,
            err.to_owned(),
        ));
    }

    if !mem.memories_loading && mem.memories.is_empty() {
        return section.child(
            col()
                .key("memories-empty")
                .w_full()
                .padding(space::XL)
                .radius(radius::XL)
                .fill(theme.fg.alpha(0.02))
                .border(1.0, theme.hairline)
                .center()
                .child(
                    text("No memories match this view. Memories are created automatically by nightly reflection or saved by agents as you work.")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                ),
        );
    }

    let (row_count, version) = {
        let mut cache = mem.list_cache.borrow_mut();
        cache.sync(mem, projects);
        (cache.rows.len(), cache.version)
    };

    let sys_scale = theme.font_scale / s.app_prefs.font_size.scale();
    let row_theme = std::rc::Rc::new(Theme::with_font_scale(
        theme.dark,
        s.app_prefs.font_size,
        sys_scale,
    ));
    let list = col()
        .key("memories-virtual-list")
        .w_full()
        .virtual_rows(
            row_count,
            78.0,
            move |st: &State, i| {
                let cache = st.memories.list_cache.borrow();
                let key = match cache.rows.get(i) {
                    Some(MemoryListEntry::GroupHeader { key, .. })
                    | Some(MemoryListEntry::Row { key, .. })
                    | Some(MemoryListEntry::GroupToggle { key, .. }) => key.clone(),
                    None => String::new(),
                };
                Cow::Owned(key)
            },
            move |st: &State, i| {
                let cache = st.memories.list_cache.borrow();
                match cache.rows.get(i) {
                    Some(entry) => render_entry(st, &row_theme, entry),
                    None => col(),
                }
            },
        )
        .virtual_rows_version(version);

    section.child(list)
}
