//! The overview card of a session that is not a bot's own chat (`overview/SessionOverview.tsx`,
//! `OverviewCard.tsx`): a worker, a normal session, an automation's run or a subagent. It stands
//! where a bot's panel stands, floating, as a popover over the chat or as a phone's sheet.

mod card;
mod dialog;
mod info;
mod lists;

use std::collections::HashSet;
use std::sync::Arc;

use rune::{El, row, text};

use super::State;
use super::kit::diff::PreparedFileDiff;
use super::kit::{self, Theme, icons, radius, size};
use super::overview::{MARGIN, Place};
use crate::model::session_card::{self as model, Memo, Summary};
use crate::model::types::Bot;

pub use card::{menu, view};
pub use dialog::view as dialog;

/// The card's width when it floats beside or over the chat (`CARD_WIDTH`).
pub const WIDTH: f32 = 264.0;
/// Room the chat leaves on its right for the floating card.
pub const INSET: f32 = WIDTH + 2.0 * MARGIN;
/// How far the popover's opener stands from the chat's top and right edges.
pub const OPENER_EDGE: f32 = 8.0;
const OPENER_SIZE: f32 = 36.0;
/// Where the popover starts: under its opener.
pub const OVER_TOP: f32 = OPENER_EDGE + OPENER_SIZE + 8.0;

/// The dialog of one edited file.
pub struct FileDialog {
    pub session_id: String,
    pub path: String,
    pub diffs: Vec<Arc<PreparedFileDiff>>,
    pub last_call: String,
}

#[derive(Default)]
pub struct SessionCard {
    /// The session `summary` was counted for.
    counted: String,
    memo: Memo,
    summary: Summary,
    /// The session the folds below belong to; another one starts folded again.
    folds_for: String,
    pub changes_open: bool,
    pub agents_open: bool,
    /// The sessions list starts open, so this says it was closed.
    pub sessions_closed: bool,
    pub menu_open: bool,
    /// Cards on screen: edits are counted only while there is one.
    cards: usize,
    pub file: Option<FileDialog>,
    /// Automation ids that were missing from a loaded list and already refreshed once this connection.
    pub asked_automations: HashSet<String>,
}

impl SessionCard {
    /// What the transcript of `session_id` holds; nothing until it was counted for that one.
    pub fn summary(&self, session_id: &str) -> Option<&Summary> {
        (self.counted == session_id).then_some(&self.summary)
    }

    fn fold_for(&mut self, session_id: &str) {
        if self.folds_for != session_id {
            self.folds_for = session_id.to_owned();
            self.changes_open = false;
            self.agents_open = false;
            self.sessions_closed = false;
            self.menu_open = false;
        }
    }

    /// Closes transient overlays (file diff dialog and options menu) on a chat or page switch.
    pub fn close_overlays(&mut self) {
        self.file = None;
        self.menu_open = false;
    }
}

/// The session in front that gets this card: one that is not a bot's own chat.
pub fn session_in_front(s: &State) -> Option<&str> {
    if s.new_session_target().is_some() || s.active_page != super::ActivePage::Chat {
        return None;
    }
    s.managed_session_id()
}

/// Room the chat leaves for the floating card.
pub fn inset(s: &State, place: Place) -> f32 {
    if place == Place::Beside && s.overview.open_in(place) {
        INSET
    } else {
        0.0
    }
}

fn dot(color: rune::Color) -> El {
    rune::el()
        .size(7.0, 7.0)
        .shrink_by(0.0)
        .radius(3.5)
        .fill(color)
}

/// A spawned child's own entry knows best whether it still works.
pub(crate) fn subagent_state(s: &State, agent: &model::Subagent) -> model::ChildState {
    match agent
        .session
        .as_deref()
        .and_then(|id| s.overview.store.session(id))
    {
        Some(child) if child.running() => model::ChildState::Running,
        Some(child) if child.status == "faulted" => model::ChildState::Failed,
        _ => agent.state,
    }
}

/// Running subagents of `session_id` (using the child session's own status when known).
pub(crate) fn running_subagents(s: &State, session_id: &str) -> usize {
    s.session_card.summary(session_id).map_or(0, |x| {
        x.subagents
            .iter()
            .filter(|a| subagent_state(s, a) == model::ChildState::Running)
            .count()
    })
}

fn busy(s: &State, id: &str) -> bool {
    running_subagents(s, id) > 0
        || s.overview.store.managed(id).iter().any(|x| x.running())
        || s.chats
            .get(id)
            .is_some_and(|c| c.processes.list.iter().any(|p| p.status == "running"))
        || s.overview.store.session(id).is_some_and(|x| x.compacting)
}

fn mcp_failed(s: &State, id: &str) -> bool {
    s.overview
        .store
        .mcp(id)
        .data
        .into_iter()
        .flatten()
        .any(|server| {
            crate::model::overview::text::mcp_state(server).0
                == crate::model::overview::text::McpKind::Failed
        })
}

/// What opens the overview again where no card stands: a button over the chat's corner (popover),
/// or the "Overview" pill of a collapsed card. `target` is a bot's own session or the one in
/// front.
pub fn opener(
    s: &State,
    theme: &Theme,
    place: Place,
    bot: Option<&Bot>,
    session_id: &str,
    reduced_motion: bool,
) -> Option<El> {
    if place == Place::Page || (place == Place::Beside && s.overview.open_in(place)) {
        return None;
    }
    let (working, failed) = match bot {
        Some(bot) => (bot.running() || bot.compacting || bot.summarizing, false),
        None => (busy(s, session_id), mcp_failed(s, session_id)),
    };
    let open = s.overview.open_in(place);
    let press = move |s: &mut State| {
        let open = !s.overview.open_in(place);
        s.set_overview_open(place, open);
    };
    let button = if place == Place::Beside {
        let indicator = if working {
            Some(kit::spinner_ring(theme, 12.0, theme.accent, reduced_motion))
        } else {
            failed.then(|| dot(theme.danger))
        };
        kit::focusable(row(), theme)
            .key("overview-toggle")
            .h(32.0)
            .pl(14.0)
            .pr(10.0)
            .gap(8.0)
            .center_y()
            .radius(radius::L)
            .fill(theme.panel)
            .border(1.0, theme.border.alpha(0.6))
            .role("button")
            .label("Show session overview")
            .on_press(press)
            .child(
                text("Overview")
                    .font(theme.text(size::SMALL, 500.0))
                    .color(theme.faint),
            )
            .children(indicator)
            .child(icons::view(&icons::CHEVRON_DOWN, 16.0, theme.faint))
    } else {
        let label = if open {
            "Hide session overview"
        } else {
            "Session overview"
        };
        let mut button =
            kit::icon_button(theme, "overview-toggle", &icons::LAYOUT_LIST, label, press)
                .size(OPENER_SIZE, OPENER_SIZE)
                .fill(if open { theme.raised } else { theme.canvas });
        if working || failed {
            button = button.child(dot(if working { theme.working } else { theme.danger }).pin(
                Some(22.0),
                Some(8.0),
                None,
                None,
            ));
        }
        button
    };
    let edge = if place == Place::Beside {
        MARGIN
    } else {
        OPENER_EDGE
    };
    Some(button.pin(None, Some(edge), Some(edge), None))
}

impl State {
    /// Counts the subagents (and edits when a card is open) of whichever session is in front.
    pub(in crate::ui) fn count_session_in_front(&mut self) {
        if let Some(id) = session_in_front(self).map(str::to_owned) {
            self.session_card_counted(&id);
        }
    }

    /// Counts the edits and subagents of the session in front; a bot's own chat has its panel.
    pub(in crate::ui) fn session_card_counted(&mut self, session_id: &str) {
        if self.chat_id().as_deref() != Some(session_id)
            || self.bots.iter().any(|b| b.session_id == session_id)
        {
            return;
        }
        let card = &mut self.session_card;
        if card.counted != session_id {
            card.counted = session_id.to_owned();
            card.memo = Memo::default();
        }
        card.summary = match self.chats.get(session_id) {
            Some(chat) => model::summary(&chat.transcript.messages, &mut card.memo, card.cards > 0),
            None => Summary::default(),
        };
    }

    pub(super) fn session_card_mounted(&mut self, session_id: &str) {
        self.session_card.cards += 1;
        self.session_card.fold_for(session_id);
        self.session_bar_shown(session_id);
        self.session_overview_shown(session_id);
    }

    pub(super) fn session_card_unmounted(&mut self) {
        self.session_card.cards = self.session_card.cards.saturating_sub(1);
    }

    /// What both the card and the phone's bar say: the running subagents and the automation. The
    /// card's own reads (MCP, quota) wait until it is opened.
    pub(in crate::ui) fn session_bar_shown(&mut self, session_id: &str) {
        self.session_card_counted(session_id);
        let run_of = self
            .overview
            .store
            .session(session_id)
            .and_then(|x| x.automation_id.as_deref());
        if let Some(id) = run_of
            && self.automations.find(id).is_none()
        {
            let loaded = matches!(
                self.automations.status,
                crate::ui::automations::LoadStatus::Ready
            );
            let ask = if loaded {
                self.session_card.asked_automations.insert(id.to_owned())
            } else {
                !matches!(
                    self.automations.status,
                    crate::ui::automations::LoadStatus::Loading
                )
            };
            if ask {
                crate::ui::automations::actions::refresh(self);
            }
        }
    }

    /// Opens the diff of one edited file.
    pub fn open_file_diff(&mut self, session_id: &str, path: &str) {
        let Some(chat) = self.chats.get(session_id) else {
            return;
        };
        let Some(last_call) = self
            .session_card
            .summary(session_id)
            .and_then(|x| x.files.iter().find(|f| f.path == path))
            .map(|f| f.last_call.clone())
        else {
            return;
        };
        let diffs = model::file_diffs(&chat.transcript.messages, path)
            .iter()
            .map(PreparedFileDiff::from_model)
            .collect();
        self.overview.sheet.close_now();
        self.overview.set_open(Place::Over, false);
        self.session_card.file = Some(FileDialog {
            session_id: session_id.to_owned(),
            path: path.to_owned(),
            diffs,
            last_call,
        });
    }

    /// Scrolls the transcript to a tool call, opening the folded turn that holds it.
    pub fn jump_to_call(&mut self, session_id: &str, call_id: &str, tx: &mut rune::Tx) {
        self.overview.sheet.close_now();
        self.overview.set_open(Place::Over, false);
        self.session_card.file = None;
        if self.row_of_call(session_id, call_id).is_none() {
            let folds: Vec<String> = self.chats.get(session_id).map_or_else(Vec::new, |c| {
                c.rows
                    .iter()
                    .rev()
                    .filter_map(|r| match &r.kind {
                        crate::model::rows::RowKind::Turn { fold, .. } if !fold.is_empty() => {
                            Some(fold.clone())
                        }
                        _ => None,
                    })
                    .collect()
            });
            for fold in folds {
                let Some(chat) = self.chats.get_mut(session_id) else {
                    return;
                };
                if !chat.open_turns.insert(fold.clone()) {
                    continue;
                }
                self.rebuild(session_id);
                if self.row_of_call(session_id, call_id).is_some() {
                    break;
                }
                if let Some(chat) = self.chats.get_mut(session_id) {
                    chat.open_turns.remove(&fold);
                }
                self.rebuild(session_id);
            }
        }
        if let Some(key) = self.row_of_call(session_id, call_id) {
            tx.release_stick_bottom(format!("chat-{session_id}"));
            tx.scroll_key_to(key, 0.0);
        }
    }

    fn row_of_call(&self, session_id: &str, call_id: &str) -> Option<String> {
        use crate::model::rows::RowKind;
        self.chats.get(session_id)?.rows.iter().find_map(|r| {
            let holds = match &r.kind {
                RowKind::Tool { call, .. } => call.id == call_id,
                RowKind::ToolGroup { calls } => calls.iter().any(|c| c.call.id == call_id),
                _ => false,
            };
            holds.then(|| r.key.clone())
        })
    }

    /// Leaves a session for whoever runs it, as the web's "Back to …" does.
    pub fn back_to_owner(&mut self) {
        let Some(owner) = self
            .managed_session_id()
            .and_then(|id| self.overview.store.session(id))
            .and_then(|x| x.owner_session_id.clone())
        else {
            return;
        };
        self.overview.sheet.close_now();
        self.close_managed();
        if self.chat_id().as_deref() != Some(owner.as_str()) {
            self.open_session(&owner);
        }
    }
}
