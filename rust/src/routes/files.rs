//! API du gestionnaire de fichiers : navigation, opérations, envoi et téléchargement.
use crate::auth::{write_audit, Auth, ClientIp};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::files::{default_roots, file_too_large, FileManager, UploadPlan};
use crate::state::SharedState;
use axum::body::Body;
use axum::extract::{Multipart, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use tokio::io::AsyncWriteExt;

#[derive(Deserialize)]
pub struct WriteRequest {
    pub path: String,
    pub content: String,
}

#[derive(Deserialize)]
pub struct PathRequest {
    pub path: String,
}

#[derive(Deserialize)]
pub struct RenameRequest {
    pub path: String,
    pub new_name: String,
}

#[derive(Deserialize)]
pub struct TransferRequest {
    pub source: String,
    pub destination: String,
}

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/files", get(list_files).delete(delete_file))
        .route("/api/files/roots", get(list_roots))
        .route("/api/files/stat", get(stat_file))
        .route("/api/files/read", get(read_file))
        .route("/api/files/write", put(write_file))
        .route("/api/files/mkdir", post(make_directory))
        .route("/api/files/upload", post(upload_file))
        .route("/api/files/download", get(download_file))
        .route("/api/files/rename", post(rename_file))
        .route("/api/files/copy", post(copy_file))
        .route("/api/files/move", post(move_file))
}

fn snapshot(state: &SharedState, path: &str, label: &str) {
    let _ = crate::services::backups::snapshot_paths_sync(state.settings.as_ref(), &[path.to_string()], label);
}

fn parse_bool_param(query: &HashMap<String, String>, key: &str, default: bool) -> bool {
    match query.get(key).map(|v| v.trim().to_ascii_lowercase()) {
        Some(v) if v == "1" || v == "true" || v == "yes" || v == "on" => true,
        Some(v) if v == "0" || v == "false" || v == "no" || v == "off" => false,
        _ => default,
    }
}

fn required_query<'a>(query: &'a HashMap<String, String>, key: &str) -> ApiResult<&'a str> {
    query
        .get(key)
        .map(|v| v.as_str())
        .ok_or_else(|| ApiError::unprocessable(format!("Paramètre '{key}' requis.")))
}

async fn list_roots(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("files.view")?;
    let roots: Vec<Value> = default_roots(&state.settings)
        .iter()
        .map(|root| {
            let text = root.to_string_lossy().to_string();
            json!({ "path": text.clone(), "name": text, "exists": root.exists() })
        })
        .collect();
    Ok(Json(json!({ "roots": roots })))
}

async fn list_files(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("files.view")?;
    let path = query.get("path").map(|s| s.as_str()).unwrap_or("/");
    let show_hidden = parse_bool_param(&query, "show_hidden", false);
    let sort = query.get("sort").map(|s| s.as_str()).unwrap_or("name");
    let order = query.get("order").map(|s| s.as_str()).unwrap_or("asc");
    if !["name", "modified", "size", "type"].contains(&sort) {
        return Err(ApiError::unprocessable("Paramètre 'sort' invalide."));
    }
    if !["asc", "desc"].contains(&order) {
        return Err(ApiError::unprocessable("Paramètre 'order' invalide."));
    }
    let q = query.get("q").map(|s| s.as_str()).filter(|s| !s.is_empty());
    if let Some(text) = q {
        if text.chars().count() > 100 {
            return Err(ApiError::unprocessable("Recherche trop longue (100 caractères maximum)."));
        }
    }
    let manager = FileManager::new(state.settings.clone());
    let listing = manager.list_dir(Some(path), show_hidden, sort, order, q)?;
    Ok(Json(listing))
}

async fn stat_file(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("files.view")?;
    let path = required_query(&query, "path")?;
    let manager = FileManager::new(state.settings.clone());
    Ok(Json(manager.stat_path(path)?))
}

async fn read_file(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("files.view")?;
    let path = required_query(&query, "path")?;
    let manager = FileManager::new(state.settings.clone());
    Ok(Json(manager.read_text(path)?))
}

async fn write_file(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<WriteRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("files.manage")?;
    if payload.content.chars().count() > 4_000_000 {
        return Err(ApiError::unprocessable("Contenu trop long (4 000 000 caractères maximum)."));
    }
    let manager = FileManager::new(state.settings.clone());
    let cb = |p: &str| snapshot(&state, p, "file-edit");
    let result = manager.write_text(&payload.path, &payload.content, Some(&cb as &dyn Fn(&str)))?;
    let conn = state.db.connect()?;
    write_audit(
        &conn,
        "files.write",
        Some(&auth.user),
        None,
        Some(&payload.path),
        Some(&json!({ "size": result["size"] })),
        ip.as_deref(),
        true,
    );
    let mut body = Map::new();
    body.insert("ok".into(), json!(true));
    if let Some(obj) = result.as_object() {
        for (key, value) in obj {
            body.insert(key.clone(), value.clone());
        }
    }
    Ok(Json(Value::Object(body)))
}

async fn make_directory(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<PathRequest>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require("files.manage")?;
    let manager = FileManager::new(state.settings.clone());
    let entry = manager.create_dir(&payload.path)?;
    let conn = state.db.connect()?;
    write_audit(&conn, "files.mkdir", Some(&auth.user), None, Some(&payload.path), None, ip.as_deref(), true);
    Ok((StatusCode::CREATED, Json(json!({ "ok": true, "entry": entry }))))
}

async fn upload_file(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    Query(query): Query<HashMap<String, String>>,
    mut multipart: Multipart,
) -> ApiResult<Response> {
    auth.require("files.manage")?;
    let directory = required_query(&query, "path")?.to_string();
    let manager = FileManager::new(state.settings.clone());
    let mut plan: Option<UploadPlan> = None;
    let mut failure: Option<ApiError> = None;

    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(err) => {
                failure = Some(ApiError::bad_request(format!("Téléversement invalide : {err}")));
                break;
            }
        };
        if field.name() != Some("file") {
            continue;
        }
        let mut field = field;
        let filename = field.file_name().unwrap_or("").to_string();
        let filename = if filename.is_empty() { "fichier".to_string() } else { filename };
        let cb = |p: &str| snapshot(&state, p, "upload");
        let upload = match manager.begin_upload(&directory, &filename, Some(&cb as &dyn Fn(&str))) {
            Ok(plan) => plan,
            Err(err) => {
                failure = Some(err.into());
                break;
            }
        };
        let mut file = match tokio::fs::OpenOptions::new().write(true).truncate(true).open(upload.path()).await {
            Ok(file) => file,
            Err(err) => {
                failure = Some(ApiError::bad_request(format!("Téléversement impossible : {err}")));
                break;
            }
        };
        let mut total: u64 = 0;
        loop {
            match field.chunk().await {
                Ok(Some(chunk)) => {
                    total += chunk.len() as u64;
                    if total > upload.limit {
                        failure = Some(file_too_large(state.settings.file_upload_max_mb).into());
                        break;
                    }
                    if let Err(err) = file.write_all(&chunk).await {
                        failure = Some(ApiError::bad_request(format!("Téléversement impossible : {err}")));
                        break;
                    }
                }
                Ok(None) => break,
                Err(err) => {
                    failure = Some(ApiError::bad_request(format!("Téléversement invalide : {err}")));
                    break;
                }
            }
        }
        let _ = file.flush().await;
        drop(file);
        if failure.is_some() {
            drop(upload);
            break;
        }
        plan = Some(upload);
        break;
    }

    if let Some(err) = failure {
        return Err(err);
    }
    let Some(plan) = plan else {
        return Err(ApiError::unprocessable("Fichier manquant."));
    };
    let entry = manager.finish_upload(plan)?;
    let conn = state.db.connect()?;
    write_audit(
        &conn,
        "files.upload",
        Some(&auth.user),
        None,
        entry["path"].as_str(),
        Some(&json!({ "size": entry["size"] })),
        ip.as_deref(),
        true,
    );
    Ok((StatusCode::CREATED, Json(json!({ "ok": true, "entry": entry }))).into_response())
}

async fn download_file(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Response> {
    auth.require("files.view")?;
    let path = required_query(&query, "path")?.to_string();
    let manager = FileManager::new(state.settings.clone());
    let (real, name) = manager.download_path(&path)?;
    let bytes = tokio::fs::read(&real).await.map_err(|err| match err.kind() {
        std::io::ErrorKind::PermissionDenied => ApiError::forbidden("Permission refusée pour lire ce fichier."),
        _ => ApiError::not_found("Fichier introuvable."),
    })?;
    let conn = state.db.connect()?;
    write_audit(&conn, "files.download", Some(&auth.user), None, Some(&path), None, ip.as_deref(), true);
    let mut response = Response::new(Body::from(bytes));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    if let Ok(value) = HeaderValue::from_str(&content_disposition(&name)) {
        response.headers_mut().insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}

async fn delete_file(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("files.manage")?;
    let path = required_query(&query, "path")?.to_string();
    let manager = FileManager::new(state.settings.clone());
    let cb = |p: &str| snapshot(&state, p, "file-delete");
    manager.delete(&path, Some(&cb as &dyn Fn(&str)))?;
    let conn = state.db.connect()?;
    write_audit(&conn, "files.delete", Some(&auth.user), None, Some(&path), None, ip.as_deref(), true);
    Ok(Json(json!({ "ok": true, "message": "Élément supprimé (copie de sécurité créée)." })))
}

async fn rename_file(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<RenameRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("files.manage")?;
    if payload.new_name.is_empty() || payload.new_name.chars().count() > 255 {
        return Err(ApiError::unprocessable("Nom invalide (1 à 255 caractères)."));
    }
    let manager = FileManager::new(state.settings.clone());
    let entry = manager.rename(&payload.path, &payload.new_name)?;
    let conn = state.db.connect()?;
    write_audit(
        &conn,
        "files.rename",
        Some(&auth.user),
        None,
        Some(&payload.path),
        Some(&json!({ "new_name": payload.new_name })),
        ip.as_deref(),
        true,
    );
    Ok(Json(json!({ "ok": true, "entry": entry })))
}

async fn copy_file(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<TransferRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("files.manage")?;
    let manager = FileManager::new(state.settings.clone());
    let entry = manager.copy(&payload.source, &payload.destination)?;
    let conn = state.db.connect()?;
    write_audit(
        &conn,
        "files.copy",
        Some(&auth.user),
        None,
        Some(&payload.source),
        Some(&json!({ "destination": payload.destination })),
        ip.as_deref(),
        true,
    );
    Ok(Json(json!({ "ok": true, "entry": entry })))
}

async fn move_file(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<TransferRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("files.manage")?;
    let manager = FileManager::new(state.settings.clone());
    let entry = manager.move_entry(&payload.source, &payload.destination)?;
    let conn = state.db.connect()?;
    write_audit(
        &conn,
        "files.move",
        Some(&auth.user),
        None,
        Some(&payload.source),
        Some(&json!({ "destination": payload.destination })),
        ip.as_deref(),
        true,
    );
    Ok(Json(json!({ "ok": true, "entry": entry })))
}

fn content_disposition(name: &str) -> String {
    if name.is_ascii() {
        let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
        return format!("attachment; filename=\"{escaped}\"");
    }
    let ascii: String = name
        .chars()
        .map(|c| if c.is_ascii_graphic() && c != '"' && c != '\\' && c != ';' { c } else { '_' })
        .collect();
    let fallback = if ascii.is_empty() { "fichier".to_string() } else { ascii };
    format!(
        "attachment; filename=\"{fallback}\"; filename*=UTF-8''{}",
        percent_encoding::utf8_percent_encode(name, percent_encoding::NON_ALPHANUMERIC)
    )
}
