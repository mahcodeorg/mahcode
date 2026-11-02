//! Remote model catalog discovery for providers with public model endpoints.

use serde::{Deserialize, Serialize};
use std::time::Duration;
use url::Url;

use crate::ProviderError;

const OPENCODE_MODELS_URL: &str = "https://opencode.ai/inference/v1/models";
const OPENCODE_CHAT_BASE_URL: &str = "https://opencode.ai/inference/openai/v1";

/// A zero-cost chat model exposed by OpenCode's public inference catalog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredModel {
    pub id: String,
    pub name: String,
    pub base_url: String,
    /// Context window reported by the provider catalog, when available.
    pub context_window_tokens: Option<u64>,
}

#[derive(Deserialize)]
struct ModelCatalog {
    data: Vec<CatalogEntry>,
}

#[derive(Deserialize)]
struct CatalogEntry {
    id: Option<String>,
    name: Option<String>,
    #[serde(rename = "type")]
    model_type: Option<String>,
    cost: Option<Cost>,
    limit: Option<ModelLimits>,
    api: Option<ApiRoutes>,
}

#[derive(Deserialize)]
struct ModelLimits {
    context: Option<u64>,
}

#[derive(Deserialize)]
struct Cost {
    text: Option<TextCost>,
}

#[derive(Deserialize)]
struct TextCost {
    input: Option<TokenCost>,
    output: Option<TokenCost>,
}

#[derive(Deserialize)]
struct TokenCost {
    price: f64,
}

#[derive(Deserialize)]
struct ApiRoutes {
    #[serde(rename = "chat-completions")]
    chat_completions: Option<ChatCompletions>,
}

#[derive(Deserialize)]
struct ChatCompletions {
    base_url: String,
}

/// Fetch and validate OpenCode's advertised zero-cost chat models.
///
/// The remote catalog is treated as untrusted metadata: only identifiers,
/// display names, and an exactly validated inference base URL are retained.
/// Request headers and credentials are supplied locally by the server.
pub async fn discover_opencode_free_models() -> Result<Vec<DiscoveredModel>, ProviderError> {
    let response = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()?
        .get(OPENCODE_MODELS_URL)
        .header(reqwest::header::USER_AGENT, "mahcode-model-catalog")
        .send()
        .await?;
    let response = response.error_for_status()?;
    let catalog: ModelCatalog = response.json().await?;

    Ok(discovered_models(catalog))
}

fn discovered_models(catalog: ModelCatalog) -> Vec<DiscoveredModel> {
    catalog
        .data
        .into_iter()
        .filter_map(|model| {
            let id = model.id?;
            let name = model.name?;
            let cost = model.cost?.text?;
            let input_price = cost.input?.price;
            let output_price = cost.output?.price;
            let api = model.api?;
            if model.model_type.as_deref() != Some("chat")
                || input_price != 0.0
                || output_price != 0.0
                || !is_opencode_chat_url(&api.chat_completions)
                || !valid_model_id(&id)
                || name.trim().is_empty()
            {
                return None;
            }
            Some(DiscoveredModel {
                id,
                name,
                base_url: OPENCODE_CHAT_BASE_URL.to_string(),
                context_window_tokens: model.limit.and_then(|limit| limit.context),
            })
        })
        .collect()
}

fn is_opencode_chat_url(api: &Option<ChatCompletions>) -> bool {
    api.as_ref().is_some_and(|api| {
        normalize_chat_url(&api.base_url).as_deref() == Some(OPENCODE_CHAT_BASE_URL)
    })
}

fn normalize_chat_url(value: &str) -> Option<String> {
    if value != OPENCODE_CHAT_BASE_URL && value != format!("{OPENCODE_CHAT_BASE_URL}/") {
        return None;
    }
    let url = Url::parse(value).ok()?;
    if url.scheme() != "https"
        || url.host_str() != Some("opencode.ai")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "/inference/openai/v1" | "/inference/openai/v1/")
    {
        return None;
    }
    Some(OPENCODE_CHAT_BASE_URL.to_string())
}

fn valid_model_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 160
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

#[cfg(test)]
#[path = "model_catalog_tests.rs"]
mod tests;
