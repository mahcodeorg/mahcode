//! The branch picker of the message box (`BranchPicker.tsx`): the trigger, the list, and what
//! its entries do.

use std::collections::HashMap;

use rune::{Align, Cursor, El, Tx, col, row, text};

use super::kit::{self, Theme, Tone, icons, radius, size, space};
use super::state::{Request, State};
use crate::model::actions::{Command, GitDone};
use crate::model::git::GitStatus;

/// The trigger's key, and the toolbar's "More options" it hides behind.
pub const TRIGGER: &str = "branch";
const LIST_MAX: f32 = 192.0;

#[derive(Default)]
pub struct BranchUi {
    /// The session whose list is open.
    pub open: Option<String>,
    /// The session with a switch or a new worktree on its way.
    pub busy: Option<String>,
    pub error: Option<String>,
    /// The number of the newest read per session; an older answer is dropped.
    reads: HashMap<String, u64>,
    /// The number of the action whose answer is still wanted.
    action: u64,
    /// The chat in front and its folder when last looked at.
    seen: Option<(String, Option<String>)>,
}

impl State {
    /// Reads the branches again: on opening the chat or the list, and when the folder changed.
    pub(super) fn ask_git(&mut self, session_id: &str) {
        let seq = self
            .branches
            .reads
            .entry(session_id.to_owned())
            .or_default();
        *seq += 1;
        let seq = *seq;
        self.ask(Request::Branch {
            session_id: session_id.to_owned(),
            seq,
        });
    }

    pub(super) fn git_read(
        &mut self,
        session_id: &str,
        seq: u64,
        result: Result<Option<GitStatus>, String>,
    ) {
        if self.branches.reads.get(session_id) != Some(&seq) {
            return;
        }
        // A failed read stays quiet: an older daemon has no such route.
        if let (Some(chat), Ok(Some(status))) = (self.chats.get_mut(session_id), result) {
            chat.git = Some(status);
            if self.branches.open.as_deref() == Some(session_id) {
                self.branches.error = None;
            }
        }
    }

    /// The picker shows for a git folder, and never for a personal bot.
    pub(super) fn git_of(&self, session_id: &str) -> Option<&GitStatus> {
        if self
            .bots
            .iter()
            .any(|b| b.session_id == session_id && b.personal())
        {
            return None;
        }
        self.chats
            .get(session_id)?
            .git
            .as_ref()
            .filter(|g| g.is_git_repo)
    }

    /// Nothing of the picker can be used.
    pub(super) fn branch_disabled(&self, session_id: &str) -> bool {
        !self.online
            || self.lost
            || self.handoff_locked(session_id)
            || self
                .bots
                .iter()
                .any(|b| b.session_id == session_id && (b.compacting || b.summarizing))
            || self
                .overview
                .store
                .session(session_id)
                .is_some_and(|s| s.compacting || s.summarizing)
    }

    fn branch_action_disabled(&self, session_id: &str) -> bool {
        self.branch_disabled(session_id)
            || self.running(session_id)
            || self.branches.busy.as_deref() == Some(session_id)
    }

    pub fn toggle_branches(&mut self) {
        let Some(session_id) = self.chat_id() else {
            return;
        };
        if self.branches.open.is_some() {
            self.close_branches();
        } else if !self.branch_disabled(&session_id) && self.git_of(&session_id).is_some() {
            self.composer_more = None;
            self.branches.open = Some(session_id.clone());
            self.ask_git(&session_id);
        }
    }

    pub fn close_branches(&mut self) {
        self.branches.open = None;
        self.branches.error = None;
    }

    /// The picker belongs to the chat in front: leaving it drops the list and what is on its way.
    pub(super) fn sync_branches(&mut self) -> bool {
        let front = self.chat_id();
        // A session that moved to another folder has other branches.
        let now = front.clone().map(|id| {
            let dir = self
                .overview
                .store
                .session(&id)
                .and_then(|s| s.working_dir.clone());
            (id, dir)
        });
        if now != self.branches.seen {
            let moved = matches!(
                (&self.branches.seen, &now),
                (Some((a, Some(_))), Some((b, _))) if a == b
            );
            self.branches.seen = now;
            if let Some(id) = front.as_deref().filter(|_| moved) {
                self.ask_git(id);
            }
        }
        if self.active_page != super::ActivePage::Chat && self.branches.open.is_some() {
            self.close_branches();
            return true;
        }
        let other = |id: &Option<String>| id.is_some() && *id != front;
        let changed = other(&self.branches.open) || other(&self.branches.busy);
        if changed {
            self.close_branches();
            self.branches.busy = None;
            self.branches.action += 1;
        }
        changed
    }

    fn start_git_action(&mut self, session_id: &str, command: impl FnOnce(u64) -> Command) {
        self.branches.action += 1;
        let seq = self.branches.action;
        self.branches.error = None;
        let sent = self
            .actions
            .as_ref()
            .is_some_and(|tx| tx.send(command(seq)).is_ok());
        if sent {
            self.branches.busy = Some(session_id.to_owned());
        }
    }

    pub fn checkout_branch(&mut self, branch: &str) {
        let Some(session_id) = self.branches.open.clone() else {
            return;
        };
        if self.branch_action_disabled(&session_id)
            || self
                .git_of(&session_id)
                .is_none_or(|g| g.current_branch.as_deref() == Some(branch))
        {
            return;
        }
        let (id, branch) = (session_id.clone(), branch.to_owned());
        self.start_git_action(&session_id, |seq| Command::Checkout {
            session_id: id,
            seq,
            branch,
        });
    }

    pub fn new_worktree(&mut self) {
        let Some(session_id) = self.branches.open.clone() else {
            return;
        };
        if self.branch_action_disabled(&session_id) {
            return;
        }
        let Some(base_branch) = self.git_of(&session_id).map(|g| g.current_branch.clone()) else {
            return;
        };
        let id = session_id.clone();
        self.start_git_action(&session_id, |seq| Command::Worktree {
            session_id: id,
            seq,
            base_branch,
        });
    }

    pub(super) fn git_done(
        &mut self,
        session_id: &str,
        seq: u64,
        result: Result<GitDone, (bool, String)>,
    ) {
        self.sync_branches();
        // Another session's late answer changes nothing.
        if seq != self.branches.action || self.chat_id().as_deref() != Some(session_id) {
            return;
        }
        self.branches.busy = None;
        match result {
            Ok(GitDone::Switched(status)) => {
                // A read asked before the switch is older than this.
                *self
                    .branches
                    .reads
                    .entry(session_id.to_owned())
                    .or_default() += 1;
                if let Some(chat) = self.chats.get_mut(session_id) {
                    chat.git = Some(status);
                }
                self.close_branches();
            }
            Ok(GitDone::Worktree(done)) => {
                let done = *done;
                *self
                    .branches
                    .reads
                    .entry(session_id.to_owned())
                    .or_default() += 1;
                self.close_branches();
                let id = done.session.id.clone();
                self.overview.store.upsert_session(done.session);
                self.request(crate::model::overview::api::Want::Sessions);
                if done.created_new_session {
                    // Whoever opened a page or a dialog meanwhile keeps it.
                    if self.active_page == super::ActivePage::Chat
                        && self.new_session_target().is_none()
                        && !self.has_open_dialog()
                        && !self.overlay_open()
                    {
                        self.open_listed(&id);
                    }
                } else if let Some(chat) = self.chats.get_mut(session_id) {
                    chat.git = Some(done.git);
                }
            }
            Err((worktree, message)) => {
                let fallback = if worktree {
                    "Failed to create worktree"
                } else {
                    "Failed to switch branch"
                };
                self.branches.error = Some(if message.is_empty() {
                    fallback.to_owned()
                } else {
                    message
                });
            }
        }
    }
}

/// The trigger in the toolbar.
pub(super) fn trigger(s: &State, session_id: &str, theme: &Theme) -> Option<El> {
    let status = s.git_of(session_id)?;
    let disabled = s.branch_disabled(session_id);
    let hint = if status.is_worktree {
        format!("Isolated worktree: {}", status.working_dir)
    } else {
        format!("Branch: {}", status.label())
    };
    Some(kit::branch_button(
        theme,
        status.label(),
        status.is_worktree,
        &hint,
        disabled,
        State::toggle_branches,
    ))
}

fn entry(theme: &Theme, key: String, label: &str, disabled: bool, narrow: bool) -> El {
    let el = kit::focusable(row(), theme)
        .key(key)
        .w_full()
        .min_h(if narrow { 44.0 } else { 30.0 })
        .px(space::M)
        .gap(space::S)
        .center_y()
        .radius(radius::S)
        .role("option")
        .label(label.to_owned());
    if disabled {
        el.disabled(true)
    } else {
        el.cursor(Cursor::Pointer).hover_fill(theme.fg.alpha(0.05))
    }
}

fn line(theme: &Theme, words: &str, size: f32, weight: f32, color: rune::Color) -> El {
    text(words.to_owned())
        .font(theme.text(size, weight))
        .color(color)
}

/// The open list, anchored at the trigger or, on a narrow pane, at "More options".
pub(super) fn view(
    s: &State,
    theme: &Theme,
    anchor: &str,
    window: (f32, f32),
    narrow: bool,
) -> Option<El> {
    let session_id = s.branches.open.as_deref()?;
    if s.chat_id().as_deref() != Some(session_id) || s.active_page != super::ActivePage::Chat {
        return None;
    }
    let status = s.git_of(session_id)?;
    let locked = s.branch_action_disabled(session_id);
    let row_h = if narrow { 44.0 } else { 30.0 } * theme.font_scale;

    let mut head = row()
        .w_full()
        .px(space::M)
        .py(space::S)
        .gap(space::S)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
        .child(
            line(
                theme,
                if status.is_worktree {
                    "Isolated worktree"
                } else {
                    "Checkout branch"
                },
                size::TINY,
                500.0,
                theme.muted,
            )
            .truncate()
            .grow(1.0)
            .w(0.0),
        );
    if status.is_dirty {
        head = head.child(
            kit::status(theme, Tone::Warn, "uncommitted")
                .key("branch-dirty")
                .shrink_by(0.0),
        );
    }
    let error = s.branches.error.as_ref().map(|error| {
        row()
            .key("branch-error")
            .w_full()
            .px(space::M)
            .py(space::S)
            .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
            .fill(theme.danger.alpha(0.1))
            .role("alert")
            .label(error.clone())
            .child(
                line(theme, error, size::TINY, 450.0, theme.danger)
                    .wrap()
                    .w_full(),
            )
    });

    let mut list = col()
        .key("branch-list")
        .w_full()
        .px(space::XS)
        .py(space::XS)
        .role("listbox")
        .label("Local branches")
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        });
    for (index, branch) in status.branches.iter().enumerate() {
        let active = status.current_branch.as_deref() == Some(branch.as_str());
        let name = branch.clone();
        let mut item = entry(
            theme,
            format!("branch-option-{index}"),
            branch,
            locked || active,
            narrow,
        )
        .checked(active)
        .child(icons::view(&icons::GIT_BRANCH, 13.0, theme.muted))
        .child(
            text(branch.clone())
                .font(theme.mono(size::SMALL))
                .color(if active { theme.fg } else { theme.muted })
                .truncate()
                .grow(1.0)
                .w(0.0),
        );
        if active {
            item = item.fill(theme.fg.alpha(0.06)).child(icons::view(
                &icons::TICK,
                13.0,
                theme.accent,
            ));
        } else if locked {
            item = item.opacity(0.5);
        } else {
            item = item.on_press(move |s: &mut State| s.checkout_branch(&name));
        }
        list = list.child(item);
    }

    let hint = if status.has_messages || status.is_worktree {
        "Opens a new session in an isolated worktree"
    } else {
        "Keeps your checkout untouched"
    };
    let mut worktree = entry(
        theme,
        "branch-worktree".to_owned(),
        "Work in a New Worktree",
        locked,
        narrow,
    )
    .role("button")
    .py(space::S)
    .child(icons::view(&icons::GIT_FORK, 14.0, theme.accent))
    .child(
        col()
            .grow(1.0)
            .w(0.0)
            .child(
                line(
                    theme,
                    "Work in a New Worktree",
                    size::SMALL,
                    600.0,
                    theme.fg,
                )
                .wrap()
                .w_full(),
            )
            .child(
                line(theme, hint, size::TINY, 400.0, theme.muted)
                    .wrap()
                    .w_full(),
            ),
    );
    worktree = if locked {
        worktree.opacity(0.5)
    } else {
        worktree.on_press(State::new_worktree)
    };

    let body = col()
        .w_full()
        .h_full()
        .child(head)
        .children(error)
        .child(list)
        .child(
            row()
                .w_full()
                .px(space::XS)
                .py(space::XS)
                .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
                .child(worktree),
        );
    let rows =
        (status.branches.len() as f32 * row_h + 2.0 * space::XS).min(LIST_MAX.max(row_h * 4.0));
    let extra = if s.branches.error.is_some() {
        52.0 * theme.font_scale
    } else {
        0.0
    };
    let height = (rows + 104.0 * theme.font_scale + extra).min(window.1 * 0.8);
    Some(kit::popover(
        theme,
        kit::Popover {
            key: "branch-popover",
            anchor,
            sheet: narrow,
            width: 280.0,
            height,
            align: Align::Start,
        },
        |s: &mut State, _: &mut Tx| s.close_branches(),
        body,
    ))
}
