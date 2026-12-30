//! Pure view-model helpers for the Quota and Models & providers settings pages.
//! Mirrors `usageSettingsModel.ts`, `QuotaTab.tsx`, and `modelsGroup.ts`.

use std::collections::{BTreeMap, HashSet};

use super::types::{ModelCatalogItem, QuotaWarmupSettings, UsageProviderItem};
use crate::model::sidebar::types::{UsageMode, UsagePrefs, UsageProviderId};

/// Normalize a provider order list: deduplicate, drop unknown IDs, and append
/// any missing providers in `UsageProviderId::ALL` order.
pub fn normalize_order(order: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(UsageProviderId::ALL.len());
    for raw in order {
        if let Some(id) = UsageProviderId::from_id(raw)
            && seen.insert(id)
        {
            out.push(id.as_str().to_owned());
        }
    }
    for id in UsageProviderId::ALL {
        if seen.insert(id) {
            out.push(id.as_str().to_owned());
        }
    }
    out
}

/// Move a provider up (`-1`) or down (`1`) within `prefs.order`.
pub fn move_provider(prefs: &UsagePrefs, id: &str, delta: isize) -> UsagePrefs {
    let mut order = normalize_order(&prefs.order);
    let Some(idx) = order.iter().position(|item| item == id) else {
        return UsagePrefs {
            order,
            ..prefs.clone()
        };
    };
    let target = idx as isize + delta;
    if target < 0 || (target as usize) >= order.len() {
        return UsagePrefs {
            order,
            ..prefs.clone()
        };
    }
    order.swap(idx, target as usize);
    UsagePrefs {
        order,
        ..prefs.clone()
    }
}

/// Toggle a provider's membership in `prefs.hidden`.
pub fn toggle_hidden(prefs: &UsagePrefs, id: &str) -> UsagePrefs {
    let mut next = prefs.clone();
    if next.hidden.iter().any(|item| item == id) {
        next.hidden.retain(|item| item != id);
    } else {
        next.hidden.push(id.to_owned());
    }
    next
}

/// Set the default usage display mode.
pub fn set_mode(prefs: &UsagePrefs, mode: UsageMode) -> UsagePrefs {
    UsagePrefs {
        mode,
        ..prefs.clone()
    }
}

/// Merge `providers` with `UsageProviderId::ALL` in normalized `order`
/// so missing providers still appear with default labels and `not_configured` status.
pub fn resolve_settings_providers(
    order: &[String],
    providers: &[UsageProviderItem],
) -> Vec<UsageProviderItem> {
    normalize_order(order)
        .into_iter()
        .map(|id| {
            if let Some(found) = providers.iter().find(|p| p.id == id) {
                found.clone()
            } else {
                let label = UsageProviderId::from_id(&id)
                    .map(UsageProviderId::label)
                    .unwrap_or("Unknown")
                    .to_owned();
                UsageProviderItem {
                    id,
                    label,
                    status: "not_configured".to_owned(),
                    ..Default::default()
                }
            }
        })
        .collect()
}

pub fn normalize_model_value(model: Option<&str>) -> Option<String> {
    model.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    })
}

/// True when `model_id` is a selectable Antigravity model for warm-up (`QuotaTab.tsx`).
pub fn is_selectable_warmup_model(model_id: &str) -> bool {
    let lower = model_id.to_ascii_lowercase();
    if !(lower.starts_with("antigravity/") || lower.starts_with("agy/")) {
        return false;
    }
    let Some((_, rest)) = model_id.split_once('/') else {
        return false;
    };
    let slug = rest.trim().to_ascii_lowercase();
    !slug.is_empty() && slug != "default"
}

pub fn is_warmup_dirty(saved: &QuotaWarmupSettings, draft: &QuotaWarmupSettings) -> bool {
    saved.enabled != draft.enabled
        || normalize_model_value(saved.model.as_deref())
            != normalize_model_value(draft.model.as_deref())
}

/// One provider group for the Models & providers page (`modelsGroup.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderGroup<'a> {
    pub provider: &'a str,
    pub models: Vec<&'a ModelCatalogItem>,
    pub configured: usize,
}

pub fn filter_models<'a>(models: &'a [ModelCatalogItem], query: &str) -> Vec<&'a ModelCatalogItem> {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return models.iter().collect();
    }
    models
        .iter()
        .filter(|m| {
            format!("{} {} {}", m.id, m.name, m.provider)
                .to_ascii_lowercase()
                .contains(&needle)
        })
        .collect()
}

pub fn group_models_by_provider<'a>(models: &[&'a ModelCatalogItem]) -> Vec<ProviderGroup<'a>> {
    let mut map: BTreeMap<&'a str, Vec<&'a ModelCatalogItem>> = BTreeMap::new();
    for &m in models {
        map.entry(m.provider.as_str()).or_default().push(m);
    }
    map.into_iter()
        .map(|(provider, mut list)| {
            list.sort_by_key(|a| a.name.to_lowercase());
            let configured = list.iter().filter(|m| m.status == "configured").count();
            ProviderGroup {
                provider,
                models: list,
                configured,
            }
        })
        .collect()
}
