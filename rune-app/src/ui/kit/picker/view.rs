//! What the open picker looks like.

use rune::{El, ScrollSpec, Tx, col, el, row, text};

use super::super::theme::{radius, size, space};
use super::super::{
    Popover, Search, Theme, icons, key_hint, list_row, popover, search_field, section_title,
    step_slider,
};
use super::{Data, Frame, Host, LIST, PickerState, SEARCH};
use crate::model::picker::{
    self, FAVORITES, Pane, Provider, Row, base_id, context_label, provider_label,
};
use crate::model::types::Model;

const WIDTH: f32 = 820.0;
/// Matches the message box column so every screen's picker shares the same two-pane width.
const COLUMN: f32 = 780.0;
/// Narrower than this the providers are a row of chips above the list.
const TWO_PANES: f32 = 520.0;
const HEIGHT: f32 = 560.0;
const PROVIDERS_WIDTH: f32 = 200.0;
/// The lowest window that still shows the key hints.
const HINTS_FROM: f32 = 560.0;

/// Width of the model picker for the given available width, matching the message box.
pub fn frame_width(available: f32, sheet: bool) -> f32 {
    let margin = if sheet { space::M } else { space::XL };
    (available.min(COLUMN) - 2.0 * margin).max(0.0)
}

pub(super) fn row_key(row: &Row) -> String {
    match row {
        Row::Model { model, .. } => format!("pick:{}", model.id),
        Row::Older { .. } => "pick-older".into(),
    }
}

pub(super) fn provider_row_key(key: &str) -> String {
    format!("provider:{key}")
}

/// The open picker, to be put last in the window's root.
pub fn view<S: 'static>(
    theme: &Theme,
    state: &PickerState,
    data: Data<'_>,
    host: Host<S>,
    frame: Frame<'_>,
) -> El {
    let narrow = frame.sheet || frame.width < TWO_PANES;
    let catalog = data.catalog;
    let providers = catalog.providers();
    let searching = !state.query.text.trim().is_empty();
    let rows = catalog.rows(
        &state.query.text,
        &state.panel,
        state.older.as_ref() == Some(&state.panel),
    );
    let search = search_field(
        theme,
        Search {
            key: SEARCH,
            value: &state.query,
            placeholder: "Search all models",
            autofocus: true,
        },
        move |s: &mut S| &mut (host.state)(s).query,
        move |s: &mut S, tx| super::searched(s, host, tx),
    );
    let mut body = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .on_key_preview(move |s: &mut S, event, tx| super::key_down(s, host, event, tx))
        .child(
            col()
                .w_full()
                .shrink_by(0.0)
                .padding(space::S)
                .child(search),
        );

    let list = list(theme, state, data, &providers, &rows, host, searching);
    if narrow {
        body = body
            .child(chips(theme, state, &providers, host, searching))
            .child(rule(theme))
            .child(list);
    } else {
        body = body.child(rule(theme)).child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(panel_list(theme, state, &providers, host, searching))
                .child(el().w(1.0).h_full().fill(theme.hairline))
                .child(list),
        );
        // In a low window the list needs the room more.
        if frame.window_height >= HINTS_FROM {
            body = body.child(rule(theme)).child(hints(theme, searching));
        }
    }
    if let Some(stats) = data.stats {
        let active_row = state
            .nav
            .active
            .or_else(|| picker::selected_row(&rows, data.value));
        let active_model = active_row.and_then(|idx| match rows.get(idx)? {
            Row::Model { model, .. } => Some(*model),
            Row::Older { .. } => None,
        });
        let active_effort = active_model.and_then(|m| {
            data.value
                .filter(|v| base_id(v) == base_id(&m.id))
                .and_then(picker::effort_of)
                .or_else(|| picker::effort_of(&m.id))
        });
        let active_stat = active_model.and_then(|m| stats.get(base_id(&m.id), active_effort));
        body = body
            .child(rule(theme))
            .child(super::super::model_stats::detail_strip(
                theme,
                active_stat,
                stats.fetched_at.as_deref(),
            ));
    }
    if let Some(footer) = effort_bar(theme, data, host, narrow) {
        body = body.child(rule(theme)).child(footer);
    }
    popover(
        theme,
        Popover {
            key: "picker",
            anchor: frame.anchor,
            sheet: frame.sheet,
            width: WIDTH.min(frame.width),
            height: HEIGHT.min(frame.window_height - if frame.sheet { 48.0 } else { 16.0 }),
        },
        move |s: &mut S, tx| super::close(s, host, tx),
        body,
    )
}

fn rule(theme: &Theme) -> El {
    el().w_full().h(1.0).shrink_by(0.0).fill(theme.hairline)
}

/// A star, the tool's spark, or the provider's first letter.
fn mark(theme: &Theme, provider: &str) -> El {
    let boxed = row().size(18.0, 18.0).shrink_by(0.0).center();
    match provider {
        FAVORITES => boxed.child(icons::view(&icons::STAR, 15.0, theme.attention)),
        "claude-code" => boxed.child(icons::view(&icons::SPARK, 15.0, theme.attention)),
        _ => boxed.radius(radius::S).border(1.0, theme.border).child(
            text(provider_label(provider).chars().take(1).collect::<String>())
                .font(theme.text(size::TINY, 700.0))
                .color(theme.muted),
        ),
    }
}

fn press_provider<S: 'static>(view: El, key: &str, host: Host<S>) -> El {
    let key = key.to_owned();
    view.on_press(move |s: &mut S, tx: &mut Tx| {
        super::show_panel(s, host, key.clone(), tx);
        tx.focus(SEARCH, false);
    })
}

/// The left panel.
fn panel_list<S: 'static>(
    theme: &Theme,
    state: &PickerState,
    providers: &[Provider],
    host: Host<S>,
    searching: bool,
) -> El {
    let rows = providers.iter().map(|p| {
        let selected = !searching && p.key == state.panel;
        let key = provider_row_key(&p.key);
        let mut name = col().grow(1.0).min_w(0.0).child(
            text(p.label.clone())
                .font(theme.text(size::UI, if selected { 600.0 } else { 400.0 }))
                .color(if selected { theme.fg } else { theme.muted })
                .truncate(),
        );
        if p.signed_out {
            name = name.child(
                text("Not signed in")
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.attention)
                    .truncate(),
            );
        }
        let mut view = list_row(
            theme,
            super::super::Row {
                key: &key,
                active: false,
                selected,
                height: 36.0,
            },
        )
        .gap(space::S)
        .px(space::S)
        .child(mark(theme, &p.key))
        .child(name);
        if selected && state.nav.pane == Pane::Providers {
            view = view.border(1.0, theme.accent.alpha(0.6));
        }
        if !p.signed_out {
            view = view.child(
                text(p.count.to_string())
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.faint),
            );
        }
        press_provider(view, &p.key, host)
    });
    col()
        .key("picker-providers")
        .w(PROVIDERS_WIDTH)
        .h_full()
        .shrink_by(0.0)
        .padding(space::S)
        .gap(space::HAIR)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .children(rows)
}

/// The providers as a row of chips, on a narrow window.
fn chips<S: 'static>(
    theme: &Theme,
    state: &PickerState,
    providers: &[Provider],
    host: Host<S>,
    searching: bool,
) -> El {
    let chips = providers.iter().map(|p| {
        let selected = !searching && p.key == state.panel;
        let count = if p.signed_out {
            "Not signed in".to_owned()
        } else {
            p.count.to_string()
        };
        let view = row()
            .key(provider_row_key(&p.key))
            .min_h(34.0)
            .shrink_by(0.0)
            .px(space::M)
            .gap(space::S)
            .center_y()
            .radius(radius::PILL)
            .border(
                1.0,
                if selected {
                    theme.accent.alpha(0.6)
                } else {
                    theme.border
                },
            )
            .fill(if selected {
                theme.accent.alpha(0.12)
            } else {
                theme.panel
            })
            .child(mark(theme, &p.key))
            .child(
                text(p.label.clone())
                    .font(theme.text(size::SMALL, 500.0))
                    .color(if selected { theme.fg } else { theme.muted }),
            )
            .child(
                text(count)
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.faint),
            );
        press_provider(view, &p.key, host)
    });
    row()
        .key("picker-providers")
        .w_full()
        .shrink_by(0.0)
        .px(space::S)
        .pb(space::S)
        .gap(space::S)
        .scroll_x()
        .children(chips)
}

#[allow(clippy::too_many_arguments)]
fn list<S: 'static>(
    theme: &Theme,
    state: &PickerState,
    data: Data<'_>,
    providers: &[Provider],
    rows: &[Row<'_>],
    host: Host<S>,
    searching: bool,
) -> El {
    let entry = providers.iter().find(|p| p.key == state.panel);
    let (title, count) = if searching {
        let found = rows.len();
        let noun = if found == 1 { "match" } else { "matches" };
        ("Results".to_owned(), Some(format!("{found} {noun}")))
    } else {
        (
            entry.map_or_else(|| "Models".to_owned(), |p| p.label.clone()),
            entry.filter(|p| !p.signed_out).map(|p| p.count.to_string()),
        )
    };
    let mut items: Vec<El> = Vec::new();
    for (index, item) in rows.iter().enumerate() {
        let active =
            state.nav.active == Some(index) && (searching || state.nav.pane == Pane::Models);
        match item {
            Row::Model {
                model,
                header,
                nested,
            } => {
                if let Some(header) = header {
                    items.push(section_title(theme, None, header, None));
                }
                let shown = Shown {
                    index,
                    active,
                    nested: *nested,
                    provider: searching || state.panel == FAVORITES,
                };
                items.push(model_row(theme, data, model, shown, host));
            }
            Row::Older { count, open } => {
                items.push(older_row(theme, data, *count, *open, index, active, host));
            }
        }
    }
    if rows.is_empty() {
        let note = if searching {
            format!("No models match “{}”", state.query.text.trim())
        } else if entry.is_some_and(|p| p.signed_out) {
            "This tool is not signed in. Connect it from the web app for now.".to_owned()
        } else if state.panel == FAVORITES {
            "Star models to pin them here".to_owned()
        } else {
            "No models".to_owned()
        };
        items.push(
            row().w_full().padding(space::XL).center().child(
                text(note)
                    .font(theme.text(size::UI, 400.0))
                    .color(theme.muted)
                    .wrap(),
            ),
        );
    }
    col()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .child(section_title(
            theme,
            entry.filter(|_| !searching).map(|p| mark(theme, &p.key)),
            &title,
            count.as_deref(),
        ))
        .child(
            col()
                .key(LIST)
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(space::S)
                .pb(space::S)
                .gap(space::HAIR)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .role("listbox")
                .children(items),
        )
}

struct Shown {
    index: usize,
    active: bool,
    nested: bool,
    /// The provider is named: favourites and search results mix them.
    provider: bool,
}

fn hover<S: 'static>(view: El, index: usize, host: Host<S>) -> El {
    view.on_hover(move |s: &mut S| {
        let nav = &mut (host.state)(s).nav;
        nav.pane = Pane::Models;
        nav.active = Some(index);
    })
}

fn model_row<S: 'static>(
    theme: &Theme,
    data: Data<'_>,
    model: &Model,
    shown: Shown,
    host: Host<S>,
) -> El {
    let selected = data.value.is_some_and(|v| base_id(v) == base_id(&model.id));
    let key = format!("pick:{}", model.id);
    let provider = picker::provider_key(model);
    let short = model
        .id
        .split_once('/')
        .map_or(model.id.as_str(), |(_, rest)| rest);
    let small = |s: String| {
        text(s)
            .font(theme.text(size::TINY, 400.0))
            .color(theme.faint)
            .shrink_by(0.0)
    };
    let mut meta = row().w_full().min_w(0.0).gap(space::XS).center_y();
    if shown.provider {
        meta = meta.child(small(provider_label(&provider)).color(theme.muted));
    }
    meta = meta.child(
        text(base_id(short).to_owned())
            .font(theme.mono(size::TINY))
            .color(theme.faint)
            .min_w(0.0)
            .truncate(),
    );
    if let Some(window) = model.context_window.filter(|w| *w > 0) {
        meta = meta.child(small(format!("· {}", context_label(window))));
    }
    if model.is_default {
        meta = meta.child(small("· default".to_owned()));
    }
    if !picker::efforts(data.catalog.models, &model.id).is_empty() {
        meta = meta.child(
            row()
                .shrink_by(0.0)
                .min_h(16.0)
                .px(space::XS)
                .ml(space::XS)
                .gap(space::HAIR)
                .center_y()
                .radius(radius::S)
                .fill(theme.accent.alpha(0.14))
                .child(icons::view(&icons::REASONING, 10.0, theme.accent))
                .child(small("Reasoning".to_owned()).color(theme.accent)),
        );
    }
    let mut view = list_row(
        theme,
        super::super::Row {
            key: &key,
            active: shown.active,
            selected,
            height: 48.0,
        },
    )
    .label(model.name.clone());
    if shown.nested {
        view = view.pl(space::XXL);
    }
    view = view.child(mark(theme, &provider)).child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(space::HAIR)
            .child(
                text(model.name.clone())
                    .font(theme.text(size::UI, if selected { 600.0 } else { 500.0 }))
                    .color(theme.fg)
                    .truncate(),
            )
            .child(meta),
    );
    if let Some(stats) = data.stats {
        let effort = data
            .value
            .filter(|v| base_id(v) == base_id(&model.id))
            .and_then(picker::effort_of)
            .or_else(|| picker::effort_of(&model.id));
        if let Some(score) = stats
            .get(base_id(&model.id), effort)
            .and_then(|s| s.intelligence_index)
        {
            view = view.child(super::super::model_stats::index_badge(theme, score));
        }
    }
    if let Some(pinned) = data.catalog.is_favorite(&model.id) {
        let id = base_id(&model.id).to_owned();
        // Pinned stars always show; the others on the row in hand.
        let ink = if pinned {
            theme.attention
        } else if shown.active {
            theme.faint
        } else {
            theme.faint.alpha(0.0)
        };
        view = view.child(
            row()
                .key(format!("star:{}", model.id))
                .size(30.0, 30.0)
                .shrink_by(0.0)
                .center()
                .radius(radius::M)
                .role("button")
                .label(if pinned { "Unpin" } else { "Pin to favorites" })
                .hover_fill(theme.raised)
                .on_press(move |s: &mut S, tx: &mut Tx| {
                    (host.favorite)(s, &id);
                    tx.focus(SEARCH, false);
                })
                .child(icons::view(
                    if pinned {
                        &icons::STAR_FILLED
                    } else {
                        &icons::STAR
                    },
                    15.0,
                    ink,
                )),
        );
    }
    let mut check = row().size(16.0, 16.0).shrink_by(0.0).center();
    if selected {
        check = check.child(icons::view(&icons::TICK, 15.0, theme.accent));
    }
    let id = model.id.clone();
    let view = view
        .child(check)
        .on_press(move |s: &mut S, tx: &mut Tx| super::choose(s, host, &id, tx));
    hover(view, shown.index, host)
}

#[allow(clippy::too_many_arguments)]
fn older_row<S: 'static>(
    theme: &Theme,
    data: Data<'_>,
    count: usize,
    open: bool,
    index: usize,
    active: bool,
    host: Host<S>,
) -> El {
    // Folded away, the row still says which of them is in use.
    let current = data.value.filter(|_| !open).and_then(|value| {
        data.catalog
            .models
            .iter()
            .find(|m| m.secondary && base_id(&m.id) == base_id(value))
    });
    let label = match current {
        Some(model) => format!("Older versions · {}", model.name),
        None => "Older versions".to_owned(),
    };
    let view = list_row(
        theme,
        super::super::Row {
            key: "pick-older",
            active,
            selected: false,
            height: 36.0,
        },
    )
    .gap(space::S)
    .child(icons::view(
        if open {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_RIGHT
        },
        13.0,
        theme.faint,
    ))
    .child(
        text(label)
            .font(theme.text(size::SMALL, 400.0))
            .color(theme.muted)
            .grow(1.0)
            .min_w(0.0)
            .truncate(),
    )
    .child(
        text(count.to_string())
            .font(theme.text(size::TINY, 400.0))
            .color(theme.faint),
    )
    .on_press(move |s: &mut S, tx: &mut Tx| {
        super::toggle_older(s, host);
        tx.focus(SEARCH, false);
    });
    hover(view, index, host)
}

fn hints(theme: &Theme, searching: bool) -> El {
    let mut view = row()
        .w_full()
        .min_h(32.0)
        .shrink_by(0.0)
        .px(space::M)
        .gap(space::L)
        .center_y()
        .child(key_hint(theme, "↑↓", "navigate"));
    if !searching {
        view = view
            .child(key_hint(theme, "←→", "providers"))
            .child(key_hint(theme, "⇧←→", "effort"));
    }
    view.child(key_hint(theme, "↵", "select")).child(key_hint(
        theme,
        "esc",
        if searching { "clear" } else { "close" },
    ))
}

/// The effort of the model in use, when it has a choice of them.
fn effort_bar<S: 'static>(
    theme: &Theme,
    data: Data<'_>,
    host: Host<S>,
    frame_width_narrow: bool,
) -> Option<El> {
    let value = data.value?;
    let efforts = picker::efforts(data.catalog.models, value);
    if efforts.len() < 2 {
        return None;
    }
    let current = picker::effort_of(value).filter(|e| efforts.contains(e));
    let at = current.and_then(|e| efforts.iter().position(|x| *x == e));
    let name = current.map_or("Default", |e| e.short());
    let slider_w = if frame_width_narrow { 160.0 } else { 220.0 };
    Some(
        row()
            .w_full()
            .min_h(46.0)
            .shrink_by(0.0)
            .px(space::M)
            .gap(space::M)
            .center_y()
            .child(
                text("EFFORT")
                    .font(theme.text(size::TINY, 700.0))
                    .color(theme.faint),
            )
            .child(
                row().min_w(56.0).shrink_by(0.0).child(
                    text(name)
                        .font(theme.text(size::SMALL, 600.0))
                        .color(theme.fg),
                ),
            )
            .child(step_slider(
                theme,
                "effort",
                slider_w,
                efforts.len(),
                at,
                "Reasoning effort",
                move |s: &mut S, stop, tx| super::set_effort(s, host, |_, _| stop, tx),
            )),
    )
}
