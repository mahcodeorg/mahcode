//! Arrow Up/Down prompt history navigation per chat (mirrors `promptHistory.ts`).

use rune::{Key, KeyEvent, TextEdit};

use super::super::State;
use crate::model::prompt_history::{
    HistoryNavState, can_step_history_down, can_step_history_up, push_prompt_history,
    step_history_down, step_history_up,
};

pub fn push(s: &mut State, chat_key: &str, prompt: &str) {
    let entry = s
        .composer_menu
        .prompt_history
        .entry(chat_key.to_owned())
        .or_default();
    push_prompt_history(entry, prompt);
    s.composer_menu.history_nav = HistoryNavState::default();
}

pub fn reset_nav(s: &mut State) {
    if s.composer_menu.history_nav.index.is_some() {
        s.composer_menu.history_nav = HistoryNavState::default();
    }
}

fn plain_arrow(ev: &KeyEvent) -> bool {
    !ev.mods.shift && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt && !ev.mods.logo
}

pub fn on_history_key(s: &mut State, ev: &KeyEvent) -> bool {
    let Some(chat_key) = s.chat_id() else {
        return false;
    };
    handle_arrow(s, &chat_key, ev, false)
}

pub fn on_draft_history_key(s: &mut State, ev: &KeyEvent, _tx: &mut rune::Tx) -> bool {
    if s.draft_text().is_composing() {
        return false;
    }
    let Some(chat_key) = s.new_session_target().map(|t| t.key()) else {
        return false;
    };
    handle_arrow(s, &chat_key, ev, true)
}

fn handle_arrow(s: &mut State, chat_key: &str, ev: &KeyEvent, is_draft_page: bool) -> bool {
    if !plain_arrow(ev) {
        return false;
    }
    let Some(history) = s.composer_menu.prompt_history.get(chat_key) else {
        return false;
    };
    let (text, anchor, focus) = if is_draft_page {
        let ed = s.draft_text();
        (ed.text.clone(), ed.anchor, ed.focus)
    } else {
        (s.draft.text.clone(), s.draft.anchor, s.draft.focus)
    };
    let nav = &s.composer_menu.history_nav;

    let stepped = match ev.key {
        Key::Up if can_step_history_up(&text, anchor, focus, nav) => {
            step_history_up(history, nav, &text)
        }
        Key::Down if can_step_history_down(&text, anchor, focus, nav) => {
            step_history_down(history, nav)
        }
        _ => None,
    };

    let Some((next_text, next_nav)) = stepped else {
        return false;
    };
    s.composer_menu.history_nav = next_nav;
    let mut edit = TextEdit::new(next_text);
    edit.focused = true;
    if is_draft_page {
        *s.draft_edit() = edit;
    } else {
        s.draft = edit;
        s.composer_menu.on_draft_changed(&s.draft.text);
    }
    s.save();
    true
}
