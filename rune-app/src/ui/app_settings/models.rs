//! Models & providers settings page, matching `ModelsSection.tsx`.

use rune::{El, col, el, row, text};

use crate::model::settings::quota::{filter_models, group_models_by_provider};
use crate::model::settings::types::ModelCatalogItem;
use crate::ui::State;
use crate::ui::kit::{self, Search, Theme, Tone, radius, size, space};

fn model_row(theme: &Theme, model: &ModelCatalogItem, phone: bool) -> El {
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

    if phone {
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
        return page.child(kit::notice(
            theme,
            "app-settings-models-loading",
            Tone::Neutral,
            "Loading models…",
        ));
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

    let filtered = filter_models(
        &s.app_settings.models_catalog,
        &s.app_settings.models_query.text,
    );
    let groups = group_models_by_provider(&filtered);

    if groups.is_empty() {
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

    for group in groups {
        let head = row()
            .w_full()
            .px(space::XS)
            .gap(space::S)
            .center_y()
            .child(
                text(group.provider.to_owned())
                    .font(theme.text(size::SMALL, 600.0))
                    .color(theme.fg),
            )
            .child(kit::status(
                theme,
                Tone::Neutral,
                &group.models.len().to_string(),
            ))
            .child(
                text(format!("{} configured", group.configured))
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.faint),
            );

        let mut card = col()
            .w_full()
            .radius(radius::XL)
            .fill(theme.fg.alpha(0.028))
            .border(1.0, theme.hairline);
        for (i, model) in group.models.iter().enumerate() {
            if i > 0 {
                card = card.child(el().w_full().h(1.0).fill(theme.hairline));
            }
            card = card.child(model_row(theme, model, phone));
        }

        page = page.child(
            col()
                .key(format!("app-settings-models-group-{}", group.provider))
                .w_full()
                .gap(space::S)
                .child(head)
                .child(card),
        );
    }

    page
}
