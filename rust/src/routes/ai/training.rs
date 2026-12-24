//! Routes REST et WebSocket des entraînements NOVA AI Studio.
use crate::ai::errors::AIError;
use crate::ai::training;
use crate::auth::{authenticate_ws, Auth};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::state::SharedState;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;

pub fn router() -> Router<SharedState> {
    Router::new()
        .route(
            "/api/ai/projects/{project_id}/training",
            get(list_runs).post(start_training),
        )
        .route(
            "/api/ai/projects/{project_id}/training/{run_id}",
            get(get_run).delete(delete_run),
        )
        .route("/api/ai/projects/{project_id}/training/{run_id}/pause", post(pause_run))
        .route("/api/ai/projects/{project_id}/training/{run_id}/resume", post(resume_run))
        .route("/api/ai/projects/{project_id}/training/{run_id}/stop", post(stop_run))
        .route("/api/ai/projects/{project_id}/training/{run_id}/reset", post(reset_run))
        .route("/api/ai/projects/{project_id}/training/{run_id}/network", get(run_network))
        .route("/api/ws/ai/training/{project_id}", get(ws_training))
}

fn require_enabled(state: &SharedState) -> Result<(), ApiError> {
    if !state.settings.ai_enabled {
        return Err(AIError::new("NOVA AI Studio est désactivé (NOVA_AI_ENABLED=false).", 403).into());
    }
    Ok(())
}

fn parse_limit(query: &HashMap<String, String>, default: i64, low: i64, high: i64) -> Result<usize, ApiError> {
    match query.get("limit") {
        None => Ok(default as usize),
        Some(raw) => {
            let value: i64 = raw
                .trim()
                .parse()
                .map_err(|_| ApiError::unprocessable("Paramètre « limit » invalide."))?;
            if value < low || value > high {
                return Err(ApiError::unprocessable(format!(
                    "Paramètre « limit » hors limites ({low} à {high})."
                )));
            }
            Ok(value as usize)
        }
    }
}

async fn list_runs(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let limit = parse_limit(&query, 30, 1, 100)?;
    let runs = training::manager().list_runs(&state.settings, &project_id, limit)?;
    Ok(Json(json!({
        "runs": runs,
        "active_count": training::manager().active_count(),
    })))
}

async fn start_training(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    ApiJson(payload): ApiJson<Value>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    require_enabled(&state)?;
    let meta = training::manager()
        .start_training(
            &state,
            &project_id,
            payload,
            Some(&auth.user.username),
            Some(auth.user.id),
        )
        .await?;
    Ok(Json(meta))
}

async fn get_run(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, run_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let meta = training::manager().get_run_meta(&state.settings, &project_id, &run_id)?;
    Ok(Json(meta))
}

async fn pause_run(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, run_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let meta = training::manager().pause(&state.settings, &project_id, &run_id)?;
    Ok(Json(meta))
}

async fn resume_run(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, run_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let meta = training::manager().resume(&state.settings, &project_id, &run_id)?;
    Ok(Json(meta))
}

async fn stop_run(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, run_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let meta = training::manager().stop(&state.settings, &project_id, &run_id)?;
    Ok(Json(meta))
}

async fn reset_run(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, run_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    require_enabled(&state)?;
    let meta = training::manager().get_run_meta(&state.settings, &project_id, &run_id)?;
    let config = meta
        .get("config")
        .filter(|value| value.is_object())
        .cloned()
        .ok_or_else(|| ApiError::from(AIError::new("Configuration de l'entraînement introuvable.", 400)))?;
    let result = training::manager()
        .reset_training(
            &state,
            &project_id,
            Some(config),
            Some(&auth.user.username),
            Some(auth.user.id),
        )
        .await?;
    Ok(Json(result))
}

async fn delete_run(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, run_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    training::manager().delete_run(&state.settings, &project_id, &run_id, Some(&auth.user.username))?;
    Ok(Json(json!({"ok": true})))
}

async fn run_network(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, run_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let data = training::manager().network(&state.settings, &project_id, &run_id)?;
    Ok(Json(data))
}

// --------------------------------------------------------------------------- WebSocket

async fn send_json(socket: &mut WebSocket, value: &Value) -> Result<(), axum::Error> {
    let text = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    socket.send(Message::Text(text.into())).await
}

async fn close_code(socket: &mut WebSocket, code: u16) {
    let _ = socket
        .send(Message::Close(Some(CloseFrame { code, reason: "".into() })))
        .await;
}

async fn ws_training(
    ws: WebSocketUpgrade,
    State(state): State<SharedState>,
    Path(project_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    ws.on_upgrade(move |socket| training_loop(socket, state, project_id, headers))
}

async fn training_loop(mut socket: WebSocket, state: SharedState, project_id: String, headers: HeaderMap) {
    let auth = match authenticate_ws(&state, &headers, "ai.view") {
        Ok(auth) => auth,
        Err(code) => {
            close_code(&mut socket, code).await;
            return;
        }
    };
    let mut receiver = training::manager().subscribe();
    if send_json(&mut socket, &json!({"type": "hello", "username": auth.user.username}))
        .await
        .is_err()
    {
        return;
    }
    let runs = training::manager()
        .list_runs(&state.settings, &project_id, 10)
        .unwrap_or_default();
    if send_json(
        &mut socket,
        &json!({"type": "ai.training.snapshot", "data": {"project_id": project_id, "runs": runs}}),
    )
    .await
    .is_err()
    {
        return;
    }

    let sleep = tokio::time::sleep(Duration::from_secs(25));
    tokio::pin!(sleep);
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        sleep.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(25));
                        if text.as_str() == "ping" {
                            if send_json(&mut socket, &json!({"type": "pong"})).await.is_err() {
                                break;
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
            event = receiver.recv() => {
                match event {
                    Ok(value) => {
                        let matches = value
                            .get("data")
                            .and_then(|d| d.get("project_id"))
                            .and_then(|v| v.as_str())
                            == Some(project_id.as_str());
                        if matches {
                            sleep.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(25));
                            if send_json(&mut socket, &value).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => break,
                }
            }
            _ = &mut sleep => {
                if send_json(&mut socket, &json!({"type": "heartbeat"})).await.is_err() {
                    break;
                }
                sleep.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(25));
            }
        }
    }
    let _ = socket.send(Message::Close(None)).await;
}
