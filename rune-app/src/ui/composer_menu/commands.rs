//! Slash command menu state, keyboard handling, and command execution.

use rune::{Key, KeyEvent, TextEdit, Tx};

use super::super::kit::ToastTone;
use super::super::state::{Request, State};
use super::super::{ActivePage, Role};
use super::LIST_KEY;
use crate::model::commands::{
    CommandName, CommandSuggestion, EnterAction, ParsedCommand, accept_on_enter, filter_commands,
    parse_slash_command, parse_watchdog_arg, resolve_selection, suggestion_query,
};

pub fn slash_row_key(command: &str) -> String {
    format!("slash-{}", command.strip_prefix('/').unwrap_or(command))
}

pub fn is_open(s: &State) -> bool {
    if s.active_page != ActivePage::Chat
        || s.new_session_target().is_some()
        || s.overlay_open()
        || s.has_open_dialog()
        || s.composer_menu.slash_dismissed
    {
        return false;
    }
    let Some(sid) = s.chat_id() else {
        return false;
    };
    if s.session_private(&sid)
        || s.input_blocked(&sid)
        || s.handoff_locked(&sid)
        || s.session_role(&sid) == Some(Role::Child)
        || !s.attachments_of(&sid).is_empty()
    {
        return false;
    }
    suggestion_query(&s.draft.text).is_some()
}

pub fn matches_and_selected(s: &State) -> (Vec<&'static CommandSuggestion>, usize) {
    let query = suggestion_query(&s.draft.text);
    let Some(q) = query else {
        return (Vec::new(), 0);
    };
    let matches = filter_commands(q);
    let selected = resolve_selection(&s.composer_menu.slash_selection, Some(q), matches.len());
    (matches, selected)
}

pub fn on_slash_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !is_open(s) {
        return false;
    }
    let query = suggestion_query(&s.draft.text).unwrap_or("");
    let matches = filter_commands(query);
    let selected = resolve_selection(&s.composer_menu.slash_selection, Some(query), matches.len());

    match ev.key {
        Key::Escape => {
            s.draft = TextEdit::default();
            s.draft.focused = true;
            s.composer_menu.slash_last_query = None;
            s.save();
            true
        }
        Key::Up => {
            let next = selected.saturating_sub(1);
            s.composer_menu.slash_selection.query = Some(query.to_owned());
            s.composer_menu.slash_selection.index = next;
            if let Some(item) = matches.get(next) {
                tx.scroll_into_view_in(LIST_KEY, slash_row_key(item.command));
            }
            true
        }
        Key::Down => {
            let max = matches.len().saturating_sub(1);
            let next = (selected + 1).min(max);
            s.composer_menu.slash_selection.query = Some(query.to_owned());
            s.composer_menu.slash_selection.index = next;
            if let Some(item) = matches.get(next) {
                tx.scroll_into_view_in(LIST_KEY, slash_row_key(item.command));
            }
            true
        }
        Key::Tab => {
            if let Some(pick) = matches.get(selected) {
                set_draft_focused(s, pick.command.to_owned(), tx);
            }
            true
        }
        Key::Enter if !ev.mods.shift => {
            let Some(pick) = matches.get(selected) else {
                // No match: fall through to submit -> "Unknown command '...'"
                return false;
            };
            accept_suggestion(s, pick, tx);
            true
        }
        _ => false,
    }
}

pub fn accept_suggestion(s: &mut State, suggestion: &CommandSuggestion, tx: &mut Tx) {
    match accept_on_enter(suggestion) {
        EnterAction::Prefill(text) => set_draft_focused(s, text, tx),
        EnterAction::Execute(cmd) => {
            if execute_command(s, cmd, tx) {
                s.draft.clear();
                s.composer_menu.slash_last_query = None;
                s.save();
            }
            tx.focus("draft", tx.by_keys());
        }
    }
}

fn set_draft_focused(s: &mut State, text: String, tx: &mut Tx) {
    let mut edit = TextEdit::new(text);
    edit.focused = true;
    s.draft = edit;
    s.composer_menu.on_draft_changed(&s.draft.text);
    s.save();
    tx.focus("draft", tx.by_keys());
}

/// Runs `content` if it is a slash command. Returns `true` when `content` was a slash command
/// (known or unknown) so it is never sent to the model as text.
/// Clears `s.draft` only when the command succeeded; refused/failed/unknown commands keep the text.
pub fn handle_submit(s: &mut State, content: &str, tx: &mut Tx) -> bool {
    if parse_slash_command(content).is_none() {
        return false;
    }
    if execute_command(s, content, tx) {
        s.draft.clear();
        s.composer_menu.slash_last_query = None;
        s.save();
    }
    true
}

/// Executes a slash command string; returns `true` if accepted/succeeded, `false` if refused/failed/unknown.
fn execute_command(s: &mut State, content: &str, tx: &mut Tx) -> bool {
    let Some(parsed) = parse_slash_command(content) else {
        return false;
    };
    let Some(session_id) = s.chat_id() else {
        return false;
    };
    let compacting = s
        .overview
        .store
        .session(&session_id)
        .is_some_and(|x| x.compacting)
        || s.bots
            .iter()
            .any(|b| b.session_id == session_id && b.compacting);
    let running = s.running(&session_id);

    match parsed {
        ParsedCommand::Unknown { raw } => {
            s.show_toast(format!("Unknown command '{raw}'."), ToastTone::Error);
            false
        }
        ParsedCommand::Command { name, arg, .. } => {
            if compacting
                && matches!(
                    name,
                    CommandName::Model | CommandName::Compact | CommandName::Handoff
                )
            {
                s.show_toast(
                    format!(
                        "/{} is available once the compaction finishes.",
                        name.as_str()
                    ),
                    ToastTone::Info,
                );
                return false;
            }
            match name {
                CommandName::Model => {
                    s.open_picker(tx);
                    true
                }
                CommandName::New => open_new_session_from_chat(s, &session_id),
                CommandName::Rename => {
                    if s.overview.store.session(&session_id).is_none() {
                        s.show_toast("Session is not loaded yet.", ToastTone::Error);
                        return false;
                    }
                    if arg.is_empty() {
                        s.open_rename_session_dialog(&session_id);
                    } else {
                        s.rename_session(&session_id, arg);
                    }
                    true
                }
                CommandName::Delete => {
                    if s.overview.store.session(&session_id).is_none() {
                        s.show_toast("Session is not loaded yet.", ToastTone::Error);
                        return false;
                    }
                    s.open_delete_session_dialog(&session_id);
                    true
                }
                CommandName::Compact => {
                    if running {
                        s.show_toast("Run /compact after generation finishes", ToastTone::Info);
                        false
                    } else if !s.online || s.link.is_none() {
                        s.show_toast(
                            "Not connected; compaction was not requested.",
                            ToastTone::Error,
                        );
                        false
                    } else {
                        s.telemetry_compact();
                        true
                    }
                }
                CommandName::Handoff => {
                    s.open_handoff();
                    true
                }
                CommandName::Watchdog => match parse_watchdog_arg(arg) {
                    None => {
                        let label = watchdog_label(s, &session_id);
                        s.show_toast(
                            format!("Usage: /watchdog on|off (currently {label})"),
                            ToastTone::Info,
                        );
                        false
                    }
                    Some(enabled) => {
                        if !s.online || s.link.is_none() {
                            s.show_toast(
                                "Not connected; watchdog setting was not changed.",
                                ToastTone::Error,
                            );
                            false
                        } else {
                            s.telemetry_watchdog(enabled);
                            s.show_toast(
                                if enabled {
                                    "Watchdog enable requested."
                                } else {
                                    "Watchdog disable requested."
                                },
                                ToastTone::Info,
                            );
                            true
                        }
                    }
                },
                CommandName::RefreshModels => {
                    if !s.online {
                        s.show_toast("Not connected; model refresh failed.", ToastTone::Error);
                        return false;
                    }
                    s.show_toast("Refreshing model providers...", ToastTone::Info);
                    s.ask(Request::RefreshModels);
                    true
                }
            }
        }
    }
}

fn open_new_session_from_chat(s: &mut State, session_id: &str) -> bool {
    if let Some((ws_id, project_id)) = s
        .overview
        .store
        .session(session_id)
        .map(|sess| (sess.workspace_id.clone(), sess.project_id.clone()))
    {
        if let Some(ws_id) = ws_id.as_deref() {
            s.open_draft_in_workspace(ws_id, None);
            return true;
        }
        if !project_id.is_empty() {
            s.open_draft_in_project(&project_id);
            return true;
        }
    }
    if let Some(bot) = s.bots.iter().find(|b| b.session_id == session_id)
        && !bot.details.project_id.is_empty()
    {
        let project_id = bot.details.project_id.clone();
        s.open_draft_in_project(&project_id);
        return true;
    }
    s.show_toast(
        "Could not create a session: current session has no project",
        ToastTone::Error,
    );
    false
}

fn watchdog_label(s: &State, session_id: &str) -> &'static str {
    match s.telemetry.watchdog_for(session_id) {
        Some(w) if w.enabled => "on",
        Some(w) if w.available => "off",
        Some(_) => "unavailable",
        None => "off",
    }
}
