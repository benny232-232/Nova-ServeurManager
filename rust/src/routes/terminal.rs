//! API du terminal Linux (sessions PTY).
//! Portage de `backend/app/api/terminal.py`.
use crate::auth::{write_audit, Auth, ClientIp};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::state::SharedState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
pub struct TerminalCreateRequest {
    #[serde(default)]
    pub shell: Option<String>,
    #[serde(default = "default_cols")]
    pub cols: i64,
    #[serde(default = "default_rows")]
    pub rows: i64,
}

fn default_cols() -> i64 {
    120
}

fn default_rows() -> i64 {
    30
}

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/terminal/shells", get(list_shells))
        .route("/api/terminal/sessions", get(list_sessions).post(create_session))
        .route("/api/terminal/sessions/{session_id}", delete(close_session))
}

async fn list_shells(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("terminal.view")?;
    let shells = crate::terminal::manager().available_shells(&state.settings);
    Ok(Json(json!({
        "enabled": state.settings.terminal_enabled,
        "shells": shells,
        "default_shell": state.settings.terminal_default_shell,
        "can_use": auth.has_perm("terminal.use"),
    })))
}

async fn list_sessions(State(_state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("terminal.view")?;
    let sessions = crate::terminal::manager().list_sessions(Some(auth.user.id));
    Ok(Json(json!({ "sessions": sessions })))
}

async fn create_session(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<TerminalCreateRequest>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require("terminal.use")?;
    if let Some(shell) = &payload.shell {
        if shell.chars().count() > 64 {
            return Err(ApiError::unprocessable("Nom de shell trop long (64 caractères maximum)."));
        }
    }
    if !(20..=500).contains(&payload.cols) {
        return Err(ApiError::unprocessable(
            "Le nombre de colonnes doit être compris entre 20 et 500.",
        ));
    }
    if !(5..=300).contains(&payload.rows) {
        return Err(ApiError::unprocessable(
            "Le nombre de lignes doit être compris entre 5 et 300.",
        ));
    }
    let session = crate::terminal::manager()
        .create_session(
            &state.settings,
            auth.user.id,
            &auth.user.username,
            payload.shell.as_deref(),
            payload.cols,
            payload.rows,
        )
        .map_err(|err| ApiError::bad_request(err.0))?;
    let meta = session.meta();
    let conn = state.db.connect()?;
    let target: String = session.id.chars().take(8).collect();
    write_audit(
        &conn,
        "terminal.session.create",
        Some(&auth.user),
        None,
        Some(&target),
        Some(&json!({ "shell": session.shell })),
        ip.as_deref(),
        true,
    );
    Ok((StatusCode::CREATED, Json(meta)))
}

async fn close_session(
    State(state): State<SharedState>,
    auth: Auth,
    Path(session_id): Path<String>,
    ClientIp(ip): ClientIp,
) -> ApiResult<Json<Value>> {
    auth.require("terminal.use")?;
    let manager = crate::terminal::manager();
    let Some(session) = manager.get_session(&session_id) else {
        return Err(ApiError::not_found("Session introuvable ou déjà terminée."));
    };
    if session.user_id != auth.user.id && auth.user.role != "admin" {
        return Err(ApiError::forbidden("Cette session appartient à un autre utilisateur."));
    }
    let scope = if auth.user.role != "admin" {
        Some(session.user_id)
    } else {
        None
    };
    let ok = manager.close_session(&session_id, scope).await;
    if !ok {
        return Err(ApiError::not_found("Session introuvable."));
    }
    let conn = state.db.connect()?;
    let target: String = session_id.chars().take(8).collect();
    write_audit(
        &conn,
        "terminal.session.close",
        Some(&auth.user),
        None,
        Some(&target),
        None,
        ip.as_deref(),
        true,
    );
    Ok(Json(json!({ "ok": true })))
}
