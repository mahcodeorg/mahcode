//! Dynamic model metadata registry and capability discovery.
//!
//! Loads model metadata from local cache files (`~/.cache/mahcode/models.json`,
//! `~/.cache/opencode/models.json`) or remote (`https://models.opencode.ai/api.json`),
//! providing provider-agnostic, zero-hardcoding capability discovery (reasoning support,
//! reasoning effort options, context limits, display names).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::ProviderError;

const OPENCODE_MODELS_REGISTRY_URL: &str = "https://models.opencode.ai/api.json";

/// Discovered or cached metadata for an LLM.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelMetadata {
    pub reasoning: bool,
    pub reasoning_efforts: Vec<String>,
    pub context_window_tokens: Option<u64>,
    /// Largest output the model accepts, when the catalog says so.
    #[serde(default)]
    pub max_output_tokens: Option<u64>,
    pub display_name: Option<String>,
    /// Whether the model accepts image input, when the catalog says so.
    #[serde(default)]
    pub vision: Option<bool>,
}

impl ModelMetadata {
    /// Merge information from another entry, preferring populated fields.
    pub fn merge(&mut self, other: &ModelMetadata) {
        if !self.reasoning && other.reasoning {
            self.reasoning = true;
        }
        for effort in &other.reasoning_efforts {
            if !self.reasoning_efforts.contains(effort) {
                self.reasoning_efforts.push(effort.clone());
            }
        }
        sort_reasoning_efforts(&mut self.reasoning_efforts);
        if self.context_window_tokens.is_none() {
            self.context_window_tokens = other.context_window_tokens;
        }
        // Entries can disagree between providers; the smaller limit is safe.
        self.max_output_tokens = match (self.max_output_tokens, other.max_output_tokens) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if self.display_name.is_none() {
            self.display_name = other.display_name.clone();
        }
        if self.vision.is_none() {
            self.vision = other.vision;
        }
    }
}

/// Predictable canonical ordering for reasoning efforts.
pub fn sort_reasoning_efforts(efforts: &mut [String]) {
    fn effort_rank(e: &str) -> usize {
        match e.to_ascii_lowercase().as_str() {
            "none" => 0,
            "low" => 1,
            "medium" => 2,
            "high" => 3,
            "xhigh" => 4,
            "max" => 5,
            _ => 10,
        }
    }
    efforts.sort_by(|a, b| {
        let rank_a = effort_rank(a);
        let rank_b = effort_rank(b);
        rank_a.cmp(&rank_b).then_with(|| a.cmp(b))
    });
}

#[derive(Deserialize)]
struct RawProviderEntry {
    #[serde(default)]
    models: BTreeMap<String, RawModelEntry>,
}

#[derive(Deserialize)]
struct RawModelEntry {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    reasoning: Option<bool>,
    #[serde(default)]
    reasoning_options: Vec<RawReasoningOption>,
    #[serde(default)]
    limit: Option<RawModelLimit>,
    #[serde(default)]
    canonical_model_id: Option<String>,
    #[serde(default)]
    modalities: Option<Modalities>,
}

/// models.dev-style `modalities` block: `{"input": ["text", "image"], ...}`.
#[derive(Deserialize)]
pub(crate) struct Modalities {
    #[serde(default)]
    input: Option<Vec<String>>,
}

impl Modalities {
    /// `Some(true)` when the input list contains `"image"`, `None` when the
    /// catalog does not publish an input list.
    pub(crate) fn accepts_images(&self) -> Option<bool> {
        self.input
            .as_ref()
            .map(|input| input.iter().any(|kind| kind.eq_ignore_ascii_case("image")))
    }
}

#[derive(Deserialize)]
struct RawReasoningOption {
    #[serde(rename = "type")]
    option_type: Option<String>,
    #[serde(default)]
    values: Vec<Option<String>>,
}

#[derive(Deserialize)]
struct RawModelLimit {
    #[serde(default)]
    context: Option<u64>,
    #[serde(default)]
    output: Option<u64>,
}

impl RawModelEntry {
    fn to_metadata(&self) -> ModelMetadata {
        let mut reasoning_efforts = Vec::new();
        for opt in &self.reasoning_options {
            if opt.option_type.as_deref() == Some("effort") || opt.option_type.is_none() {
                for val in opt.values.iter().flatten() {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() && !reasoning_efforts.contains(&trimmed.to_string()) {
                        reasoning_efforts.push(trimmed.to_string());
                    }
                }
            }
        }
        let reasoning = self.reasoning.unwrap_or(false) || !reasoning_efforts.is_empty();
        sort_reasoning_efforts(&mut reasoning_efforts);
        ModelMetadata {
            reasoning,
            reasoning_efforts,
            context_window_tokens: self.limit.as_ref().and_then(|l| l.context),
            max_output_tokens: self.limit.as_ref().and_then(|l| l.output).filter(|&o| o > 0),
            display_name: self.name.clone().filter(|s| !s.trim().is_empty()),
            vision: self.modalities.as_ref().and_then(Modalities::accepts_images),
        }
    }
}

/// In-memory indexed model registry.
#[derive(Clone, Debug, Default)]
pub struct ModelRegistry {
    index: HashMap<String, ModelMetadata>,
}

impl ModelRegistry {
    /// Construct a new empty registry.
    pub fn new() -> Self {
        Self {
            index: HashMap::new(),
        }
    }

    /// Load registry from JSON string.
    pub fn from_json_str(json_str: &str) -> Result<Self, serde_json::Error> {
        let raw_map: HashMap<String, RawProviderEntry> = serde_json::from_str(json_str)?;
        let mut registry = Self::new();
        for (provider_key, provider_entry) in raw_map {
            for (model_key, model_entry) in provider_entry.models {
                let metadata = model_entry.to_metadata();
                registry.insert_entry(&provider_key, &model_key, &model_entry, metadata);
            }
        }
        Ok(registry)
    }

    /// Insert a model entry with indexing across keys.
    fn insert_entry(
        &mut self,
        provider_key: &str,
        model_key: &str,
        raw: &RawModelEntry,
        metadata: ModelMetadata,
    ) {
        let mut keys_to_index = Vec::new();
        keys_to_index.push(model_key.to_string());
        keys_to_index.push(format!("{provider_key}/{model_key}"));
        if let Some(id) = &raw.id {
            keys_to_index.push(id.clone());
            keys_to_index.push(format!("{provider_key}/{id}"));
        }
        if let Some(canonical) = &raw.canonical_model_id {
            keys_to_index.push(canonical.clone());
        }

        let mut all_variations = Vec::new();
        for key in keys_to_index {
            let trimmed = key.trim();
            if trimmed.is_empty() {
                continue;
            }
            all_variations.push(trimmed.to_string());
            all_variations.push(trimmed.to_ascii_lowercase());
            if let Some((_, slug)) = trimmed.split_once('/') {
                all_variations.push(slug.to_string());
                all_variations.push(slug.to_ascii_lowercase());
                if let Some(last) = slug.rsplit('/').next() {
                    all_variations.push(last.to_string());
                    all_variations.push(last.to_ascii_lowercase());
                }
            }
        }

        for var in all_variations {
            self.index
                .entry(var)
                .and_modify(|existing| existing.merge(&metadata))
                .or_insert_with(|| metadata.clone());
        }
    }

    /// Look up model metadata matching `model_id`.
    pub fn lookup(&self, model_id: &str) -> Option<ModelMetadata> {
        for candidate in candidate_lookup_keys(model_id) {
            if let Some(found) = self.index.get(&candidate) {
                return Some(found.clone());
            }
        }
        None
    }

    /// Load registry from disk cache, falling back to empty.
    pub fn load_from_disk_or_default() -> Self {
        for path in local_cache_paths() {
            if path.exists() {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    if let Ok(registry) = Self::from_json_str(&content) {
                        return registry;
                    }
                }
            }
        }
        Self::new()
    }
}

/// Returns `true` when `s` is a recognized reasoning-effort suffix.
pub fn is_known_effort_suffix(s: &str) -> bool {
    matches!(
        s.trim().to_ascii_lowercase().as_str(),
        "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
    )
}

/// Strip reasoning variant or effort suffix from a model identifier.
pub fn strip_effort_suffix(s: &str) -> &str {
    let trimmed = s.trim();
    if let Some((base, _)) = trimmed.split_once('#') {
        return base.trim();
    }
    if let Some((base, suffix)) = trimmed.rsplit_once(':')
        && is_known_effort_suffix(suffix)
    {
        return base.trim();
    }
    for suffix in &[
        "-high",
        "-low",
        "-medium",
        "-xhigh",
        "-max",
        "-none",
        "-thinking",
        "-reasoning",
    ] {
        if let Some(base) = trimmed.strip_suffix(suffix) {
            return base.trim();
        }
    }
    trimmed
}

/// Generate candidate keys for looking up `model_id` in the registry.
pub fn candidate_lookup_keys(model_id: &str) -> Vec<String> {
    let mut candidates = Vec::new();
    let trimmed = model_id.trim();
    if trimmed.is_empty() {
        return candidates;
    }

    candidates.push(trimmed.to_string());

    let without_effort = strip_effort_suffix(trimmed);
    if without_effort != trimmed {
        candidates.push(without_effort.to_string());
    }

    if let Some((_, slug)) = trimmed.split_once('/') {
        candidates.push(slug.to_string());
        let slug_without_effort = strip_effort_suffix(slug);
        if slug_without_effort != slug {
            candidates.push(slug_without_effort.to_string());
        }
    }

    if let Some((_, slug)) = without_effort.split_once('/') {
        candidates.push(slug.to_string());
    }

    let mut suffix_stripped = Vec::new();
    for c in &candidates {
        for suffix in &[
            "-high",
            "-low",
            "-medium",
            "-xhigh",
            "-max",
            "-none",
            "-thinking",
            "-reasoning",
        ] {
            if let Some(stripped) = c.strip_suffix(suffix) {
                suffix_stripped.push(stripped.to_string());
                if let Some((_, slug)) = stripped.split_once('/') {
                    suffix_stripped.push(slug.to_string());
                }
            }
        }
    }
    candidates.extend(suffix_stripped);

    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for c in candidates {
        let lower = c.to_ascii_lowercase();
        if seen.insert(c.clone()) {
            result.push(c);
        }
        if seen.insert(lower.clone()) {
            result.push(lower);
        }
    }
    result
}

/// Candidate local paths on disk for model registry cache.
pub fn local_cache_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(cache) = mahcode_core::platform::cache_dir() {
        paths.push(cache.join("models.json"));
    }
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        let mahcode = xdg.join("mahcode").join("models.json");
        if !paths.contains(&mahcode) {
            paths.push(mahcode);
        }
        paths.push(xdg.join("opencode").join("models.json"));
    }
    if let Some(home) = mahcode_core::platform::home_dir() {
        let mahcode = home.join(".cache").join("mahcode").join("models.json");
        if !paths.contains(&mahcode) {
            paths.push(mahcode);
        }
        paths.push(home.join(".cache").join("opencode").join("models.json"));
    }
    paths
}

/// Primary path for writing refreshed cache file.
pub fn primary_cache_write_path() -> PathBuf {
    mahcode_core::platform::cache_dir()
        .unwrap_or_else(|| std::env::temp_dir().join("mahcode"))
        .join("models.json")
}

static REGISTRY: OnceLock<RwLock<ModelRegistry>> = OnceLock::new();

fn global_registry() -> &'static RwLock<ModelRegistry> {
    REGISTRY.get_or_init(|| {
        let registry = ModelRegistry::load_from_disk_or_default();
        RwLock::new(registry)
    })
}

/// Look up model metadata dynamically without hardcoding model names.
pub fn lookup_model_metadata(model_id: &str) -> Option<ModelMetadata> {
    let reg = global_registry().read().ok()?;
    reg.lookup(model_id)
}

/// Fetch model registry from remote `https://models.opencode.ai/api.json`,
/// persist to local cache, and update in-memory registry.
pub async fn fetch_and_cache_model_registry() -> Result<(), ProviderError> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()?;
    let resp = client
        .get(OPENCODE_MODELS_REGISTRY_URL)
        .header(reqwest::header::USER_AGENT, "mahcode-model-registry")
        .send()
        .await?
        .error_for_status()?;
    let text = resp.text().await?;
    let registry = ModelRegistry::from_json_str(&text)?;

    let path = primary_cache_write_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, text.as_bytes());

    if let Ok(mut lock) = global_registry().write() {
        *lock = registry;
    }
    Ok(())
}

/// Internal helper for test harnesses to inject a registry.
#[doc(hidden)]
pub fn set_global_registry_for_test(registry: ModelRegistry) {
    if let Ok(mut lock) = global_registry().write() {
        *lock = registry;
    }
}

/// Serializes tests that swap the process-wide registry: they run in
/// parallel threads and would otherwise read each other's registry.
#[cfg(test)]
pub(crate) static TEST_REGISTRY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
#[path = "model_registry_tests.rs"]
mod tests;
