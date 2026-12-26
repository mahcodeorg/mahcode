//! Remote model catalog discovery for providers with public model endpoints.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Duration;
use url::Url;

use crate::ProviderError;
use crate::model_registry::Modalities;

const OPENCODE_MODELS_URL: &str = "https://opencode.ai/inference/v1/models";
const OPENCODE_CHAT_BASE_URL: &str = "https://opencode.ai/inference/openai/v1";

/// Built-in Kilo OpenAI-compatible gateway base URL (keyless for `:free` models).
pub const KILO_GATEWAY_BASE_URL: &str = "https://api.kilo.ai/api/gateway/v1";
/// Default model when the user has not configured one.
pub const KILO_DEFAULT_MODEL_ID: &str = "kilo/nvidia/nemotron-3.5-super-vl:free";
/// Fast built-in Kilo option.
pub const KILO_FAST_MODEL_ID: &str = "kilo/nvidia/nemotron-3.5-lightning:free";

const KILO_BUILTIN_MODELS: [(&str, &str, u64, bool); 2] = [
    (
        "nvidia/nemotron-3.5-super-vl:free",
        "Nemotron 3.5 Super VL (free, Kilo)",
        1_000_000,
        true,
    ),
    (
        "nvidia/nemotron-3.5-lightning:free",
        "Nemotron 3.5 Lightning (free, Kilo)",
        1_000_000,
        true,
    ),
];

fn kilo_builtin_metadata(model_id: &str) -> Option<(&'static str, u64, bool)> {
    let slug = model_id.strip_prefix("kilo/").unwrap_or(model_id);
    KILO_BUILTIN_MODELS
        .iter()
        .find(|(id, _, _, _)| *id == slug)
        .map(|(_, name, ctx, reasoning)| (*name, *ctx, *reasoning))
}

/// Returns the built-in keyless Kilo models so fresh installs work offline or
/// before remote `/models` discovery completes.
pub fn builtin_kilo_models(
    api_key: Option<&str>,
    headers: Option<&BTreeMap<String, String>>,
) -> Vec<DiscoveredModel> {
    let key = api_key
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(str::to_string);
    let hdrs = headers.cloned().unwrap_or_default();
    KILO_BUILTIN_MODELS
        .iter()
        .map(|(slug, name, ctx, reasoning)| DiscoveredModel {
            id: format!("kilo/{slug}"),
            name: (*name).to_string(),
            base_url: KILO_GATEWAY_BASE_URL.to_string(),
            api_key: key.clone(),
            headers: hdrs.clone(),
            context_window_tokens: Some(*ctx),
            reasoning: *reasoning,
            reasoning_efforts: Vec::new(),
            vision: Some(slug.contains("-vl")),
        })
        .collect()
}

/// A zero-cost chat model exposed by OpenCode's public inference catalog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredModel {
    pub id: String,
    pub name: String,
    pub base_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// Context window reported by the provider catalog, when available.
    pub context_window_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reasoning: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasoning_efforts: Vec<String>,
    /// Image input support published by the catalog, when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision: Option<bool>,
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
    #[serde(default)]
    modalities: Option<Modalities>,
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
            let meta = crate::model_registry::lookup_model_metadata(&id);
            let reasoning = meta.as_ref().is_some_and(|m| m.reasoning);
            let reasoning_efforts = meta
                .as_ref()
                .map_or_else(Vec::new, |m| m.reasoning_efforts.clone());
            let context_window_tokens = model
                .limit
                .and_then(|limit| limit.context)
                .or_else(|| meta.as_ref().and_then(|m| m.context_window_tokens));
            let vision = model
                .modalities
                .as_ref()
                .and_then(Modalities::accepts_images)
                .or_else(|| meta.as_ref().and_then(|m| m.vision));

            Some(DiscoveredModel {
                id,
                name,
                base_url: OPENCODE_CHAT_BASE_URL.to_string(),
                api_key: None,
                headers: BTreeMap::new(),
                context_window_tokens,
                reasoning,
                reasoning_efforts,
                vision,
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

#[derive(Deserialize)]
struct WirellmProviderEntry {
    name: String,
    #[serde(default = "default_enabled")]
    enabled: bool,
    #[serde(default)]
    models: Vec<String>,
}

fn default_enabled() -> bool {
    true
}

#[derive(Deserialize)]
struct OpenAiModelList {
    data: Vec<OpenAiModelEntry>,
}

#[derive(Deserialize)]
struct OpenAiModelEntry {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    capabilities: Option<OpenAiModelCapabilities>,
    #[serde(default)]
    limit: Option<OpenAiModelLimit>,
    #[serde(default)]
    modalities: Option<Modalities>,
    #[serde(default)]
    input_modalities: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct OpenAiModelCapabilities {
    #[serde(default)]
    reasoning: Option<ReasoningField>,
    #[serde(default)]
    reasoning_efforts: Vec<String>,
    #[serde(default)]
    reasoning_options: Vec<OpenAiReasoningOption>,
    #[serde(default)]
    vision: Option<bool>,
}

#[derive(Deserialize, Debug)]
#[serde(untagged)]
enum ReasoningField {
    Bool(bool),
    Structured(ReasoningDetails),
}

#[derive(Deserialize, Debug, Default)]
struct ReasoningDetails {
    #[serde(default)]
    supported: Option<bool>,
    #[serde(default)]
    effort: Vec<Option<String>>,
    #[serde(default)]
    efforts: Vec<Option<String>>,
    #[serde(default)]
    toggle: Option<bool>,
}

#[derive(Deserialize)]
struct OpenAiReasoningOption {
    #[serde(rename = "type")]
    option_type: Option<String>,
    #[serde(default)]
    values: Vec<Option<String>>,
}

#[derive(Deserialize)]
struct OpenAiModelLimit {
    #[serde(default)]
    context: Option<u64>,
}

/// Derive a human-readable display name for a model slug.
pub fn friendly_name_for_model(model_id: &str) -> String {
    if let Some(meta) = crate::model_registry::lookup_model_metadata(model_id) {
        if let Some(display) = meta.display_name {
            return display;
        }
    }
    let suffix = model_id
        .split_once('/')
        .map_or(model_id, |(_, slug)| slug)
        .trim();
    match suffix {
        "big-pickle" => "Big Pickle (Free)".to_string(),
        "deepseek-v4.1-flash-free" => "DeepSeek V4.1 Flash Free".to_string(),
        "beam-free" => "Beam Free".to_string(),
        "flint-40b-free" => "Flint 40B Free".to_string(),
        "glm-5.3-flash-free" => "GLM 5.3 Flash Free".to_string(),
        "mimo-v2.6-flash-free" => "MIMO V2.6 Flash Free".to_string(),
        "nemotron-3.5-lightning-free" => "Nemotron 3.5 Lightning Free".to_string(),
        "nemotron-3.5-super-vl-free" => "Nemotron 3.5 Super VL Free".to_string(),
        "pulse-alpha-free" => "Pulse Alpha Free".to_string(),
        _ => suffix
            .split('-')
            .map(|segment| {
                let mut c = segment.chars();
                match c.next() {
                    None => String::new(),
                    Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// Returns the known context window size in tokens for a model identifier, if known.
pub fn context_window_for_model(model_id: &str) -> Option<u64> {
    if let Some(meta) = crate::model_registry::lookup_model_metadata(model_id) {
        if let Some(ctx) = meta.context_window_tokens {
            return Some(ctx);
        }
    }
    let norm = model_id
        .trim()
        .split_once('/')
        .map_or(model_id.trim(), |(_, slug)| slug);
    match norm {
        "big-pickle"
        | "deepseek-v4.1-flash-free"
        | "glm-5.3-flash-free"
        | "mimo-v2.6-flash-free"
        | "pulse-alpha-free" => Some(200_000),
        "flint-40b-free" | "nemotron-3.5-lightning-free" => Some(262_144),
        "beam-free" | "nemotron-3.5-super-vl-free" => Some(1_048_576),
        "nvidia/nemotron-3.5-super-vl:free" | "nvidia/nemotron-3.5-lightning:free" => {
            Some(1_000_000)
        }
        _ => None,
    }
}

/// Autodiscover models from a configured gateway/provider endpoint.
///
/// When `base_url` points at a WireLLM gateway (e.g. `http://127.0.0.1:8765/v1`)
/// and `provider_name` names a specific WireLLM provider (such as `opencode-free`),
/// this queries `{root}/api/providers` first to return that provider's exact model
/// list. Otherwise it falls back to standard OpenAI `GET {base_url}/models`.
pub async fn discover_gateway_provider_models(
    provider_name: &str,
    base_url: &str,
    api_key: Option<&str>,
    headers: Option<&BTreeMap<String, String>>,
) -> Result<Vec<DiscoveredModel>, ProviderError> {
    let provider_name = provider_name.trim();
    let normalized_base = base_url.trim().trim_end_matches('/');
    if provider_name.is_empty() || normalized_base.is_empty() {
        return Ok(Vec::new());
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()?;

    let root = normalized_base
        .strip_suffix("/v1")
        .unwrap_or(normalized_base);
    if provider_name != "wirellm" && provider_name != "kilo" {
        let providers_url = format!("{root}/api/providers");
        let mut req = client.get(&providers_url);
        if let Some(key) = api_key.map(str::trim).filter(|k| !k.is_empty()) {
            req = req.bearer_auth(key);
        }
        if let Some(hdrs) = headers {
            for (k, v) in hdrs {
                req = req.header(k, v);
            }
        }
        if let Ok(resp) = req.send().await {
            if resp.status().is_success() {
                if let Ok(entries) = resp.json::<Vec<WirellmProviderEntry>>().await {
                    if let Some(found) = entries
                        .into_iter()
                        .find(|entry| entry.enabled && entry.name == provider_name)
                    {
                        let discovered: Vec<DiscoveredModel> = found
                            .models
                            .into_iter()
                            .filter(|m| !m.trim().is_empty())
                            .map(|model_id| {
                                let meta = crate::model_registry::lookup_model_metadata(&model_id);
                                let name = meta
                                    .as_ref()
                                    .and_then(|m| m.display_name.clone())
                                    .unwrap_or_else(|| friendly_name_for_model(&model_id));
                                let context_window_tokens = meta
                                    .as_ref()
                                    .and_then(|m| m.context_window_tokens)
                                    .or_else(|| context_window_for_model(&model_id));
                                let reasoning = meta.as_ref().is_some_and(|m| m.reasoning);
                                let reasoning_efforts = meta
                                    .as_ref()
                                    .map_or_else(Vec::new, |m| m.reasoning_efforts.clone());

                                DiscoveredModel {
                                    id: format!("{provider_name}/{model_id}"),
                                    name,
                                    base_url: normalized_base.to_string(),
                                    api_key: api_key.map(str::to_string),
                                    headers: headers.cloned().unwrap_or_default(),
                                    context_window_tokens,
                                    reasoning,
                                    reasoning_efforts,
                                    vision: meta.as_ref().and_then(|m| m.vision),
                                }
                            })
                            .collect();
                        if !discovered.is_empty() {
                            return Ok(discovered);
                        }
                    }
                }
            }
        }
    }

    let models_url = format!("{normalized_base}/models");
    let mut req = client.get(&models_url);
    if let Some(key) = api_key.map(str::trim).filter(|k| !k.is_empty()) {
        req = req.bearer_auth(key);
    }
    if let Some(hdrs) = headers {
        for (k, v) in hdrs {
            req = req.header(k, v);
        }
    }
    let resp = req.send().await?.error_for_status()?;
    let list: OpenAiModelList = resp.json().await?;
    Ok(list
        .data
        .into_iter()
        .filter(|entry| !entry.id.trim().is_empty())
        .map(|entry| {
            let model_id = entry.id;
            let meta = crate::model_registry::lookup_model_metadata(&model_id);
            let vision = entry
                .capabilities
                .as_ref()
                .and_then(|caps| caps.vision)
                .or_else(|| entry.modalities.as_ref().and_then(Modalities::accepts_images))
                .or_else(|| {
                    entry
                        .input_modalities
                        .as_ref()
                        .map(|input| input.iter().any(|kind| kind.eq_ignore_ascii_case("image")))
                })
                .or_else(|| meta.as_ref().and_then(|m| m.vision));
            let kilo_meta = if provider_name == "kilo" {
                kilo_builtin_metadata(&model_id)
            } else {
                None
            };
            let name = kilo_meta
                .map(|(n, _, _)| n.to_string())
                .or_else(|| entry.name.filter(|n| !n.trim().is_empty()))
                .or_else(|| meta.as_ref().and_then(|m| m.display_name.clone()))
                .unwrap_or_else(|| friendly_name_for_model(&model_id));
            let context_window_tokens = kilo_meta
                .map(|(_, ctx, _)| ctx)
                .or_else(|| entry.limit.and_then(|l| l.context))
                .or_else(|| meta.as_ref().and_then(|m| m.context_window_tokens))
                .or_else(|| context_window_for_model(&model_id));

            let (reasoning, reasoning_efforts) = if let Some(caps) = entry.capabilities {
                let mut efforts = caps.reasoning_efforts;
                for opt in caps.reasoning_options {
                    if opt.option_type.as_deref() == Some("effort") || opt.option_type.is_none() {
                        for val in opt.values.into_iter().flatten() {
                            let trimmed = val.trim();
                            if !trimmed.is_empty() && !efforts.contains(&trimmed.to_string()) {
                                efforts.push(trimmed.to_string());
                            }
                        }
                    }
                }
                let reasoning_from_field = match caps.reasoning {
                    Some(ReasoningField::Bool(b)) => b,
                    Some(ReasoningField::Structured(details)) => {
                        for val in details.effort.into_iter().chain(details.efforts).flatten() {
                            let trimmed = val.trim();
                            if !trimmed.is_empty() && !efforts.contains(&trimmed.to_string()) {
                                efforts.push(trimmed.to_string());
                            }
                        }
                        details.supported.unwrap_or(true) || details.toggle.unwrap_or(false)
                    }
                    None => false,
                };
                if efforts.is_empty() {
                    if let Some(ref m) = meta {
                        efforts.extend(m.reasoning_efforts.clone());
                    }
                }
                crate::model_registry::sort_reasoning_efforts(&mut efforts);
                let reasoning = reasoning_from_field
                    || !efforts.is_empty()
                    || meta.as_ref().is_some_and(|m| m.reasoning);
                (reasoning, efforts)
            } else if let Some(ref m) = meta {
                (m.reasoning, m.reasoning_efforts.clone())
            } else {
                (false, Vec::new())
            };

            let reasoning = reasoning || kilo_meta.is_some_and(|(_, _, r)| r);

            DiscoveredModel {
                id: format!("{provider_name}/{model_id}"),
                name,
                base_url: normalized_base.to_string(),
                api_key: api_key.map(str::to_string),
                headers: headers.cloned().unwrap_or_default(),
                context_window_tokens,
                reasoning,
                reasoning_efforts,
                vision,
            }
        })
        .collect())
}

#[cfg(test)]
#[path = "model_catalog_tests.rs"]
mod tests;
