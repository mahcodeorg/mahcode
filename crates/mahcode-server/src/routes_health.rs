//! `GET /api/health`.

use axum::{Json, response::IntoResponse};
use serde::Serialize;

#[derive(Serialize)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    /// The daemon's operating system (`linux`, `macos`, `windows`), so a page
    /// on another system knows which paths it takes.
    pub os: String,
}

/// Liveness check returning the daemon version and system.
pub(crate) async fn health() -> impl IntoResponse {
    Json(HealthResponse {
        status: "ok".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
    })
}
