//! CLI client for refreshing the daemon's shared remote model catalog.

use crate::error::CliError;
use mahcode_tui::App;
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

/// Apply a saved session model only when the daemon currently advertises it.
/// The configured default is used when the saved choice is absent or stale.
pub(super) fn apply_session_model(app: &mut App, saved: Option<&str>, default: Option<&str>) {
    app.configured_default_model = default.map(str::to_string);
    let selected = saved
        .filter(|id| app.available_models.iter().any(|model| model.id == *id))
        .or_else(|| default.filter(|id| app.available_models.iter().any(|model| model.id == *id)));
    app.active_model = selected.map(str::to_string);
    app.input.model_label = selected
        .and_then(|id| app.available_models.iter().find(|model| model.id == id))
        .map(|model| mahcode_tui::widgets::input::format_model_label(&model.provider, &model.name))
        .unwrap_or_default();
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
    let Some(model_id) = model_override.filter(|id| id.starts_with("opencode/")) else {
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
