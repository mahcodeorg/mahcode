//! Bearer-token middleware for the versioned API and remote listener.

use axum::body::Body;
use axum::http::{Request, StatusCode, header::AUTHORIZATION};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

#[derive(Clone)]
pub(crate) struct ApiAuth {
    token: Option<String>,
    protect_all_api: bool,
}

impl ApiAuth {
    pub(crate) fn new(token: Option<String>, protect_all_api: bool) -> Self {
        Self {
            token,
            protect_all_api,
        }
    }
}

#[derive(Serialize)]
struct UnauthorizedBody {
    error: &'static str,
    message: &'static str,
}

/// Require the configured bearer token on every API route.
pub(crate) async fn require_bearer(
    axum::extract::State(auth): axum::extract::State<ApiAuth>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let path = request.uri().path();
    let versioned_api = path.starts_with("/api/v1/");
    if !(versioned_api || auth.protect_all_api && path.starts_with("/api/")) {
        if path.starts_with("/api/")
            && (path == "/api/ws" || is_unsafe_method(request.method()))
            && request.headers().contains_key(axum::http::header::ORIGIN)
            && !crate::ws::origin_matches_request(
                request.headers(),
                request.uri(),
                auth.protect_all_api,
            )
        {
            return (
                StatusCode::FORBIDDEN,
                axum::Json(UnauthorizedBody {
                    error: "cross_origin_request",
                    message: "cross-origin requests to the local API are not allowed",
                }),
            )
                .into_response();
        }
        return next.run(request).await;
    }
    if request.method() == axum::http::Method::OPTIONS {
        return next.run(request).await;
    }
    if (path == "/api/ws" || is_unsafe_method(request.method()))
        && request.headers().contains_key(axum::http::header::ORIGIN)
        && !crate::ws::origin_matches_request(
            request.headers(),
            request.uri(),
            auth.protect_all_api,
        )
    {
        return (
            StatusCode::FORBIDDEN,
            axum::Json(UnauthorizedBody {
                error: "cross_origin_request",
                message: "cross-origin API requests are not allowed",
            }),
        )
            .into_response();
    }
    let supplied = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|header| header.to_str().ok())
        .and_then(|header| header.strip_prefix("Bearer "));
    if let (Some(candidate), Some(token)) = (supplied, auth.token.as_deref())
        && constant_time_eq(candidate.as_bytes(), token.as_bytes())
    {
        return next.run(request).await;
    }
    if auth
        .token
        .as_deref()
        .is_none_or(|token| token.trim().is_empty())
    {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(UnauthorizedBody {
                error: "api_token_required",
                message: "configure MAHCODE_API_TOKEN to enable the protected session API",
            }),
        )
            .into_response();
    }
    (
        StatusCode::UNAUTHORIZED,
        [(axum::http::header::WWW_AUTHENTICATE, "Bearer")],
        axum::Json(UnauthorizedBody {
            error: "unauthorized",
            message: "a valid bearer token is required",
        }),
    )
        .into_response()
}

fn is_unsafe_method(method: &axum::http::Method) -> bool {
    matches!(
        *method,
        axum::http::Method::POST
            | axum::http::Method::PUT
            | axum::http::Method::PATCH
            | axum::http::Method::DELETE
    )
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0_u8, |difference, (left, right)| {
            difference | (left ^ right)
        })
        == 0
}
