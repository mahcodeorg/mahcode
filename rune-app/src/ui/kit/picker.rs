//! The model picker: search, favourites, providers, their models and the effort. It holds its
//! own [`PickerState`], reads what there is to choose from through [`Host::data`] and reports
//! the choice through [`Host::change`], so any screen can use it.

mod view;

use rune::{Key, KeyEvent, TextEdit, Tx};

pub use view::{frame_width, view};

use crate::model::picker::{self, Action, Catalog, Nav, Pane, Press, base_id};

/// Keys of the picker's own elements.
const SEARCH: &str = "picker-search";
const LIST: &str = "picker-list";

#[derive(Default)]
pub struct PickerState {
    pub open: bool,
    query: TextEdit,
    panel: String,
    nav: Nav,
    /// The provider whose older versions are unfolded.
    older: Option<String>,
    /// Where the focus goes back to.
    opener: String,
}

impl PickerState {
    pub fn query(&self) -> &str {
        &self.query.text
    }
}

/// Where the picker stands; the screen knows its own layout.
pub struct Frame<'a> {
    /// Key of the element it hangs above, its left edges lined up.
    pub anchor: &'a str,
    /// As wide as that element, up to the picker's own limit.
    pub width: f32,
    pub window_height: f32,
    /// A full-width sheet instead, for a phone.
    pub sheet: bool,
}

#[derive(Clone, Copy, Default)]
pub struct Data<'a> {
    pub catalog: Catalog<'a>,
    /// The model in use.
    pub value: Option<&'a str>,
    /// Optional pre-resolved model statistics when enabled.
    pub stats: Option<&'a super::model_stats::ResolvedStats>,
}

/// The screen's side of the picker.
pub struct Host<S> {
    pub state: fn(&mut S) -> &mut PickerState,
    pub data: for<'a> fn(&'a S) -> Data<'a>,
    /// A model was chosen, or its effort changed.
    pub change: fn(&mut S, String, &mut Tx),
    /// A star was pressed; the id has no effort suffix.
    pub favorite: fn(&mut S, &str),
}

impl<S> Clone for Host<S> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<S> Copy for Host<S> {}

/// Opens on the current model's provider. `opener` is the key of the control pressed.
pub fn open<S>(s: &mut S, host: Host<S>, opener: &str, tx: &mut Tx) {
    let data = (host.data)(s);
    let catalog = data.catalog;
    let panel = catalog.initial_panel(data.value);
    // An older model in use shows unfolded.
    let older = data.value.and_then(|value| {
        catalog
            .models
            .iter()
            .find(|m| base_id(&m.id) == base_id(value) && m.secondary)
            .map(picker::provider_key)
    });
    let rows = catalog.rows("", &panel, older.as_ref() == Some(&panel));
    let active = picker::selected_row(&rows, data.value);
    // A long list opens at the model in use.
    reveal(tx, rows.get(active.unwrap_or(0)));
    let state = (host.state)(s);
    state.open = true;
    state.query = TextEdit::default();
    state.query.focused = true;
    state.nav = Nav {
        pane: Pane::Models,
        active,
    };
    state.panel = panel;
    state.older = older;
    state.opener = opener.to_owned();
}

fn reveal(tx: &mut Tx, row: Option<&picker::Row>) {
    if let Some(row) = row {
        tx.scroll_into_view_in(LIST, view::row_key(row));
    }
}

/// Closes and gives the focus back.
pub fn close<S>(s: &mut S, host: Host<S>, tx: &mut Tx) {
    let state = (host.state)(s);
    state.open = false;
    state.query = TextEdit::default();
    tx.focus(state.opener.clone(), tx.by_keys());
}

/// The typed text changed: the best match is next for Return.
fn searched<S>(s: &mut S, host: Host<S>, tx: &mut Tx) {
    let state = (host.state)(s);
    let (query, panel) = (state.query.text.clone(), state.panel.clone());
    let older = state.older.as_ref() == Some(&panel);
    let data = (host.data)(s);
    let rows = data.catalog.rows(&query, &panel, older);
    let active = if query.trim().is_empty() {
        picker::selected_row(&rows, data.value)
    } else {
        (!rows.is_empty()).then_some(0)
    };
    reveal(tx, rows.get(active.unwrap_or(0)));
    (host.state)(s).nav = Nav {
        pane: Pane::Models,
        active,
    };
}

fn show_panel<S>(s: &mut S, host: Host<S>, key: String, tx: &mut Tx) {
    let data = (host.data)(s);
    reveal(tx, data.catalog.rows("", &key, false).first());
    let state = (host.state)(s);
    state.panel = key;
    state.query.clear();
    state.nav = Nav {
        pane: Pane::Providers,
        active: None,
    };
}

fn choose<S>(s: &mut S, host: Host<S>, id: &str, tx: &mut Tx) {
    let data = (host.data)(s);
    let id = picker::chosen(data.catalog.models, id, data.value);
    close(s, host, tx);
    (host.change)(s, id, tx);
}

fn toggle_older<S>(s: &mut S, host: Host<S>) {
    let state = (host.state)(s);
    state.older = if state.older.as_ref() == Some(&state.panel) {
        None
    } else {
        Some(state.panel.clone())
    };
}

/// Moves the effort one step, from the keyboard or the slider.
fn set_effort<S>(
    s: &mut S,
    host: Host<S>,
    to: impl FnOnce(Option<usize>, usize) -> usize,
    tx: &mut Tx,
) {
    let data = (host.data)(s);
    let Some(value) = data.value else {
        return;
    };
    let efforts = picker::efforts(data.catalog.models, value);
    if efforts.len() < 2 {
        return;
    }
    let at = picker::effort_of(value).and_then(|e| efforts.iter().position(|x| *x == e));
    let next = to(at, efforts.len()).min(efforts.len() - 1);
    if Some(next) == at {
        return;
    }
    let id = picker::with_effort(data.catalog.models, value, efforts[next]);
    (host.change)(s, id, tx);
}

/// Keys are taken before the search field sees them.
fn key_down<S>(s: &mut S, host: Host<S>, event: &KeyEvent, tx: &mut Tx) -> bool {
    let mods = event.mods;
    if mods.cmd || mods.ctrl || mods.alt {
        return false;
    }
    let key = match event.key {
        Key::Up => Press::Up,
        Key::Down => Press::Down,
        Key::Left => Press::Left,
        Key::Right => Press::Right,
        Key::Tab => Press::Tab { back: mods.shift },
        Key::Enter => Press::Enter,
        Key::Escape => Press::Escape,
        _ => return false,
    };
    let state = (host.state)(s);
    let (query, panel, nav) = (state.query.text.clone(), state.panel.clone(), state.nav);
    let older = state.older.as_ref() == Some(&panel);
    let searching = !query.trim().is_empty();
    // With nothing typed there is no text to select, so Shift and an arrow is the effort.
    if mods.shift && !searching && matches!(key, Press::Left | Press::Right) {
        let up = key == Press::Right;
        set_effort(
            s,
            host,
            |at, _| match at {
                Some(at) if up => at + 1,
                Some(at) => at.saturating_sub(1),
                None => usize::from(up),
            },
            tx,
        );
        return true;
    }
    let data = (host.data)(s);
    let rows = data.catalog.rows(&query, &panel, older);
    let providers = data.catalog.providers();
    let Some((nav, action)) = picker::press(nav, key, searching, &rows, &providers, &panel) else {
        return false;
    };
    let target = nav.active.and_then(|i| rows.get(i)).map(view::row_key);
    (host.state)(s).nav = nav;
    match action {
        Some(Action::Choose(id)) => choose(s, host, &id, tx),
        Some(Action::ToggleOlder) => toggle_older(s, host),
        Some(Action::Panel(key)) => {
            tx.scroll_into_view(view::provider_row_key(&key));
            show_panel(s, host, key, tx);
        }
        Some(Action::ClearQuery) => {
            (host.state)(s).query.clear();
            searched(s, host, tx);
        }
        Some(Action::Close) => close(s, host, tx),
        None => {
            if let Some(target) = target {
                tx.scroll_into_view_in(LIST, target);
            }
        }
    }
    true
}
