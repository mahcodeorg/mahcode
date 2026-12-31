//! `mahcode relay-server`: the public rendezvous between daemon tunnels and
//! remote clients (design §2–§3). It forwards opaque Noise messages only.

mod apns_transport;
pub mod client;
pub mod config;
pub mod db;
pub mod http;
pub mod hub;
pub mod limits;
pub mod push;
pub mod push_apns;
pub mod push_fcm;
pub mod push_limits;
mod stream_queue;
pub mod tunnel;

use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::HeaderMap;
use axum::routing::{get, post};
use tokio::net::TcpListener;

use crate::auth_throttle::{AuthThrottle, ThrottleConfig};
use crate::client_ip::throttle_key;
pub use config::RelayConfig;

/// Shared state of the relay HTTP server.
#[derive(Clone)]
pub struct RelayState {
    /// Persistent store.
    pub db: Arc<db::RelayDb>,
    /// Live routing.
    pub hub: Arc<hub::Hub>,
    /// Configuration.
    pub config: Arc<RelayConfig>,
    pub(crate) throttle: Arc<AuthThrottle>,
    /// Per-IP client socket counter.
    pub ips: limits::IpCounter,
    /// Push services this relay has keys for.
    pub push: push::PushGateway,
    pub(crate) push_limiter: push_limits::PushLimiter,
}

impl RelayState {
    /// Open `<data_dir>/relay.db` and build the state.
    pub fn open(config: RelayConfig) -> Result<Self, String> {
        std::fs::create_dir_all(&config.data_dir)
            .map_err(|error| format!("cannot create relay data dir: {error}"))?;
        let db = db::RelayDb::open(&config.data_dir.join("relay.db"))
            .map_err(|error| format!("cannot open relay.db: {error}"))?;
        Ok(Self {
            db: Arc::new(db),
            hub: Arc::default(),
            config: Arc::new(config),
            throttle: Arc::new(AuthThrottle::new(ThrottleConfig::default())),
            ips: limits::IpCounter::default(),
            push: push::PushGateway::from_env(),
            push_limiter: Default::default(),
        })
    }

    /// Throttle key of a request (trusted-proxy aware).
    pub(crate) fn client_key(&self, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
        throttle_key(
            self.config
                .trusted_proxies
                .client_ip(Some(peer.ip()), headers),
        )
    }
}

/// Build the relay router.
pub fn relay_router(state: RelayState) -> Router {
    Router::new()
        .route("/healthz", get(http::healthz))
        .route("/v1/machines", post(http::register_machine))
        .route(
            "/v1/push",
            get(push::capabilities_handler)
                .post(push::push_handler)
                .layer(DefaultBodyLimit::max(push::MAX_PUSH_BODY)),
        )
        .route("/v1/tunnel", get(tunnel::tunnel_handler))
        .route("/v1/connect/{machine_id}", get(client::connect_handler))
        .route("/v1/pair/{machine_id}", get(client::pair_handler))
        .with_state(state)
}

/// Serve the relay on `listener` until `shutdown` resolves.
pub async fn serve_relay(
    listener: TcpListener,
    state: RelayState,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(
        listener,
        relay_router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown)
    .await
}

/// Entry point of `mahcode relay-server`.
pub async fn run_relay_server(
    host: &str,
    port: u16,
    data_dir: std::path::PathBuf,
) -> Result<(), String> {
    let config = RelayConfig::from_env(data_dir)?;
    let state = RelayState::open(config)?;
    let address = match host.parse::<IpAddr>() {
        Ok(IpAddr::V6(ip)) => SocketAddr::from((ip, port)),
        Ok(IpAddr::V4(ip)) => SocketAddr::from((ip, port)),
        Err(_) => return Err(format!("invalid relay host '{host}'")),
    };
    let listener = TcpListener::bind(address)
        .await
        .map_err(|error| format!("cannot bind {address}: {error}"))?;
    tracing::info!(%address, "mahcode relay listening");
    serve_relay(listener, state, crate::daemon::wait_for_shutdown_signal())
        .await
        .map_err(|error| error.to_string())
}

/// Requested WebSocket subprotocols (all `Sec-WebSocket-Protocol` values).
pub(crate) fn offered_protocols(headers: &HeaderMap) -> Vec<String> {
    headers
        .get_all(axum::http::header::SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .collect()
}

#[cfg(test)]
#[path = "relay_tests.rs"]
mod relay_tests;

#[cfg(test)]
#[path = "backpressure_tests.rs"]
mod backpressure_tests;
