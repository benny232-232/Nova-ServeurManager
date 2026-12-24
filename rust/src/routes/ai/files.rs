//! Routes des fichiers, de l'historique et des diagnostics de NOVA AI Studio.
use crate::ai::{files, projects};
use crate::auth::Auth;
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::state::SharedState;
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn router() -> Router<SharedState> {
    Router::new()
        .route(
            "/api/ai/projects/{project_id}/files",
            get(files_tree).post(file_create).delete(file_delete),
        )
        .route("/api/ai/projects/{project_id}/files/content", get(file_read).put(file_write))
        .route("/api/ai/projects/{project_id}/files/rename", post(file_rename))
        .route("/api/ai/projects/{project_id}/files/duplicate", post(file_duplicate))
        .route("/api/ai/projects/{project_id}/files/diagnostics", post(file_diagnostics))
        .route("/api/ai/projects/{project_id}/files/format", post(file_format))
        .route("/api/ai/projects/{project_id}/files/history", get(file_history))
        .route(
            "/api/ai/projects/{project_id}/files/revision/{revision_id}",
            get(file_revision),
        )
        .route(
            "/api/ai/projects/{project_id}/files/revision/{revision_id}/restore",
            post(file_restore),
        )
        .route("/api/ai/projects/{project_id}/files/diff", get(file_diff))
}

// --------------------------------------------------------------------------- corps de requêtes

#[derive(Deserialize)]
struct FileWriteRequest {
    #[serde(default)]
    path: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Deserialize)]
struct FileCreateRequest {
    #[serde(default)]
    path: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    content: String,
}

#[derive(Deserialize)]
struct FileRenameRequest {
    #[serde(default)]
    path: String,
    #[serde(default)]
    new_name: String,
}

#[derive(Deserialize)]
struct PathRequest {
    #[serde(default)]
    path: String,
}

#[derive(Deserialize)]
struct DiagnosticsRequest {
    #[serde(default)]
    path: String,
    #[serde(default)]
    code: Option<String>,
}

#[derive(Deserialize)]
struct FormatRequest {
    #[serde(default)]
    path: String,
    #[serde(default)]
    code: String,
}

// --------------------------------------------------------------------------- validation

const MAX_CONTENT_CHARS: usize = 2_000_000;

fn check_chars(value: &str, field: &str, min: usize, max: usize) -> ApiResult<()> {
    let len = value.chars().count();
    if len < min || len > max {
        return Err(ApiError::unprocessable(format!(
            "Champ « {field} » invalide ({min} à {max} caractères)."
        )));
    }
    Ok(())
}

fn query_param(query: &HashMap<String, String>, key: &str, name: &str, min: usize, max: usize) -> ApiResult<String> {
    let Some(value) = query.get(key) else {
        return Err(ApiError::unprocessable(format!("Paramètre « {name} » requis.")));
    };
    check_chars(value, name, min, max)?;
    Ok(value.clone())
}

fn parse_limit(query: &HashMap<String, String>, default: i64, min: i64, max: i64) -> ApiResult<i64> {
    match query.get("limit") {
        None => Ok(default),
        Some(raw) => match raw.trim().parse::<i64>() {
            Ok(value) if value >= min && value <= max => Ok(value),
            _ => Err(ApiError::unprocessable(format!(
                "Paramètre « limit » invalide ({min} à {max})."
            ))),
        },
    }
}

// --------------------------------------------------------------------------- handlers

async fn files_tree(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let tree = files::list_tree(&state.settings, &project_id)?;
    Ok(Json(json!({ "tree": tree })))
}

async fn file_read(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let path = query_param(&query, "path", "path", 1, 500)?;
    let result = files::read_file(&state.settings, &project_id, &path)?;
    Ok(Json(result))
}

async fn file_write(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    ApiJson(payload): ApiJson<FileWriteRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    check_chars(&payload.path, "path", 1, 500)?;
    if payload.content.chars().count() > MAX_CONTENT_CHARS {
        return Err(ApiError::unprocessable("Contenu trop volumineux."));
    }
    if let Some(message) = &payload.message {
        check_chars(message, "message", 0, 160)?;
    }
    let result = files::write_file(
        &state.settings,
        &project_id,
        &payload.path,
        &payload.content,
        Some(&auth.user.username),
        payload.message.as_deref(),
    )?;
    Ok(Json(result))
}

async fn file_create(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    ApiJson(payload): ApiJson<FileCreateRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    check_chars(&payload.path, "path", 1, 500)?;
    if payload.kind != "file" && payload.kind != "dir" {
        return Err(ApiError::unprocessable("Type d'élément invalide (file ou dir)."));
    }
    if payload.content.chars().count() > MAX_CONTENT_CHARS {
        return Err(ApiError::unprocessable("Contenu trop volumineux."));
    }
    let result = files::create_entry(
        &state.settings,
        &project_id,
        &payload.path,
        &payload.kind,
        &payload.content,
        Some(&auth.user.username),
    )?;
    Ok(Json(result))
}

async fn file_rename(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    ApiJson(payload): ApiJson<FileRenameRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    check_chars(&payload.path, "path", 1, 500)?;
    check_chars(&payload.new_name, "new_name", 1, 80)?;
    let result = files::rename_entry(
        &state.settings,
        &project_id,
        &payload.path,
        &payload.new_name,
        Some(&auth.user.username),
    )?;
    Ok(Json(result))
}

async fn file_duplicate(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    ApiJson(payload): ApiJson<PathRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    check_chars(&payload.path, "path", 1, 500)?;
    let result = files::duplicate_entry(&state.settings, &project_id, &payload.path, Some(&auth.user.username))?;
    Ok(Json(result))
}

async fn file_delete(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let path = query_param(&query, "path", "path", 1, 500)?;
    files::delete_entry(&state.settings, &project_id, &path, Some(&auth.user.username))?;
    Ok(Json(json!({ "ok": true })))
}

async fn file_diagnostics(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    ApiJson(payload): ApiJson<DiagnosticsRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    check_chars(&payload.path, "path", 1, 500)?;
    if let Some(code) = &payload.code {
        if code.chars().count() > MAX_CONTENT_CHARS {
            return Err(ApiError::unprocessable("Contenu trop volumineux."));
        }
    }
    let result = files::diagnostics(&state.settings, &project_id, &payload.path, payload.code.as_deref()).await?;
    Ok(Json(result))
}

async fn file_format(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    ApiJson(payload): ApiJson<FormatRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    check_chars(&payload.path, "path", 1, 500)?;
    if payload.code.chars().count() > MAX_CONTENT_CHARS {
        return Err(ApiError::unprocessable("Contenu trop volumineux."));
    }
    let result = files::format_code(&state.settings, &project_id, &payload.path, &payload.code).await?;
    Ok(Json(result))
}

async fn file_history(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let path = match query.get("path") {
        Some(value) => {
            check_chars(value, "path", 0, 500)?;
            Some(value.clone())
        }
        None => None,
    };
    let limit = parse_limit(&query, 60, 1, 300)?;
    let items = files::list_history(&state.settings, &project_id, path.as_deref(), limit as usize)?;
    Ok(Json(json!({ "revisions": items })))
}

async fn file_revision(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, revision_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let result = files::get_revision(&state.settings, &project_id, &revision_id)?;
    Ok(Json(result))
}

async fn file_restore(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, revision_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let result = files::restore_revision(&state.settings, &project_id, &revision_id, Some(&auth.user.username))?;
    let rel = result.get("path").and_then(|v| v.as_str()).unwrap_or("").to_string();
    projects::append_event(
        &state.settings,
        &project_id,
        "file.restored",
        &format!("Révision restaurée : {rel}"),
        Some(&revision_id),
        Some(&auth.user.username),
        None,
    );
    Ok(Json(result))
}

async fn file_diff(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let from_id = query_param(&query, "from", "from", 3, 80)?;
    let to = match query.get("to") {
        Some(value) => {
            check_chars(value, "to", 3, 80)?;
            value.clone()
        }
        None => "current".to_string(),
    };
    let result = files::diff_revisions(&state.settings, &project_id, &from_id, &to)?;
    Ok(Json(result))
}
