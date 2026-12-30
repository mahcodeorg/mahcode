//! The tab strip's "+" and the draft's tab (`tabs/TabStrip.tsx`, `tabs/newTabOptions.ts`).

use rune::{El, col, row, text};

use super::super::State;
use super::super::kit::{self, Theme, focusable, icons, radius, size};
use crate::model::create::Target;
use crate::model::types::Model;

/// Also the anchor of the open menu.
pub const NEW_TAB_KEY: &str = "tab-new";

const ENGINES: [(&str, &str); 3] = [
    ("claude-code", "Claude Code"),
    ("codex", "Codex"),
    ("antigravity", "Antigravity"),
];

/// Which command line agent runs a model, by the web's `externalEngine`.
fn engine(model: &Model) -> Option<&'static str> {
    let hints = format!("{} {}", model.provider, model.id).to_lowercase();
    if hints.contains("antigravity") {
        return Some("antigravity");
    }
    if hints.contains("claude-code") || hints.contains("claude-cli") {
        return Some("claude-code");
    }
    hints
        .split(|c: char| c == '/' || c.is_whitespace())
        .any(|part| part == "codex" || part == "codex-cli")
        .then_some("codex")
}

/// The menu's entries: what each says, and the model its session starts with.
fn options(models: &[Model]) -> Vec<(&'static str, Option<String>)> {
    let mut out = vec![("Agent session", None)];
    for (id, label) in ENGINES {
        let own = || models.iter().filter(|m| engine(m) == Some(id));
        let chosen = own()
            .find(|m| m.id.ends_with("/default"))
            .or_else(|| own().find(|m| m.is_default))
            .or_else(|| own().next());
        if let Some(model) = chosen {
            out.push((label, Some(model.id.clone())));
        }
    }
    out
}

impl State {
    /// A draft beside what is in front: in its workspace, else in its project.
    pub fn new_tab_session(&mut self, model: Option<String>) {
        self.tab_ui.new_menu = false;
        let workspace = match self.new_session_target() {
            Some(target) => target.workspace_id.clone(),
            None => self
                .chat_id()
                .and_then(|id| self.overview.store.session(&id)?.workspace_id.clone()),
        };
        if let Some(id) = workspace {
            self.open_draft_in_workspace(&id, model);
        } else if let Some(project_id) = self.front_project() {
            let target: Target = self.draft_in_project(&project_id);
            self.open_draft(target, model);
        } else {
            self.open_new_project(false);
        }
    }
}

/// "+" after the tabs.
pub fn plus(theme: &Theme) -> El {
    kit::icon_button(
        theme,
        NEW_TAB_KEY,
        &icons::PLUS,
        "New tab",
        |s: &mut State| {
            s.tab_ui.new_menu = !s.tab_ui.new_menu;
        },
    )
    .no_window_drag()
}

/// The open menu of "+"; goes near the end of the window's root.
pub fn menu(s: &State, theme: &Theme) -> Option<El> {
    if !s.tab_ui.new_menu {
        return None;
    }
    let entries = options(&s.models);
    let listed: Vec<kit::SelectOption<'_>> = entries
        .iter()
        .map(|(label, _)| kit::SelectOption {
            value: label,
            label,
        })
        .collect();
    let models: Vec<Option<String>> = entries.iter().map(|(_, m)| m.clone()).collect();
    Some(kit::select_menu(
        theme,
        NEW_TAB_KEY,
        &listed,
        "Agent session",
        200.0,
        move |s: &mut State, i| s.new_tab_session(models.get(i).cloned().flatten()),
        |s: &mut State| s.tab_ui.new_menu = false,
    ))
}

/// The draft's own tab: "New · {place}" with its close button.
pub fn tab(s: &State, theme: &Theme) -> Option<El> {
    let target = s.new_session_target()?;
    let label = super::view::label(s, target)
        .map_or_else(|| "New session".to_owned(), |name| format!("New · {name}"));
    Some(
        row()
            .key("draft-tab")
            .h(32.0)
            .max_w(240.0)
            .shrink_by(0.0)
            .px(10.0)
            .gap(8.0)
            .center_y()
            .radius(radius::M)
            .fill(theme.canvas)
            .border(1.0, theme.border)
            .no_window_drag()
            .label(label.clone())
            .child(icons::view(&icons::MESSAGES_SQUARE, 13.0, theme.accent))
            .child(
                col().min_w(0.0).child(
                    text(label.clone())
                        .font(theme.text(size::UI, 500.0))
                        .color(theme.fg)
                        .truncate(),
                ),
            )
            .child(
                focusable(row(), theme)
                    .key("close-draft-tab")
                    .w(18.0)
                    .h(18.0)
                    .shrink_by(0.0)
                    .center()
                    .radius(radius::M)
                    .role("button")
                    .label(format!("Close {label}"))
                    .help(format!("Close {label}"))
                    .on_press(|s: &mut State| s.close_draft())
                    .child(icons::view(&icons::CLOSE, 11.0, theme.faint)),
            ),
    )
}
