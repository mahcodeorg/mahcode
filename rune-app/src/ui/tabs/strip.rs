//! Desktop tab strip (`frontend/src/components/tabs/TabStrip.tsx`, wide >= 900 px).

use rune::{Cursor, Cx, El, col, el, row, text};

use super::{PinnedTabDragPayload, SessionDragPayload, TabDragPayload, pinned};
use crate::model::layout::TabKind;
use crate::model::layout::pinned::is_tab_pinned;
use crate::ui::State;
use crate::ui::kit::{self, MenuAnchor, Theme, icons, radius, size};

pub struct StripBar {
    pub sidebar_open: bool,
    pub inset: f32,
    pub top_inset: f32,
    pub height: f32,
}

pub fn view(s: &State, cx: &Cx<State>, theme: &Theme, bar: StripBar) -> El {
    let fold = kit::icon_button(
        theme,
        "show-sidebar",
        &icons::PANEL_LEFT,
        if bar.sidebar_open {
            "Hide sidebar"
        } else {
            "Show sidebar"
        },
        State::toggle_panel_sidebar_open,
    )
    .checked(bar.sidebar_open)
    .no_window_drag();

    let pinned_tabs = s.pinned_tabs();
    let session_dragging = cx.active_app_drag().is_some_and(|drag| {
        drag.payload.downcast_ref::<SessionDragPayload>().is_some()
            || drag.payload.downcast_ref::<TabDragPayload>().is_some()
    });

    let mut list = row()
        .key("tab-strip-list")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .gap(4.0)
        .center_y()
        .on_payload_drop_as(|st: &mut State, payload: &SessionDragPayload, _, _| {
            st.pin_session(&payload.session_id, None);
        })
        .on_payload_drop_as(|st: &mut State, payload: &TabDragPayload, _, _| {
            st.pin_session(&payload.session_id, None);
        })
        .on_payload_drop_as(|st: &mut State, payload: &PinnedTabDragPayload, _, _| {
            let end = st.pinned_tabs().len();
            st.reorder_pinned_tab(&payload.pin_id, end);
        });

    for (index, item) in pinned_tabs.iter().enumerate() {
        list = list.child(pinned::view(s, theme, item, index));
    }

    if session_dragging {
        list = list.child(
            row()
                .key("pin-drop-indicator")
                .h(28.0)
                .shrink_by(0.0)
                .px(8.0)
                .gap(4.0)
                .center_y()
                .radius(radius::M)
                .border(1.0, theme.accent)
                .child(icons::view(&icons::PIN, 11.0, theme.accent))
                .child(
                    text("Drop to pin")
                        .font(theme.text(size::TINY, 500.0))
                        .color(theme.accent),
                ),
        );
    }

    let visible_tabs: Vec<(String, TabKind, String, Option<String>, bool)> = s
        .layout
        .as_ref()
        .and_then(|layout| {
            let group = layout.groups.get(&layout.active_group_id)?;
            let active_id = group.active_tab_id.as_deref();
            let mut out = Vec::new();
            for tid in &group.tab_ids {
                let Some(tab) = layout.tabs.get(tid) else {
                    continue;
                };
                match &tab.kind {
                    TabKind::Session => {
                        if !is_tab_pinned(pinned_tabs, "session", &tab.ref_id)
                            && active_id == Some(tid.as_str())
                        {
                            out.push((
                                tab.id.clone(),
                                tab.kind.clone(),
                                tab.ref_id.clone(),
                                tab.title.clone(),
                                true,
                            ));
                        }
                    }
                    TabKind::Memories | TabKind::Automations => {
                        if !is_tab_pinned(pinned_tabs, tab.kind.as_str(), &tab.ref_id) {
                            out.push((
                                tab.id.clone(),
                                tab.kind.clone(),
                                tab.ref_id.clone(),
                                tab.title.clone(),
                                false,
                            ));
                        }
                    }
                    _ => {
                        out.push((
                            tab.id.clone(),
                            tab.kind.clone(),
                            tab.ref_id.clone(),
                            tab.title.clone(),
                            false,
                        ));
                    }
                }
            }
            Some(out)
        })
        .unwrap_or_default();

    if !pinned_tabs.is_empty() && !visible_tabs.is_empty() {
        list = list.child(
            el().key("tab-strip-divider")
                .w(1.0)
                .h(16.0)
                .mx(4.0)
                .shrink_by(0.0)
                .fill(theme.hairline),
        );
    }

    let group_id = s
        .layout
        .as_ref()
        .map(|l| l.active_group_id.clone())
        .unwrap_or_else(|| "group-1".to_owned());

    for (index, (tab_id, kind, ref_id, title_override, is_preview)) in
        visible_tabs.into_iter().enumerate()
    {
        list = list.child(preview_tab_el(
            s,
            theme,
            &group_id,
            &tab_id,
            &kind,
            &ref_id,
            title_override.as_deref(),
            is_preview,
            index,
        ));
    }

    let line = row()
        .key("tab-strip")
        .w_full()
        .h(bar.height)
        .shrink_by(0.0)
        .pt(bar.top_inset)
        .pl(10.0 + bar.inset)
        .pr(10.0)
        .gap(8.0)
        .center_y()
        .fill(theme.panel)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
        .window_drag()
        .child(fold)
        .child(list);

    col().w_full().shrink_by(0.0).child(line)
}

#[allow(clippy::too_many_arguments)]
fn preview_tab_el(
    s: &State,
    theme: &Theme,
    group_id: &str,
    tab_id: &str,
    kind: &TabKind,
    ref_id: &str,
    title_override: Option<&str>,
    is_preview: bool,
    index: usize,
) -> El {
    let label = if let Some(t) = title_override.filter(|t| !t.trim().is_empty()) {
        t.to_owned()
    } else if *kind == TabKind::Session {
        s.session_tab_label(ref_id)
    } else {
        kind.label().to_owned()
    };
    let hovered = s.tab_ui.hovered_tab.as_deref() == Some(tab_id);
    let is_bot = *kind == TabKind::Session && s.bots.iter().any(|b| b.session_id == ref_id);
    let lead_icon = match kind {
        TabKind::Session if is_bot => &icons::BOT,
        TabKind::Session => &icons::MESSAGE,
        TabKind::Diff => &icons::FILE_DIFF,
        TabKind::File | TabKind::Terminal | TabKind::Other(_) => &icons::FILE_TEXT,
        TabKind::Memories => &icons::SPARK,
        TabKind::Automations => &icons::CALENDAR,
    };
    let active = s
        .layout
        .as_ref()
        .and_then(|l| l.groups.get(group_id))
        .and_then(|g| g.active_tab_id.as_deref())
        == Some(tab_id);
    let tooltip = if is_preview {
        format!("{label} (preview — drag or pin to keep)")
    } else {
        label.clone()
    };

    let tab_id_hover = tab_id.to_owned();
    let tab_id_click = tab_id.to_owned();
    let tab_id_mid = tab_id.to_owned();
    let tab_id_close = tab_id.to_owned();
    let tab_id_drag = tab_id.to_owned();
    let tab_id_menu = tab_id.to_owned();
    let gid_click = group_id.to_owned();
    let gid_drop = group_id.to_owned();
    let sid_pin = ref_id.to_owned();
    let sid_drag = ref_id.to_owned();
    let sid_menu = ref_id.to_owned();
    let key = format!("tab-{tab_id}");
    let menu_key = key.clone();

    let mut label_font = theme.text(size::UI, 500.0);
    if is_preview {
        label_font = label_font.italic();
    }

    let mut tab = row()
        .key(key)
        .h(30.0)
        .max_w(240.0)
        .shrink_by(0.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(radius::M)
        .cursor(Cursor::Pointer)
        .no_window_drag()
        .label(tooltip)
        .border(1.0, if active { theme.border } else { theme.hairline })
        .fill(if active { theme.raised } else { theme.panel })
        .child(icons::view(
            lead_icon,
            13.0,
            if active { theme.fg } else { theme.muted },
        ))
        .child(
            text(label.clone())
                .font(label_font)
                .color(if active { theme.fg } else { theme.muted })
                .truncate()
                .min_w(0.0),
        );

    if is_preview {
        tab = tab.child(
            row()
                .key(format!("pin-tab-{tab_id}"))
                .w(18.0)
                .h(18.0)
                .center()
                .radius(radius::M)
                .cursor(Cursor::Pointer)
                .label(format!("Pin {label}"))
                .on_press(move |st: &mut State| st.pin_session(&sid_pin, None))
                .child(icons::view(&icons::PIN, 11.0, theme.faint)),
        );
    }

    if hovered {
        tab = tab.child(
            row()
                .key(format!("close-tab-{tab_id}"))
                .w(18.0)
                .h(18.0)
                .center()
                .radius(radius::M)
                .cursor(Cursor::Pointer)
                .label(format!("Close {label}"))
                .on_press(move |st: &mut State| st.close_layout_tab(&tab_id_close))
                .child(icons::view(&icons::CLOSE, 11.0, theme.muted)),
        );
    } else {
        tab = tab.child(
            el().key(format!("close-slot-{tab_id}"))
                .w(18.0)
                .h(18.0)
                .shrink_by(0.0),
        );
    }

    tab.on_hover_change(move |st: &mut State, is_over, _| {
        if is_over {
            st.tab_ui.hovered_tab = Some(tab_id_hover.clone());
        } else if st.tab_ui.hovered_tab.as_deref() == Some(tab_id_hover.as_str()) {
            st.tab_ui.hovered_tab = None;
        }
    })
    .on_press(move |st: &mut State| st.activate_layout_tab(&gid_click, &tab_id_click))
    .on_middle_press(move |st: &mut State| st.close_layout_tab(&tab_id_mid))
    .on_secondary_press(move |st: &mut State, p, _| {
        st.open_tab_menu(
            tab_id_menu.clone(),
            sid_menu.clone(),
            MenuAnchor::Point([p.x, p.y]),
            Some(menu_key.clone()),
        );
    })
    .drag_payload(TabDragPayload {
        tab_id: tab_id_drag,
        session_id: sid_drag,
    })
    .on_payload_drop_as(move |st: &mut State, payload: &TabDragPayload, _, _| {
        st.reorder_tab(&payload.tab_id, &gid_drop, index);
    })
}
