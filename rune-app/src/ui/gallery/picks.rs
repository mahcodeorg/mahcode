//! The picker and its parts, on a made-up catalog.

use rune::{Cx, El, TextEdit, col, row, text};

use super::Gallery;
use crate::model::picker::{Catalog, deduplicate};
use crate::model::types::{Engine, Model};
use crate::ui::kit::{self, Theme, picker, space};

pub(super) struct Picks {
    state: picker::PickerState,
    models: Vec<Model>,
    favorites: Vec<String>,
    engines: Vec<Engine>,
    value: String,
    search: TextEdit,
    stop: usize,
    summarize: bool,
}

fn model(id: &str, name: &str, window: u64, efforts: &[&str], secondary: bool) -> Model {
    Model {
        id: id.into(),
        name: name.into(),
        provider: id.split('/').next().unwrap_or_default().into(),
        context_window: Some(window),
        reasoning: !efforts.is_empty(),
        reasoning_efforts: efforts.iter().map(|e| (*e).to_owned()).collect(),
        secondary,
        ..Model::default()
    }
}

impl Default for Picks {
    fn default() -> Picks {
        let all = ["low", "medium", "high", "max"];
        let models = [
            model("claude-code/nova", "Nova Large", 200_000, &all, false),
            model("claude-code/comet", "Nova Small", 200_000, &all, false),
            model("claude-code/nova-4", "Nova Large 4", 200_000, &all, true),
            model("codex/quill", "Quill", 400_000, &["low", "high"], false),
            model("lantern/ember", "Ember", 1_000_000, &[], false),
            model("lantern/spark", "Spark", 128_000, &[], false),
        ];
        Picks {
            state: picker::PickerState::default(),
            models: deduplicate(&models),
            favorites: vec!["lantern/ember".into()],
            engines: vec![Engine {
                id: "codex".into(),
                status: "signed_out".into(),
            }],
            value: "claude-code/nova#medium".into(),
            search: TextEdit::default(),
            stop: 1,
            summarize: true,
        }
    }
}

fn data(g: &Gallery) -> picker::Data<'_> {
    picker::Data {
        catalog: Catalog {
            models: &g.picks.models,
            favorites: Some(&g.picks.favorites),
            engines: &g.picks.engines,
        },
        value: Some(&g.picks.value),
    }
}

fn host() -> picker::Host<Gallery> {
    picker::Host {
        state: |g| &mut g.picks.state,
        data,
        change: |g, id, _| g.picks.value = id,
        favorite: |g, id| {
            let list = &mut g.picks.favorites;
            match list.iter().position(|x| x == id) {
                Some(at) => {
                    list.remove(at);
                }
                None => list.push(id.to_owned()),
            }
        },
    }
}

pub(super) fn parts(g: &Gallery, theme: &Theme) -> Vec<El> {
    let picks = &g.picks;
    let opener = kit::model_label(
        theme,
        Some(&picks.value),
        &picks.value,
        None,
        Some(|g: &mut Gallery, tx: &mut rune::Tx| picker::open(g, host(), "model", tx)),
    );
    let sample = |key: &str, label: &str, active: bool, selected: bool| {
        kit::list_row(
            theme,
            kit::Row {
                key,
                active,
                selected,
                height: 36.0,
            },
        )
        .child(
            text(label.to_owned())
                .font(theme.text(kit::size::UI, 500.0))
                .color(theme.fg),
        )
    };
    let switch = |summarize: bool| {
        kit::choice_card(
            theme,
            kit::Choices {
                key: "g-switch",
                title: "Switch to Quill",
                question: "This chat is long. What should the new model get?",
                options: [
                    kit::Choice {
                        title: "Summarize",
                        badge: Some("Recommended"),
                        text: "A short summary of earlier messages, plus the latest ones.",
                        chosen: summarize,
                        enabled: true,
                    },
                    kit::Choice {
                        title: "Continue as is",
                        badge: None,
                        text: "Sends the whole conversation.",
                        chosen: !summarize,
                        enabled: true,
                    },
                ],
                side_by_side: false,
                hint: None,
                error: None,
                confirm: "Send",
                busy: false,
                touch: false,
            },
            |g: &mut Gallery, at, _| g.picks.summarize = at == 0,
            |_, _| {},
            |_, _| {},
        )
    };
    vec![
        row().w_full().child(opener),
        kit::search_field(
            theme,
            kit::Search {
                key: "g-search",
                value: &picks.search,
                placeholder: "Search",
                autofocus: false,
            },
            |g: &mut Gallery| &mut g.picks.search,
            |_, _| {},
        ),
        col()
            .w_full()
            .max_w(360.0)
            .gap(space::HAIR)
            .child(kit::section_title(theme, None, "Section", Some("3")))
            .child(sample("g-row", "A row", false, false))
            .child(sample("g-row-active", "Under the keyboard", true, false))
            .child(sample("g-row-selected", "The current one", false, true)),
        row()
            .gap(space::L)
            .child(kit::key_hint(theme, "↑↓", "navigate"))
            .child(kit::key_hint(theme, "esc", "close")),
        kit::step_slider(
            theme,
            "g-slider",
            220.0,
            4,
            Some(picks.stop),
            "Sample",
            |g: &mut Gallery, stop, _| g.picks.stop = stop,
        ),
        switch(picks.summarize),
    ]
}

/// The open picker goes above the page.
pub(super) fn overlay(g: &Gallery, theme: &Theme, root: El, cx: &mut Cx<Gallery>) -> El {
    if !g.picks.state.open {
        return root;
    }
    let (width, window_height) = cx.window_size();
    root.child(picker::view(
        theme,
        &g.picks.state,
        data(g),
        host(),
        picker::Frame {
            anchor: "model",
            width: width - 2.0 * space::XL,
            window_height,
            sheet: width < crate::ui::NARROW,
        },
    ))
}
