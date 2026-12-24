//! Terminal IA : routes REST et WebSocket (portage de la partie terminal de `backend/app/api/ai.py`).
use crate::ai::errors::AIError;
use crate::ai::paths::project_dir;
use crate::ai::runner::{runner, AiRunner};
use crate::auth::{authenticate_ws, Auth};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::state::SharedState;
use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use tokio::sync::broadcast::error::RecvError;

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/ai/projects/{project_id}/terminal", get(terminal_info))
        .route("/api/ai/projects/{project_id}/terminal/run", post(terminal_run))
        .route("/api/ai/projects/{project_id}/terminal/venv", post(terminal_venv))
        .route("/api/ai/projects/{project_id}/terminal/jobs/{job_id}", get(terminal_job))
        .route("/api/ai/projects/{project_id}/terminal/jobs/{job_id}/stop", post(terminal_stop))
        .route("/api/ws/ai/terminal/{project_id}/{job_id}", get(ws_ai_terminal))
}

#[derive(Deserialize)]
struct TerminalRunRequest {
    #[serde(default)]
    command: String,
}

#[derive(Deserialize, Default)]
struct VenvCreateRequest {
    #[serde(default)]
    packages: Option<Vec<String>>,
}

fn require_enabled(state: &SharedState) -> Result<(), AIError> {
    if state.settings.ai_enabled {
        Ok(())
    } else {
        Err(AIError::new("NOVA AI Studio est désactivé (NOVA_AI_ENABLED=false).", 403))
    }
}

/// GET /api/ai/projects/{project_id}/terminal
async fn terminal_info(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let limit: usize = query
        .get("limit")
        .and_then(|value| value.parse::<i64>().ok())
        .map(|value| value.clamp(1, 100) as usize)
        .unwrap_or(20);
    let settings = state.settings.as_ref();
    let root = project_dir(settings, &project_id)?;
    let jobs = runner().list_jobs(settings, &project_id, limit);
    let venv_path = AiRunner::venv_python(&root);
    let default_python = AiRunner::default_python(settings, &root, venv_path.is_some());
    Ok(Json(json!({
        "jobs": jobs,
        "venv": {
            "exists": venv_path.is_some(),
            "python": venv_path.as_ref().map(|path| path.to_string_lossy().to_string()),
        },
        "default_python": default_python,
    })))
}

/// POST /api/ai/projects/{project_id}/terminal/run
async fn terminal_run(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    ApiJson(payload): ApiJson<TerminalRunRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    require_enabled(&state)?;
    if payload.command.is_empty() || payload.command.chars().count() > 500 {
        return Err(ApiError::unprocessable("Le champ commande est requis (1 à 500 caractères)."));
    }
    let job = runner()
        .start_job(&state, &project_id, &payload.command, Some(&auth.user.username), Some(auth.user.id))
        .await?;
    Ok(Json(job.summary(false)))
}

/// POST /api/ai/projects/{project_id}/terminal/venv (corps optionnel)
async fn terminal_venv(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    require_enabled(&state)?;
    let payload: VenvCreateRequest = if body.is_empty() {
        VenvCreateRequest::default()
    } else {
        serde_json::from_slice(&body).map_err(|err| ApiError::unprocessable(format!("Corps JSON invalide : {err}")))?
    };
    if let Some(packages) = &payload.packages {
        if packages.len() > 10 {
            return Err(ApiError::unprocessable("10 paquets maximum."));
        }
    }
    let job = runner()
        .create_venv(&state, &project_id, Some(&auth.user.username), Some(auth.user.id), payload.packages)
        .await?;
    Ok(Json(job.summary(false)))
}

/// GET /api/ai/projects/{project_id}/terminal/jobs/{job_id}
async fn terminal_job(
    State(_state): State<SharedState>,
    auth: Auth,
    Path((project_id, job_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let job = runner().get_job(&job_id)?;
    if job.project_id != project_id {
        return Err(AIError::new("Tâche introuvable pour ce projet.", 404).into());
    }
    Ok(Json(job.summary(true)))
}

/// POST /api/ai/projects/{project_id}/terminal/jobs/{job_id}/stop
async fn terminal_stop(
    State(_state): State<SharedState>,
    auth: Auth,
    Path((project_id, job_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let job = runner().get_job(&job_id)?;
    if job.project_id != project_id {
        return Err(AIError::new("Tâche introuvable pour ce projet.", 404).into());
    }
    runner().stop_job(&job_id).await?;
    Ok(Json(job.summary(false)))
}

/* ------------------------------------------------------------------ WebSocket */

async fn send_json(socket: &mut WebSocket, value: &Value) -> Result<(), axum::Error> {
    let text = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    socket.send(Message::Text(text.into())).await
}

async fn close_code(socket: &mut WebSocket, code: u16) {
    let _ = socket.send(Message::Close(Some(CloseFrame { code, reason: "".into() }))).await;
}

async fn ws_ai_terminal(
    ws: WebSocketUpgrade,
    State(state): State<SharedState>,
    Path((project_id, job_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    ws.on_upgrade(move |socket| ai_terminal_loop(socket, state, project_id, job_id, headers))
}

async fn ai_terminal_loop(
    mut socket: WebSocket,
    state: SharedState,
    project_id: String,
    job_id: String,
    headers: HeaderMap,
) {
    if let Err(code) = authenticate_ws(&state, &headers, "ai.use") {
        close_code(&mut socket, code).await;
        return;
    }
    let job = match runner().get_job(&job_id) {
        Ok(job) => job,
        Err(_) => {
            close_code(&mut socket, 4404).await;
            return;
        }
    };
    if job.project_id != project_id {
        close_code(&mut socket, 4404).await;
        return;
    }
    // S'abonner AVANT l'instantané pour ne manquer aucun événement du job.
    let mut receiver = runner().subscribe();
    let snapshot = json!({
        "type": "ai.job",
        "data": {
            "job_id": job.id,
            "project_id": job.project_id,
            "event": "snapshot",
            "job": job.summary(true),
            "output": job.output(),
        }
    });
    if send_json(&mut socket, &snapshot).await.is_err() {
        return;
    }
    if job.is_finished() {
        let _ = socket.send(Message::Close(None)).await;
        return;
    }
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        let message = text.as_str();
                        if message == "ping" {
                            if send_json(&mut socket, &json!({ "type": "pong" })).await.is_err() {
                                break;
                            }
                        } else if message == "stop" {
                            let _ = runner().stop_job(&job_id).await;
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
                        let is_this_job = value.get("type").and_then(|v| v.as_str()) == Some("ai.job")
                            && value.pointer("/data/job_id").and_then(|v| v.as_str()) == Some(job_id.as_str());
                        if !is_this_job {
                            continue;
                        }
                        if send_json(&mut socket, &value).await.is_err() {
                            break;
                        }
                        if value.pointer("/data/event").and_then(|v| v.as_str()) == Some("finished") {
                            break;
                        }
                    }
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => break,
                }
            }
        }
    }
    let _ = socket.send(Message::Close(None)).await;
}
