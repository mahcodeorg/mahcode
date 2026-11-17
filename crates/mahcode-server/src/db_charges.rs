//! Charge ledger for dollar-pool providers (OpenCode Go).
//!
//! One row per native model step whose usage reported a positive
//! `allowance` against the provider's plan pool. The OpenCode usage API
//! exposes account-wide percentages only, so per-model monthly spend is
//! metered here by summing `cost_nanos` per model over the monthly window.

use rusqlite::params;

use super::{Database, ServerError};

impl Database {
    /// Record one metered charge. `session_id` is informational (charges are
    /// not tied to a foreign key so model-only spend survives session deletion).
    pub fn insert_charge(
        &self,
        session_id: Option<&str>,
        provider: &str,
        model: &str,
        cost_nanos: i64,
        list_cost_nanos: i64,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO provider_charges
                (session_id, provider, model, cost_nanos, list_cost_nanos, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                session_id,
                provider,
                model,
                cost_nanos,
                list_cost_nanos,
                chrono::Utc::now().timestamp_micros(),
            ],
        )?;
        Ok(())
    }

    /// Sum the pool charges for `provider`/`model` recorded at or after
    /// `since_micros` (epoch microseconds).
    pub fn sum_charges(&self, provider: &str, model: &str, since_micros: i64) -> Result<i64, ServerError> {
        let conn = self.lock();
        conn.query_row(
            "SELECT COALESCE(SUM(cost_nanos), 0) FROM provider_charges
             WHERE provider = ?1 AND model = ?2 AND created_at >= ?3",
            params![provider, model, since_micros],
            |row| row.get(0),
        )
        .map_err(ServerError::from)
    }

    /// Test helper: record a charge with an explicit `created_at` (epoch micros).
    #[cfg(test)]
    pub(crate) fn insert_charge_at(&self, provider: &str, model: &str, cost_nanos: i64, created_at: i64) {
        self.lock()
            .execute(
                "INSERT INTO provider_charges
                    (session_id, provider, model, cost_nanos, list_cost_nanos, created_at)
                 VALUES (NULL, ?1, ?2, ?3, ?3, ?4)",
                params![provider, model, cost_nanos, created_at],
            )
            .expect("insert charge");
    }
}
