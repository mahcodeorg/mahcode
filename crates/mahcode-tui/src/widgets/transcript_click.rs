//! Mouse click routing and plain-line wrapping for [`TranscriptWidget`].
//!
//! Extracted into a sibling module so `transcript.rs` stays focused on state
//! and rendering well below the file-size cap.

use std::sync::atomic::Ordering;

use super::{TranscriptClick, TranscriptItem, TranscriptWidget, transcript_text_width};
use crate::widgets::tool_card::ToolCardWidget;

impl<'a> TranscriptWidget<'a> {
    /// Toggles expansion of a thinking block when the user left-clicks at
    /// terminal coordinates `(col, row)`. Returns `Some(item_index)` when an
    /// assistant item's thinking block was toggled.
    pub fn handle_click(&mut self, col: u16, row: u16) -> Option<usize> {
        match self.handle_click_action(col, row) {
            Some(TranscriptClick::ThinkingToggled(idx)) => Some(idx),
            _ => None,
        }
    }

    /// Handles a mouse left-click at `(col, row)` inside the transcript:
    /// toggles thinking blocks (`+ Thought` / `- Thought`) or activates a
    /// clicked subagent delegation block (`spawn_agent` / `subagent`).
    pub fn handle_click_action(&mut self, col: u16, row: u16) -> Option<TranscriptClick> {
        let vx = self.state.viewport_x.load(Ordering::Relaxed);
        let vy = self.state.viewport_y.load(Ordering::Relaxed);
        let vw = {
            let w = self.state.viewport_width.load(Ordering::Relaxed);
            if w == 0 { self.width.max(80) } else { w }
        };
        let vh = {
            let h = self.state.viewport_height.load(Ordering::Relaxed);
            if h == 0 { 40 } else { h }
        };
        if row < vy || row >= vy.saturating_add(vh) || col < vx || col >= vx.saturating_add(vw) {
            return None;
        }
        let total = self.content_height(vw);
        let max_scroll = total.saturating_sub(vh);
        let offset = if self.state.auto_scroll {
            max_scroll
        } else {
            self.state.scroll_offset.min(max_scroll)
        };
        let target_line = offset.saturating_add(row.saturating_sub(vy));
        let inner_w = transcript_text_width(vw);

        let mut current_line: u16 = 0;
        let len = self.state.items.len();
        let win_start = self.state.window_start.min(len);
        if win_start > 0 {
            current_line = current_line.saturating_add(1);
        }
        for index in win_start..len {
            if index > win_start || win_start > 0 {
                current_line = current_line.saturating_add(1);
            }
            let item_lines = self.item_lines(&self.state.items[index], vw);
            if item_lines.is_empty() {
                continue;
            }
            let item_height = item_lines.len() as u16;
            if target_line >= current_line && target_line < current_line.saturating_add(item_height)
            {
                let rel_line = (target_line - current_line) as usize;
                let mut cursor = 0usize;
                let mut toggle_thinking = false;
                let mut clicked_subagent = None;
                let mut clicked_tool = None;

                if let TranscriptItem::Watchdog { thinking, .. } = &self.state.items[index] {
                    if let Some(t) = thinking
                        .as_ref()
                        .filter(|t| t.is_active || !t.thinking.trim().is_empty())
                    {
                        let thinking_rows =
                            if t.transcript_expanded && !t.thinking.trim().is_empty() {
                                let bw = inner_w.saturating_sub(5).max(12) as usize;
                                let body_rows: usize = t
                                    .thinking
                                    .trim()
                                    .split('\n')
                                    .map(|l| {
                                        if l.trim().is_empty() {
                                            1
                                        } else {
                                            wrap_plain_line(l, bw).len()
                                        }
                                    })
                                    .sum();
                                2 + body_rows
                            } else {
                                1
                            };
                        if rel_line < thinking_rows {
                            toggle_thinking = true;
                        }
                    }
                }

                if let TranscriptItem::Assistant {
                    content,
                    thinking,
                    tools,
                    ..
                } = &self.state.items[index]
                {
                    if let Some(t) = thinking
                        .as_ref()
                        .filter(|t| t.is_active || !t.thinking.trim().is_empty())
                    {
                        let thinking_rows =
                            if t.transcript_expanded && !t.thinking.trim().is_empty() {
                                let bw = inner_w.saturating_sub(5).max(12) as usize;
                                let body_rows: usize = t
                                    .thinking
                                    .trim()
                                    .split('\n')
                                    .map(|l| {
                                        if l.trim().is_empty() {
                                            1
                                        } else {
                                            wrap_plain_line(l, bw).len()
                                        }
                                    })
                                    .sum();
                                2 + body_rows
                            } else {
                                1
                            };
                        if rel_line < thinking_rows {
                            toggle_thinking = true;
                        }
                        cursor += thinking_rows;
                    }
                    if !toggle_thinking && !content.trim().is_empty() {
                        if cursor > 0 {
                            cursor += 1;
                        }
                        cursor += self.markdown_lines(content, inner_w).len();
                    }
                    if !toggle_thinking && !tools.is_empty() {
                        if cursor > 0 {
                            cursor += 1;
                        }
                        for (t_idx, tool) in tools.iter().enumerate() {
                            if t_idx > 0 {
                                cursor += 1;
                            }
                            let t_rows = ToolCardWidget {
                                state: tool,
                                theme: self.theme,
                                renderer: self.renderer,
                            }
                            .render_lines(inner_w)
                            .len();
                            let is_subagent =
                                matches!(tool.tool_name.as_str(), "subagent" | "spawn_agent");
                            if rel_line >= cursor && rel_line < cursor + t_rows {
                                if is_subagent {
                                    clicked_subagent = Some(TranscriptClick::SubagentClicked {
                                        child_session_id: tool.subagent_session_id,
                                        agent_name: tool.subagent_name().to_string(),
                                        prompt: tool.subagent_prompt().map(str::to_string),
                                        output: tool.output.clone(),
                                        is_error: tool.is_error,
                                        completed: tool.completed || tool.output.is_some(),
                                    });
                                } else if tool.output.is_some()
                                    || tool.is_error
                                    || !tool.images.is_empty()
                                    || tool.tool_name == "question"
                                {
                                    clicked_tool = Some(t_idx);
                                }
                                break;
                            }
                            cursor += t_rows;
                        }
                    }
                }

                if toggle_thinking {
                    match &mut self.state.items[index] {
                        TranscriptItem::Assistant {
                            thinking: Some(thinking),
                            ..
                        }
                        | TranscriptItem::Watchdog {
                            thinking: Some(thinking),
                            ..
                        } => {
                            thinking.toggle_expand();
                            return Some(TranscriptClick::ThinkingToggled(index));
                        }
                        _ => {}
                    }
                }
                if let Some(tool_index) = clicked_tool {
                    if let TranscriptItem::Assistant { tools, .. } = &mut self.state.items[index]
                        && let Some(tool) = tools.get_mut(tool_index)
                    {
                        tool.toggle_expand();
                        return Some(TranscriptClick::ToolToggled {
                            item_index: index,
                            tool_index,
                        });
                    }
                }
                return clicked_subagent;
            }
            current_line = current_line.saturating_add(item_height);
        }
        None
    }
}

/// Word-wraps a single plain-text line to at most `max_width` characters per row.
pub(crate) fn wrap_plain_line(line: &str, max_width: usize) -> Vec<String> {
    if max_width == 0 {
        return vec![line.to_string()];
    }
    let mut rows = Vec::new();
    let mut current = String::new();
    let mut current_len = 0usize;
    for word in line.split_whitespace() {
        let word_len = word.chars().count();
        if current_len == 0 {
            if word_len <= max_width {
                current.push_str(word);
                current_len = word_len;
            } else {
                let chars: Vec<char> = word.chars().collect();
                for chunk in chars.chunks(max_width) {
                    rows.push(chunk.iter().collect());
                }
            }
        } else if current_len + 1 + word_len <= max_width {
            current.push(' ');
            current.push_str(word);
            current_len += 1 + word_len;
        } else {
            rows.push(std::mem::take(&mut current));
            current_len = 0;
            if word_len <= max_width {
                current.push_str(word);
                current_len = word_len;
            } else {
                let chars: Vec<char> = word.chars().collect();
                for chunk in chars.chunks(max_width) {
                    rows.push(chunk.iter().collect());
                }
            }
        }
    }
    if !current.is_empty() || rows.is_empty() {
        rows.push(current);
    }
    rows
}
