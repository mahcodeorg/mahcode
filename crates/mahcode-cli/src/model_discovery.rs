//! CLI client for refreshing the daemon's shared remote model catalog.

use crate::error::CliError;
use mahcode_tui::App;
use mahcode_tui::modals::ModelSummary;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelRefreshApiResult {
    refreshed: bool,
    model_count: usize,
    warning: Option<String>,
}

#[derive(Deserialize)]
struct ModelInfo {
    id: String,
}

/// Triggers `POST /api/models/refresh` and then fetches the updated `GET /api/models` catalog.
async fn fetch_refreshed_models(
    client: &reqwest::Client,
    base_url: &str,
) -> Result<Vec<ModelSummary>, String> {
    let refresh_url = format!("{base_url}/api/models/refresh");
    let models_url = format!("{base_url}/api/models");
    let res = client
        .post(&refresh_url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("daemon returned status {}", res.status()));
    }
    let models = crate::handlers::get_json::<Vec<crate::handlers::ModelApiInfo>>(client, &models_url)
        .await
        .map_err(|e| e.to_string())?;
    Ok(models
        .into_iter()
        .map(|m| ModelSummary {
            id: m.id,
            provider: m.provider,
            name: m.name,
            context_window_tokens: m.context_window_tokens,
        })
        .collect())
}

/// Spawns the startup background `POST /api/models/refresh` followed by `GET /api/models`,
/// returning a receiver that yields the refreshed catalog once discovery completes.
pub(super) fn spawn_startup_model_refresh(
    client: &reqwest::Client,
    base_url: &str,
) -> tokio::sync::mpsc::UnboundedReceiver<Vec<ModelSummary>> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let client = client.clone();
    let base_url = base_url.to_string();
    tokio::spawn(async move {
        if let Ok(models) = fetch_refreshed_models(&client, &base_url).await {
            let _ = tx.send(models);
        }
    });
    rx
}

/// Dispatches a background request to the daemon to refresh CLI providers and models.
pub(super) fn dispatch_provider_refresh(
    app: &mut App,
    client: &reqwest::Client,
    base_url: &str,
    tx: &tokio::sync::mpsc::UnboundedSender<Result<Vec<ModelSummary>, String>>,
) {
    if !app.pending_provider_refresh {
        return;
    }
    app.pending_provider_refresh = false;
    let client = client.clone();
    let base_url = base_url.to_string();
    let tx = tx.clone();
    tokio::spawn(async move {
        let _ = tx.send(fetch_refreshed_models(&client, &base_url).await);
    });
}

fn base_model_id(id: &str) -> &str {
    if let Some((base, _)) = id.split_once('#') {
        return base;
    }
    if let Some((base, suffix)) = id.rsplit_once(':')
        && mahcode_provider::model_registry::is_known_effort_suffix(suffix)
    {
        return base;
    }
    id
}

fn find_available_model<'a>(
    models: &'a [ModelSummary],
    id: &str,
) -> Option<&'a ModelSummary> {
    let base = base_model_id(id);
    models
        .iter()
        .find(|model| model.id == id || model.id == base || base_model_id(&model.id) == base)
}

/// Apply a saved session model only when the daemon currently advertises it.
/// The configured default is used when the saved choice is absent or stale.
pub(super) fn apply_session_model(app: &mut App, saved: Option<&str>, default: Option<&str>) {
    app.configured_default_model = default.map(str::to_string);
    let favorite = app
        .favorite_models
        .first()
        .map(String::as_str)
        .filter(|id| find_available_model(&app.available_models, id).is_some());
    let selected = saved
        .filter(|id| find_available_model(&app.available_models, id).is_some())
        .or(favorite)
        .or_else(|| default.filter(|id| find_available_model(&app.available_models, id).is_some()));
    app.active_model = selected.map(str::to_string);
    app.input.model_label = selected
        .and_then(|id| find_available_model(&app.available_models, id))
        .map(|model| mahcode_tui::widgets::input::format_model_label(&model.provider, &model.name))
        .unwrap_or_default();
}

/// Silently populates `app.available_models` when startup model discovery completes
/// and re-evaluates the displayed model unless the user or server already overrode it.
pub(super) fn apply_startup_model_catalog(
    app: &mut App,
    models: Vec<ModelSummary>,
    model_override: Option<&str>,
    default_model: Option<&str>,
    saved_model: Option<&str>,
    model_overridden: bool,
) {
    app.available_models = models;
    let configured_default =
        default_model.filter(|id| find_available_model(&app.available_models, id).is_some());
    if model_overridden {
        app.configured_default_model = configured_default.map(str::to_string);
        if let Some(active_id) = app.active_model.as_deref()
            && let Some(model) = find_available_model(&app.available_models, active_id)
        {
            app.input.model_label =
                mahcode_tui::widgets::input::format_model_label(&model.provider, &model.name);
        }
    } else {
        apply_session_model(app, model_override.or(saved_model), configured_default);
    }
}

/// Refresh discovered models before the CLI selects or submits a model.
/// Discovery is best-effort so configured providers remain usable offline.
pub(super) async fn refresh_model_catalog(base_url: &str) {
    let url = format!("{base_url}/api/models/refresh");
    let response = match reqwest::Client::new().post(&url).send().await {
        Ok(response) => response,
        Err(error) => {
            eprintln!("mahcode: model discovery could not reach the daemon: {error}");
            return;
        }
    };
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        eprintln!(
            "mahcode: this daemon does not support model discovery; restart it with the current mahcode version"
        );
        return;
    }
    if !response.status().is_success() {
        eprintln!(
            "mahcode: model discovery failed: daemon returned {}",
            response.status()
        );
        return;
    }
    match response.json::<ModelRefreshApiResult>().await {
        Ok(result) if !result.refreshed => {
            if let Some(warning) = result.warning {
                eprintln!(
                    "mahcode: model discovery unavailable; keeping {} cached models: {warning}",
                    result.model_count
                );
            }
        }
        Err(error) => eprintln!(
            "mahcode: daemon model discovery response was incompatible: {error}; restart the daemon with the current mahcode version"
        ),
        _ => {}
    }
}

/// Reject an explicit discovered-model override if the daemon did not load it.
pub(super) async fn validate_model_override(
    base_url: &str,
    model_override: Option<&str>,
) -> Result<(), CliError> {
    let Some(model_id) = model_override.filter(|id| id.starts_with("opencode-free/")) else {
        return Ok(());
    };
    let url = format!("{base_url}/api/models");
    let models = reqwest::Client::new()
        .get(&url)
        .send()
        .await
        .map_err(|error| CliError::Daemon(format!("failed to load discovered models: {error}")))?
        .error_for_status()
        .map_err(|error| CliError::Daemon(format!("daemon rejected model listing: {error}")))?
        .json::<Vec<ModelInfo>>()
        .await
        .map_err(|error| {
            CliError::Daemon(format!("failed to decode discovered models: {error}"))
        })?;
    if models.iter().any(|model| model.id == model_id) {
        Ok(())
    } else {
        Err(CliError::Config(format!(
            "model '{model_id}' is not currently available in the OpenCode catalog"
        )))
    }
}

#[cfg(test)]
#[path = "model_discovery_tests.rs"]
mod model_discovery_tests;
