//! Page réseau : état, connexions, diagnostics et outils.
use crate::auth::{write_audit, Auth, ClientIp};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::services::network::{self as net, NetworkToolError};
use crate::state::SharedState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/network/overview", get(overview))
        .route("/api/network/connections", get(connections))
        .route("/api/network/diagnostics/{key}", get(diagnostics))
        .route("/api/network/tools", post(tools))
}

#[derive(Deserialize)]
pub struct ToolRequest {
    pub tool: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub port: Option<i64>,
}

fn net_error(exc: NetworkToolError) -> ApiError {
    ApiError::new(StatusCode::from_u16(exc.status_code).unwrap_or(StatusCode::BAD_REQUEST), exc.message)
}

async fn overview(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("network.view")?;
    Ok(Json(net::get_network_overview(&state.settings).await))
}

async fn connections(auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("network.view")?;
    let items = net::active_connections().await;
    let total = items.len();
    let limited: Vec<Value> = items.into_iter().take(500).collect();
    Ok(Json(json!({ "connections": limited, "total": total })))
}

async fn diagnostics(
    State(state): State<SharedState>,
    auth: Auth,
    Path(key): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("network.view")?;
    let result = net::run_diagnostic(&state.settings, &key).await.map_err(net_error)?;
    Ok(Json(result))
}

async fn tools(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<ToolRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("network.tools")?;
    if !matches!(payload.tool.as_str(), "ping" | "dns" | "http" | "tcp") {
        return Err(ApiError::unprocessable("Outil réseau invalide."));
    }
    if payload.target.chars().count() > 512 {
        return Err(ApiError::unprocessable("La cible doit contenir au plus 512 caractères."));
    }
    if let Some(port) = payload.port {
        if !(1..=65535).contains(&port) {
            return Err(ApiError::unprocessable("Le port doit être compris entre 1 et 65535."));
        }
    }
    let result = net::run_tool(&state.settings, &payload.tool, &payload.target, payload.port)
        .await
        .map_err(net_error)?;
    let target_part: String = payload.target.chars().take(120).collect();
    let audit_target = if target_part.is_empty() { payload.tool.clone() } else { target_part };
    if let Ok(conn) = state.db.connect() {
        write_audit(
            &conn,
            "network.tool",
            Some(&auth.user),
            None,
            Some(audit_target.as_str()),
            Some(&json!({
                "tool": payload.tool,
                "port": payload.port,
                "ok": result.get("ok").cloned().unwrap_or(Value::Null),
            })),
            ip.as_deref(),
            true,
        );
    }
    Ok(Json(result))
}
