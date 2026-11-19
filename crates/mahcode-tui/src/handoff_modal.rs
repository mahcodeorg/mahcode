//! Handoff modal state, model caching, and rendering for `/handoff`.

use std::path::PathBuf;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};

use crate::modals::{
    ListModalContent, ModalRow, ModalSection, ModelSummary, filter_sections,
    model_picker_sections, render_list_modal,
};
use crate::theme::TuiTheme;

/// Persistent state for the `/handoff` confirmation dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandoffModalState {
    /// Currently selected native model ID for handoff summarization.
    pub selected_model: Option<String>,
    /// `true` when the Confirm button is focused, `false` for Cancel.
    pub confirm_focused: bool,
}

impl Default for HandoffModalState {
    fn default() -> Self {
        Self {
            selected_model: None,
            confirm_focused: true,
        }
    }
}

/// Returns `true` when `model_id` targets an external CLI engine that must not
/// be triggered by `/handoff`.
pub fn is_external_cli_model_id(model_id: &str) -> bool {
    let lower = model_id.to_ascii_lowercase();
    lower.starts_with("claude-code/")
        || lower.starts_with("claude-cli/")
        || lower.starts_with("antigravity/")
        || lower.starts_with("agy/")
        || lower.starts_with("codex/")
        || lower.starts_with("codex-cli/")
}

/// Filters `models` to native HTTP/ChatGPT LLM models eligible for handoff.
pub fn native_handoff_models(models: &[ModelSummary]) -> Vec<ModelSummary> {
    models
        .iter()
        .filter(|m| !is_external_cli_model_id(&m.id))
        .cloned()
        .collect()
}

/// Path to the cached handoff model JSON file (`~/.config/mahcode/handoff_model.json`).
pub fn handoff_cache_path() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|h| h.join(".config/mahcode/handoff_model.json"))
}

/// Loads the last-selected handoff model ID from `~/.config/mahcode/handoff_model.json`.
pub fn load_cached_handoff_model() -> Option<String> {
    let path = handoff_cache_path()?;
    let raw = std::fs::read_to_string(path).ok()?;
    let parsed: String = serde_json::from_str(&raw).ok()?;
    let trimmed = parsed.trim();
    (!trimmed.is_empty() && !is_external_cli_model_id(trimmed)).then(|| trimmed.to_string())
}

/// Persists the selected handoff model ID to `~/.config/mahcode/handoff_model.json`.
pub fn save_cached_handoff_model(model_id: &str) {
    let Some(path) = handoff_cache_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(model_id) {
        let _ = std::fs::write(path, json);
    }
}

/// Builds the filtered sections for the handoff model list, marking the
/// currently selected model with `[selected]`.
pub fn handoff_sections(
    models: &[ModelSummary],
    favorites: &[String],
    selected_model: Option<&str>,
    filter: &str,
) -> Vec<ModalSection> {
    let native = native_handoff_models(models);
    let mut sections = filter_sections(&model_picker_sections(&native, favorites), filter);
    for section in &mut sections {
        for row in &mut section.rows {
            if selected_model.is_some_and(|sel| row.id.as_deref() == Some(sel)) {
                row.badge = "[selected]".to_string();
            }
        }
    }
    sections
}

/// Flattens [`handoff_sections`] into selectable rows.
pub fn handoff_rows(
    models: &[ModelSummary],
    favorites: &[String],
    selected_model: Option<&str>,
    filter: &str,
) -> Vec<ModalRow> {
    handoff_sections(models, favorites, selected_model, filter)
        .into_iter()
        .flat_map(|s| s.rows)
        .collect()
}

/// Renders the `/handoff` modal: native model picker + Confirm/Cancel buttons.
#[allow(clippy::too_many_arguments)]
pub fn render_handoff(
    inner: Rect,
    buf: &mut Buffer,
    theme: &TuiTheme,
    state: &HandoffModalState,
    models: &[ModelSummary],
    favorites: &[String],
    filter: &str,
    selected_row: usize,
    tick: u64,
) {
    let sections = handoff_sections(models, favorites, state.selected_model.as_deref(), filter);
    let list_height = inner.height.saturating_sub(2);
    let list_area = Rect::new(inner.x, inner.y, inner.width, list_height);

    render_list_modal(
        list_area,
        buf,
        theme,
        ListModalContent {
            sections: &sections,
            filter,
            selected: selected_row,
            header_title: "Handoff session",
            bottom_hint: "↑↓ select model  tab switch button  enter confirm  esc cancel",
            tick,
        },
    );

    if inner.height < 2 {
        return;
    }
    let button_y = inner.y.saturating_add(inner.height.saturating_sub(1));
    let button_area = Rect::new(inner.x, button_y, inner.width, 1);

    let confirm_style = if state.confirm_focused {
        Style::default()
            .fg(theme.surface)
            .bg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_primary)
    };
    let cancel_style = if !state.confirm_focused {
        Style::default()
            .fg(theme.surface)
            .bg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };

    let selected_label = state
        .selected_model
        .as_deref()
        .unwrap_or("no native model");
    let line = Line::from(vec![
        Span::styled(
            format!("Model: {selected_label}   "),
            Style::default().fg(theme.text_muted),
        ),
        Span::styled(" [ Confirm ] ", confirm_style),
        Span::raw("  "),
        Span::styled(" [ Cancel ] ", cancel_style),
    ]);
    Paragraph::new(line).render(button_area, buf);
}

#[cfg(test)]
#[path = "handoff_modal_tests.rs"]
mod tests;
