//! Bearer-token middleware for the versioned API and remote listener.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

use crate::cors::{self, AllowedOrigins};

#[derive(Clone)]
pub(crate) struct ApiAuth {
    token: Option<String>,
    protect_all_api: bool,
    allowed_origins: AllowedOrigins,
}

impl ApiAuth {
    pub(crate) fn new(
        token: Option<String>,
        protect_all_api: bool,
        allowed_origins: AllowedOrigins,
    ) -> Self {
        Self {
            token: token.filter(|token| !token.trim().is_empty()),
            protect_all_api,
            allowed_origins,
        }
    }
}

#[derive(Serialize)]
struct UnauthorizedBody {
    error: &'static str,
    message: &'static str,
}

/// Require the configured bearer token on protected API routes and apply the
/// cross-origin policy.
///
/// Requests from an origin in [`AllowedOrigins`] get CORS headers, and their
/// preflights are answered without credentials. Such cross-origin requests
/// must carry the bearer token on **every** `/api/*` route whenever a token is
/// configured: the loopback exemption for legacy routes exists for the
/// same-origin TUI/Web UI, and an allowlisted foreign origin should not
/// inherit it once the operator has chosen to require credentials. Without a
/// token (loopback dev setups) allowlisted origins behave like same-origin.
pub(crate) async fn require_bearer(
    axum::extract::State(auth): axum::extract::State<ApiAuth>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let path = request.uri().path();
    if !path.starts_with("/api/") {
        return next.run(request).await;
    }
    let cors_origin = cors::allowlisted_origin(
        &auth.allowed_origins,
        request.headers(),
        auth.token.is_some(),
    )
    .filter(|_| {
        !crate::ws::origin_matches_request(request.headers(), request.uri(), auth.protect_all_api)
    });
    let Some(origin) = cors_origin else {
        return authorize(&auth, request, next, false).await;
    };
    if request.method() == Method::OPTIONS {
        return cors::preflight_response(origin);
    }
    cors::with_allow_origin(authorize(&auth, request, next, true).await, origin)
}

async fn authorize(
    auth: &ApiAuth,
    request: Request<Body>,
    next: Next,
    allowlisted_cross_origin: bool,
) -> Response {
    let path = request.uri().path();
    let protected = path.starts_with("/api/v1/")
        || auth.protect_all_api
        || allowlisted_cross_origin && auth.token.is_some();
    let rejected_origin = !allowlisted_cross_origin
        && (path == "/api/ws" || is_unsafe_method(request.method()))
        && request.headers().contains_key(axum::http::header::ORIGIN)
        && !crate::ws::origin_matches_request(
            request.headers(),
            request.uri(),
            auth.protect_all_api,
        );
    if !protected {
        if rejected_origin {
            return cross_origin_forbidden(
                "cross-origin requests to the local API are not allowed",
            );
        }
        return next.run(request).await;
    }
    if request.method() == Method::OPTIONS {
        return next.run(request).await;
    }
    if rejected_origin {
        return cross_origin_forbidden("cross-origin API requests are not allowed");
    }
    let Some(token) = auth.token.as_deref() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(UnauthorizedBody {
                error: "api_token_required",
                message: "configure MAHCODE_API_TOKEN to enable the protected session API",
            }),
        )
            .into_response();
    };
    if cors::bearer_candidates(&request)
        .iter()
        .any(|candidate| constant_time_eq(candidate.as_bytes(), token.as_bytes()))
    {
        return next.run(request).await;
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

fn cross_origin_forbidden(message: &'static str) -> Response {
    (
        StatusCode::FORBIDDEN,
        axum::Json(UnauthorizedBody {
            error: "cross_origin_request",
            message,
        }),
    )
        .into_response()
}

fn is_unsafe_method(method: &Method) -> bool {
    matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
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
