//! Routeur HTTP + WebSocket, health-check et service de l'interface compilée (SPA).
pub mod ai;
pub mod app_update;
pub mod apps;
pub mod auth;
pub mod backups;
pub mod files;
pub mod hardware;
pub mod help;
pub mod maintenance;
pub mod minecraft;
pub mod monitoring;
pub mod music;
pub mod network;
pub mod notifications;
pub mod power;
pub mod public;
pub mod services;
pub mod settings;
pub mod system;
pub mod terminal;
pub mod updates;
pub mod users;
pub mod ws;

use crate::db::now_iso;
use crate::error::{ApiError, APP_VERSION};
use crate::middleware::security_middleware;
use crate::state::SharedState;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{header, Method, StatusCode, Uri};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};

pub fn build_router(state: SharedState) -> Router {
    let max_body = state.settings.max_body_mb.saturating_mul(1024 * 1024);
    Router::new()
        .route("/api/health", get(health))
        .merge(auth::router())
        .merge(users::router())
        .merge(settings::router())
        .merge(system::router())
        .merge(services::router())
        .merge(apps::router())
        .merge(monitoring::router())
        .merge(notifications::router())
        .merge(files::router())
        .merge(minecraft::router())
        .merge(music::router())
        .merge(backups::router())
        .merge(help::router())
        .merge(maintenance::router())
        .merge(public::router())
        .merge(hardware::router())
        .merge(network::router())
        .merge(updates::router())
        .merge(app_update::router())
        .merge(power::router())
        .merge(terminal::router())
        .merge(ai::router())
        .merge(ws::router())
        .fallback(serve_spa)
        .layer(DefaultBodyLimit::max(max_body))
        .layer(middleware::from_fn_with_state(state.clone(), security_middleware))
        .with_state(state)
}

async fn health(State(state): State<SharedState>) -> Json<Value> {
    Json(json!({
        "status": "ok",
        "app": "NOVA Server Manager",
        "version": APP_VERSION,
        "time": now_iso(),
        "tls": state.settings.tls_enabled(),
    }))
}

/// Sert l'interface React compilée (fichiers statiques + repli `index.html` pour le SPA).
async fn serve_spa(State(state): State<SharedState>, method: Method, uri: Uri) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let Some(dist) = state.settings.resolve_frontend_dist() else {
        return ApiError::not_found(
            "Interface Web non compilée. Lancez le frontend ou installez NOVA avec install.sh.",
        )
        .into_response();
    };
    let full_path = uri.path().trim_start_matches('/');
    if full_path.starts_with("api/") || full_path == "api" {
        return ApiError::not_found("Ressource introuvable.").into_response();
    }
    if !full_path.is_empty() {
        let candidate = dist.join(full_path);
        if let Ok(canon) = candidate.canonicalize() {
            if canon.starts_with(&dist) && canon.is_file() {
                if let Ok(bytes) = tokio::fs::read(&canon).await {
                    let mime = mime_guess::from_path(&canon).first_or_octet_stream();
                    return ([(header::CONTENT_TYPE, mime.to_string())], bytes).into_response();
                }
            }
        }
    }
    match tokio::fs::read(dist.join("index.html")).await {
        Ok(bytes) => {
            let mut response = ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], bytes).into_response();
            response.headers_mut().insert(header::CACHE_CONTROL, "no-cache".parse().unwrap());
            response
        }
        Err(_) => ApiError::not_found("Interface Web introuvable.").into_response(),
    }
}
