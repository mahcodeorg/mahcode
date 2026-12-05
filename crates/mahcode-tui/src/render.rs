//! Rendering for the full-screen terminal application.
//!
//! This module holds [`App::render`] — header bar, layout bands, transcript
//! viewport, side drawer, input card, status line, running animation, and
//! modal overlay — plus the running animation itself.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph, Widget};
use std::sync::atomic::Ordering;

use crate::app::{AbortState, App, SidePanelMode};
use crate::modals::ModalWidget;
use crate::telemetry::shorten_cwd;
use crate::widgets::commands::suggestion_popup_rect;
use crate::widgets::{CommandSuggestionsWidget, InputWidget, TranscriptWidget};

/// Colors for the running animation gradient, cycling from dark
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

/// Connection dot: green when the WebSocket link to the daemon is up.
const HEADER_CONNECTED_DOT: Color = Color::Rgb(74, 222, 128);
/// Connection dot: red when the daemon is disconnected.
const HEADER_DISCONNECTED_DOT: Color = Color::Rgb(239, 68, 68);
/// Session title foreground (`rgb(240, 240, 245)`).
const HEADER_TITLE_FG: Color = Color::Rgb(240, 240, 245);

impl App {
    /// Renders one full frame: header bar, transcript, side drawer, input
    /// bar, status line, running animation, and any active modal overlay.
    ///
    /// The header bar occupies a single row at the top: a connection dot
    /// (green when connected, red otherwise) followed by the session title
    /// in bold readable text. There is no model readout in the header.
    ///
    /// # Panics
    ///
    /// Never: the side drawer is only computed for an open side panel, so
    /// the drawer match arm is exhaustive in practice.
    pub fn render(&self, frame: &mut Frame) {
        let area = frame.area();
        let buf = frame.buffer_mut();
        // Set a deterministic base color for every cell before widgets draw.
        // Without this, cells no widget touches inherit the terminal profile's
        // default background (often charcoal), producing a visibly mixed canvas
        // in terminals whose default differs from the app's near-black theme.
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_bg(self.theme.bg);
                }
            }
        }
        let provisional = crate::layout::layout_with_input_rows_and_sidebar(
            area,
            (self.side_panel != SidePanelMode::None).then_some(self.side_panel),
            1,
            self.sidebar_visible,
        );
        // Reserve the input border, compact two-column left pad, right pad,
        // and (without a frame) the shared one-column content inset.
        let composer_inset = if provisional.chat_panel.is_some() {
            4
        } else {
            5
        };
        let composer_width = provisional.input.width.saturating_sub(composer_inset);
        let composer_rows = InputWidget {
            state: &self.input,
            theme: &self.theme,
            view_only: matches!(self.side_panel, SidePanelMode::Subagent(_)),
        }
        .wrapped_row_count(composer_width);
        let areas = crate::layout::layout_with_input_rows_and_sidebar(
            area,
            (self.side_panel != SidePanelMode::None).then_some(self.side_panel),
            composer_rows,
            self.sidebar_visible,
        );
        *self
            .sidebar_area
            .lock()
            .expect("sidebar area lock not poisoned") = areas.sessions_sidebar;
        if let Some(sidebar) = areas.sessions_sidebar {
            crate::app::app_sessions_sidebar::render(
                sidebar,
                buf,
                crate::app::app_sessions_sidebar::SidebarRenderState {
                    theme: &self.theme,
                    sessions: &self.available_sessions,
                    filter: &self.sidebar_filter,
                    selected: self.sidebar_selected_session.or(self.active_session_id),
                    active: self.active_session_id,
                    focused: self.sidebar_search_focused,
                    tick: self.input.tick,
                    scroll: self.sidebar_scroll,
                },
            );
        }
        if let Some(chat_panel) = areas.chat_panel {
            Block::default()
                .title(" Chat ")
                .title_style(Style::default().fg(self.theme.text_muted))
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(self.theme.border))
                .render(chat_panel, buf);
        }

        // ---- top header bar ----
        let dot_color = if self.connected {
            HEADER_CONNECTED_DOT
        } else {
            HEADER_DISCONNECTED_DOT
        };
        let watchdog_label = if self.watchdog_enabled {
            if self.watchdog_running {
                "  · Watchdog ◌".to_string()
            } else if let Some(seconds) = self.watchdog_frequency_seconds {
                format!("  · Watchdog {}s", seconds)
            } else {
                "  · Watchdog on stop".to_string()
            }
        } else if self.watchdog_available {
            "  · Watchdog off for session".to_string()
        } else {
            String::new()
        };
        let left_width = (2usize
            .saturating_add(self.session_title.len())
            .saturating_add(watchdog_label.len()))
        .min(areas.header.width as usize) as u16;
        Paragraph::new(Line::from(vec![
            Span::styled("●", Style::default().fg(dot_color)),
            Span::styled(" ", Style::default()),
            Span::styled(
                self.session_title.as_str(),
                Style::default()
                    .fg(HEADER_TITLE_FG)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(watchdog_label, Style::default().fg(self.theme.text_muted)),
        ]))
        .render(
            Rect::new(areas.header.x, areas.header.y, left_width, 1),
            buf,
        );

        // ---- central transcript viewport ----
        // Paint only inside the transcript's allocated Chat content rectangle.
        // In particular, never widen the viewport across the frame edge: the
        // session list is a separate column and must remain untouched.
        let framed_chat = areas.chat_panel.is_some();
        let transcript_x = areas.transcript.x;
        let transcript_width = areas.transcript.width;
        let inspected_subagent = match self.side_panel {
            SidePanelMode::Subagent(idx) => self
                .subagents
                .get(idx)
                .and_then(|sub| self.subagent_views.get(&sub.session_id).map(|v| (sub, v))),
            _ => None,
        };
        let effective_running = inspected_subagent
            .map(|(_, view)| view.is_running)
            .unwrap_or(self.is_running);
        let transcript_area = if framed_chat {
            areas.transcript
        } else {
            Rect::new(
                transcript_x.saturating_add(1),
                areas.transcript.y,
                transcript_width.saturating_sub(1),
                areas.transcript.height,
            )
        };
        // `TranscriptWidget` normalizes scrolling while rendering, so render
        // onto a clone and keep `&self` on this method.
        if let Some((sub, view)) = inspected_subagent {
            let mut transcript = view.transcript.clone();
            TranscriptWidget {
                state: &mut transcript,
                theme: &self.theme,
                renderer: &self.renderer,
                width: transcript_width,
                agent_label: &sub.agent,
                model_label: &self.input.model_label,
            }
            .render(transcript_area, buf);
            view.transcript.content_height.store(
                transcript.content_height.load(Ordering::Relaxed),
                Ordering::Relaxed,
            );
            view.transcript.viewport_height.store(
                transcript.viewport_height.load(Ordering::Relaxed),
                Ordering::Relaxed,
            );
            view.transcript.viewport_width.store(
                transcript.viewport_width.load(Ordering::Relaxed),
                Ordering::Relaxed,
            );
            view.transcript.viewport_x.store(
                transcript.viewport_x.load(Ordering::Relaxed),
                Ordering::Relaxed,
            );
            view.transcript.viewport_y.store(
                transcript.viewport_y.load(Ordering::Relaxed),
                Ordering::Relaxed,
            );
        } else {
            let mut transcript = self.transcript.clone();
            TranscriptWidget {
                state: &mut transcript,
                theme: &self.theme,
                renderer: &self.renderer,
                width: transcript_width,
                agent_label: &self.input.agent_label,
                model_label: &self.input.model_label,
            }
            .render(transcript_area, buf);
            // Mirror the rendered content/viewport dimensions onto the real
            // state so key-driven scrolling can detect when the viewport reaches
            // the bottom and re-enable auto-scroll.
            self.transcript.content_height.store(
                transcript.content_height.load(Ordering::Relaxed),
                Ordering::Relaxed,
            );
            self.transcript.viewport_height.store(
                transcript.viewport_height.load(Ordering::Relaxed),
                Ordering::Relaxed,
            );
            self.transcript.viewport_width.store(
                transcript.viewport_width.load(Ordering::Relaxed),
                Ordering::Relaxed,
            );
            self.transcript.viewport_x.store(
                transcript.viewport_x.load(Ordering::Relaxed),
                Ordering::Relaxed,
            );
            self.transcript.viewport_y.store(
                transcript.viewport_y.load(Ordering::Relaxed),
                Ordering::Relaxed,
            );
        }

        // ---- optional right-hand side drawer ----
        //
        // The drawer is a real layout column (never a floating overlay):
        // a slightly lighter elevated dark surface background (rgb 16, 16, 18)
        // for seamless, borderless panel contrast against the base canvas,
        // with 2 columns of inner left padding and 1 row of top padding.
        if let Some(drawer) = areas.side_drawer {
            let drawer_bg = Color::Rgb(16, 16, 18);
            let drawer_block = Block::default().style(Style::default().bg(drawer_bg));
            let mut drawer_inner = drawer_block.inner(drawer);
            // 2-col left padding, 1-row top padding inside the drawer.
            drawer_inner = Rect::new(
                drawer_inner.x.saturating_add(2),
                drawer_inner.y.saturating_add(1),
                drawer_inner.width.saturating_sub(2),
                drawer_inner.height.saturating_sub(1),
            );
            drawer_block.render(drawer, buf);
            match self.side_panel {
                SidePanelMode::Telemetry => {
                    // Rich telemetry readout: current prompt occupancy,
                    // cumulative session usage, MCP processes, and
                    // the project directory.
                    let active_model = self
                        .active_model
                        .as_deref()
                        .or(Some(&self.input.model_label));
                    let mut lines = crate::telemetry::telemetry_lines_with_compaction(
                        &self.session_title,
                        &self.session_token_usage,
                        &shorten_cwd(&self.cwd),
                        &self.theme,
                        drawer_inner.width,
                        crate::telemetry::TelemetryPanelData {
                            context_window: crate::telemetry::ContextWindowInfo {
                                current_prompt_tokens: self.current_prompt_input_tokens,
                                model_context_window: active_model.and_then(|id| {
                                    self.available_models
                                        .iter()
                                        .find(|model| model.id == id)
                                        .and_then(|model| model.context_window_tokens)
                                }),
                            },
                            compaction_settings: self.compaction_settings.as_ref(),
                            mcp_rows: &self.mcp_servers,
                            quota: self.quota_display.as_ref(),
                        },
                    );
                    let mut viewport = self
                        .telemetry_drawer
                        .lock()
                        .expect("telemetry drawer lock not poisoned");
                    viewport.area = Some(drawer);
                    let title_line = (!lines.is_empty()).then(|| lines.remove(0));
                    let fixed_header_height = drawer_inner.height.min(2);
                    let fixed_header_area = Rect::new(
                        drawer_inner.x,
                        drawer_inner.y,
                        drawer_inner.width,
                        fixed_header_height,
                    );
                    let content_area = Rect::new(
                        drawer_inner.x,
                        drawer_inner.y.saturating_add(fixed_header_height),
                        drawer_inner.width,
                        drawer_inner.height.saturating_sub(fixed_header_height),
                    );
                    viewport.content_height = content_area.height;
                    if fixed_header_height > 0 {
                        let hint_line = Line::from(Span::styled(
                            "PgUp/Dn: drawer",
                            Style::default().fg(self.theme.text_muted),
                        ));
                        let header_lines = if fixed_header_height == 1 {
                            vec![hint_line]
                        } else {
                            title_line.into_iter().chain([hint_line]).collect()
                        };
                        Paragraph::new(Text::from(header_lines))
                            .render(fixed_header_area, buf);
                    }
                    viewport.max_scroll = lines
                        .len()
                        .saturating_sub(usize::from(content_area.height));
                    viewport.scroll = viewport.scroll.min(viewport.max_scroll);
                    Paragraph::new(Text::from(lines))
                        .scroll((viewport.scroll.min(u16::MAX as usize) as u16, 0))
                        .render(content_area, buf);
                }
                SidePanelMode::Subagent(index) => {
                    let mut viewport = self
                        .telemetry_drawer
                        .lock()
                        .expect("telemetry drawer lock not poisoned");
                    viewport.area = None;
                    viewport.scroll = 0;
                    viewport.max_scroll = 0;
                    viewport.content_height = 0;
                    let mut drawer_lines: Vec<Line> = Vec::new();
                    if let Some(agent) = self.subagents.get(index) {
                        let (icon, icon_style) = match agent.status.as_str() {
                            "completed" => ("✓", self.theme.success),
                            "failed" => ("✗", self.theme.danger),
                            _ => ("⚡", self.theme.warning),
                        };
                        drawer_lines.push(Line::from(vec![
                            Span::styled(
                                icon,
                                Style::default().fg(icon_style).add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(" ", Style::default()),
                            Span::styled(
                                agent.agent.to_string(),
                                Style::default()
                                    .fg(self.theme.text_primary)
                                    .add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(
                                format!(" — {}", agent.status),
                                Style::default().fg(self.theme.text_muted),
                            ),
                        ]));
                        if let Some(view) = self.subagent_views.get(&agent.session_id) {
                            let model_id =
                                view.model_id.as_deref().or(self.active_model.as_deref());
                            let model_context = model_id
                                .and_then(|id| {
                                    self.available_models
                                        .iter()
                                        .find(|model| model.id == id)
                                        .and_then(|model| model.context_window_tokens)
                                })
                                .filter(|limit| *limit > 0)
                                .unwrap_or(crate::telemetry::FALLBACK_CONTEXT_WINDOW);
                            if let Some(prompt_tokens) = view.current_prompt_input_tokens {
                                let percent_tenths = u64::try_from(
                                    (u128::from(prompt_tokens) * 1_000 / u128::from(model_context))
                                        .min(u128::from(u64::MAX)),
                                )
                                .unwrap_or(u64::MAX);
                                drawer_lines.push(Line::from(""));
                                drawer_lines.push(Line::from(Span::styled(
                                    "Current prompt context",
                                    Style::default()
                                        .fg(self.theme.accent)
                                        .add_modifier(Modifier::BOLD),
                                )));
                                let occupancy = format!(
                                    "{} / {} tokens ({}.{:01}%)",
                                    crate::telemetry::format_tokens(prompt_tokens),
                                    crate::telemetry::format_tokens(model_context),
                                    percent_tenths / 10,
                                    percent_tenths % 10,
                                );
                                drawer_lines.extend(
                                    crate::telemetry::wrap_at_width(
                                        &occupancy,
                                        usize::from(drawer_inner.width),
                                    )
                                    .into_iter()
                                    .map(|line| {
                                        Line::from(Span::styled(
                                            line,
                                            Style::default().fg(self.theme.text_muted),
                                        ))
                                    }),
                                );
                            }
                            drawer_lines.push(Line::from(""));
                            drawer_lines.push(Line::from(Span::styled(
                                "Session usage",
                                Style::default()
                                    .fg(self.theme.accent)
                                    .add_modifier(Modifier::BOLD),
                            )));
                            drawer_lines.push(Line::from(Span::styled(
                                format!(
                                    "{} cumulative tokens",
                                    crate::telemetry::format_tokens(view.token_usage.total())
                                ),
                                Style::default().fg(self.theme.text_muted),
                            )));
                        }
                        drawer_lines.push(Line::from(""));
                        drawer_lines.push(Line::from(Span::styled(
                            "Press ↑ or Esc to return",
                            Style::default()
                                .fg(self.theme.accent)
                                .add_modifier(Modifier::BOLD),
                        )));
                    } else {
                        drawer_lines.push(Line::from(Span::styled(
                            "—",
                            Style::default().fg(self.theme.text_muted),
                        )));
                    }
                    Paragraph::new(Text::from(drawer_lines)).render(drawer_inner, buf);
                }
                SidePanelMode::None => {}
            }
        } else {
            let mut viewport = self
                .telemetry_drawer
                .lock()
                .expect("telemetry drawer lock not poisoned");
            viewport.area = None;
            viewport.scroll = 0;
            viewport.max_scroll = 0;
            viewport.content_height = 0;
        }

        // ---- bottom input bar, subline, and status line ----
        // Align the composer accent with the Chat content's left edge and
        // user-message rail; its compact inset keeps their text columns equal.
        InputWidget {
            state: &self.input,
            theme: &self.theme,
            view_only: matches!(self.side_panel, SidePanelMode::Subagent(_)),
        }
        .render(
            if framed_chat {
                let chat_panel = areas.chat_panel.expect("framed chat panel is present");
                Rect::new(
                    chat_panel.x.saturating_add(1),
                    areas.input.y,
                    areas.input.width,
                    areas.input.height,
                )
            } else {
                Rect::new(
                    areas.input.x.saturating_add(1),
                    areas.input.y,
                    areas.input.width.saturating_sub(1),
                    areas.input.height,
                )
            },
            buf,
        );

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

        if self.skill_suggestions.active && !self.skill_suggestions.matches.is_empty() {
            // Each skill occupies two rows, but the widget only renders up to
            // five entries at once. Size the popup to that visible window so
            // a large catalog does not leave an empty block below the list.
            let visible_skills = self.skill_suggestions.matches.len().min(5);
            let rows = visible_skills.saturating_mul(2);
            if let Some(popup) = suggestion_popup_rect(areas.input, rows, areas.transcript.y) {
                crate::SkillSuggestionsWidget {
                    state: &self.skill_suggestions,
                    theme: &self.theme,
                }
                .render(popup, buf);
            }
        }

        // Left: compact running indicator (`▪▪▪ thinking... · esc to abort`)
        // while a turn is active, or `cwd:git_branch` when idle (never shows
        // "Press ESC to abort" when the session is idle).
        // Left margin: 1 column so the status line is perfectly aligned with
        // the input card above it.
        let status_left_area = if framed_chat {
            areas.status
        } else {
            Rect::new(
                areas.status.x.saturating_add(1),
                areas.status.y,
                areas.status.width.saturating_sub(1),
                areas.status.height,
            )
        };
        if effective_running {
            render_running_animation(buf, status_left_area, self.animation_tick, &self.theme);
        } else {
            let left = match self.abort_state {
                AbortState::Aborted => "Run aborted".to_string(),
                _ => format!("{}:{}", self.cwd, self.git_branch),
            };
            Paragraph::new(Line::from(Span::styled(
                &left,
                Style::default().fg(self.theme.text_muted),
            )))
            .render(status_left_area, buf);
        }

        // The sessions column leaves a narrower Chat status line on typical
        // terminal widths. Keep the token metric visible there and omit the
        // keyboard hints so they cannot paint over the running indicator or
        // working-directory label on the left.
        let base = if areas.status.width < 100 {
            self.token_metric()
        } else {
            format!(
                "{}   ctrl+p commands   ?: help   tab: side panel",
                self.token_metric()
            )
        };
        let mut right_spans: Vec<Span> = Vec::new();
        if let Some(hint) = &self.status_hint {
            right_spans.push(Span::styled(
                hint.as_str(),
                Style::default()
                    .fg(self.theme.success)
                    .add_modifier(Modifier::BOLD),
            ));
            right_spans.push(Span::styled(
                "   ",
                Style::default().fg(self.theme.text_muted),
            ));
        }
        right_spans.push(Span::styled(
            base.as_str(),
            Style::default().fg(self.theme.text_muted),
        ));
        let right_width = (base.len()
            + self.status_hint.as_deref().map_or(0, |hint| hint.len() + 3))
        .min(areas.status.width as usize) as u16;
        let right_x = areas
            .status
            .x
            .saturating_add(areas.status.width.saturating_sub(right_width));
        Paragraph::new(Line::from(right_spans)).render(
            Rect::new(right_x, areas.status.y, right_width, areas.status.height),
            buf,
        );

        // ---- modal overlay ----
        if let Some(modal) = &self.active_modal {
            let chat_modal_area = Rect::new(
                areas.input.x,
                areas.transcript.y,
                areas.input.width,
                areas.status.y.saturating_sub(areas.transcript.y),
            );
            ModalWidget {
                modal,
                theme: &self.theme,
                filter: &self.modal_filter,
                selected: self.modal_selected,
                available_sessions: &self.available_sessions,
                available_models: &self.available_models,
                favorite_models: &self.favorite_models,
                tick: self.input.tick,
                chat_area: Some(chat_modal_area),
                cwd: &self.cwd,
                show_current_project_only: self.sessions_modal_show_current_project_only,
            }
            .render(area, buf);
        }
    }
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod render_tests;

/// Draws the compact running indicator — `▪▪▪ thinking... · esc to abort` —
/// into the left side of the bottom status bar.
///
/// The three small centered squares cycle smoothly through the
/// dark-purple-to-bright-magenta gradient on every tick, `thinking... · ` and
/// ` to abort` use muted text, and `esc` uses light cyan.
fn render_running_animation(
    buf: &mut Buffer,
    area: Rect,
    tick: u64,
    theme: &crate::theme::TuiTheme,
) {
    let mut x = area.x;
    let right = area.x.saturating_add(area.width);
    let y = area.y;

    // Three compact centered squares cycling through the gradient across ticks.
    for i in 0..3 {
        if x >= right {
            return;
        }
        let color = RUNNING_GRADIENT[((i as u64).wrapping_add(tick) % 5) as usize];
        let cell = &mut buf[(x, y)];
        cell.set_symbol("▪");
        cell.set_style(Style::default().fg(color));
        x = x.saturating_add(1);
    }

    // Muted " thinking... · " label.
    for ch in " thinking... · ".chars() {
        if x >= right {
            return;
        }
        let cell = &mut buf[(x, y)];
        cell.set_symbol(&ch.to_string());
        cell.set_style(Style::default().fg(theme.text_muted));
        x = x.saturating_add(1);
    }

    // Light-cyan "esc" key hint.
    for ch in "esc".chars() {
        if x >= right {
            return;
        }
        let cell = &mut buf[(x, y)];
        cell.set_symbol(&ch.to_string());
        cell.set_style(Style::default().fg(RUNNING_INTERRUPT));
        x = x.saturating_add(1);
    }

    // Muted " to abort" suffix.
    for ch in " to abort".chars() {
        if x >= right {
            return;
        }
        let cell = &mut buf[(x, y)];
        cell.set_symbol(&ch.to_string());
        cell.set_style(Style::default().fg(theme.text_muted));
        x = x.saturating_add(1);
    }
}
