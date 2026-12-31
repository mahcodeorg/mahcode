//! Changes, Subagents and Sessions, with the web's empty words (`overview/OverviewCard.tsx`).

use rune::{Color, El, ScrollSpec, col, row, text};

use super::super::State;
use super::super::kit::{self, Theme, Tone, icons, radius, size, space};
use super::info::{line_h, meta, pressable};
use crate::model::session_card::Summary;
use crate::model::subagent::ChildStatus;

fn diff_words(theme: &Theme, added: usize, removed: usize) -> Vec<El> {
    vec![
        meta(theme, format!("+{added}"), theme.success).shrink_by(0.0),
        meta(theme, format!("−{removed}"), theme.danger).shrink_by(0.0),
    ]
}

fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .find(|x| !x.is_empty())
        .unwrap_or(path)
}

fn scrolled(key: &str, max_h: f32, rows: Vec<El>) -> El {
    let mut list = col().key(key.to_owned()).w_full();
    for item in rows {
        list = list.child(item);
    }
    list.max_h(max_h).scroll(ScrollSpec {
        stick_bottom: false,
    })
}

/// A compact row of a list: a mark, a name and quiet words at the right.
fn entry(
    theme: &Theme,
    key: String,
    mark: El,
    name: &str,
    color: Color,
    aside: Option<El>,
    sheet: bool,
) -> El {
    let mut entry = row()
        .key(key)
        .w_full()
        .min_h(if sheet { 40.0 } else { 28.0 })
        .pl(10.0)
        .pr(space::S)
        .gap(10.0)
        .center_y()
        .radius(radius::M)
        .child(row().w(16.0).shrink_by(0.0).center().child(mark))
        .child(
            text(name.to_owned())
                .font(theme.text(size::SMALL, 400.0))
                .color(color)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    if let Some(aside) = aside {
        entry = entry.child(aside);
    }
    entry
}

pub(super) fn changes(
    s: &State,
    theme: &Theme,
    session_id: &str,
    summary: &Summary,
    sheet: bool,
) -> Vec<El> {
    let open = s.session_card.changes_open && !summary.files.is_empty();
    let words = if summary.edits > 0 {
        diff_words(theme, summary.added, summary.removed)
    } else {
        vec![meta(theme, "No edits yet", theme.faint)]
    };
    let head = line_h(
        theme,
        "session-card-changes",
        &icons::FILE_DIFF,
        "Changes",
        words,
        (!summary.files.is_empty()).then_some(open),
        if sheet { 40.0 } else { 32.0 },
    );
    let head = if summary.files.is_empty() {
        head
    } else {
        pressable(theme, head, "Changes".to_owned(), |s: &mut State| {
            s.session_card.changes_open = !s.session_card.changes_open
        })
    };
    let mut out = vec![head];
    if !open {
        return out;
    }
    let rows = summary
        .files
        .iter()
        .map(|file| {
            let name = base_name(&file.path);
            let (id, path) = (session_id.to_owned(), file.path.clone());
            let inspect = pressable(
                theme,
                entry(
                    theme,
                    format!("session-card-file-{}", file.path),
                    icons::view(&icons::FILE_TEXT, 14.0, theme.faint),
                    name,
                    theme.chat_fg,
                    Some(
                        row()
                            .shrink_by(0.0)
                            .gap(4.0)
                            .child(diff_words(theme, file.added, file.removed).remove(0))
                            .child(diff_words(theme, file.added, file.removed).remove(1)),
                    ),
                    sheet,
                ),
                format!("Inspect diff for {}", file.path),
                move |s: &mut State| s.open_file_diff(&id, &path),
            )
            .help(file.path.clone())
            .grow(1.0)
            .min_w(0.0);
            let (id, call) = (session_id.to_owned(), file.last_call.clone());
            let jump = kit::icon_button(
                theme,
                &format!("session-card-jump-{}", file.path),
                &icons::OPEN,
                &format!("Jump to {name} in chat"),
                move |s: &mut State, tx: &mut rune::Tx| s.jump_to_call(&id, &call, tx),
            )
            .help("Jump to latest in chat");
            row()
                .w_full()
                .center_y()
                .gap(2.0)
                .child(inspect)
                .child(jump)
        })
        .collect();
    out.push(scrolled("session-card-files", 192.0, rows));
    out
}

fn count_words(theme: &Theme, total: usize, running: usize) -> Vec<El> {
    let mut words = vec![kit::count_pill(theme, Tone::Neutral, &total.to_string())];
    if running > 0 {
        words.push(meta(theme, format!("{running} running"), theme.accent));
    }
    words
}

pub(super) fn subagents(
    s: &State,
    theme: &Theme,
    summary: &Summary,
    reduced_motion: bool,
    sheet: bool,
) -> Vec<El> {
    let agents = &summary.subagents;
    let running = agents
        .iter()
        .filter(|a| super::subagent_state(s, a) == ChildStatus::Running)
        .count();
    let open = s.session_card.agents_open && !agents.is_empty();
    let words = if agents.is_empty() {
        vec![meta(theme, "None", theme.faint)]
    } else {
        count_words(theme, agents.len(), running)
    };
    let mut head = line_h(
        theme,
        "session-card-subagents",
        &icons::BOT,
        "Subagents",
        words,
        (!agents.is_empty()).then_some(open),
        if sheet { 40.0 } else { 32.0 },
    );
    if !agents.is_empty() {
        head = pressable(theme, head, "Subagents".to_owned(), |s: &mut State| {
            s.session_card.agents_open = !s.session_card.agents_open;
        });
    }
    let mut out = vec![head];
    if !open {
        return out;
    }
    // Newest first; running ones float to the top.
    let mut ordered: Vec<_> = agents.iter().rev().collect();
    ordered.sort_by_key(|a| super::subagent_state(s, a) != ChildStatus::Running);
    let rows = ordered
        .into_iter()
        .map(|agent| {
            let state = super::subagent_state(s, agent);
            let (mark, color, words) = match state {
                ChildStatus::Running => (
                    kit::spinner_ring(theme, 12.0, theme.accent, reduced_motion),
                    theme.fg,
                    "Working",
                ),
                ChildStatus::Failed => (
                    icons::view(&icons::CLOSE, 12.0, theme.danger),
                    theme.danger,
                    "Failed",
                ),
                ChildStatus::Completed => (
                    icons::view(&icons::TICK, 12.0, theme.success),
                    theme.chat_fg,
                    "Done",
                ),
                ChildStatus::Unknown => (
                    icons::view(&icons::CIRCLE_DASHED, 12.0, theme.faint),
                    theme.chat_fg,
                    "Status unknown",
                ),
            };
            let task = text(agent.task.clone())
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint)
                .truncate()
                .min_w(0.0)
                .max_w(130.0);
            let line = entry(
                theme,
                format!("session-card-agent-{}", agent.call_id),
                mark,
                &agent.agent,
                color,
                Some(task),
                sheet,
            );
            // Only a child the daemon has named can be opened.
            match agent
                .session_id
                .clone()
                .filter(|id| s.overview.store.session(id).is_some())
            {
                Some(id) => {
                    let agent_name = agent.agent.clone();
                    let opener = format!("session-card-agent-{}", agent.call_id);
                    pressable(
                        theme,
                        line,
                        format!("{} subagent, {words}, open transcript", agent.agent),
                        move |s: &mut State, tx: &mut rune::Tx| {
                            s.overview.sheet.close_now();
                            s.open_child_from_main(
                                crate::ui::ChildRef {
                                    session_id: id.clone(),
                                    agent: Some(agent_name.clone()),
                                    status: Some(state),
                                    kind: crate::ui::ChildKind::Subagent,
                                    opener_key: Some(opener.clone()),
                                },
                                tx,
                            );
                        },
                    )
                }
                None => line,
            }
        })
        .collect();
    out.push(scrolled("session-card-agents", 224.0, rows));
    out
}

/// The sessions this one owns; no section when there are none.
pub(super) fn sessions(
    s: &State,
    theme: &Theme,
    session_id: &str,
    reduced_motion: bool,
    sheet: bool,
) -> Vec<El> {
    let mut owned = s.overview.store.managed(session_id);
    if owned.is_empty() {
        return Vec::new();
    }
    owned.sort_by_cached_key(|x| std::cmp::Reverse((x.running(), x.created_at.clone())));
    let running = owned.iter().filter(|x| x.running()).count();
    let open = !s.session_card.sessions_closed;
    let head = line_h(
        theme,
        "session-card-sessions",
        &icons::MESSAGE,
        "Sessions",
        count_words(theme, owned.len(), running),
        Some(open),
        if sheet { 40.0 } else { 32.0 },
    );
    let mut out = vec![pressable(
        theme,
        head,
        "Sessions".to_owned(),
        |s: &mut State| s.session_card.sessions_closed = !s.session_card.sessions_closed,
    )];
    if !open {
        return out;
    }
    let models = s.overview.store.models().data.unwrap_or_default();
    let rows = owned
        .into_iter()
        .map(|x| {
            let title = x.label();
            let (mark, color, words) = if x.running() {
                (
                    kit::pulse_dot(
                        format!("session-card-dot-{}", x.id),
                        8.0,
                        theme.working,
                        true,
                        reduced_motion,
                    ),
                    theme.fg,
                    "Running",
                )
            } else {
                let (dot, color, words) = match x.status.as_str() {
                    "faulted" => (theme.danger, theme.danger, "Failed"),
                    "completed" => (theme.success.alpha(0.8), theme.chat_fg, "Completed"),
                    _ => (theme.faint, theme.chat_fg, "Idle"),
                };
                (super::dot(dot), color, words)
            };
            let model = x.selected_model.as_deref().map(|m| {
                let name = crate::model::overview::text::model_name(m, models);
                text(name.rsplit(" · ").next().unwrap_or(&name).to_owned())
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.faint)
                    .truncate()
                    .min_w(0.0)
                    .max_w(90.0)
            });
            let id = x.id.clone();
            let attached_title = title.clone();
            let attached_state = crate::model::subagent::child_status_for_session(Some(&x.status));
            let opener = format!("session-card-session-{}", x.id);
            pressable(
                theme,
                entry(
                    theme,
                    opener.clone(),
                    mark,
                    &title,
                    color,
                    model,
                    sheet,
                ),
                format!("{title}, {words}, open session"),
                move |s: &mut State, tx: &mut rune::Tx| {
                    s.overview.sheet.close_now();
                    s.open_child_from_main(
                        crate::ui::ChildRef {
                            session_id: id.clone(),
                            agent: Some(attached_title.clone()),
                            status: attached_state,
                            kind: crate::ui::ChildKind::Attached,
                            opener_key: Some(opener.clone()),
                        },
                        tx,
                    );
                },
            )
        })
        .collect();
    out.push(scrolled("session-card-owned", 224.0, rows));
    out
}

pub(super) fn mcp(
    s: &State,
    session_id: &str,
    theme: &Theme,
    reduced_motion: bool,
    sheet: bool,
) -> Vec<El> {
    let ((note, color), action, body) =
        super::super::overview::lists::mcp_parts(s, session_id, theme, reduced_motion);
    let open = s.overview.is_open("session-mcp");
    let head = line_h(
        theme,
        "session-card-mcp",
        &icons::PLUG,
        "MCP servers",
        vec![meta(theme, note, color)],
        Some(open),
        if sheet { 40.0 } else { 32.0 },
    );
    let mut out = vec![pressable(
        theme,
        head,
        "MCP servers".to_owned(),
        |s: &mut State| s.overview.fold("session-mcp"),
    )];
    if open {
        if let Some(action) = action {
            out.push(row().w_full().pl(10.0).pr(space::S).child(action));
        }
        out.push(row().w_full().pl(10.0).pr(space::S).child(body));
    }
    out
}
