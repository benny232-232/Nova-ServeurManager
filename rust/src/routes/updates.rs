//! Page mises à jour Fedora : état DNF, historique, recherche, tâches de mise à jour.
use crate::auth::{write_audit, Auth, ClientIp};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::services::tasks::{task_manager, TaskConflict};
use crate::services::updates as updates_service;
use crate::state::SharedState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/updates/status", get(status))
        .route("/api/updates/check", post(check))
        .route("/api/updates/history", get(history))
        .route("/api/updates/search", get(search))
        .route("/api/updates/upgrade", post(upgrade))
        .route("/api/updates/autoremove", post(autoremove))
        .route("/api/updates/tasks", get(list_tasks))
        .route("/api/updates/tasks/{task_id}", get(get_task))
}

fn parse_bool(value: Option<&String>) -> bool {
    match value {
        Some(v) => matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "true" | "1" | "yes" | "on" | "y" | "t"
        ),
        None => false,
    }
}

#[derive(Deserialize)]
pub struct AutoremoveRequest {
    #[serde(default)]
    pub confirm: bool,
}

async fn status(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("updates.view")?;
    let refresh = parse_bool(query.get("refresh"));
    Ok(Json(updates_service::get_status(&state.settings, refresh).await))
}

async fn check(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("updates.view")?;
    updates_service::invalidate_cache();
    Ok(Json(updates_service::get_status(&state.settings, true).await))
}

async fn history(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("updates.view")?;
    let refresh = parse_bool(query.get("refresh"));
    Ok(Json(updates_service::get_history(&state.settings, refresh).await))
}

async fn search(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("updates.view")?;
    let Some(q) = query.get("q") else {
        return Err(ApiError::unprocessable("Champ requis : q"));
    };
    let length = q.chars().count();
    if !(1..=64).contains(&length) {
        return Err(ApiError::unprocessable("Le terme de recherche doit contenir entre 1 et 64 caractères."));
    }
    match updates_service::search_packages(&state.settings, q).await {
        Ok(result) => Ok(Json(result)),
        Err(exc) => Err(ApiError::new(
            StatusCode::from_u16(exc.status_code).unwrap_or(StatusCode::BAD_REQUEST),
            exc.message,
        )),
    }
}

async fn upgrade(State(state): State<SharedState>, auth: Auth, ClientIp(ip): ClientIp) -> ApiResult<Json<Value>> {
    auth.require("updates.manage")?;
    let task = match task_manager().start_package_task(&state, "upgrade", Some(auth.user.username.as_str())) {
        Ok(task) => task,
        Err(TaskConflict(message)) => return Err(ApiError::conflict(message)),
    };
    updates_service::invalidate_cache();
    let task_id = task.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if let Ok(conn) = state.db.connect() {
        write_audit(
            &conn,
            "updates.upgrade.start",
            Some(&auth.user),
            None,
            Some("dnf upgrade"),
            Some(&json!({ "task_id": task_id })),
            ip.as_deref(),
            true,
        );
    }
    Ok(Json(json!({ "task": task })))
}

async fn autoremove(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<AutoremoveRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("updates.manage")?;
    if !payload.confirm {
        return Err(ApiError::bad_request("Confirmation requise pour supprimer les paquets inutilisés."));
    }
    let task = match task_manager().start_package_task(&state, "autoremove", Some(auth.user.username.as_str())) {
        Ok(task) => task,
        Err(TaskConflict(message)) => return Err(ApiError::conflict(message)),
    };
    let task_id = task.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if let Ok(conn) = state.db.connect() {
        write_audit(
            &conn,
            "updates.autoremove.start",
            Some(&auth.user),
            None,
            Some("dnf autoremove"),
            Some(&json!({ "task_id": task_id })),
            ip.as_deref(),
            true,
        );
    }
    Ok(Json(json!({ "task": task })))
}

async fn list_tasks(auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("updates.view")?;
    let manager = task_manager();
    Ok(Json(json!({ "tasks": manager.list(), "busy": manager.busy() })))
}

async fn get_task(auth: Auth, Path(task_id): Path<String>) -> ApiResult<Json<Value>> {
    auth.require("updates.view")?;
    match task_manager().get_detail(&task_id) {
        Some(detail) => Ok(Json(detail)),
        None => Err(ApiError::not_found("Tâche introuvable.")),
    }
}
