//! Middleware de sécurité : origine, CSRF, taille du corps, en-têtes HTTP.
use crate::auth::{
    constant_time_equals, cookie_value, header_str, origin_is_allowed, request_origin, resolve_session_conn,
    CSRF_HEADER, SESSION_COOKIE,
};
use crate::error::ApiError;
use crate::state::SharedState;
use axum::extract::{Request, State};
use axum::http::{header, HeaderName, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

pub const CSP_POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' ws: wss:; \
worker-src 'self' blob:; frame-ancestors 'none'; base-uri 'self'; form-action 'self'";

pub async fn security_middleware(State(state): State<SharedState>, request: Request, next: Next) -> Response {
    let settings = state.settings.clone();
    let path = request.uri().path().to_string();
    let method = request.method().clone();

    if path.starts_with("/api/") && !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS) {
        let origin = request_origin(request.headers());
        let host = header_str(request.headers(), "host");
        if !origin_is_allowed(origin.as_deref(), host.as_deref(), &settings.cors_origins()) {
            return ApiError::new(StatusCode::FORBIDDEN, "Origine non autorisée.").into_response();
        }
        if path != "/api/auth/login" {
            if let Some(token) = cookie_value(request.headers(), SESSION_COOKIE) {
                if let Ok(conn) = state.db.connect() {
                    if let Ok(Some(ctx)) = resolve_session_conn(&conn, &settings, &token) {
                        let provided = header_str(request.headers(), CSRF_HEADER);
                        if !constant_time_equals(Some(&ctx.csrf_token), provided.as_deref()) {
                            return ApiError::new(StatusCode::FORBIDDEN, "Jeton CSRF manquant ou invalide.")
                                .into_response();
                        }
                    }
                }
            }
        }
    }

    if let Some(len) = header_str(request.headers(), "content-length") {
        if let Ok(n) = len.trim().parse::<u64>() {
            if n > (settings.max_body_mb as u64) * 1024 * 1024 {
                return ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "Requête trop volumineuse.").into_response();
            }
        }
    }

    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(HeaderName::from_static("x-content-type-options"), HeaderValue::from_static("nosniff"));
    headers.insert(HeaderName::from_static("x-frame-options"), HeaderValue::from_static("DENY"));
    headers.insert(HeaderName::from_static("referrer-policy"), HeaderValue::from_static("no-referrer"));
    headers.insert(
        HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    headers.insert(HeaderName::from_static("content-security-policy"), HeaderValue::from_static(CSP_POLICY));
    headers.insert(HeaderName::from_static("cross-origin-opener-policy"), HeaderValue::from_static("same-origin"));
    if settings.cookie_secure_effective() {
        headers.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
    }
    response
}
