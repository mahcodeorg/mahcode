//! Tab context menu (`frontend/src/components/tabs/TabContextMenu.tsx`, L4a: Pin/Unpin + Close).

use rune::El;

use crate::model::layout::TabKind;
use crate::ui::State;
use crate::ui::kit::{self, MenuEntry, MenuSpec, Theme};

pub const MENU_KEY: &str = "tab-context-menu";
const MENU_WIDTH: f32 = 160.0;

pub fn overlay(s: &State, theme: &Theme, _width: f32, _height: f32) -> Option<El> {
    let open = s.tab_ui.menu.as_ref()?;
    let pin_label = if open.is_pinned {
        "Unpin tab"
    } else {
        "Pin tab"
    };
    let is_pinned = open.is_pinned;
    let pin_id = open.pin_id.clone();
    let target_ref = open.target_ref.clone();
    let tab_id = open.tab_id.clone();
    let is_pinned_tab_entry = tab_id.starts_with("pin:");
    let can_pin = matches!(
        open.kind,
        TabKind::Session | TabKind::Memories | TabKind::Automations
    );
    let label = if open.kind == TabKind::Session {
        format!("Tab options for {}", s.session_tab_label(&target_ref))
    } else {
        format!("Tab options for {target_ref}")
    };

    let mut entries = Vec::new();
    if can_pin && (open.kind == TabKind::Session || is_pinned) {
        entries.push(MenuEntry::item(
            "tab-menu-pin",
            pin_label,
            None,
            move |st: &mut State, tx| {
                if is_pinned {
                    if let Some(pid) = &pin_id {
                        st.unpin_tab(pid);
                    }
                } else {
                    st.pin_session(&target_ref, None);
                }
                st.close_tab_menu(tx, true);
            },
        ));
    }

    if !is_pinned_tab_entry {
        entries.push(MenuEntry::item(
            "tab-menu-close",
            "Close tab",
            None,
            move |st: &mut State, tx| {
                st.close_layout_tab(&tab_id);
                st.close_tab_menu(tx, false);
            },
        ));
    }

    if entries.is_empty() {
        return None;
    }

    Some(kit::menu(
        theme,
        MenuSpec {
            key: MENU_KEY,
            label: &label,
            anchor: open.anchor.clone(),
            width: MENU_WIDTH,
        },
        entries,
        |st: &mut State, tx| st.close_tab_menu(tx, true),
    ))
}
