//! Routes /api/minecraft : statut, actions systemd, console RCON, fichiers du serveur.
use crate::auth::{write_audit, Auth, ClientIp};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::minecraft::{self, mask_server_properties, unmask_server_properties, McFiles};
use crate::services::command::error_summary;
use crate::services::secrets_filter::redact_secrets;
use crate::services::systemd;
use crate::state::SharedState;
use axum::body::Body;
use axum::extract::{Multipart, Query, State};
use axum::http::{header, StatusCode};
use axum::response::Response;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/minecraft/status", get(minecraft_status))
        .route("/api/minecraft/action", post(minecraft_action))
        .route("/api/minecraft/console", post(minecraft_console))
        .route("/api/minecraft/files", get(mc_files).delete(mc_file_delete))
        .route("/api/minecraft/files/stat", get(mc_file_stat))
        .route("/api/minecraft/files/read", get(mc_file_read))
        .route("/api/minecraft/files/write", put(mc_file_write))
        .route("/api/minecraft/files/mkdir", post(mc_file_mkdir))
        .route("/api/minecraft/files/upload", post(mc_file_upload))
        .route("/api/minecraft/files/download", get(mc_file_download))
        .route("/api/minecraft/files/search", get(mc_file_search))
}

#[derive(Deserialize)]
struct ActionRequest {
    action: String,
}

#[derive(Deserialize)]
struct ConsoleRequest {
    command: String,
}

#[derive(Deserialize)]
struct WriteFileRequest {
    path: String,
    content: String,
}

#[derive(Deserialize)]
struct MkdirRequest {
    path: String,
}

fn parse_bool_param(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" | "t" | "y" => Some(true),
        "false" | "0" | "no" | "off" | "f" | "n" => Some(false),
        _ => None,
    }
}

fn query_required<'a>(query: &'a HashMap<String, String>, key: &str) -> ApiResult<&'a str> {
    query
        .get(key)
        .map(|s| s.as_str())
        .ok_or_else(|| ApiError::unprocessable(format!("Paramètre '{key}' manquant.")))
}

fn annotate_relative(value: &mut Value, base: &Path) {
    if let Some(entries) = value.get_mut("entries").and_then(|e| e.as_array_mut()) {
        for entry in entries.iter_mut() {
            let name = entry.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
            let path = entry.get("path").and_then(|p| p.as_str()).unwrap_or("").to_string();
            let rel = Path::new(&path)
                .strip_prefix(base)
                .map(|r| r.to_string_lossy().into_owned())
                .unwrap_or(name);
            if let Some(obj) = entry.as_object_mut() {
                obj.insert("relative".into(), json!(rel));
            }
        }
    }
}

// --------------------------------------------------------------------------- statut / actions / console

async fn minecraft_status(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("apps.view")?;
    Ok(Json(minecraft::get_status(&state).await))
}

async fn minecraft_action(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<ActionRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("apps.manage")?;
    let settings = state.settings.clone();
    let action = payload.action.trim().to_lowercase();
    if !["start", "stop", "restart"].contains(&action.as_str()) {
        return Err(ApiError::bad_request("Action non autorisée (start, stop ou restart)."));
    }
    let conn = state.db.connect()?;
    let res = match systemd::unit_action(&settings, &settings.minecraft_unit, &action).await {
        Ok(res) => res,
        Err(exc) => {
            write_audit(
                &conn,
                "minecraft.action",
                Some(&auth.user),
                None,
                Some(&settings.minecraft_unit),
                Some(&json!({"action": &action, "ok": false})),
                ip.as_deref(),
                false,
            );
            return Err(ApiError::bad_gateway(redact_secrets(
                &format!("Échec de l'action {action} : {}", exc.0),
                &[],
            )));
        }
    };
    let ok = res.ok();
    write_audit(
        &conn,
        "minecraft.action",
        Some(&auth.user),
        None,
        Some(&settings.minecraft_unit),
        Some(&json!({"action": &action, "ok": ok})),
        ip.as_deref(),
        ok,
    );
    if !ok {
        return Err(ApiError::bad_gateway(redact_secrets(
            &format!("Échec de l'action {action} : {}", error_summary(&res)),
            &[],
        )));
    }
    let label = match action.as_str() {
        "start" => "démarré",
        "stop" => "arrêté",
        _ => "redémarré",
    };
    Ok(Json(json!({
        "ok": true,
        "action": action,
        "message": format!("Serveur Minecraft {} {label}.", settings.minecraft_label),
    })))
}

async fn minecraft_console(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<ConsoleRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("minecraft.console")?;
    if payload.command.is_empty() || payload.command.chars().count() > 1000 {
        return Err(ApiError::unprocessable("Commande invalide (1 à 1000 caractères)."));
    }
    let command = payload.command.trim().to_string();
    let unit = state.settings.minecraft_unit.clone();
    let short: String = command.chars().take(200).collect();
    let extra: Vec<String> = minecraft::read_rcon_password(&state.settings).into_iter().collect();
    let conn = state.db.connect()?;
    match minecraft::execute_console(&state.settings, &command).await {
        Err(exc) => {
            write_audit(
                &conn,
                "minecraft.console",
                Some(&auth.user),
                None,
                Some(&unit),
                Some(&json!({"command": short, "ok": false})),
                ip.as_deref(),
                false,
            );
            Err(ApiError::bad_request(redact_secrets(&exc.message, &extra)))
        }
        Ok(output) => {
            write_audit(
                &conn,
                "minecraft.console",
                Some(&auth.user),
                None,
                Some(&unit),
                Some(&json!({"command": short, "ok": true})),
                ip.as_deref(),
                true,
            );
            Ok(Json(json!({
                "ok": true,
                "command": command,
                "output": redact_secrets(&output, &extra),
            })))
        }
    }
}

// --------------------------------------------------------------------------- fichiers

async fn mc_files(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("minecraft.files.view")?;
    let show_hidden = match query.get("show_hidden") {
        Some(value) => parse_bool_param(value)
            .ok_or_else(|| ApiError::unprocessable("Paramètre 'show_hidden' invalide."))?,
        None => true,
    };
    let manager = McFiles::new(&state.settings)?;
    let path = query.get("path").map(|s| s.as_str());
    let mut listing = manager.list_dir(&state.settings, path, show_hidden, "name", "asc", None)?;
    if let Some(obj) = listing.as_object_mut() {
        obj.insert("directory".into(), json!(state.settings.minecraft_dir.to_string_lossy()));
    }
    let base = std::fs::canonicalize(&state.settings.minecraft_dir).unwrap_or_else(|_| state.settings.minecraft_dir.clone());
    annotate_relative(&mut listing, &base);
    Ok(Json(listing))
}

async fn mc_file_stat(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("minecraft.files.view")?;
    let path = query_required(&query, "path")?;
    let manager = McFiles::new(&state.settings)?;
    Ok(Json(manager.stat_path(path)?))
}

async fn mc_file_read(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("minecraft.files.view")?;
    let path = query_required(&query, "path")?;
    let manager = McFiles::new(&state.settings)?;
    let mut info = manager.read_text(&state.settings, path)?;
    let name = info.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if name == "server.properties" {
        let content = info.get("content").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if let Some(obj) = info.as_object_mut() {
            obj.insert("content".into(), json!(mask_server_properties(&content)));
            obj.insert("masked".into(), json!(true));
        }
    } else if let Some(obj) = info.as_object_mut() {
        obj.insert("masked".into(), json!(false));
    }
    Ok(Json(info))
}

async fn mc_file_write(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<WriteFileRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("minecraft.files.manage")?;
    if payload.content.chars().count() > 3_000_000 {
        return Err(ApiError::unprocessable("Contenu trop long (3 000 000 de caractères maximum)."));
    }
    let manager = McFiles::new(&state.settings)?;
    let mut content = payload.content;
    let target_name = Path::new(&payload.path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if target_name == "server.properties" {
        content = unmask_server_properties(&state.settings, &content);
    }
    let result = manager.write_text(&state.settings, &payload.path, &content, "minecraft-edit")?;
    let conn = state.db.connect()?;
    let size = result.get("size").cloned().unwrap_or(Value::Null);
    write_audit(
        &conn,
        "minecraft.file.write",
        Some(&auth.user),
        None,
        Some(&payload.path),
        Some(&json!({"size": size})),
        ip.as_deref(),
        true,
    );
    let mut merged = result.as_object().cloned().unwrap_or_default();
    merged.insert("ok".into(), json!(true));
    Ok(Json(Value::Object(merged)))
}

async fn mc_file_mkdir(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<MkdirRequest>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require("minecraft.files.manage")?;
    let manager = McFiles::new(&state.settings)?;
    let entry = manager.create_dir(&payload.path)?;
    let conn = state.db.connect()?;
    write_audit(
        &conn,
        "minecraft.file.mkdir",
        Some(&auth.user),
        None,
        Some(&payload.path),
        None,
        ip.as_deref(),
        true,
    );
    Ok((StatusCode::CREATED, Json(json!({"ok": true, "entry": entry}))))
}

async fn mc_file_upload(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
    ClientIp(ip): ClientIp,
    mut multipart: Multipart,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require("minecraft.files.manage")?;
    let path = query_required(&query, "path")?.to_string();
    let manager = McFiles::new(&state.settings)?;
    let limit = state.settings.file_upload_max_mb * 1024.0 * 1024.0;
    let limit_mio = state.settings.file_upload_max_mb;
    let mut upload: Option<(String, Vec<u8>)> = None;
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|err| ApiError::bad_request(format!("Requête multipart invalide : {err}")))?
    {
        let field_name = field.name().map(|s| s.to_string()).unwrap_or_default();
        if field_name != "file" {
            continue;
        }
        let filename = field.file_name().map(|s| s.to_string()).unwrap_or_else(|| "fichier".to_string());
        let mut data: Vec<u8> = Vec::new();
        while let Some(chunk) = field
            .chunk()
            .await
            .map_err(|err| ApiError::bad_request(format!("Téléversement interrompu : {err}")))?
        {
            if (data.len() + chunk.len()) as f64 > limit {
                return Err(ApiError::new(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    format!("Fichier trop volumineux (limite {limit_mio:?} Mio)."),
                ));
            }
            data.extend_from_slice(&chunk);
        }
        upload = Some((filename, data));
        break;
    }
    let Some((filename, data)) = upload else {
        return Err(ApiError::unprocessable("Fichier manquant (champ 'file')."));
    };
    let entry = manager.save_upload(&state.settings, &path, &filename, &data, "minecraft-upload")?;
    let conn = state.db.connect()?;
    let target = entry.get("path").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or_default();
    let size = entry.get("size").cloned().unwrap_or(Value::Null);
    write_audit(
        &conn,
        "minecraft.file.upload",
        Some(&auth.user),
        None,
        Some(&target),
        Some(&json!({"size": size})),
        ip.as_deref(),
        true,
    );
    Ok((StatusCode::CREATED, Json(json!({"ok": true, "entry": entry}))))
}

async fn mc_file_delete(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
    ClientIp(ip): ClientIp,
) -> ApiResult<Json<Value>> {
    auth.require("minecraft.files.manage")?;
    let path = query_required(&query, "path")?.to_string();
    let manager = McFiles::new(&state.settings)?;
    manager.delete(&state.settings, &path, "minecraft-delete")?;
    let conn = state.db.connect()?;
    write_audit(
        &conn,
        "minecraft.file.delete",
        Some(&auth.user),
        None,
        Some(&path),
        None,
        ip.as_deref(),
        true,
    );
    Ok(Json(json!({"ok": true, "message": "Élément supprimé (une copie de sécurité a été créée)."})))
}

async fn mc_file_download(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
    ClientIp(ip): ClientIp,
) -> ApiResult<Response> {
    auth.require("minecraft.files.view")?;
    let path = query_required(&query, "path")?.to_string();
    let manager = McFiles::new(&state.settings)?;
    let (real, name) = manager.download_path(&path)?;
    let conn = state.db.connect()?;
    write_audit(
        &conn,
        "minecraft.file.download",
        Some(&auth.user),
        None,
        Some(&path),
        None,
        ip.as_deref(),
        true,
    );
    let bytes = match tokio::fs::read(&real).await {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Err(ApiError::not_found("Fichier introuvable.")),
        Err(_) => return Err(ApiError::internal("Erreur interne du serveur.")),
    };
    let disposition = format!("attachment; filename=\"{}\"", name.replace('"', ""));
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_DISPOSITION, disposition)
        .header(header::CONTENT_LENGTH, bytes.len().to_string())
        .body(Body::from(bytes))
        .map_err(|_| ApiError::internal("Erreur interne du serveur."))
}

async fn mc_file_search(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("minecraft.files.view")?;
    let q = query_required(&query, "q")?.to_string();
    if q.is_empty() || q.chars().count() > 100 {
        return Err(ApiError::unprocessable("Paramètre 'q' invalide (1 à 100 caractères)."));
    }
    let manager = McFiles::new(&state.settings)?;
    let path = query.get("path").map(|s| s.as_str()).filter(|p| !p.is_empty());
    let mut listing = manager.list_dir(&state.settings, path, true, "name", "asc", Some(&q))?;
    let base = std::fs::canonicalize(&state.settings.minecraft_dir).unwrap_or_else(|_| state.settings.minecraft_dir.clone());
    annotate_relative(&mut listing, &base);
    Ok(Json(listing))
}
