//! Mise à jour de NOVA depuis le dépôt GitHub (helper root nova-update).
use crate::auth::{write_audit, Auth, ClientIp};
use crate::error::{ApiError, ApiResult};
use crate::services::command as cr;
use crate::services::tasks::{task_manager, TaskConflict};
use crate::state::SharedState;
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/app-update/status", get(status))
        .route("/api/app-update/update", post(update))
        .route("/api/app-update/tasks", get(list_tasks))
        .route("/api/app-update/tasks/{task_id}", get(get_task))
}

async fn status(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("updates.view")?;
    let args = cr::helper_command(&state.settings, "nova-update", &["status"]);
    let res = cr::run_command(&args, 30.0, None, None).await;
    let text = res.stdout.trim();
    if text.is_empty() {
        return Ok(Json(json!({
            "ok": false,
            "error": cr::error_summary(&res),
            "source_dir": Value::Null,
        })));
    }
    match serde_json::from_str::<Value>(text) {
        Ok(mut data) => {
            let no_error = data.get("error").map(|value| value.is_null()).unwrap_or(true);
            if let Some(obj) = data.as_object_mut() {
                obj.insert("ok".to_string(), json!(res.ok() && no_error));
            }
            Ok(Json(data))
        }
        Err(_) => Ok(Json(json!({
            "ok": false,
            "error": "Réponse invalide du helper nova-update.",
            "raw": text,
        }))),
    }
}

async fn update(State(state): State<SharedState>, auth: Auth, ClientIp(ip): ClientIp) -> ApiResult<Json<Value>> {
    auth.require("updates.manage")?;
    let task = match task_manager().start_app_update_task(&state, Some(auth.user.username.as_str())) {
        Ok(task) => task,
        Err(TaskConflict(message)) => return Err(ApiError::conflict(message)),
    };
    let task_id = task.get("id").and_then(|value| value.as_str()).unwrap_or("").to_string();
    if let Ok(conn) = state.db.connect() {
        write_audit(
            &conn,
            "app_update.start",
            Some(&auth.user),
            None,
            Some("nova-update"),
            Some(&json!({ "task_id": task_id })),
            ip.as_deref(),
            true,
        );
    }
    Ok(Json(json!({ "task": task })))
}

async fn list_tasks(auth: Auth, Query(query): Query<HashMap<String, String>>) -> ApiResult<Json<Value>> {
    auth.require("updates.view")?;
    let manager = task_manager();
    let mut tasks = manager.list();
    if let Some(kind) = query.get("kind") {
        let kind = kind.trim();
        if !kind.is_empty() {
            tasks.retain(|task| {
                task.get("kind")
                    .and_then(|value| value.as_str())
                    .map(|value| value == kind || value.starts_with(kind))
                    .unwrap_or(false)
            });
        }
    }
    Ok(Json(json!({ "tasks": tasks, "busy": manager.busy() })))
}

async fn get_task(auth: Auth, Path(task_id): Path<String>) -> ApiResult<Json<Value>> {
    auth.require("updates.view")?;
    match task_manager().get_detail(&task_id) {
        Some(detail) => Ok(Json(detail)),
        None => Err(ApiError::not_found("Tâche introuvable.")),
    }
}
