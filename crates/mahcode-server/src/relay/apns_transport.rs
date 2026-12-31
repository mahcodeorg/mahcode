//! The HTTP/2 client of APNs.
//!
//! APNs speaks HTTP/2 only. This client is the one place that offers it, so
//! that every other request of the program stays on the HTTP version it had.

use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt as _, Full, Limited};
use hyper::Request;
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::{TokioExecutor, TokioTimer};
use rustls::pki_types::CertificateDer;
use rustls::{ClientConfig, RootCertStore};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// For a whole exchange, the TLS handshake and the answer's body included.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const PING_EVERY: Duration = Duration::from_secs(60);
const PING_TIMEOUT: Duration = Duration::from_secs(10);
/// Apple's answers are a line of JSON.
const MAX_REPLY: usize = 4096;

pub(crate) struct Reply {
    pub status: u16,
    /// Empty when the answer was longer than any real one.
    pub body: Vec<u8>,
}

pub(crate) struct ApnsTransport {
    client: Client<HttpsConnector<HttpConnector>, Full<Bytes>>,
}

impl ApnsTransport {
    /// `extra_roots` are trusted next to the public ones.
    pub(crate) fn new(extra_roots: Vec<CertificateDer<'static>>) -> Result<Self, String> {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        for certificate in extra_roots {
            roots.add(certificate).map_err(|e| e.to_string())?;
        }
        let provider = rustls::crypto::ring::default_provider();
        let tls = ClientConfig::builder_with_provider(provider.into())
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let mut tcp = HttpConnector::new();
        tcp.enforce_http(false);
        tcp.set_connect_timeout(Some(CONNECT_TIMEOUT));
        let connector = HttpsConnectorBuilder::new()
            .with_tls_config(tls)
            .https_only()
            .enable_http2()
            .wrap_connector(tcp);
        let client = Client::builder(TokioExecutor::new())
            .timer(TokioTimer::new())
            .http2_only(true)
            .http2_keep_alive_interval(PING_EVERY)
            .http2_keep_alive_timeout(PING_TIMEOUT)
            .http2_keep_alive_while_idle(true)
            .build(connector);
        Ok(Self { client })
    }

    /// `Err` names what failed, never the URL: it holds the device token.
    pub(crate) async fn post(&self, request: Request<Full<Bytes>>) -> Result<Reply, &'static str> {
        tokio::time::timeout(REQUEST_TIMEOUT, async {
            let response = self.client.request(request).await.map_err(|error| {
                if error.is_connect() {
                    "connect"
                } else {
                    "request"
                }
            })?;
            let status = response.status().as_u16();
            let body = Limited::new(response.into_body(), MAX_REPLY)
                .collect()
                .await
                .map(|body| body.to_bytes().to_vec())
                .unwrap_or_default();
            Ok(Reply { status, body })
        })
        .await
        .map_err(|_| "timeout")?
    }
}

#[cfg(test)]
#[path = "apns_transport_tests.rs"]
mod apns_transport_tests;
