//! What the model picker lists and how its keys move, as `frontend/src/lib/modelProviders.ts`,
//! `models.ts` and `modelPickerNav.ts` have it. Pure: data in, rows and moves out.

mod score;

use std::collections::HashSet;

use super::model_label::split_effort;
use super::types::{Engine, Model};

/// Panel key of the pinned favourites.
pub const FAVORITES: &str = "favorites";

/// Tools that lead the provider list, in this order.
const ENGINE_ORDER: [&str; 3] = ["claude-code", "antigravity", "codex"];

/// How hard a model thinks, weakest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Effort {
    Low,
    Medium,
    High,
    Max,
}

impl Effort {
    pub fn short(self) -> &'static str {
        match self {
            Effort::Low => "Low",
            Effort::Medium => "Med",
            Effort::High => "High",
            Effort::Max => "Max",
        }
    }

    fn parse(word: &str) -> Option<Effort> {
        match word.to_ascii_lowercase().as_str() {
            "low" => Some(Effort::Low),
            "medium" => Some(Effort::Medium),
            "high" => Some(Effort::High),
            "xhigh" | "x-high" | "max" => Some(Effort::Max),
            _ => None,
        }
    }
}

/// The id without its effort suffix, which is what favourites store.
pub fn base_id(id: &str) -> &str {
    split_effort(id).0
}

pub fn effort_of(id: &str) -> Option<Effort> {
    split_effort(id).1.and_then(Effort::parse)
}

pub fn provider_key(model: &Model) -> String {
    let raw = match model.provider.trim() {
        "" => model.id.split_once('/').map_or("other", |(head, _)| head),
        provider => provider,
    }
    .to_lowercase();
    match raw.as_str() {
        "agy" => "antigravity".into(),
        "claude-cli" => "claude-code".into(),
        "codex-cli" => "codex".into(),
        "google" => "gemini".into(),
        _ => raw,
    }
}

pub fn provider_label(key: &str) -> String {
    let known = match key {
        FAVORITES => "Favorites",
        "claude-code" => "Claude Code",
        "antigravity" => "Antigravity",
        "codex" => "Codex",
        "opencode-go" => "OpenCode Go",
        "opencode-free" => "OpenCode Free",
        "wirellm" => "WireLLM",
        "anthropic" => "Anthropic",
        "openai" => "OpenAI",
        "openrouter" => "OpenRouter",
        "gemini" => "Gemini",
        "deepseek" => "DeepSeek",
        "xai" => "xAI",
        "groq" => "Groq",
        "mistral" => "Mistral",
        "ollama" => "Ollama",
        "lmstudio" => "LM Studio",
        "other" => "Other",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    let word = |part: &str| {
        let mut chars = part.chars();
        chars
            .next()
            .map(|first| first.to_uppercase().chain(chars).collect::<String>())
    };
    let words: Vec<String> = key.split(['-', '_', ' ']).filter_map(word).collect();
    words.join(" ")
}

/// `1M`, `200k`, `1.5M`.
pub fn context_label(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        let millions = format!("{:.1}", tokens as f64 / 1_000_000.0);
        format!("{}M", millions.strip_suffix(".0").unwrap_or(&millions))
    } else if tokens >= 1000 {
        format!("{}k", (tokens + 500) / 1000)
    } else {
        tokens.to_string()
    }
}

/// One model per base id: the effort variants of a model are one row.
pub fn deduplicate(models: &[Model]) -> Vec<Model> {
    let mut list: Vec<Model> = Vec::new();
    for model in models {
        let base = base_id(&model.id);
        match list.iter_mut().find(|m| base_id(&m.id) == base) {
            Some(seen) => {
                if matches!(effort_of(&model.id), Some(Effort::Medium | Effort::High)) {
                    seen.id = model.id.clone();
                }
            }
            None => {
                let mut model = model.clone();
                if effort_of(&model.id).is_some() {
                    model.name = super::model_label::clean(&model.name).to_owned();
                }
                list.push(model);
            }
        }
    }
    list
}

fn find<'a>(models: &'a [Model], id: &str) -> Option<&'a Model> {
    let base = base_id(id);
    models.iter().find(|m| m.id == id || base_id(&m.id) == base)
}

/// The efforts `id` can be run at; empty when it has no such setting.
pub fn efforts(models: &[Model], id: &str) -> Vec<Effort> {
    let found = find(models, id);
    let mut list: Vec<Effort> = found
        .map(|m| {
            m.reasoning_efforts
                .iter()
                .filter_map(|e| Effort::parse(e))
                .collect()
        })
        .unwrap_or_default();
    if list.is_empty() && found.is_some_and(|m| m.reasoning) {
        list = vec![Effort::Low, Effort::Medium, Effort::High, Effort::Max];
    }
    if list.is_empty() {
        let base = base_id(id);
        list = models
            .iter()
            .filter(|m| base_id(&m.id) == base)
            .filter_map(|m| effort_of(&m.id))
            .collect();
    }
    list.sort_unstable();
    list.dedup();
    list
}

/// The id that runs `id`'s model at `effort`.
pub fn with_effort(models: &[Model], id: &str, effort: Effort) -> String {
    let base = base_id(id);
    let variants = || models.iter().filter(|m| base_id(&m.id) == base);
    if let Some(found) = variants().find(|m| effort_of(&m.id) == Some(effort)) {
        return found.id.clone();
    }
    let max = find(models, id).is_some_and(|m| {
        m.reasoning_efforts
            .iter()
            .any(|e| e.eq_ignore_ascii_case("max"))
    });
    let word = match effort {
        Effort::Low => "low",
        Effort::Medium => "medium",
        Effort::High => "high",
        Effort::Max if max => "max",
        Effort::Max => "xhigh",
    };
    let hyphenated =
        variants().any(|m| effort_of(&m.id).is_some() && m.id[base.len()..].starts_with('-'));
    let joint = if hyphenated { '-' } else { '#' };
    format!("{base}{joint}{word}")
}

/// The id to use when `id`'s row is chosen while `current` is in use: the same effort where
/// the model has it.
pub fn chosen(models: &[Model], id: &str, current: Option<&str>) -> String {
    let available = efforts(models, id);
    let Some(&first) = available.first() else {
        return id.to_owned();
    };
    let effort = current
        .and_then(effort_of)
        .filter(|e| available.contains(e))
        .unwrap_or(if available.contains(&Effort::High) {
            Effort::High
        } else {
            first
        });
    with_effort(models, id, effort)
}

/// What the picker chooses from.
#[derive(Clone, Copy, Debug, Default)]
pub struct Catalog<'a> {
    /// One per base id: [`deduplicate`].
    pub models: &'a [Model],
    /// Base ids in pin order; `None` when the daemon keeps none.
    pub favorites: Option<&'a [String]>,
    pub engines: &'a [Engine],
}

impl<'a> Catalog<'a> {
    fn status(&self, key: &str) -> Option<&str> {
        self.engines
            .iter()
            .find(|e| e.id == key)
            .map(|e| e.status.as_str())
    }

    pub fn signed_out(&self, key: &str) -> bool {
        self.status(key) == Some("signed_out")
    }

    fn usable(&self) -> impl Iterator<Item = &'a Model> + '_ {
        self.models.iter().filter(|m| {
            let key = provider_key(m);
            !matches!(self.status(&key), Some("signed_out" | "not_found"))
        })
    }

    fn pinned(&self) -> Vec<&'a Model> {
        let mut list: Vec<&Model> = Vec::new();
        for id in self.favorites.unwrap_or_default() {
            let base = base_id(id);
            if let Some(model) = self.usable().find(|m| base_id(&m.id) == base)
                && !list.iter().any(|m| m.id == model.id)
            {
                list.push(model);
            }
        }
        list
    }

    pub fn is_favorite(&self, id: &str) -> Option<bool> {
        let base = base_id(id);
        self.favorites
            .map(|list| list.iter().any(|f| base_id(f) == base))
    }

    /// The left panel: favourites, the tools, then providers by name.
    pub fn providers(&self) -> Vec<Provider> {
        let keys: HashSet<String> = self
            .models
            .iter()
            .map(provider_key)
            .filter(|key| self.status(key) != Some("not_found"))
            .collect();
        let mut keys: Vec<String> = keys.into_iter().collect();
        keys.sort_by_key(|key| rank(key));
        let mut list: Vec<Provider> = keys
            .into_iter()
            .map(|key| {
                let signed_out = self.signed_out(&key);
                Provider {
                    count: if signed_out {
                        0
                    } else {
                        self.models
                            .iter()
                            .filter(|m| provider_key(m) == key)
                            .count()
                    },
                    label: provider_label(&key),
                    signed_out,
                    key,
                }
            })
            .collect();
        if self.favorites.is_some() {
            list.insert(
                0,
                Provider {
                    key: FAVORITES.into(),
                    label: provider_label(FAVORITES),
                    count: self.pinned().len(),
                    signed_out: false,
                },
            );
        }
        list
    }

    /// The panel shown when the picker opens.
    pub fn initial_panel(&self, value: Option<&str>) -> String {
        let providers = self.providers();
        if let Some(value) = value {
            let key = find(self.models, value)
                .map(provider_key)
                .unwrap_or_else(|| {
                    provider_key(&Model {
                        id: value.to_owned(),
                        ..Model::default()
                    })
                });
            if providers.iter().any(|p| p.key == key) {
                return key;
            }
        }
        if providers.iter().any(|p| p.key == FAVORITES && p.count > 0) {
            return FAVORITES.into();
        }
        let mut rest = providers.iter().filter(|p| p.key != FAVORITES);
        rest.clone()
            .find(|p| !p.signed_out)
            .or_else(|| rest.next())
            .map_or_else(|| FAVORITES.into(), |p| p.key.clone())
    }

    /// The rows of the right panel.
    pub fn rows(&self, query: &str, panel: &str, older_open: bool) -> Vec<Row<'a>> {
        let plain = |model| Row::Model {
            model,
            header: None,
            nested: false,
        };
        if !query.trim().is_empty() {
            return self.search(query.trim());
        }
        if panel == FAVORITES {
            return self.pinned().into_iter().map(plain).collect();
        }
        let (older, current): (Vec<&Model>, Vec<&Model>) = self
            .usable()
            .filter(|m| provider_key(m) == panel)
            .partition(|m| m.secondary);
        let mut rows: Vec<Row> = current.into_iter().map(plain).collect();
        if !older.is_empty() {
            rows.push(Row::Older {
                count: older.len(),
                open: older_open,
            });
            if older_open {
                rows.extend(older.into_iter().map(|model| Row::Model {
                    model,
                    header: None,
                    nested: true,
                }));
            }
        }
        rows
    }

    /// Matches across every provider, grouped by provider, best group and best match first.
    fn search(&self, query: &str) -> Vec<Row<'a>> {
        let mut groups: Vec<(String, Vec<(f32, &Model)>)> = Vec::new();
        for model in self.usable() {
            let key = provider_key(model);
            let points = score::score(model, query, &provider_label(&key));
            if points <= 0.0 {
                continue;
            }
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, list)) => list.push((points, model)),
                None => groups.push((key, vec![(points, model)])),
            }
        }
        for (_, list) in &mut groups {
            list.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        }
        groups.sort_by(|a, b| {
            b.1[0]
                .0
                .total_cmp(&a.1[0].0)
                .then_with(|| rank(&a.0).cmp(&rank(&b.0)))
        });
        groups
            .into_iter()
            .flat_map(|(key, list)| {
                let label = provider_label(&key);
                list.into_iter()
                    .enumerate()
                    .map(move |(i, (_, model))| Row::Model {
                        model,
                        header: (i == 0).then(|| label.clone()),
                        nested: false,
                    })
            })
            .collect()
    }
}

fn rank(key: &str) -> (usize, bool, String) {
    let engine = ENGINE_ORDER.iter().position(|e| *e == key);
    (
        engine.unwrap_or(ENGINE_ORDER.len()),
        key == "other",
        provider_label(key).to_lowercase(),
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct Provider {
    pub key: String,
    pub label: String,
    pub count: usize,
    /// Installed but signed out: listed without models.
    pub signed_out: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Row<'a> {
    Model {
        model: &'a Model,
        /// The provider's name above the first row of a search group.
        header: Option<String>,
        /// Listed under "Older versions".
        nested: bool,
    },
    Older {
        count: usize,
        open: bool,
    },
}

/// The row holding `value`.
pub fn selected_row(rows: &[Row], value: Option<&str>) -> Option<usize> {
    let base = base_id(value?);
    rows.iter()
        .position(|row| matches!(row, Row::Model { model, .. } if base_id(&model.id) == base))
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Pane {
    Providers,
    #[default]
    Models,
}

/// Where the keyboard is. The search field keeps real focus; the panes are a virtual one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Nav {
    pub pane: Pane,
    pub active: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Up,
    Down,
    Left,
    Right,
    Tab { back: bool },
    Enter,
    Escape,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Choose(String),
    ToggleOlder,
    Panel(String),
    ClearQuery,
    Close,
}

fn cycle(at: Option<usize>, len: usize, forward: bool) -> Option<usize> {
    (len > 0).then(|| match at {
        None if forward => 0,
        None => len - 1,
        Some(at) if forward => (at + 1) % len,
        Some(at) => (at + len - 1) % len,
    })
}

/// What a key does. `None` leaves it to the search field.
pub fn press(
    nav: Nav,
    key: Press,
    searching: bool,
    rows: &[Row],
    providers: &[Provider],
    panel: &str,
) -> Option<(Nav, Option<Action>)> {
    let pane = if searching { Pane::Models } else { nav.pane };
    let to_models = || Nav {
        pane: Pane::Models,
        active: nav.active.or((!rows.is_empty()).then_some(0)),
    };
    let to_providers = || Nav {
        pane: Pane::Providers,
        ..nav
    };
    Some(match key {
        Press::Escape => (
            nav,
            Some(if searching {
                Action::ClearQuery
            } else {
                Action::Close
            }),
        ),
        Press::Up | Press::Down => {
            let forward = key == Press::Down;
            if pane == Pane::Providers {
                let at = providers.iter().position(|p| p.key == panel);
                let next = cycle(at, providers.len(), forward)
                    .map(|i| Action::Panel(providers[i].key.clone()));
                let nav = Nav {
                    pane: Pane::Providers,
                    active: None,
                };
                (nav, next)
            } else {
                let nav = Nav {
                    pane: Pane::Models,
                    active: cycle(nav.active, rows.len(), forward),
                };
                (nav, None)
            }
        }
        Press::Left | Press::Right if searching => return None,
        Press::Right => (to_models(), None),
        Press::Left => (to_providers(), None),
        Press::Tab { .. } if searching => (nav, None),
        Press::Tab { back } if back || pane == Pane::Models => (to_providers(), None),
        Press::Tab { .. } => (to_models(), None),
        Press::Enter if pane == Pane::Providers => (to_models(), None),
        Press::Enter => {
            let at = nav.active.or(searching.then_some(0));
            let action = at.and_then(|i| rows.get(i)).map(|row| match row {
                Row::Older { .. } => Action::ToggleOlder,
                Row::Model { model, .. } => Action::Choose(model.id.clone()),
            });
            (nav, action)
        }
    })
}
