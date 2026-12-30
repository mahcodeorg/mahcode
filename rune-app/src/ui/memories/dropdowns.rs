//! Dropdown menu overlays for the Memories page.

use rune::El;

use super::super::State;
use super::super::kit::{self, SelectOption, Theme};
use super::MemoriesDropdown;
use crate::model::settings::memory::{MemoryKind, MemoryScope, MemoryStatusFilter};

pub fn dropdown_overlay(s: &State, theme: &Theme) -> Option<El> {
    let which = s.memories.open_dropdown?;
    let dismiss = |st: &mut State| st.memories.open_dropdown = None;
    match which {
        MemoriesDropdown::NewKind => {
            let options: Vec<SelectOption<'_>> = MemoryKind::ALL
                .iter()
                .map(|k| SelectOption {
                    value: k.as_str(),
                    label: k.label(),
                })
                .collect();
            Some(kit::select_menu(
                theme,
                which.anchor_key(),
                &options,
                s.memories.new_kind.as_str(),
                180.0,
                |st: &mut State, idx| {
                    if let Some(&k) = MemoryKind::ALL.get(idx) {
                        st.set_new_memory_kind(k);
                    }
                },
                dismiss,
            ))
        }
        MemoriesDropdown::NewScope => {
            let options = [
                SelectOption {
                    value: "global",
                    label: "Global",
                },
                SelectOption {
                    value: "project",
                    label: "Project",
                },
            ];
            Some(kit::select_menu(
                theme,
                which.anchor_key(),
                &options,
                s.memories.new_scope.as_str(),
                140.0,
                |st: &mut State, idx| {
                    let scope = if idx == 1 && !st.sidebar.store.projects.is_empty() {
                        MemoryScope::Project
                    } else {
                        MemoryScope::Global
                    };
                    st.set_new_memory_scope(scope);
                },
                dismiss,
            ))
        }
        MemoriesDropdown::NewProject => {
            let options: Vec<SelectOption<'_>> = s
                .sidebar
                .store
                .projects
                .iter()
                .map(|p| SelectOption {
                    value: p.id.as_str(),
                    label: p.name.as_str(),
                })
                .collect();
            Some(kit::select_menu(
                theme,
                which.anchor_key(),
                &options,
                s.memories.new_project_id.as_str(),
                220.0,
                |st: &mut State, idx| {
                    if let Some(p) = st.sidebar.store.projects.get(idx) {
                        st.set_new_memory_project(p.id.clone());
                    }
                },
                dismiss,
            ))
        }
        MemoriesDropdown::FilterScope => {
            let options = [
                SelectOption {
                    value: "all",
                    label: "All scopes",
                },
                SelectOption {
                    value: "global",
                    label: "Global",
                },
                SelectOption {
                    value: "project",
                    label: "Project",
                },
            ];
            let current = s.memories.filter.scope.map_or("all", MemoryScope::as_str);
            Some(kit::select_menu(
                theme,
                which.anchor_key(),
                &options,
                current,
                150.0,
                |st: &mut State, idx| {
                    let scope = match idx {
                        1 => Some(MemoryScope::Global),
                        2 => Some(MemoryScope::Project),
                        _ => None,
                    };
                    st.set_filter_scope(scope);
                },
                dismiss,
            ))
        }
        MemoriesDropdown::FilterProject => {
            let mut options = vec![SelectOption {
                value: "",
                label: "All projects",
            }];
            for p in &s.sidebar.store.projects {
                options.push(SelectOption {
                    value: p.id.as_str(),
                    label: p.name.as_str(),
                });
            }
            Some(kit::select_menu(
                theme,
                which.anchor_key(),
                &options,
                s.memories.filter.project_id.as_str(),
                220.0,
                |st: &mut State, idx| {
                    let pid = if idx == 0 {
                        String::new()
                    } else {
                        st.sidebar
                            .store
                            .projects
                            .get(idx - 1)
                            .map(|p| p.id.clone())
                            .unwrap_or_default()
                    };
                    st.set_filter_project(pid);
                },
                dismiss,
            ))
        }
        MemoriesDropdown::FilterKind => {
            let mut options = vec![SelectOption {
                value: "all",
                label: "All kinds",
            }];
            for k in MemoryKind::ALL {
                options.push(SelectOption {
                    value: k.as_str(),
                    label: k.label(),
                });
            }
            let current = s.memories.filter.kind.map_or("all", MemoryKind::as_str);
            Some(kit::select_menu(
                theme,
                which.anchor_key(),
                &options,
                current,
                180.0,
                |st: &mut State, idx| {
                    let kind = if idx == 0 {
                        None
                    } else {
                        MemoryKind::ALL.get(idx - 1).copied()
                    };
                    st.set_filter_kind(kind);
                },
                dismiss,
            ))
        }
        MemoriesDropdown::FilterStatus => {
            let options: Vec<SelectOption<'_>> = MemoryStatusFilter::ALL
                .iter()
                .map(|f| SelectOption {
                    value: f.as_str(),
                    label: f.label(),
                })
                .collect();
            Some(kit::select_menu(
                theme,
                which.anchor_key(),
                &options,
                s.memories.filter.status.as_str(),
                180.0,
                |st: &mut State, idx| {
                    if let Some(&status) = MemoryStatusFilter::ALL.get(idx) {
                        st.set_filter_status(status);
                    }
                },
                dismiss,
            ))
        }
    }
}
