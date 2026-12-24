//! Sauvegardes et restaurations.
use crate::auth::{write_audit, Auth, ClientIp};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::services::backups as backups_service;
use crate::services::backups::BackupError;
use crate::services::notifications::create_notification;
use crate::state::SharedState;
use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/backups/kinds", get(kinds))
        .route("/api/backups", get(list_backups).post(create_backup))
        .route("/api/backups/{backup_id}/restore", post(restore_backup))
        .route("/api/backups/{backup_id}", delete(delete_backup))
        .route("/api/backups/{backup_id}/download", get(download_backup))
}

#[derive(Deserialize)]
pub struct BackupCreateRequest {
    pub kind: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub paths: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub struct RestoreRequest {
    #[serde(default)]
    pub confirm: bool,
}

fn kinds_json() -> Vec<Value> {
    backups_service::BACKUP_KINDS
        .iter()
        .map(|(kind, label)| json!({ "kind": kind, "label": label }))
        .collect()
}

fn backup_err(exc: BackupError) -> ApiError {
    ApiError::new(StatusCode::from_u16(exc.status_code).unwrap_or(StatusCode::BAD_REQUEST), exc.message)
}

async fn kinds(auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("backups.view")?;
    Ok(Json(json!({ "kinds": kinds_json() })))
}

async fn list_backups(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("backups.view")?;
    let conn = state.db.connect()?;
    let backups = backups_service::list_backups(&conn)?;
    Ok(Json(json!({ "backups": backups, "kinds": kinds_json() })))
}

async fn create_backup(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<BackupCreateRequest>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require("backups.manage")?;
    if let Some(name) = &payload.name {
        if name.chars().count() > 80 {
            return Err(ApiError::unprocessable("Le nom doit contenir au plus 80 caractères."));
        }
    }
    if payload.notes.chars().count() > 500 {
        return Err(ApiError::unprocessable("Les notes doivent contenir au plus 500 caractères."));
    }
    let result = backups_service::create_backup(
        &state,
        &payload.kind,
        payload.name.as_deref(),
        Some(auth.user.username.as_str()),
        &payload.notes,
        payload.paths.as_deref(),
    )
    .await;
    match result {
        Err(exc) => {
            if let Ok(conn) = state.db.connect() {
                write_audit(
                    &conn,
                    "backups.create",
                    Some(&auth.user),
                    None,
                    Some(payload.kind.as_str()),
                    Some(&json!({ "ok": false, "error": &exc.message })),
                    ip.as_deref(),
                    false,
                );
            }
            let display = match &payload.name {
                Some(name) if !name.is_empty() => name.clone(),
                _ => payload.kind.clone(),
            };
            let message = format!("La sauvegarde « {display} » a échoué : {}", exc.message);
            let _ = create_notification(
                &state,
                "backup.failed",
                "critical",
                "Sauvegarde en échec",
                &message,
                None,
            )
            .await;
            Err(backup_err(exc))
        }
        Ok(record) => {
            let record_id = record.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if let Ok(conn) = state.db.connect() {
                write_audit(
                    &conn,
                    "backups.create",
                    Some(&auth.user),
                    None,
                    Some(record_id.as_str()),
                    Some(&json!({ "kind": payload.kind, "size": record.get("size_bytes").cloned().unwrap_or(Value::Null) })),
                    ip.as_deref(),
                    true,
                );
            }
            let display_name = record.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let size = record.get("size_bytes").and_then(|v| v.as_i64()).unwrap_or(0);
            let message = format!("La sauvegarde « {display_name} » est terminée ({size} octets).");
            let _ = create_notification(
                &state,
                "backup.completed",
                "success",
                "Sauvegarde terminée",
                &message,
                Some(json!({ "backup_id": record_id })),
            )
            .await;
            Ok((StatusCode::CREATED, Json(record)))
        }
    }
}

async fn restore_backup(
    State(state): State<SharedState>,
    auth: Auth,
    Path(backup_id): Path<String>,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<RestoreRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("backups.manage")?;
    if !payload.confirm {
        return Err(ApiError::bad_request("Confirmation requise pour restaurer une sauvegarde."));
    }
    match backups_service::restore_backup(&state, &backup_id, Some(auth.user.username.as_str())).await {
        Err(exc) => {
            if let Ok(conn) = state.db.connect() {
                write_audit(
                    &conn,
                    "backups.restore",
                    Some(&auth.user),
                    None,
                    Some(backup_id.as_str()),
                    Some(&json!({ "ok": false, "error": &exc.message })),
                    ip.as_deref(),
                    false,
                );
            }
            Err(backup_err(exc))
        }
        Ok(result) => {
            if let Ok(conn) = state.db.connect() {
                write_audit(
                    &conn,
                    "backups.restore",
                    Some(&auth.user),
                    None,
                    Some(backup_id.as_str()),
                    Some(&result),
                    ip.as_deref(),
                    true,
                );
            }
            let message = result
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("Restauration terminée.")
                .to_string();
            let _ = create_notification(
                &state,
                "backup.restored",
                "success",
                "Restauration terminée",
                &message,
                Some(json!({ "backup_id": backup_id.as_str() })),
            )
            .await;
            Ok(Json(result))
        }
    }
}

async fn delete_backup(
    State(state): State<SharedState>,
    auth: Auth,
    Path(backup_id): Path<String>,
    ClientIp(ip): ClientIp,
) -> ApiResult<Json<Value>> {
    auth.require("backups.manage")?;
    backups_service::delete_backup(&state, &backup_id).map_err(backup_err)?;
    if let Ok(conn) = state.db.connect() {
        write_audit(
            &conn,
            "backups.delete",
            Some(&auth.user),
            None,
            Some(backup_id.as_str()),
            None,
            ip.as_deref(),
            true,
        );
    }
    Ok(Json(json!({ "ok": true })))
}

async fn download_backup(
    State(state): State<SharedState>,
    auth: Auth,
    Path(backup_id): Path<String>,
    ClientIp(ip): ClientIp,
) -> ApiResult<Response> {
    auth.require("backups.manage")?;
    let (filename, path) = {
        let conn = state.db.connect()?;
        let record = backups_service::get_backup(&conn, &backup_id).map_err(backup_err)?;
        let path = backups_service::backup_file_path(&state.settings, &record).map_err(backup_err)?;
        write_audit(
            &conn,
            "backups.download",
            Some(&auth.user),
            None,
            Some(backup_id.as_str()),
            None,
            ip.as_deref(),
            true,
        );
        (record.filename.clone(), path)
    };
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|e| ApiError::internal(format!("Lecture de l'archive impossible : {e}")))?;
    let mut response = bytes.into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/gzip"));
    if let Ok(value) = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}
