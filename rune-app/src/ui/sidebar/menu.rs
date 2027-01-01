//! Bot action menu (right-click, `...` button, touch long press, Menu / Shift+F10).
//! Follows `frontend/src/components/bots/useBotMenu.tsx` and `ReorderMenu.tsx`.

use rune::{El, Tx};

use super::super::State;
use super::super::kit::{self, MenuAnchor, MenuEntry, MenuSpec, Theme, ToastTone, icons};
use super::Tab;
use crate::model::settings::types::SettingsPage;
use crate::model::sidebar::order::{OrderMove, step_move};
use crate::model::sidebar::tree::{partition_bots, sort_by_order};
use crate::model::types::Bot;

pub const MENU_KEY: &str = "bot-action-menu";
pub const MENU_WIDTH: f32 = 196.0;
const TOAST_SECONDS: f64 = 3.5;

#[derive(Clone, Debug, PartialEq)]
pub struct OpenBotMenu {
    pub bot_id: String,
    pub anchor: MenuAnchor,
    pub return_focus: Option<String>,
}

/// Visible bot ids in the same section as `bot` (personal or its project), sorted by the
/// currently displayed order.
pub fn section_bot_ids(s: &State, bot: &Bot) -> Vec<String> {
    let (personal, by_project) = partition_bots(&s.bots);
    let list: Vec<&Bot> = if s.sidebar.tab == Tab::Bots && !bot.personal() {
        s.bots.iter().filter(|b| !b.personal()).collect()
    } else if bot.personal() {
        personal
    } else {
        by_project
            .get(&bot.details.project_id)
            .cloned()
            .unwrap_or_default()
    };
    let mut created = list;
    created.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
    let order = s.displayed_bot_order();
    sort_by_order(&created, &order, |b| b.id.as_str())
        .into_iter()
        .map(|b| b.id.clone())
        .collect()
}

/// All bot ids in creation order, so moving a bot in one project keeps other projects' places.
pub fn known_bot_ids(s: &State) -> Vec<String> {
    let mut all: Vec<&Bot> = s.bots.iter().collect();
    all.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
    all.into_iter().map(|b| b.id.clone()).collect()
}

impl State {
    pub fn open_bot_menu(
        &mut self,
        bot_id: String,
        anchor: MenuAnchor,
        return_focus: Option<String>,
    ) {
        self.sidebar.menu = Some(OpenBotMenu {
            bot_id,
            anchor,
            return_focus,
        });
    }

    pub fn close_bot_menu(&mut self, tx: &mut Tx, restore_focus: bool) {
        let Some(open) = self.sidebar.menu.take() else {
            return;
        };
        if restore_focus && let Some(key) = open.return_focus {
            if key.starts_with("bot-menu-") {
                self.sidebar.focused_bot = Some(open.bot_id);
            }
            tx.return_focus(key, tx.by_keys());
        }
    }

    /// Closes the menu as its pick opens a dialog. The dialog hands focus back to what opened the
    /// menu, so a `...` button stays usable until then instead of hiding with its row unfocused.
    fn leave_bot_menu_for_dialog(&mut self, tx: &mut Tx) {
        self.sidebar.dialog_opener = self
            .sidebar
            .menu
            .as_ref()
            .filter(|m| {
                m.return_focus
                    .as_deref()
                    .is_some_and(|k| k.starts_with("bot-menu-"))
            })
            .map(|m| m.bot_id.clone());
        self.close_bot_menu(tx, false);
    }

    /// A menu does not outlive its bot.
    pub(in crate::ui) fn forget_gone_bot_menu(&mut self) {
        if let Some(menu) = &self.sidebar.menu
            && !self.bots.iter().any(|b| b.id == menu.bot_id)
        {
            self.sidebar.menu = None;
        }
    }

    pub fn show_toast(&mut self, message: impl Into<String>, tone: ToastTone) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        self.toast = Some(kit::Toast {
            id: self.toast_seq,
            message: message.into(),
            tone,
        });
    }

    pub fn dismiss_toast(&mut self) {
        self.toast = None;
    }

    /// Takes a toast down once it has stood for [`TOAST_SECONDS`], as the web does.
    pub fn expire_toast(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(id) = self.toast.as_ref().map(|t| t.id) else {
            self.toast_due = None;
            return false;
        };
        match self.toast_due {
            Some((timed, due)) if timed == id => {
                if clock >= due {
                    self.dismiss_toast();
                    self.toast_due = None;
                    return true;
                }
                false
            }
            _ => {
                let due = clock + self.combine.toast_seconds(id).unwrap_or(TOAST_SECONDS);
                self.toast_due = Some((id, due));
                tx.wake_at(due);
                false
            }
        }
    }

    pub fn apply_bot_step(&mut self, mv: OrderMove, known: Vec<String>, tx: &mut Tx) {
        let focus_key = format!("bot-menu-{}", mv.id);
        self.sidebar.focused_bot = Some(mv.id.clone());
        self.step_bot(mv, known, tx);
        tx.focus(focus_key, true);
    }
}

/// Renders the open bot action menu overlay, if any.
pub fn overlay(s: &State, theme: &Theme) -> Option<El> {
    let open = s.sidebar.menu.as_ref()?;
    let bot = s.bots.iter().find(|b| b.id == open.bot_id)?;
    let label = format!("Actions for {}", bot.name);
    let visible = section_bot_ids(s, bot);
    let known = known_bot_ids(s);
    let can_reorder = true;

    let mut entries: Vec<MenuEntry<State>> = Vec::new();

    let prefs_id = bot.id.clone();
    entries.push(MenuEntry::item(
        "bot-menu-item-prefs",
        "Preferences",
        Some(&icons::SETTINGS),
        move |st: &mut State, tx: &mut Tx| {
            st.leave_bot_menu_for_dialog(tx);
            st.open_preferences(&prefs_id, SettingsPage::General);
        },
    ));

    let name_to_copy = bot.name.clone();
    entries.push(MenuEntry::item(
        "bot-menu-item-copy",
        "Copy bot name",
        Some(&icons::COPY),
        move |st: &mut State, tx: &mut Tx| {
            st.close_bot_menu(tx, true);
            tx.copy(name_to_copy.clone());
            st.show_toast("Bot name copied", ToastTone::Info);
        },
    ));

    let fork_id = bot.id.clone();
    entries.push(MenuEntry::item(
        "bot-menu-item-fork",
        "Fork bot",
        Some(&icons::GIT_FORK),
        move |st: &mut State, tx: &mut Tx| {
            st.leave_bot_menu_for_dialog(tx);
            st.open_fork_dialog(&fork_id);
        },
    ));

    if can_reorder {
        let up = step_move(&visible, &bot.id, -1);
        let down = step_move(&visible, &bot.id, 1);
        let known_up = known.clone();
        let known_down = known;
        entries.push(MenuEntry::Separator);
        entries.push(
            MenuEntry::item(
                "bot-menu-item-up",
                "Move up",
                Some(&icons::ARROW_UP),
                move |st: &mut State, tx: &mut Tx| {
                    st.close_bot_menu(tx, false);
                    if let Some(mv) = up.clone() {
                        st.apply_bot_step(mv, known_up.clone(), tx);
                    }
                },
            )
            .disabled(step_move(&visible, &bot.id, -1).is_none()),
        );
        entries.push(
            MenuEntry::item(
                "bot-menu-item-down",
                "Move down",
                Some(&icons::ARROW_DOWN),
                move |st: &mut State, tx: &mut Tx| {
                    st.close_bot_menu(tx, false);
                    if let Some(mv) = down.clone() {
                        st.apply_bot_step(mv, known_down.clone(), tx);
                    }
                },
            )
            .disabled(step_move(&visible, &bot.id, 1).is_none()),
        );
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
        |st: &mut State, tx: &mut Tx| st.close_bot_menu(tx, true),
    ))
}
