//! Persistent project/session sidebar state, rendering, and input handling.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mahcode_core::{SessionId, TokenUsage};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph, Widget};

use crate::app::{App, STATUS_HINT_TTL, SidePanelMode};
use crate::modals::{QuestionMode, QuestionState, SessionSummary, TuiModal};
use crate::theme::TuiTheme;
use crate::widgets::TranscriptState;

const DELETE_CONFIRM_TITLE: &str = "Delete session";
const SIDEBAR_SEARCH_ROWS: usize = 1;
const SIDEBAR_SEPARATOR_ROWS: usize = 1;
const SIDEBAR_FOOTER_ROWS: usize = 2;
const SIDEBAR_FOOTER_GAP_ROWS: usize = 1;

#[derive(Clone, Copy, Debug)]
struct SidebarVerticalLayout {
    separator_rows: usize,
    list_height: usize,
    footer_gap_rows: usize,
    footer_rows: usize,
}

fn sidebar_vertical_layout(inner_height: usize) -> SidebarVerticalLayout {
    // The search and both hints are the useful fixed content. Keep the divider
    // and breathing room when there is enough height, and reclaim them first
    // in small terminals so the delete shortcut stays visible.
    let minimum_full_layout = SIDEBAR_SEARCH_ROWS
        + SIDEBAR_SEPARATOR_ROWS
        + SIDEBAR_FOOTER_ROWS
        + SIDEBAR_FOOTER_GAP_ROWS;
    let separator_rows = usize::from(inner_height >= minimum_full_layout);
    let footer_rows =
        SIDEBAR_FOOTER_ROWS.min(inner_height.saturating_sub(SIDEBAR_SEARCH_ROWS + separator_rows));
    let footer_gap_rows = usize::from(separator_rows > 0 && inner_height >= minimum_full_layout)
        * SIDEBAR_FOOTER_GAP_ROWS;
    let list_height = inner_height
        .saturating_sub(SIDEBAR_SEARCH_ROWS + separator_rows + footer_rows + footer_gap_rows);
    SidebarVerticalLayout {
        separator_rows,
        list_height,
        footer_gap_rows,
        footer_rows,
    }
}

fn sidebar_list_height(area: Rect) -> usize {
    sidebar_vertical_layout(area.height.saturating_sub(2) as usize).list_height
}

impl App {
    /// Bring the selected session into view, including before the first render.
    pub fn reveal_sidebar_selection(&mut self) {
        let Some(id) = self.sidebar_selected_session.or(self.active_session_id) else {
            return;
        };
        let rows = grouped_rows(&filtered_sessions(
            &self.available_sessions,
            &self.sidebar_filter,
        ));
        let Some(index) = rows.iter().position(|row| *row == SidebarRow::Session(id)) else {
            return;
        };
        let height = self
            .sidebar_area
            .lock()
            .expect("sidebar area lock not poisoned")
            .map(sidebar_list_height)
            .unwrap_or(0);
        if height == 0 || index < self.sidebar_scroll {
            self.sidebar_scroll = index;
        } else if index >= self.sidebar_scroll.saturating_add(height) {
            self.sidebar_scroll = index.saturating_sub(height - 1);
        }
    }

    /// Clears sidebar focus when a resize makes its panel unavailable.
    pub fn handle_terminal_resize(&mut self, columns: u16) {
        let sidebar_min_width = if self.side_panel == crate::SidePanelMode::None {
            96
        } else {
            120
        };
        if columns < sidebar_min_width || !self.sidebar_visible {
            self.sidebar_search_focused = false;
            self.sidebar_list_focused = false;
            *self
                .sidebar_area
                .lock()
                .expect("sidebar area lock not poisoned") = None;
        }
    }
}

/// Starts a clean view of another session before its persisted history loads.
pub(crate) fn prepare_session_switch(app: &mut App, id: SessionId, title: &str) {
    app.reset_telemetry_drawer_scroll();
    if let Some(previous_id) = app.active_session_id.filter(|previous| *previous != id) {
        app.save_live_session_view(previous_id);
        app.save_session_draft(previous_id);
    } else if app.active_session_id.is_none() {
        let _ = app.input.take_draft();
    }
    if let Some(project) = app
        .available_sessions
        .iter()
        .find(|session| session.id == id)
        .map(|session| session.project.as_str())
        .filter(|project| !project.trim().is_empty())
        && app.cwd != project
    {
        app.cwd = project.to_string();
        // The CLI refreshes this from the selected workspace after the switch.
        app.git_branch.clear();
    }
    // A child inspector belongs to the currently selected parent session.
    // Do not leave its view open after moving to a different conversation.
    if matches!(app.side_panel, crate::SidePanelMode::Subagent(_)) {
        app.side_panel = crate::SidePanelMode::None;
    }
    app.session_view_revision = app.session_view_revision.wrapping_add(1);
    app.active_session_id = Some(id);
    app.pending_session_switch = Some(id);
    app.session_title = if title.trim().is_empty() {
        "Untitled session".into()
    } else {
        sanitize_terminal_text(title)
    };
    app.active_model = None;
    app.compaction_settings = None;
    app.input.model_label.clear();
    app.session_history_loading = true;
    app.pending_assistant = None;
    app.pending_watchdog = None;
    app.watchdog_enabled = false;
    app.watchdog_available = false;
    app.watchdog_frequency_seconds = None;
    app.watchdog_running = false;
    app.transcript.clear();
    app.session_token_usage = mahcode_core::TokenUsage::default();
    app.current_prompt_input_tokens = None;
    app.is_running = false;
    app.abort_state = crate::AbortState::Idle;
    app.clear_provider_retry();
    app.restore_live_session_view(id);
    app.restore_session_draft(id);
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SidebarRow {
    Project(String),
    Session(SessionId),
    Blank,
}

/// Sessions matching the sidebar search, preserving the catalog's recency order.
pub(crate) fn filtered_sessions<'a>(
    sessions: &'a [SessionSummary],
    filter: &str,
) -> Vec<&'a SessionSummary> {
    let needle = filter.to_lowercase();
    sessions
        .iter()
        .filter(|session| {
            session.title.to_lowercase().contains(&needle)
                || session.project.to_lowercase().contains(&needle)
                || project_label(&session.project)
                    .to_lowercase()
                    .contains(&needle)
        })
        .collect()
}

/// Basename of a project path, with a useful fallback for missing metadata.
pub(crate) fn project_label(path: &str) -> String {
    let trimmed = path.trim_end_matches(std::path::MAIN_SEPARATOR);
    std::path::Path::new(trimmed)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(sanitize_terminal_text)
        .unwrap_or_else(|| {
            if path.is_empty() {
                "Unknown project".into()
            } else {
                sanitize_terminal_text(path)
            }
        })
}

fn sanitize_terminal_text(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect()
}

fn grouped_rows(sessions: &[&SessionSummary]) -> Vec<SidebarRow> {
    let mut ordered = sessions.to_vec();
    ordered.sort_by(|left, right| left.project.cmp(&right.project));
    let distinct_paths: std::collections::BTreeSet<_> = sessions
        .iter()
        .map(|session| session.project.as_str())
        .collect();
    let mut basename_counts = std::collections::HashMap::new();
    for path in &distinct_paths {
        *basename_counts.entry(project_label(path)).or_insert(0usize) += 1;
    }
    let mut rows = Vec::new();
    let mut previous = None;
    for session in ordered {
        if previous.as_deref() != Some(session.project.as_str()) {
            if previous.is_some() {
                rows.push(SidebarRow::Blank);
            }
            let name = project_label(&session.project);
            let duplicates = basename_counts.get(&name).copied().unwrap_or_default() > 1;
            let label = if duplicates && !session.project.is_empty() {
                let ordinal = distinct_paths
                    .iter()
                    .filter(|path| {
                        project_label(path) == name && **path <= session.project.as_str()
                    })
                    .count();
                let parent = std::path::Path::new(&session.project)
                    .parent()
                    .and_then(std::path::Path::file_name)
                    .and_then(|parent| parent.to_str())
                    .map(sanitize_terminal_text)
                    .unwrap_or_else(|| "path".into());
                format!("{name} · {parent} #{ordinal}")
            } else {
                name
            };
            rows.push(SidebarRow::Project(label));
            previous = Some(session.project.clone());
        }
        rows.push(SidebarRow::Session(session.id));
    }
    rows
}

pub(crate) fn selected_session(app: &App) -> Option<SessionId> {
    let filtered = filtered_sessions(&app.available_sessions, &app.sidebar_filter);
    if let Some(id) = app.sidebar_selected_session
        && filtered.iter().any(|session| session.id == id)
    {
        return Some(id);
    }
    app.active_session_id
        .filter(|id| filtered.iter().any(|session| session.id == *id))
        .or_else(|| ordered_session_ids(&filtered).first().copied())
}

fn queued_message_is_focused(app: &App) -> bool {
    app.transcript.selected.is_some_and(|index| {
        matches!(
            app.transcript.items().get(index),
            Some(crate::TranscriptItem::QueuedUser { .. })
        )
    })
}

fn ordered_session_ids(sessions: &[&SessionSummary]) -> Vec<SessionId> {
    grouped_rows(sessions)
        .into_iter()
        .filter_map(|row| match row {
            SidebarRow::Session(id) => Some(id),
            SidebarRow::Project(_) | SidebarRow::Blank => None,
        })
        .collect()
}

fn set_selected(app: &mut App, direction: i32) {
    let filtered = filtered_sessions(&app.available_sessions, &app.sidebar_filter);
    if filtered.is_empty() {
        app.sidebar_selected_session = None;
        return;
    }
    let ordered = ordered_session_ids(&filtered);
    let current = selected_session(app)
        .and_then(|id| ordered.iter().position(|candidate| *candidate == id))
        .unwrap_or(0);
    let next = if direction < 0 {
        current.saturating_sub(1)
    } else {
        (current + 1).min(ordered.len().saturating_sub(1))
    };
    app.sidebar_selected_session = Some(ordered[next]);
    let rows = grouped_rows(&filtered);
    let selected_row = rows
        .iter()
        .position(|row| *row == SidebarRow::Session(ordered[next]))
        .unwrap_or(0);
    let area = *app
        .sidebar_area
        .lock()
        .expect("sidebar area lock not poisoned");
    let visible_height = area.map_or(0, sidebar_list_height);
    if selected_row < app.sidebar_scroll {
        app.sidebar_scroll = selected_row;
    } else if visible_height > 0
        && selected_row >= app.sidebar_scroll.saturating_add(visible_height)
    {
        app.sidebar_scroll = selected_row.saturating_sub(visible_height.saturating_sub(1));
    }
}

fn select_session(app: &mut App, id: SessionId) {
    if app.active_session_id == Some(id) {
        app.sidebar_search_focused = false;
        return;
    }
    let Some(summary) = app
        .available_sessions
        .iter()
        .find(|session| session.id == id)
    else {
        return;
    };
    prepare_session_switch(app, id, &display_title(summary));
    app.sidebar_selected_session = Some(id);
    app.sidebar_search_focused = false;
}

fn display_title(session: &SessionSummary) -> String {
    if session.title.trim().is_empty() {
        "Untitled session".to_string()
    } else {
        sanitize_terminal_text(&session.title)
    }
}

pub(crate) fn request_delete(app: &mut App, id: SessionId) {
    let title = if let Some(session) = app
        .available_sessions
        .iter()
        .find(|session| session.id == id)
    {
        if session.status.eq_ignore_ascii_case("running") {
            app.status_hint = Some("A running session cannot be deleted".into());
            app.status_hint_ttl = super::STATUS_HINT_TTL;
            return;
        }
        display_title(session)
    } else {
        if app.is_running && app.active_session_id == Some(id) {
            app.status_hint = Some("A running session cannot be deleted".into());
            app.status_hint_ttl = super::STATUS_HINT_TTL;
            return;
        }
        if !app.session_title.trim().is_empty() {
            sanitize_terminal_text(&app.session_title)
        } else {
            "Current session".to_string()
        }
    };
    let prompt = format!(
        "Are you sure you want to delete \"{}\" and its child sessions and conversation data?",
        title
    );
    app.sidebar_selected_session = Some(id);
    app.pending_delete_confirmation = Some(id);
    let mut question = QuestionState::single(
        DELETE_CONFIRM_TITLE,
        prompt,
        vec!["Yes, delete permanently".into(), "No, cancel".into()],
    );
    question.mode = QuestionMode::Confirmation;
    app.active_modal = Some(TuiModal::Question(question));
    app.modal_selected = 0;
}

pub(crate) fn handle_key(app: &mut App, key: KeyEvent) -> bool {
    if key.code == KeyCode::Char('b') && key.modifiers.contains(KeyModifiers::CONTROL) {
        app.sidebar_visible = !app.sidebar_visible;
        app.sidebar_search_focused = false;
        app.sidebar_list_focused = app.sidebar_visible;
        return true;
    }
    let area_is_visible = app
        .sidebar_area
        .lock()
        .expect("sidebar area lock not poisoned")
        .is_some();
    // Mouse/keyboard focus is authoritative once the user has entered the
    // list. A resize or the first frame can briefly leave no cached sidebar
    // rectangle, but that must not drop a delete keystroke on the floor.
    let visible = app.sidebar_visible && (area_is_visible || app.sidebar_list_focused);
    if !visible {
        app.sidebar_search_focused = false;
        app.sidebar_list_focused = false;
    }
    // Backspace on a selected queued transcript card cancels that queued
    // message in App::handle_key_event. Let it reach that handler even when
    // the sidebar has rendered and the composer is empty.
    if key.code == KeyCode::Backspace
        && !app.sidebar_search_focused
        && !app.sidebar_list_focused
        && queued_message_is_focused(app)
    {
        return false;
    }
    let focus_shortcut =
        key.code == KeyCode::Char('f') && key.modifiers.contains(KeyModifiers::CONTROL);
    if focus_shortcut && visible {
        app.sidebar_search_focused = true;
        app.sidebar_list_focused = false;
        return true;
    }
    // In the session list, Cmd+Backspace (SUPER), Ctrl+Backspace, Alt+Backspace, Ctrl+U,
    // plain Delete, plain Backspace, KeyCode::Char('d' | 'D'), or KeyCode::Char('x' | 'X') triggers deletion.
    let list_delete_shortcut = visible
        && app.sidebar_list_focused
        && (matches!(key.code, KeyCode::Backspace | KeyCode::Delete)
            || (matches!(key.code, KeyCode::Char('u' | 'U'))
                && key.modifiers.contains(KeyModifiers::CONTROL))
            || (matches!(key.code, KeyCode::Char('h' | 'H'))
                && key
                    .modifiers
                    .intersects(KeyModifiers::SUPER | KeyModifiers::CONTROL))
            || matches!(key.code, KeyCode::Char('d' | 'D' | 'x' | 'X')));
    if list_delete_shortcut {
        if let Some(id) = selected_session(app) {
            request_delete(app, id);
        }
        return true;
    }

    if app.sidebar_list_focused && visible {
        match key.code {
            KeyCode::Enter => {
                if let Some(id) = selected_session(app) {
                    select_session(app, id);
                }
                return true;
            }
            KeyCode::Up => {
                set_selected(app, -1);
                return true;
            }
            KeyCode::Down => {
                set_selected(app, 1);
                return true;
            }
            KeyCode::Esc => {
                app.sidebar_list_focused = false;
                return true;
            }
            _ => {}
        }
        app.sidebar_list_focused = false;
    }
    if !app.sidebar_search_focused || !visible {
        return false;
    }
    match key.code {
        KeyCode::Esc => app.sidebar_search_focused = false,
        KeyCode::Enter => {
            if let Some(id) = selected_session(app) {
                select_session(app, id);
                app.sidebar_list_focused = true;
            }
        }
        KeyCode::Up => set_selected(app, -1),
        KeyCode::Down => set_selected(app, 1),
        KeyCode::Backspace => {
            app.sidebar_filter.pop();
            app.sidebar_selected_session = None;
            app.sidebar_scroll = 0;
        }
        KeyCode::Char(character)
            if !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER) =>
        {
            app.sidebar_filter.push(character);
            app.sidebar_selected_session = None;
            app.sidebar_scroll = 0;
        }
        _ => {}
    }
    true
}

pub(crate) fn contains(app: &App, column: u16, row: u16) -> bool {
    app.sidebar_visible
        && app
            .sidebar_area
            .lock()
            .expect("sidebar area lock not poisoned")
            .is_some_and(|area| {
                column >= area.x
                    && column < area.x.saturating_add(area.width)
                    && row >= area.y
                    && row < area.y.saturating_add(area.height)
            })
}

pub(crate) fn handle_mouse(app: &mut App, column: u16, row: u16) -> bool {
    let area = *app
        .sidebar_area
        .lock()
        .expect("sidebar area lock not poisoned");
    let Some(area) = area.filter(|_| app.sidebar_visible) else {
        app.sidebar_search_focused = false;
        app.sidebar_list_focused = false;
        return false;
    };
    if column < area.x
        || column >= area.x.saturating_add(area.width)
        || row < area.y
        || row >= area.y.saturating_add(area.height)
    {
        app.sidebar_search_focused = false;
        app.sidebar_list_focused = false;
        return false;
    }
    let rows = grouped_rows(&filtered_sessions(
        &app.available_sessions,
        &app.sidebar_filter,
    ));
    let search_y = area.y.saturating_add(1);
    if row == search_y {
        app.sidebar_search_focused = true;
        app.sidebar_list_focused = false;
        return true;
    }
    app.sidebar_search_focused = false;
    app.sidebar_list_focused = true;
    let visible_height = sidebar_list_height(area);
    let offset = visible_offset(&rows, visible_height, app.sidebar_scroll);
    let layout = sidebar_vertical_layout(area.height.saturating_sub(2) as usize);
    let list_y = area
        .y
        .saturating_add(1 + SIDEBAR_SEARCH_ROWS as u16 + layout.separator_rows as u16);
    if row >= list_y && row < list_y.saturating_add(layout.list_height as u16) {
        let index = row.saturating_sub(list_y) as usize + offset;
        match rows.get(index) {
            Some(SidebarRow::Session(id)) => select_session(app, *id),
            Some(SidebarRow::Project(_)) | Some(SidebarRow::Blank) | None => {}
        }
    }
    true
}

pub(crate) fn scroll(app: &mut App, up: bool) {
    if up {
        app.sidebar_scroll = app.sidebar_scroll.saturating_sub(3);
    } else {
        app.sidebar_scroll = app.sidebar_scroll.saturating_add(3);
    }
}

fn visible_offset(rows: &[SidebarRow], visible_height: usize, requested: usize) -> usize {
    rows.len()
        .saturating_sub(visible_height.max(1))
        .min(requested)
}

pub(crate) fn handle_delete_confirmation(app: &mut App, key: KeyEvent) -> bool {
    let is_delete = matches!(app.active_modal, Some(TuiModal::Question(ref state)) if state.title == DELETE_CONFIRM_TITLE);
    if !is_delete {
        return false;
    }
    match key.code {
        KeyCode::Esc => {
            app.active_modal = None;
            app.pending_delete_confirmation = None;
        }
        KeyCode::Up | KeyCode::Down => {
            app.modal_selected = 1usize.saturating_sub(app.modal_selected.min(1));
            if let Some(TuiModal::Question(question)) = app.active_modal.as_mut() {
                question.focused = app.modal_selected;
            }
        }
        KeyCode::Enter => {
            let selected = app.modal_selected;
            if selected == 0 {
                if let Some(id) = app.pending_delete_confirmation.take() {
                    app.pending_session_delete = Some(id);
                }
            }
            app.active_modal = None;
            app.pending_delete_confirmation = None;
            app.modal_selected = 0;
        }
        _ => {}
    }
    true
}

pub(crate) struct SidebarRenderState<'a> {
    pub(crate) theme: &'a TuiTheme,
    pub(crate) sessions: &'a [SessionSummary],
    pub(crate) filter: &'a str,
    pub(crate) selected: Option<SessionId>,
    pub(crate) active: Option<SessionId>,
    pub(crate) focused: bool,
    pub(crate) tick: u64,
    pub(crate) scroll: usize,
}

pub(crate) fn render(area: Rect, buf: &mut Buffer, state: SidebarRenderState<'_>) {
    let SidebarRenderState {
        theme,
        sessions,
        filter,
        selected,
        active,
        focused,
        tick,
        scroll,
    } = state;
    if area.width == 0 || area.height == 0 {
        return;
    }
    let block = Block::default()
        .title(" Sessions ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        // Keep keyboard focus visible through the selected row/caret without
        // turning the entire sidebar outline into a bright cyan frame.
        .border_style(Style::default().fg(theme.border));
    let inner = block.inner(area);
    block.render(area, buf);
    if inner.height == 0 || inner.width == 0 {
        return;
    }
    let search_text = if filter.is_empty() {
        "Search sessions"
    } else {
        filter
    };
    let mut lines = vec![Line::from(vec![
        Span::styled("⌕ ", Style::default().fg(theme.accent)),
        Span::styled(
            format!(
                "{}{}",
                search_text,
                if focused && tick % 20 < 10 { "▏" } else { "" }
            ),
            Style::default().fg(if filter.is_empty() {
                theme.text_muted
            } else {
                theme.text_primary
            }),
        ),
    ])];
    let filtered = filtered_sessions(sessions, filter);
    let rows = grouped_rows(&filtered);
    let vertical = sidebar_vertical_layout(inner.height as usize);
    let viewport_height = vertical.list_height;
    let offset = visible_offset(&rows, viewport_height, scroll);
    if vertical.separator_rows > 0 {
        lines.push(Line::from(Span::styled(
            "────────────",
            Style::default().fg(theme.border),
        )));
    }
    for list_index in 0..viewport_height {
        let Some(row) = rows.get(offset + list_index) else {
            if filtered.is_empty() && list_index == 0 {
                lines.push(Line::from(Span::styled(
                    if filter.is_empty() {
                        "No sessions yet"
                    } else {
                        "No matches"
                    },
                    Style::default().fg(theme.text_muted),
                )));
            } else {
                lines.push(Line::default());
            }
            continue;
        };
        match row {
            SidebarRow::Blank => lines.push(Line::default()),
            SidebarRow::Project(label) => lines.push(Line::from(Span::styled(
                truncate_project_label(label, inner.width.saturating_sub(2) as usize),
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ))),
            SidebarRow::Session(id) => {
                let Some(session) = filtered.iter().find(|session| session.id == *id) else {
                    continue;
                };
                let active_row = active == Some(*id);
                let selected_row = selected == Some(*id);
                let title = truncate(
                    &display_title(session),
                    inner.width.saturating_sub(6) as usize,
                );

                let is_running = session.status.eq_ignore_ascii_case("running");
                let (prefix, prefix_style): (std::borrow::Cow<'static, str>, Style) = if is_running
                {
                    let spinner = ["◐", "◓", "◑", "◒"][tick as usize % 4];
                    (
                        format!("  {spinner} ").into(),
                        Style::default().fg(theme.warning),
                    )
                } else if selected_row {
                    (
                        "  › ".into(),
                        Style::default()
                            .fg(theme.bg)
                            .bg(theme.accent)
                            .add_modifier(Modifier::BOLD),
                    )
                } else if active_row {
                    (
                        "  › ".into(),
                        Style::default()
                            .fg(theme.accent)
                            .add_modifier(Modifier::BOLD),
                    )
                } else {
                    ("  · ".into(), Style::default().fg(theme.text_muted))
                };

                let text_style = if selected_row {
                    Style::default().fg(theme.bg).bg(theme.accent)
                } else if active_row {
                    Style::default()
                        .fg(theme.text_primary)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(theme.text_muted)
                };

                lines.push(Line::from(vec![
                    Span::styled(prefix, prefix_style),
                    Span::styled(title, text_style),
                ]));
            }
        }
    }
    for _ in 0..vertical.footer_gap_rows {
        lines.push(Line::from(Span::styled("", Style::default())));
    }
    if vertical.footer_rows >= 1 {
        lines.push(Line::from(Span::styled(
            "ctrl+f search · ctrl+b",
            Style::default().fg(theme.text_muted),
        )));
    }
    if vertical.footer_rows >= 2 {
        lines.push(Line::from(Span::styled(
            DELETE_HINT,
            Style::default().fg(theme.text_muted),
        )));
    }
    Paragraph::new(Text::from(lines))
        .scroll((0, 0))
        .render(inner, buf);
}

/// The footer names the modifier the user's keyboard has.
const DELETE_HINT: &str = if cfg!(target_os = "macos") {
    "cmd+bksp: delete selected"
} else {
    "ctrl+bksp: delete selected"
};

fn truncate(value: &str, width: usize) -> String {
    let mut chars = value.chars();
    let text: String = chars.by_ref().take(width).collect();
    if chars.next().is_some() && width > 1 {
        format!("{}…", text.chars().take(width - 1).collect::<String>())
    } else {
        text
    }
}

fn truncate_project_label(value: &str, width: usize) -> String {
    let Some((name, suffix)) = value.split_once(" · ") else {
        return truncate(value, width);
    };
    if value.chars().count() <= width {
        return value.to_string();
    }
    let suffix_width = suffix.chars().count().min(width.saturating_sub(1));
    let name_width = width.saturating_sub(suffix_width + 1);
    let suffix_text: String = suffix
        .chars()
        .rev()
        .take(suffix_width)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    format!("{}·{}", truncate(name, name_width), suffix_text)
}

/// Applies the result of a confirmed session deletion.
pub(super) fn complete_session_delete(app: &mut App, id: SessionId, result: Result<(), String>) {
    if let Err(error) = result {
        app.status_hint = Some(format!("Could not delete session: {error}"));
        app.status_hint_ttl = STATUS_HINT_TTL;
        return;
    }
    let Some(deleted) = app
        .available_sessions
        .iter()
        .find(|session| session.id == id)
        .cloned()
    else {
        return;
    };
    app.queued_messages
        .retain(|message| message.session_id != id);
    app.forget_live_session_view(id);
    app.available_sessions.retain(|session| session.id != id);
    if app.sidebar_selected_session == Some(id) {
        app.sidebar_selected_session = None;
    }
    app.status_hint = Some("Session deleted".into());
    app.status_hint_ttl = STATUS_HINT_TTL;
    if app.active_session_id != Some(id) {
        return;
    }
    let next = app
        .available_sessions
        .iter()
        .find(|session| session.project == deleted.project)
        .cloned();
    app.session_drafts.remove(&deleted.id);
    if let Some(session) = next {
        prepare_session_switch(app, session.id, &session.title);
        app.sidebar_selected_session = Some(session.id);
    } else {
        app.reset_telemetry_drawer_scroll();
        app.active_session_id = None;
        app.compaction_settings = None;
        app.pending_session_create = true;
        if matches!(app.side_panel, SidePanelMode::Subagent(_)) {
            app.side_panel = SidePanelMode::None;
        }
        app.pending_session_switch = None;
        app.session_history_loading = false;
        app.pending_assistant = None;
        app.pending_watchdog = None;
        app.sidebar_selected_session = None;
        app.session_title = "New session".into();
        app.transcript = TranscriptState::default();
        app.transcript.set_auto_scroll(true);
        app.set_available_skills(Vec::new());
        app.mcp_servers = Vec::new();
        app.active_model = None;
        app.input.model_label.clear();
        app.session_token_usage = TokenUsage::default();
        app.current_prompt_input_tokens = None;
        app.is_running = false;
    }
}

#[cfg(test)]
#[path = "app_sessions_sidebar_tests.rs"]
mod tests;
