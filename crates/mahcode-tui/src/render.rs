//! Rendering for the full-screen terminal application.
//!
//! This module holds [`App::render`] — layout bands, transcript viewport,
//! side drawer, input card, status line, running animation, and modal
//! overlay — plus the OpenCode running animation itself.

use ratatui::buffer::Buffer;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Widget};

use crate::app::{App, AbortState, SidePanelMode};
use crate::layout::{layout, modal_rect};
use crate::modals::ModalWidget;
use crate::telemetry::shorten_cwd;
use crate::widgets::{CommandSuggestionsWidget, InputWidget, TranscriptWidget};
use crate::widgets::commands::suggestion_popup_rect;

/// Colors for the OpenCode running animation gradient, cycling from dark
/// purple to bright magenta.
const RUNNING_GRADIENT: [Color; 5] = [
    Color::Rgb(58, 20, 60),
    Color::Rgb(88, 28, 90),
    Color::Rgb(128, 38, 130),
    Color::Rgb(168, 50, 170),
    Color::Rgb(217, 70, 239),
];

/// Light-cyan "interrupt" hint color for the running animation
/// (`rgb(200, 240, 255)`).
const RUNNING_INTERRUPT: Color = Color::Rgb(200, 240, 255);

impl App {
    /// Renders one full frame: transcript, side drawer, input bar, status
    /// line, running animation, and any active modal overlay.
    ///
    /// The top header band is gone: the transcript (plus an optional side
    /// drawer) takes the full top height.
    ///
    /// # Panics
    ///
    /// Never: the side drawer is only computed for an open side panel, so
    /// the drawer match arm is exhaustive in practice.
    pub fn render(&self, frame: &mut Frame) {
        let area = frame.area();
        let buf = frame.buffer_mut();
        let areas = layout(
            area,
            (self.side_panel != SidePanelMode::None).then_some(self.side_panel),
        );

        // ---- central transcript viewport ----
        // While a turn is running the bottom row of the transcript area is
        // reserved for the OpenCode running animation.
        let transcript_area = if self.is_running && areas.transcript.height > 1 {
            Rect {
                y: areas.transcript.y,
                height: areas.transcript.height - 1,
                ..areas.transcript
            }
        } else {
            areas.transcript
        };
        // `TranscriptWidget` normalizes scrolling while rendering, so render
        // onto a clone and keep `&self` on this method.
        let mut transcript = self.transcript.clone();
        TranscriptWidget {
            state: &mut transcript,
            theme: &self.theme,
            renderer: &self.renderer,
            width: areas.transcript.width,
            agent_label: &self.input.agent_label,
            model_label: &self.input.model_label,
        }
        .render(transcript_area, buf);

        // ---- running animation at the bottom of the transcript ----
        if self.is_running {
            let anim_area = Rect::new(
                areas.transcript.x,
                areas.transcript.y.saturating_add(areas.transcript.height.saturating_sub(1)),
                areas.transcript.width,
                1,
            );
            render_running_animation(buf, anim_area, self.animation_tick);
        }

        // ---- optional right-hand side drawer ----
        if let Some(drawer) = areas.side_drawer {
            let (title, body) = match self.side_panel {
                SidePanelMode::Telemetry => ("Telemetry".to_string(), String::new()),
                SidePanelMode::Subagent(index) => (
                    format!("Subagent {index}"),
                    self.subagents
                        .get(index)
                        .map(|agent| format!("{} — {}", agent.agent, agent.status))
                        .unwrap_or_else(|| "—".to_string()),
                ),
                SidePanelMode::Overseer(_) => (
                    "Overseer".to_string(),
                    self.overseer_runs
                        .last()
                        .map(|run| {
                            format!(
                                "{} — {} ({} ms)",
                                run.recipe, run.action_taken, run.duration_ms
                            )
                        })
                        .unwrap_or_else(|| "—".to_string()),
                ),
                SidePanelMode::None => ("—".to_string(), "—".to_string()),
            };
            let drawer_block = Block::default().borders(Borders::ALL).title(title);
            let drawer_inner = drawer_block.inner(drawer);
            drawer_block.render(drawer, buf);
            match self.side_panel {
                SidePanelMode::Telemetry => {
                    // Rich telemetry readout: session title, context
                    // window, estimated spend, overseer/MCP processes, and
                    // the project directory.
                    Paragraph::new(Text::from(crate::telemetry::telemetry_lines(
                        &self.session_title,
                        &self.session_token_usage,
                        &shorten_cwd(&self.cwd),
                        &self.theme,
                        drawer_inner.width,
                    )))
                    .render(drawer_inner, buf);
                }
                _ => {
                    Paragraph::new(Line::from(Span::styled(
                        body,
                        Style::default().fg(self.theme.text_muted),
                    )))
                    .render(drawer_inner, buf);
                }
            }
        }

        // ---- bottom input bar, subline, and status line ----
        InputWidget {
            state: &self.input,
            theme: &self.theme,
        }
        .render(areas.input, buf);

        // ---- floating command suggestions above the input bar ----
        if self.command_suggestions.active && !self.command_suggestions.matches.is_empty() {
            if let Some(popup) = suggestion_popup_rect(
                areas.input,
                self.command_suggestions.matches.len(),
                areas.transcript.y,
            ) {
                CommandSuggestionsWidget {
                    state: &self.command_suggestions,
                    theme: &self.theme,
                }
                .render(popup, buf);
            }
        }

        // Left: cwd + git branch (superseded by the abort hint while
        // armed/aborted). Right: token metric and keybinding hints.
        let left = match self.abort_state {
            AbortState::Armed => "Press ESC again to abort".to_string(),
            AbortState::Aborted => "Run aborted".to_string(),
            _ => format!("{}:{}", self.cwd, self.git_branch),
        };
        Paragraph::new(Line::from(Span::styled(
            &left,
            Style::default().fg(self.theme.text_muted),
        )))
        .render(areas.status, buf);

        let right = format!(
            "{}   ctrl+p commands   ?: help   tab: side panel",
            self.token_metric()
        );
        let right_width = right.len().min(areas.status.width as usize) as u16;
        let right_x = areas
            .status
            .x
            .saturating_add(areas.status.width.saturating_sub(right_width));
        Paragraph::new(Line::from(Span::styled(
            &right,
            Style::default().fg(self.theme.text_muted),
        )))
        .render(Rect::new(right_x, areas.status.y, right_width, areas.status.height), buf);

        // ---- modal overlay ----
        if let Some(modal) = &self.active_modal {
            let popup = modal_rect(area, 80, 65, 40, area.width, 10, area.height);
            Clear.render(popup, buf);
            ModalWidget {
                modal,
                theme: &self.theme,
                filter: &self.modal_filter,
                selected: self.modal_selected,
            }
            .render(popup, buf);
        }
    }
}

/// Draws the OpenCode running animation — `... █████ esc interrupt` — into a
/// single row at the bottom of the transcript.
///
/// The three dots are magenta, the five block characters cycle through the
/// dark-purple-to-bright-magenta gradient on every tick, and `esc interrupt`
/// is light cyan.
fn render_running_animation(buf: &mut Buffer, area: Rect, tick: u64) {
    let mut x = area.x;
    let right = area.x.saturating_add(area.width);
    let y = area.y;

    // Three magenta dots.
    for ch in "...".chars() {
        if x >= right {
            return;
        }
        let cell = &mut buf[(x, y)];
        cell.set_symbol(&ch.to_string());
        cell.set_style(Style::default().fg(Color::Rgb(217, 70, 239)));
        x = x.saturating_add(1);
    }
    x = x.saturating_add(1); // space

    // Five block characters cycling through the gradient across ticks.
    for i in 0..5 {
        if x >= right {
            return;
        }
        let color = RUNNING_GRADIENT[((i as u64).wrapping_add(tick) % 5) as usize];
        let cell = &mut buf[(x, y)];
        cell.set_symbol("█");
        cell.set_style(Style::default().fg(color));
        x = x.saturating_add(1);
    }
    x = x.saturating_add(1); // space

    // Light-cyan interrupt hint.
    for ch in "esc interrupt".chars() {
        if x >= right {
            return;
        }
        let cell = &mut buf[(x, y)];
        cell.set_symbol(&ch.to_string());
        cell.set_style(Style::default().fg(RUNNING_INTERRUPT));
        x = x.saturating_add(1);
    }
}
