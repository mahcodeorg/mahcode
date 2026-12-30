//! Self-reflection settings, MCP help, and reflection runs (`ReflectionSection.tsx`, `MemoryMcpHelp.tsx`).

use rune::{El, col, row, text};

use super::super::State;
use super::super::kit::{self, Look, Theme, Tone, focusable, icons, picker, radius, size, space};
use super::{busy_button, disabled_button, reflection_card, reflection_runs};
use crate::model::picker::Catalog;
use crate::model::settings::memory::run_now_disabled_reason;

pub const MODEL_ANCHOR_KEY: &str = "memories-reflection-model-btn";

const SEARCH_EXAMPLE: &str = r#"{
  "name": "memory_search",
  "arguments": { "query": "commit style tests", "directory": "/path/to/project", "limit": 8 }
}"#;

const REMEMBER_EXAMPLE: &str = r#"{
  "name": "memory_remember",
  "arguments": {
    "content": "Prefers small commits pushed straight to main",
    "kind": "workflow",
    "scope": "project",
    "directory": "/path/to/project"
  }
}"#;

pub fn picker_data(s: &State) -> picker::Data<'_> {
    picker::Data {
        catalog: Catalog {
            models: &s.memories.model_choices,
            favorites: s.favorites.as_deref(),
            engines: &s.engines,
        },
        value: s.memories.draft.model.as_deref(),
    }
}

pub fn picker_host() -> picker::Host<State> {
    picker::Host {
        state: |s| &mut s.memories.model_picker,
        data: picker_data,
        change: |s, id, _| s.set_reflection_model(Some(id)),
        favorite: State::toggle_favorite,
    }
}

pub(super) fn model_label(s: &State, id: Option<&str>) -> String {
    let Some(id) = id.map(str::trim).filter(|s| !s.is_empty()) else {
        return "Select model…".to_owned();
    };
    s.choices
        .iter()
        .find(|m| m.id == id)
        .map(|m| m.name.clone())
        .or_else(|| {
            s.app_settings
                .models_catalog
                .iter()
                .find(|m| m.id == id)
                .map(|m| m.name.clone())
        })
        .unwrap_or_else(|| id.to_owned())
}

fn mcp_help_box(theme: &Theme, enabled: bool, open: bool) -> El {
    let title = if enabled {
        "How agents use memory"
    } else {
        "How agents use memory (currently off)"
    };
    let chevron = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let header = focusable(row(), theme)
        .key("memories-mcp-help-toggle")
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::S)
        .center_y()
        .role("button")
        .label(title)
        .hover_fill(theme.raised)
        .on_press(|st: &mut State| {
            st.memories.mcp_help_open = !st.memories.mcp_help_open;
        })
        .child(icons::view(chevron, 13.0, theme.muted))
        .child(
            text(title)
                .font(theme.text(size::SMALL, 550.0))
                .color(theme.fg),
        );

    let mut card = col()
        .key("memories-mcp-help")
        .w_full()
        .radius(radius::XL)
        .clip_rounded(radius::XL)
        .fill(theme.fg.alpha(0.025))
        .border(1.0, theme.hairline)
        .child(header);

    if open {
        card = card.child(
            col()
                .w_full()
                .px(space::L)
                .pb(space::L)
                .pt(space::S)
                .gap(space::S)
                .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
                .child(
                    text("Native models get a built-in memory tool. Claude Code, Antigravity and other external engines use the memory_search and memory_remember tools of the daemon's MCP server (local-mahcode), and are told to search memory before non-trivial tasks. Memories are never added to prompts automatically.")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                )
                .child(
                    text("Project scope is resolved from session_id, else from directory (longest matching project path); otherwise only global memories are used.")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                )
                .child(
                    text("Search")
                        .font(theme.text(size::TINY, 550.0))
                        .color(theme.faint),
                )
                .child(
                    col()
                        .w_full()
                        .padding(space::M)
                        .radius(radius::M)
                        .fill(theme.canvas)
                        .border(1.0, theme.hairline)
                        .child(
                            text(SEARCH_EXAMPLE)
                                .font(theme.mono(size::TINY))
                                .color(theme.fg)
                                .wrap()
                                .w_full(),
                        ),
                )
                .child(
                    text("Remember")
                        .font(theme.text(size::TINY, 550.0))
                        .color(theme.faint),
                )
                .child(
                    col()
                        .w_full()
                        .padding(space::M)
                        .radius(radius::M)
                        .fill(theme.canvas)
                        .border(1.0, theme.hairline)
                        .child(
                            text(REMEMBER_EXAMPLE)
                                .font(theme.mono(size::TINY))
                                .color(theme.fg)
                                .wrap()
                                .w_full(),
                        ),
                )
                .child(
                    text("Kinds: user_preference, coding_style, project_fact, workflow, tooling, correction, other. Content max 500 characters; search returns up to 25 results.")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                ),
        );
    }
    card
}

const SUBTITLE: &str = "Learns from idle sessions on a schedule.";

pub fn view(s: &State, theme: &Theme, narrow: bool, reduced_motion: bool) -> El {
    let mem = &s.memories;
    let dirty = s.reflection_dirty();
    let invalid = s.min_idle_invalid() || s.max_sessions_invalid();
    let run_disabled = run_now_disabled_reason(&mem.draft, &mem.saved, mem.running);

    let run_label = if mem.running { "Running…" } else { "Run now" };
    let run_btn = if run_disabled.is_some() || s.reflection_locked() || mem.triggering {
        disabled_button(theme, "memories-reflection-run-btn", run_label)
    } else {
        kit::small_button(
            theme,
            "memories-reflection-run-btn",
            Some(&icons::PLAY),
            run_label,
            Look::Quiet,
            State::trigger_memory_reflection,
        )
        .h(32.0)
        .px(space::M)
    };

    let save_label = if dirty { "Save changes" } else { "Saved" };
    let save_btn = if mem.saving {
        busy_button(
            theme,
            "memories-reflection-save-btn",
            save_label,
            reduced_motion,
        )
    } else if !dirty || invalid || s.reflection_locked() {
        disabled_button(theme, "memories-reflection-save-btn", save_label)
    } else {
        kit::small_button(
            theme,
            "memories-reflection-save-btn",
            None,
            save_label,
            Look::Accent,
            State::save_memory_settings,
        )
        .h(32.0)
        .px(space::L)
    };

    let header_bar = row()
        .w_full()
        .gap(space::M)
        .center_y()
        .child(
            text("Self-reflection")
                .font(theme.text(size::SMALL, 600.0))
                .color(theme.fg)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(run_btn)
        .child(save_btn);

    // The header's own subtitle: always there, says why Run now is off when it is.
    let subtitle = run_disabled
        .filter(|_| !mem.reflection_loading)
        .unwrap_or(SUBTITLE);
    let header = col().w_full().gap(space::XS).child(header_bar).child(
        text(subtitle)
            .key("memories-run-reason")
            .font(theme.text(size::SMALL, 400.0))
            .color(theme.muted)
            .wrap()
            .w_full(),
    );

    let mut section = col()
        .key("memories-reflection-section")
        .w_full()
        .gap(space::M)
        .child(header);

    if let Some(err) = mem.reflection_error.as_deref() {
        section = section.child(kit::notice(
            theme,
            "memories-reflection-error",
            Tone::Danger,
            err.to_owned(),
        ));
    }
    // Nothing of the server's settings is known: no form to edit, only a way to ask again.
    if !mem.reflection_loaded && !mem.reflection_loading {
        section = section.child(
            kit::small_button(
                theme,
                "memories-reflection-retry",
                Some(&icons::REFRESH),
                "Try again",
                Look::Quiet,
                State::load_memory_reflection,
            )
            .h(32.0)
            .px(space::M),
        );
    }

    // Until the server's settings are known the form is not shown at all: the defaults it would
    // hold (off, 03:00) look like what the server has.
    if mem.reflection_loaded {
        section = section.child(reflection_card::card(s, theme, narrow));
    } else if mem.reflection_loading {
        section = section.child(
            text("Loading settings…")
                .key("memories-reflection-loading")
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.faint),
        );
    }
    section = section.child(mcp_help_box(
        theme,
        mem.draft.expose_to_agents,
        mem.mcp_help_open,
    ));

    if let Some(runs) = reflection_runs::runs_section(s, theme) {
        section = section.child(runs);
    }

    section
}
