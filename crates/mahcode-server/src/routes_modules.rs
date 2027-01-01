//! Central registration point for modular HTTP route groups merged into
//! [`crate::routes::build_router`]. Add new `.merge(...)` lines here so
//! `routes.rs` stays well under the 1,000-line cap.

use axum::Router;

use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .merge(crate::routes_git::router())
        .merge(crate::routes_utility::utility_routes())
        .merge(crate::routes_files::router())
        .merge(crate::routes_git_review::router())
        .merge(crate::routes_git_commit::router())
        .merge(crate::routes_git_pr::router())
        .merge(crate::routes_review_notes::router())
        .merge(crate::routes_migration::router())
        .merge(crate::routes_ui_state::router())
        .merge(crate::routes_host::router())
        .merge(crate::routes_workspaces::router())
        .merge(crate::routes_bots::router())
        .merge(crate::routes_project_patch::router())
        .merge(crate::routes_relay::relay_routes())
        .merge(crate::push::routes::router())
        .merge(crate::telegram::routes::telegram_routes())
        .merge(crate::voice::routes::router())
        .merge(crate::routes_automations::automation_routes())
        .merge(crate::routes_memory::memory_routes())
        .merge(crate::routes_quota_warmup::quota_warmup_routes())
        .merge(crate::update_check::update_routes())
        .merge(crate::routes_usage::usage_routes())
        .merge(crate::model_favorites::favorites_routes())
        .merge(crate::routes_processes::process_routes())
        .merge(crate::routes_terminals::terminal_routes())
        .merge(crate::routes_combine::combine_routes())
        .merge(crate::browser_pin::browser_routes())
        .merge(crate::routes_onboarding::onboarding_routes())
        .merge(crate::routes_engine_status::engine_status_routes())
}
