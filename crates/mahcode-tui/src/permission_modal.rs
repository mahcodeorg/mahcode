//! Focused rendering and state for out-of-workspace tool permission prompts.

use mahcode_core::{PermissionCapability, PermissionDecision};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Widget};

use crate::theme::TuiTheme;
use mahcode_core::SessionId;

/// Safe, display-only details for a pending filesystem permission request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionPromptState {
    /// Session that owns the blocked tool call; sent back with the decision.
    pub session_id: SessionId,
    /// Parent conversation where this prompt is displayed (same as
    /// `session_id` for a request from the active session).
    pub prompt_session_id: SessionId,
    pub request_id: String,
    pub tool_name: String,
    pub canonical_target: String,
    pub suggested_directory: String,
    pub capability: PermissionCapability,
    /// Full description for non-filesystem approvals (automations).
    pub detail: Option<String>,
    /// 0 = allow once, 1 = allow the directory, 2 = deny. Automation
    /// approvals only offer 0 (approve once) and 2 (deny).
    pub focused: usize,
}

impl PermissionPromptState {
    pub fn new(
        session_id: SessionId,
        prompt_session_id: SessionId,
        request_id: impl Into<String>,
        tool_name: impl Into<String>,
        canonical_target: impl Into<String>,
        suggested_directory: impl Into<String>,
        capability: PermissionCapability,
    ) -> Self {
        Self {
            session_id,
            prompt_session_id,
            request_id: request_id.into(),
            tool_name: tool_name.into(),
            canonical_target: canonical_target.into(),
            suggested_directory: suggested_directory.into(),
            capability,
            detail: None,
            focused: 2,
        }
    }

    /// Attach the full description shown for automation approvals.
    pub fn with_detail(mut self, detail: Option<String>) -> Self {
        self.detail = detail;
        self
    }

    fn is_automation(&self) -> bool {
        matches!(
            self.capability,
            PermissionCapability::Automation | PermissionCapability::Shell
        )
    }

    /// Number of lines rendered before the focused choice.
    pub(crate) fn lines_before_focus(&self) -> usize {
        if self.is_automation() {
            let detail = self.detail.as_deref().map_or(1, |d| d.lines().count().max(1));
            4 + detail + usize::from(self.focused != 0)
        } else {
            6 + self.focused
        }
    }

    pub fn move_focus(&mut self, delta: isize) {
        if self.is_automation() {
            if delta != 0 {
                self.focused = if delta < 0 { 0 } else { 2 };
            }
            return;
        }
        self.focused = if delta < 0 {
            self.focused.saturating_sub(delta.unsigned_abs())
        } else {
            self.focused.saturating_add(delta as usize)
        }
        .min(2);
    }

    pub fn decision(&self) -> PermissionDecision {
        match self.focused {
            0 => PermissionDecision::AllowOnce,
            1 => PermissionDecision::AllowDirectory,
            _ => PermissionDecision::Deny,
        }
    }

    fn automation_lines(&self, theme: &TuiTheme) -> Vec<Line<'static>> {
        let mut lines = vec![
            Line::from(Span::styled("Automation approval", Style::default().fg(theme.text_muted))),
            Line::from(""),
            Line::from(vec![
                Span::styled(self.tool_name.clone(), Style::default().fg(theme.border_active)),
                Span::styled(" wants to change a scheduled automation:", Style::default().fg(theme.text_primary)),
            ]),
        ];
        let detail = self.detail.clone().unwrap_or_else(|| self.canonical_target.clone());
        lines.extend(
            detail
                .lines()
                .map(|line| Line::from(Span::styled(line.to_string(), Style::default().fg(theme.text_primary)))),
        );
        lines.push(Line::from(""));
        lines.push(self.choice_line(0, "Approve once", theme));
        lines.push(self.choice_line(2, "Deny", theme));
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled("↑↓", Style::default().fg(theme.border_active)),
            Span::styled(" choose   ", Style::default().fg(theme.text_muted)),
            Span::styled("enter", Style::default().fg(theme.border_active)),
            Span::styled(" confirm   ", Style::default().fg(theme.text_muted)),
            Span::styled("esc", Style::default().fg(theme.border_active)),
            Span::styled(" deny", Style::default().fg(theme.text_muted)),
        ]));
        lines
    }

    fn lines(&self, theme: &TuiTheme) -> Vec<Line<'static>> {
        if self.is_automation() {
            return self.automation_lines(theme);
        }
        vec![
            Line::from(Span::styled(
                "Permission request",
                Style::default().fg(theme.text_muted),
            )),
            Line::from(""),
            Line::from(vec![
                Span::styled(
                    self.tool_name.clone(),
                    Style::default().fg(theme.border_active),
                ),
                Span::styled(
                    format!(" requests {} access", self.capability),
                    Style::default().fg(theme.text_primary),
                ),
            ]),
            Line::from(vec![
                Span::styled("Target: ", Style::default().fg(theme.text_muted)),
                Span::styled(
                    self.canonical_target.clone(),
                    Style::default().fg(theme.text_primary),
                ),
            ]),
            Line::from(vec![
                Span::styled("Directory: ", Style::default().fg(theme.text_muted)),
                Span::styled(
                    self.suggested_directory.clone(),
                    Style::default().fg(theme.text_primary),
                ),
            ]),
            Line::from(""),
            self.choice_line(0, "Allow once", theme),
            self.choice_line(1, &self.always_allow_label(), theme),
            self.choice_line(2, "Deny", theme),
            Line::from(""),
            Line::from(vec![
                Span::styled("↑↓", Style::default().fg(theme.border_active)),
                Span::styled(" choose   ", Style::default().fg(theme.text_muted)),
                Span::styled("enter", Style::default().fg(theme.border_active)),
                Span::styled(" confirm   ", Style::default().fg(theme.text_muted)),
                Span::styled("esc", Style::default().fg(theme.border_active)),
                Span::styled(" deny", Style::default().fg(theme.text_muted)),
            ]),
        ]
    }

    fn always_allow_label(&self) -> String {
        if std::path::Path::new(&self.canonical_target)
            .file_name()
            .is_some_and(|name| name == ".env")
        {
            "Always allow this .env file".to_string()
        } else {
            format!("Always allow in {}", self.suggested_directory)
        }
    }

    fn choice_line(&self, index: usize, label: &str, theme: &TuiTheme) -> Line<'static> {
        let focused = self.focused == index;
        let number = if self.is_automation() && index == 2 { 2 } else { index + 1 };
        Line::from(vec![
            Span::styled(
                format!("{}{number}. ", if focused { "› " } else { "  " }),
                Style::default().fg(if focused {
                    theme.accent
                } else {
                    theme.text_muted
                }),
            ),
            Span::styled(
                label.to_string(),
                Style::default()
                    .fg(if focused {
                        theme.border_active
                    } else {
                        theme.text_primary
                    })
                    .add_modifier(if focused {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
        ])
    }
}

pub(super) fn permission_rect(area: Rect, prompt: &PermissionPromptState) -> Rect {
    let width = area.width.saturating_sub(8);
    let x = area.x.saturating_add(area.width.saturating_sub(width) / 2);
    let content_width = width.saturating_sub(5).max(1);
    let rows = prompt
        .lines(&TuiTheme::dark())
        .iter()
        .map(|line| wrapped_rows(line, content_width))
        .sum::<u16>();
    let available = area.height.saturating_sub(2);
    let height = rows.saturating_add(2).min(available);
    Rect::new(
        x,
        area.y
            .saturating_add(area.height.saturating_sub(2).saturating_sub(height)),
        width,
        height,
    )
}

pub(super) fn render_permission(
    popup: Rect,
    buf: &mut Buffer,
    theme: &TuiTheme,
    prompt: &PermissionPromptState,
) {
    for y in popup.y..popup.y.saturating_add(popup.height) {
        for x in popup.x..popup.x.saturating_add(popup.width) {
            buf[(x, y)].set_style(Style::default().bg(theme.surface));
        }
        if popup.width > 0 {
            let rail = &mut buf[(popup.x, y)];
            rail.set_symbol("│");
            rail.set_style(Style::default().fg(theme.border_active).bg(theme.surface));
        }
    }
    let inner = Rect::new(
        popup
            .x
            .saturating_add(3)
            .min(popup.x.saturating_add(popup.width)),
        popup.y,
        popup.width.saturating_sub(5),
        popup.height,
    );
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let mut lines = prompt.lines(theme);
    let total_rows = lines
        .iter()
        .map(|line| wrapped_rows(line, inner.width))
        .sum::<u16>();
    let focus_line = lines
        .iter()
        .take(prompt.lines_before_focus())
        .map(|line| wrapped_rows(line, inner.width))
        .sum::<u16>();
    let viewport_height = inner.height.saturating_sub(1);
    let scroll = focus_line
        .saturating_sub(viewport_height / 2)
        .min(total_rows.saturating_sub(viewport_height));
    let footer = lines.pop();
    Paragraph::new(Text::from(lines))
        .wrap(ratatui::widgets::Wrap { trim: true })
        .scroll((scroll, 0))
        .render(
            Rect::new(inner.x, inner.y, inner.width, viewport_height),
            buf,
        );
    if let Some(footer) = footer {
        Paragraph::new(footer).render(
            Rect::new(
                inner.x,
                inner.y.saturating_add(inner.height).saturating_sub(1),
                inner.width,
                1,
            ),
            buf,
        );
    }
}

fn wrapped_rows(line: &Line<'_>, width: u16) -> u16 {
    if width == 0 {
        return 0;
    }
    (line.width() as u16).max(1).div_ceil(width)
}
