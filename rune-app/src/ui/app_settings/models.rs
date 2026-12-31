//! Models & providers settings page, matching `ModelsSection.tsx`.

use std::borrow::Cow;

use rune::{El, col, el, row, text};

use crate::model::settings::quota::{filter_models, group_models_by_provider};
use crate::model::settings::types::ModelCatalogItem;
use crate::ui::State;
use crate::ui::kit::{self, Search, Theme, Tone, radius, size, space};

/// One flattened virtual-list entry in the Models & providers page.
#[derive(Clone, Debug)]
pub enum ModelListRow {
    GroupHeader {
        key: String,
        provider: String,
        total: usize,
        configured: usize,
        leading_gap: bool,
    },
    Model {
        key: String,
        item: ModelCatalogItem,
        is_first: bool,
        is_last: bool,
    },
}

/// Cached filtered + grouped + flattened rows so redraws and scrolling avoid re-sorting.
#[derive(Debug, Default)]
pub struct ModelsListCache {
    pub initialized: bool,
    pub catalog_rev: u64,
    pub query: String,
    pub version: u64,
    pub rows: Vec<ModelListRow>,
}

impl ModelsListCache {
    pub fn sync(&mut self, catalog: &[ModelCatalogItem], catalog_rev: u64, query: &str) {
        if self.initialized && self.catalog_rev == catalog_rev && self.query == query {
            return;
        }
        self.initialized = true;
        self.catalog_rev = catalog_rev;
        self.query = query.to_owned();
        self.version = self.version.wrapping_add(1);
        self.rows.clear();

        let filtered = filter_models(catalog, query);
        let groups = group_models_by_provider(&filtered);
        let mut row_idx = 0usize;
        for (group_idx, group) in groups.into_iter().enumerate() {
            let total = group.models.len();
            self.rows.push(ModelListRow::GroupHeader {
                key: format!("app-settings-models-group-{}", group.provider),
                provider: group.provider.to_owned(),
                total,
                configured: group.configured,
                leading_gap: group_idx > 0,
            });
            for (i, model) in group.models.into_iter().enumerate() {
                self.rows.push(ModelListRow::Model {
                    key: format!("app-settings-models-row-{row_idx}"),
                    item: model.clone(),
                    is_first: i == 0,
                    is_last: i + 1 == total,
                });
                row_idx += 1;
            }
        }
    }
}

fn model_row(
    theme: &Theme,
    key: &str,
    model: &ModelCatalogItem,
    phone: bool,
    is_first: bool,
    is_last: bool,
) -> El {
    let mut badges = row().gap(space::XS + 2.0).center_y().shrink_by(0.0);
    if model.reasoning {
        badges = badges.child(kit::status(theme, Tone::Neutral, "reasoning"));
    }
    if let Some(tokens) = model.context_window_tokens
        && tokens > 0
    {
        let k = (tokens as f64 / 1000.0).round() as u64;
        badges = badges.child(
            text(format!("{k}k ctx"))
                .font(theme.text(size::TINY, 450.0))
                .color(theme.muted),
        );
    }
    if model.is_active {
        badges = badges.child(kit::status(theme, Tone::Accent, "active"));
    }
    if !model.status.is_empty() {
        badges = badges.child(kit::chip(theme, &model.status));
    }

    let info = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::HAIR)
        .child(
            text(model.name.clone())
                .font(theme.text(size::CARD, 500.0))
                .color(theme.fg)
                .wrap()
                .w_full(),
        )
        .child(
            text(model.id.clone())
                .font(theme.mono(size::TINY))
                .color(theme.muted)
                .wrap()
                .w_full(),
        );

    let body = if phone {
        col()
            .w_full()
            .px(space::L)
            .py(space::M)
            .gap(space::XS + 2.0)
            .child(info)
            .child(badges)
    } else {
        row()
            .w_full()
            .px(space::L)
            .py(space::M)
            .gap(space::M)
            .center_y()
            .child(info)
            .child(badges)
    };

    let mut card_row = col()
        .key(key.to_owned())
        .w_full()
        .fill(theme.fg.alpha(0.028))
        .border_sides(
            [
                if is_first { 1.0 } else { 0.0 },
                1.0,
                if is_last { 1.0 } else { 0.0 },
                1.0,
            ],
            theme.hairline,
        );
    let (top, bottom) = (
        if is_first { radius::XL } else { 0.0 },
        if is_last { radius::XL } else { 0.0 },
    );
    card_row.vis.set_radii([top, top, bottom, bottom]);
    if !is_first {
        card_row = card_row.child(el().w_full().h(1.0).fill(theme.hairline));
    }
    card_row.child(body)
}

fn render_row(theme: &Theme, entry: &ModelListRow, phone: bool) -> El {
    match entry {
        ModelListRow::GroupHeader {
            key,
            provider,
            total,
            configured,
            leading_gap,
        } => {
            let mut head = row()
                .w_full()
                .px(space::XS)
                .gap(space::S)
                .center_y()
                .child(
                    text(provider.clone())
                        .font(theme.text(size::SMALL, 600.0))
                        .color(theme.fg),
                )
                .child(kit::status(theme, Tone::Neutral, &total.to_string()))
                .child(
                    text(format!("{configured} configured"))
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.faint),
                );
            if *leading_gap {
                head = head.pt(space::XL);
            }
            col().key(key.clone()).w_full().pb(space::S).child(head)
        }
        ModelListRow::Model {
            key,
            item,
            is_first,
            is_last,
        } => model_row(theme, key, item, phone, *is_first, *is_last),
    }
}

pub fn view(s: &State, theme: &Theme, phone: bool) -> El {
    let mut page = col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "Models & providers",
            Some("Providers and models the daemon can use. Configure API keys and providers in the daemon config or the mahcode CLI."),
            !phone,
        ))
        .child(kit::search_field(
            theme,
            Search {
                key: "app-settings-models-search",
                value: &s.app_settings.models_query,
                placeholder: "Search models…",
                autofocus: false,
            },
            |st: &mut State| &mut st.app_settings.models_query,
            |_, _| {},
        ));

    if s.app_settings.models_loading && !s.app_settings.models_loaded {
        return page.child(
            kit::loading_line(
                theme,
                "app-settings-models-loading",
                "Loading models…",
                !theme.avatar_motion,
            )
            .py(space::S),
        );
    }

    if let Some(err) = s.app_settings.models_error.as_deref() {
        page = page.child(
            row()
                .key("app-settings-models-error-row")
                .w_full()
                .gap(space::M)
                .center_y()
                .child(col().grow(1.0).min_w(0.0).child(kit::notice(
                    theme,
                    "app-settings-models-error",
                    Tone::Danger,
                    err.to_owned(),
                )))
                .child(kit::button(
                    theme,
                    "app-settings-models-retry",
                    "Try again",
                    State::retry_models_catalog,
                )),
        );
        if !s.app_settings.models_loaded {
            return page;
        }
    }

    let (row_count, version) = {
        let mut cache = s.app_settings.models_cache.borrow_mut();
        cache.sync(
            &s.app_settings.models_catalog,
            s.app_settings.models_catalog_rev,
            &s.app_settings.models_query.text,
        );
        (cache.rows.len(), cache.version)
    };

    if row_count == 0 {
        let msg = if s.app_settings.models_catalog.is_empty() {
            "No models reported by the daemon."
        } else {
            "No models match."
        };
        return page.child(kit::notice(
            theme,
            "app-settings-models-empty",
            Tone::Neutral,
            msg,
        ));
    }

    let row_theme = std::rc::Rc::new(Theme::with_font_size(theme.dark, s.app_prefs.font_size));
    let list = col()
        .key("app-settings-models-list")
        .w_full()
        .virtual_rows(
            row_count,
            58.0,
            move |st: &State, i| {
                let cache = st.app_settings.models_cache.borrow();
                let key = match cache.rows.get(i) {
                    Some(ModelListRow::GroupHeader { key, .. })
                    | Some(ModelListRow::Model { key, .. }) => key.clone(),
                    None => String::new(),
                };
                Cow::Owned(key)
            },
            move |st: &State, i| {
                let cache = st.app_settings.models_cache.borrow();
                match cache.rows.get(i) {
                    Some(entry) => render_row(&row_theme, entry, phone),
                    None => col(),
                }
            },
        )
        .virtual_rows_version(version);

    page.child(list)
}
