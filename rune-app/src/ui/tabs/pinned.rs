//! Pinned tab button in the tab strip (`frontend/src/components/tabs/PinnedTabButton.tsx`).

use rune::{Cursor, El, row, text};

use super::{PinnedTabDragPayload, SessionDragPayload, TabDragPayload};
use crate::model::layout::pinned::tab_kind_label;
use crate::model::sidebar::types::PinnedTabItem;
use crate::ui::State;
use crate::ui::kit::{MenuAnchor, Theme, icons, radius, size};

pub fn view(s: &State, theme: &Theme, item: &PinnedTabItem, index: usize) -> El {
    let label = if item.kind == "session" {
        if s.bots.iter().any(|b| b.session_id == item.target)
            || s.overview.store.session(&item.target).is_some()
        {
            s.session_tab_label(&item.target)
        } else {
            item.title
                .clone()
                .unwrap_or_else(|| tab_kind_label(&item.kind).to_owned())
        }
    } else {
        item.title
            .clone()
            .unwrap_or_else(|| tab_kind_label(&item.kind).to_owned())
    };
    let active = item.kind == "session" && s.focused_session_id() == Some(item.target.as_str());
    let hovered = s.tab_ui.hovered_pinned.as_deref() == Some(item.id.as_str());
    let is_bot = item.kind == "session" && s.bots.iter().any(|b| b.session_id == item.target);

    let pin_id = item.id.clone();
    let pin_id_hover = item.id.clone();
    let pin_id_mid = item.id.clone();
    let pin_id_unpin = item.id.clone();
    let pin_id_drag = item.id.clone();
    let pin_id_menu = item.id.clone();
    let session_id_menu = item.target.clone();
    let item_click = item.clone();
    let key = format!("pinned-tab-{}", item.id);
    let menu_key = key.clone();

    let lead_icon = if is_bot { &icons::BOT } else { &icons::MESSAGE };
    let mut tab = row()
        .key(key)
        .h(30.0)
        .max_w(220.0)
        .shrink_by(0.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(radius::M)
        .cursor(Cursor::Pointer)
        .no_window_drag()
        .label(label.clone())
        .border(1.0, if active { theme.border } else { theme.hairline })
        .fill(if active {
            theme.raised
        } else if hovered {
            theme.hover
        } else {
            theme.panel
        })
        .child(icons::view(
            lead_icon,
            13.0,
            if active { theme.fg } else { theme.muted },
        ))
        .child(
            text(label.clone())
                .font(theme.text(size::UI, 500.0))
                .color(if active { theme.fg } else { theme.muted })
                .truncate()
                .min_w(0.0),
        );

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
            session_id_menu.clone(),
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
        st.pin_session(&payload.session_id, Some(index));
    })
}
