//! Pinned tab button in the tab strip (`frontend/src/components/tabs/PinnedTabButton.tsx`).

use rune::{Cursor, El, row, text};

use super::{PinnedTabDragPayload, SessionDragPayload, TabDragPayload};
use crate::model::layout::TabKind;
use crate::model::layout::pinned::tab_kind_label;
use crate::model::sidebar::status::session_ui_state;
use crate::model::sidebar::types::PinnedTabItem;
use crate::ui::kit::{self, MenuAnchor, RingState, Theme, avatar, icons, radius, size};
use crate::ui::sidebar::{self, rows};
use crate::ui::{ActivePage, State};

pub fn view(s: &State, theme: &Theme, item: &PinnedTabItem, index: usize) -> El {
    let kind_str = item.kind_str();
    let target = item.target_str();
    let label = if kind_str == "session" {
        if s.bots.iter().any(|b| b.session_id == target)
            || s.overview.store.session(target).is_some()
        {
            s.session_tab_label(target)
        } else {
            item.title
                .clone()
                .unwrap_or_else(|| tab_kind_label(kind_str).to_owned())
        }
    } else {
        item.title
            .clone()
            .unwrap_or_else(|| tab_kind_label(kind_str).to_owned())
    };
    let active = match kind_str {
        "session" => s.active_page == ActivePage::Chat && s.focused_session_id() == Some(target),
        "memories" => s.active_page == ActivePage::Memories,
        "automations" => s.active_page == ActivePage::Automations,
        _ => false,
    };
    let hovered = s.tab_ui.hovered_pinned.as_deref() == Some(item.id.as_str());
    let subtitle = if kind_str == "session" {
        session_subtitle(s, target)
    } else {
        None
    };

    let pin_id = item.id.clone();
    let pin_id_hover = item.id.clone();
    let pin_id_mid = item.id.clone();
    let pin_id_unpin = item.id.clone();
    let pin_id_drag = item.id.clone();
    let pin_id_menu = item.id.clone();
    let target_menu = target.to_owned();
    let kind_menu = match kind_str {
        "session" => TabKind::Session,
        "memories" => TabKind::Memories,
        "automations" => TabKind::Automations,
        "terminal" => TabKind::Terminal,
        "diff" => TabKind::Diff,
        "file" => TabKind::File,
        other => TabKind::Other(other.to_owned()),
    };
    let tooltip = tab_tooltip(s, &kind_menu, target, &label, false);
    let item_click = item.clone();
    let key = format!("pinned-tab-{}", item.id);
    let menu_key = key.clone();

    let mut tab = row()
        .key(key)
        .h(32.0)
        .max_w(220.0)
        .shrink_by(0.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(radius::M)
        .cursor(Cursor::Pointer)
        .no_window_drag()
        .label(label.clone())
        .help(tooltip)
        .border(1.0, if active { theme.border } else { theme.hairline })
        .fill(if active {
            theme.canvas
        } else if hovered {
            theme.hover
        } else {
            theme.panel
        })
        .child(tab_kind_icon(s, theme, &kind_menu, target, active))
        .child(
            text(label.clone())
                .font(theme.text(size::UI, 500.0))
                .color(if active { theme.fg } else { theme.muted })
                .truncate()
                .min_w(0.0),
        );

    if let Some(chip) = project_chip(s, theme, subtitle.as_deref()) {
        tab = tab.child(chip);
    }

    if hovered {
        tab = tab.child(
            row()
                .key(format!("unpin-{}", item.id))
                .w(18.0)
                .h(18.0)
                .center()
                .radius(radius::M)
                .cursor(Cursor::Pointer)
                .label(format!("Unpin {label}"))
                .help(format!("Unpin {label}"))
                .on_press(move |st: &mut State| st.unpin_tab(&pin_id_unpin))
                .child(icons::view(&icons::CLOSE, 11.0, theme.muted)),
        );
    } else {
        tab = tab.child(
            row()
                .key(format!("pin-icon-{}", item.id))
                .w(18.0)
                .h(18.0)
                .center()
                .child(icons::view(&icons::PIN, 10.0, theme.faint)),
        );
    }

    tab.on_hover_change(move |st: &mut State, is_over, _| {
        if is_over {
            st.tab_ui.hovered_pinned = Some(pin_id_hover.clone());
        } else if st.tab_ui.hovered_pinned.as_deref() == Some(pin_id_hover.as_str()) {
            st.tab_ui.hovered_pinned = None;
        }
    })
    .on_press(move |st: &mut State| st.activate_pinned_tab(&item_click))
    .on_middle_press(move |st: &mut State| st.unpin_tab(&pin_id_mid))
    .on_secondary_press(move |st: &mut State, p, _| {
        st.open_tab_menu(
            pin_id_menu.clone(),
            kind_menu.clone(),
            target_menu.clone(),
            MenuAnchor::Point([p.x, p.y]),
            Some(menu_key.clone()),
        );
    })
    .drag_payload(PinnedTabDragPayload {
        pin_id: pin_id_drag,
    })
    .on_payload_drop_as(
        move |st: &mut State, payload: &PinnedTabDragPayload, _, _| {
            if payload.pin_id != pin_id {
                st.reorder_pinned_tab(&payload.pin_id, index);
            }
        },
    )
    .on_payload_drop_as(move |st: &mut State, payload: &SessionDragPayload, _, _| {
        st.pin_session(&payload.session_id, Some(index));
    })
    .on_payload_drop_as(move |st: &mut State, payload: &TabDragPayload, _, _| {
        if payload.kind == TabKind::Session {
            st.pin_session(&payload.ref_id, Some(index));
        }
    })
}

/// Tooltip string for an open or pinned tab (`label · project / workspace` + preview suffix).
pub fn tab_tooltip(
    s: &State,
    kind: &TabKind,
    ref_id: &str,
    label: &str,
    is_preview: bool,
) -> String {
    let subtitle = (*kind == TabKind::Session)
        .then(|| session_subtitle(s, ref_id))
        .flatten();
    let base = match subtitle {
        Some(sub) => format!("{label} · {sub}"),
        None => label.to_owned(),
    };
    if is_preview {
        format!("{base} (preview — drag or pin to keep)")
    } else {
        base
    }
}

/// `project / workspace` of a session, as the web's tab tooltips add it.
pub(super) fn session_subtitle(s: &State, session_id: &str) -> Option<String> {
    let session = s.overview.store.session(session_id)?;
    let project = s
        .sidebar
        .store
        .projects
        .iter()
        .find(|p| p.id == session.project_id)
        .map(|p| p.name.as_str());
    let workspace = session
        .workspace_id
        .as_deref()
        .and_then(|wid| {
            s.sidebar
                .store
                .workspaces
                .values()
                .flatten()
                .find(|w| w.id == wid)
        })
        .map(|w| w.title());
    match (project, workspace) {
        (Some(p), Some(w)) if p != w => Some(format!("{p} / {w}")),
        (Some(p), _) => Some(p.to_owned()),
        (None, Some(w)) => Some(w.to_owned()),
        (None, None) => None,
    }
}

/// Leading icon for an open or pinned tab (`renderTabKindIcon` in `PinnedTabButton.tsx`).
pub(super) fn tab_kind_icon(
    s: &State,
    theme: &Theme,
    kind: &TabKind,
    ref_id: &str,
    active: bool,
) -> El {
    let color = if active { theme.fg } else { theme.muted };
    match kind {
        TabKind::Session => {
            if let Some(bot) = s.bots.iter().find(|b| b.session_id == ref_id) {
                return avatar::view(sidebar::face(bot), 16.0, theme);
            }
            if let Some(session) = s.overview.store.session(ref_id) {
                let engine = session
                    .selected_model
                    .as_deref()
                    .and_then(kit::engine_key)
                    .or_else(|| kit::engine_key(&session.agent))
                    .or_else(|| session.title.as_deref().and_then(kit::engine_key));
                if let Some(icon) = engine.and_then(|e| kit::provider_icon(theme, e, 14.0)) {
                    return icon;
                }
                let state = if session.summarizing || session.compacting || session.handing_off {
                    RingState::Working
                } else {
                    rows::ring_state(session_ui_state(session, false))
                };
                return kit::state_ring(theme, state);
            }
            kit::state_ring(theme, RingState::Idle)
        }
        TabKind::Terminal => icons::view(&icons::TERMINAL, 13.0, color),
        TabKind::Diff => icons::view(&icons::FILE_DIFF, 13.0, color),
        TabKind::File => icons::view(&icons::FILE_TEXT, 13.0, color),
        TabKind::Memories => icons::view(&icons::BRAIN, 13.0, color),
        TabKind::Automations => icons::view(&icons::CALENDAR, 13.0, color),
        TabKind::Other(_) => icons::view(&icons::MESSAGE, 13.0, color),
    }
}

/// Compact `project / workspace` chip shown only on `xl` (>= 1280 px) viewports.
pub(super) fn project_chip(s: &State, theme: &Theme, subtitle: Option<&str>) -> Option<El> {
    if s.drawer.window_width() < 1280.0 {
        return None;
    }
    let sub = subtitle?;
    Some(
        row()
            .key("tab-chip")
            .max_w(72.0)
            .shrink_by(0.0)
            .px(4.0)
            .radius(radius::S)
            .fill(theme.fg.alpha(0.06))
            .child(
                text(sub.to_owned())
                    .font(theme.text(10.0, 400.0))
                    .color(theme.faint)
                    .truncate()
                    .min_w(0.0),
            ),
    )
}
