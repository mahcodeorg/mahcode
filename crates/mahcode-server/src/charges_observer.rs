//! Per-step charge recording for dollar-pool providers (OpenCode Go).
//!
//! The runner's message observer fires for every completed message. When an
//! assistant message reports a positive `allowance` (dollar-pool charge) and
//! the session's model routes to a registered pool provider, one ledger row is
//! recorded for that model. Percentages-only providers record nothing here.

use std::sync::Arc;

use mahcode_core::{Message, Role, SessionId};

use crate::db::Database;

/// Providers whose usage carries dollar-pool allowances (nano-dollar charges)
/// and therefore must be metered locally. `""` matches the bare model form.
const CHARGE_PROVIDERS: &[&str] = &["opencode-go", "opencode-free"];

/// True when `model_id` (`provider/model`) routes to a pool-billed provider.
pub fn is_charge_provider(model_id: &str) -> bool {
    model_id
        .split_once('/')
        .is_some_and(|(provider, _)| CHARGE_PROVIDERS.contains(&provider))
}

/// Build the observer closure for one native turn. `base_model_id` is the
/// session's resolved `provider/model` ID (without effort suffix).
pub(crate) fn charge_observer_for_model(
    db: Arc<Database>,
    session_id: SessionId,
    base_model_id: String,
) -> Arc<dyn Fn(&Message) + Send + Sync> {
    if !is_charge_provider(&base_model_id) {
        return Arc::new(|_: &Message| ());
    }
    Arc::new(move |message: &Message| {
        record_charge(&db, session_id, &base_model_id, message);
    })
}

/// Record one ledger row for a step that reported a positive allowance.
fn record_charge(db: &Database, session_id: SessionId, model_id: &str, message: &Message) {
    if message.role != Role::Assistant {
        return;
    }
    let Some(usage) = message.token_usage else {
        return;
    };
    if usage.cost_nanos == 0 {
        return;
    }
    if let Err(error) =
        db.insert_charge(
            Some(&session_id.0.to_string()),
            provider_of(model_id),
            model_id,
            usage.cost_nanos as i64,
            usage.list_cost_nanos as i64,
        )
    {
        tracing::warn!(
            %session_id,
            model = %model_id,
            %error,
            "failed to record provider charge"
        );
    }
}

/// Extract the `provider` segment of `provider/model`, falling back to the
/// whole ID when there is no separator.
fn provider_of(model_id: &str) -> &str {
    model_id.split_once('/').map_or(model_id, |(p, _)| p)
}

#[cfg(test)]
#[path = "charges_observer_tests.rs"]
mod charges_observer_tests;
