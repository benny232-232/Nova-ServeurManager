//! API du module Musique : proxy authentifié vers le moteur musical autonome (`nova-music.service`).
//!
//! Le moteur écoute uniquement sur 127.0.0.1 et exige l'en-tête `X-Music-Token`.
//! Toutes les routes publiques restent protégées par la session NOVA (cookie + CSRF)
//! et par les permissions `music.view` (lecture) et `music.manage` (commandes).
use crate::auth::{write_audit, Auth, ClientIp};
use crate::error::{ApiError, ApiResult};
use crate::state::SharedState;
use axum::body::Bytes;
use axum::extract::{Multipart, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

/// Formats audio pris en charge par la bibliothèque musicale.
const ALLOWED_EXTENSIONS: [&str; 7] = ["mp3", "wav", "flac", "ogg", "opus", "m4a", "aac"];

#[derive(Deserialize)]
pub struct QueueAddRequest {
    pub path: Option<String>,
    pub paths: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub struct QueueRemoveRequest {
    pub index: i64,
}

#[derive(Deserialize)]
pub struct QueueReorderRequest {
    pub from: i64,
    pub to: i64,
}

#[derive(Deserialize)]
pub struct PlayRequest {
    pub path: Option<String>,
    pub index: Option<i64>,
}

#[derive(Deserialize)]
pub struct VolumeRequest {
    pub volume: i64,
}

#[derive(Deserialize)]
pub struct RepeatRequest {
    pub mode: String,
}

#[derive(Deserialize)]
pub struct ShuffleRequest {
    pub enabled: bool,
}

#[derive(Deserialize)]
pub struct OnlineResolveRequest {
    pub input: String,
}

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/music/status", get(music_status))
        .route("/api/music/queue", get(music_queue).delete(music_clear_queue))
        .route("/api/music/queue/add", post(music_queue_add))
        .route("/api/music/queue/remove", post(music_queue_remove))
        .route("/api/music/queue/reorder", post(music_queue_reorder))
        .route("/api/music/library", get(music_library))
        .route("/api/music/library/rescan", post(music_rescan))
        .route("/api/music/library/import", post(music_import))
        .route("/api/music/cover", get(music_cover))
        .route("/api/music/play", post(music_play))
        .route("/api/music/pause", post(music_pause))
        .route("/api/music/next", post(music_next))
        .route("/api/music/previous", post(music_previous))
        .route("/api/music/stop", post(music_stop))
        .route("/api/music/volume", post(music_volume))
        .route("/api/music/repeat", post(music_repeat))
        .route("/api/music/shuffle", post(music_shuffle))
        .route("/api/music/online", get(music_online_list))
        .route("/api/music/online/resolve", post(music_online_resolve))
}

/* ------------------------------------------------------------------ Aides moteur */

fn ensure_enabled(state: &SharedState) -> ApiResult<()> {
    if state.settings.music_enabled {
        Ok(())
    } else {
        Err(ApiError::not_found("Module Musique désactivé."))
    }
}

fn engine_unavailable() -> ApiError {
    ApiError::service_unavailable("Moteur musical indisponible. Vérifiez le service nova-music.service.")
}

fn engine_url(state: &SharedState, path: &str) -> String {
    format!("{}{}", state.settings.music_engine_url.trim_end_matches('/'), path)
}

fn http_client() -> ApiResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|_| ApiError::internal("Client HTTP indisponible."))
}

fn with_token(state: &SharedState, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    if state.settings.music_engine_token.is_empty() {
        request
    } else {
        request.header("X-Music-Token", &state.settings.music_engine_token)
    }
}

fn map_upstream(code: u16, bytes: &[u8]) -> ApiError {
    let parsed: Value = serde_json::from_slice(bytes).unwrap_or(Value::Null);
    let detail = parsed
        .get("detail")
        .cloned()
        .unwrap_or_else(|| json!(format!("Erreur du moteur musical ({code}).")));
    ApiError::new(StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_GATEWAY), detail)
}

async fn proxy_json(state: &SharedState, method: &str, path: &str, body: Option<Value>) -> ApiResult<Json<Value>> {
    proxy_json_timeout(state, method, path, body, 20).await
}

async fn proxy_json_timeout(
    state: &SharedState,
    method: &str,
    path: &str,
    body: Option<Value>,
    timeout_secs: u64,
) -> ApiResult<Json<Value>> {
    ensure_enabled(state)?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .build()
        .map_err(|_| ApiError::internal("Client HTTP indisponible."))?;
    let method = reqwest::Method::from_bytes(method.as_bytes())
        .map_err(|_| ApiError::internal("Méthode HTTP invalide."))?;
    let mut request = with_token(state, client.request(method, engine_url(state, path)));
    if let Some(value) = body {
        request = request.json(&value);
    }
    let response = request.send().await.map_err(|_| engine_unavailable())?;
    let status = response.status();
    let bytes = response.bytes().await.map_err(|_| engine_unavailable())?;
    if !status.is_success() {
        return Err(map_upstream(status.as_u16(), &bytes));
    }
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|_| ApiError::bad_gateway("Réponse invalide du moteur musical."))?;
    Ok(Json(value))
}

fn parse_body<T: for<'de> Deserialize<'de>>(bytes: &Bytes) -> ApiResult<T> {
    let slice: &[u8] = if bytes.is_empty() { b"{}" } else { bytes.as_ref() };
    serde_json::from_slice(slice).map_err(|err| ApiError::unprocessable(format!("Corps JSON invalide : {err}")))
}

/// Récupère l'état complet du lecteur (utilisé aussi par le WebSocket `/api/ws/music`).
pub async fn fetch_status(state: &SharedState) -> Result<Value, ApiError> {
    ensure_enabled(state)?;
    let client = http_client()?;
    let request = with_token(state, client.get(engine_url(state, "/status")));
    let response = request.send().await.map_err(|_| engine_unavailable())?;
    let status = response.status();
    let bytes = response.bytes().await.map_err(|_| engine_unavailable())?;
    if !status.is_success() {
        return Err(map_upstream(status.as_u16(), &bytes));
    }
    serde_json::from_slice(&bytes).map_err(|_| ApiError::bad_gateway("Réponse invalide du moteur musical."))
}

/* ------------------------------------------------------------------ Lecture / état */

async fn music_status(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("music.view")?;
    proxy_json(&state, "GET", "/status", None).await
}

async fn music_queue(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("music.view")?;
    proxy_json(&state, "GET", "/queue", None).await
}

async fn music_clear_queue(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("music.manage")?;
    proxy_json(&state, "DELETE", "/queue", None).await
}

async fn music_queue_add(
    State(state): State<SharedState>,
    auth: Auth,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    auth.require("music.manage")?;
    let payload: QueueAddRequest = parse_body(&body)?;
    let mut paths: Vec<String> = Vec::new();
    if let Some(list) = payload.paths {
        paths.extend(list.into_iter().filter(|p| !p.trim().is_empty()));
    } else if let Some(single) = payload.path {
        if !single.trim().is_empty() {
            paths.push(single);
        }
    }
    if paths.is_empty() {
        return Err(ApiError::unprocessable("Aucune musique sélectionnée."));
    }
    if paths.len() > 500 {
        return Err(ApiError::unprocessable("Trop de musiques ajoutées en une seule fois (500 maximum)."));
    }
    proxy_json(&state, "POST", "/queue/add", Some(json!({ "paths": paths }))).await
}

async fn music_queue_remove(
    State(state): State<SharedState>,
    auth: Auth,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    auth.require("music.manage")?;
    let payload: QueueRemoveRequest = parse_body(&body)?;
    proxy_json(&state, "POST", "/queue/remove", Some(json!({ "index": payload.index }))).await
}

async fn music_queue_reorder(
    State(state): State<SharedState>,
    auth: Auth,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    auth.require("music.manage")?;
    let payload: QueueReorderRequest = parse_body(&body)?;
    proxy_json(
        &state,
        "POST",
        "/queue/reorder",
        Some(json!({ "from": payload.from, "to": payload.to })),
    )
    .await
}

async fn music_play(State(state): State<SharedState>, auth: Auth, body: Bytes) -> ApiResult<Json<Value>> {
    auth.require("music.manage")?;
    let payload: PlayRequest = parse_body(&body)?;
    let upstream_body = if let Some(path) = payload.path {
        json!({ "path": path })
    } else if let Some(index) = payload.index {
        json!({ "index": index })
    } else {
        json!({})
    };
    proxy_json(&state, "POST", "/play", Some(upstream_body)).await
}

async fn music_pause(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("music.manage")?;
    proxy_json(&state, "POST", "/pause", None).await
}

async fn music_next(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("music.manage")?;
    proxy_json(&state, "POST", "/next", None).await
}

async fn music_previous(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("music.manage")?;
    proxy_json(&state, "POST", "/previous", None).await
}

async fn music_stop(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("music.manage")?;
    proxy_json(&state, "POST", "/stop", None).await
}

async fn music_volume(State(state): State<SharedState>, auth: Auth, body: Bytes) -> ApiResult<Json<Value>> {
    auth.require("music.manage")?;
    let payload: VolumeRequest = parse_body(&body)?;
    if !(0..=100).contains(&payload.volume) {
        return Err(ApiError::unprocessable("Le volume doit être compris entre 0 et 100."));
    }
    proxy_json(&state, "POST", "/volume", Some(json!({ "volume": payload.volume }))).await
}

async fn music_repeat(State(state): State<SharedState>, auth: Auth, body: Bytes) -> ApiResult<Json<Value>> {
    auth.require("music.manage")?;
    let payload: RepeatRequest = parse_body(&body)?;
    if !["off", "one", "all"].contains(&payload.mode.as_str()) {
        return Err(ApiError::unprocessable("Mode de répétition invalide (off, one ou all)."));
    }
    proxy_json(&state, "POST", "/repeat", Some(json!({ "mode": payload.mode }))).await
}

async fn music_shuffle(State(state): State<SharedState>, auth: Auth, body: Bytes) -> ApiResult<Json<Value>> {
    auth.require("music.manage")?;
    let payload: ShuffleRequest = parse_body(&body)?;
    proxy_json(&state, "POST", "/shuffle", Some(json!({ "enabled": payload.enabled }))).await
}

/* ------------------------------------------------------------------ Sources en ligne */

async fn music_online_list(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("music.view")?;
    proxy_json(&state, "GET", "/online", None).await
}

async fn music_online_resolve(
    State(state): State<SharedState>,
    auth: Auth,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    auth.require("music.manage")?;
    let payload: OnlineResolveRequest = parse_body(&body)?;
    let input = payload.input.trim();
    if input.is_empty() {
        return Err(ApiError::unprocessable("Recherche ou lien requis."));
    }
    if input.chars().count() > 300 {
        return Err(ApiError::unprocessable("Recherche trop longue (300 caractères maximum)."));
    }
    if input.chars().any(|c| c.is_control()) {
        return Err(ApiError::unprocessable("Texte invalide."));
    }
    proxy_json_timeout(&state, "POST", "/online/resolve", Some(json!({ "input": input })), 120).await
}

/* ------------------------------------------------------------------ Bibliothèque */

async fn music_library(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("music.view")?;
    // Seuls les paramètres connus sont relayés au moteur.
    let mut pairs: Vec<String> = Vec::new();
    for key in ["path", "q", "artist", "sort", "order"] {
        if let Some(value) = query.get(key) {
            if !value.is_empty() {
                pairs.push(format!("{}={}", key, urlencoding::encode(value)));
            }
        }
    }
    let upstream = if pairs.is_empty() {
        "/library".to_string()
    } else {
        format!("/library?{}", pairs.join("&"))
    };
    proxy_json(&state, "GET", &upstream, None).await
}

async fn music_rescan(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("music.manage")?;
    proxy_json(&state, "POST", "/rescan", Some(json!({}))).await
}

async fn music_cover(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Response> {
    auth.require("music.view")?;
    ensure_enabled(&state)?;
    let id = query
        .get("id")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::unprocessable("Paramètre 'id' requis."))?;
    if id.chars().count() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(ApiError::unprocessable("Identifiant de musique invalide."));
    }
    let client = http_client()?;
    let upstream = engine_url(&state, &format!("/cover?id={}", urlencoding::encode(id)));
    let response = with_token(&state, client.get(upstream))
        .send()
        .await
        .map_err(|_| engine_unavailable())?;
    let status = response.status();
    if !status.is_success() {
        let bytes = response.bytes().await.unwrap_or_default();
        return Err(map_upstream(status.as_u16(), &bytes));
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("image/jpeg")
        .to_string();
    let bytes = response.bytes().await.map_err(|_| engine_unavailable())?;
    let mut out = Response::new(axum::body::Body::from(bytes));
    if let Ok(value) = HeaderValue::from_str(&content_type) {
        out.headers_mut().insert(header::CONTENT_TYPE, value);
    }
    out.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=3600"));
    Ok(out)
}

/* ------------------------------------------------------------------ Import de fichiers audio */

fn sanitize_filename(raw: &str) -> Option<String> {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let cleaned: String = base.chars().filter(|c| !c.is_control()).collect();
    let cleaned = cleaned.trim_start_matches('.').to_string();
    let cleaned: String = cleaned.chars().take(200).collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        None
    } else {
        Some(cleaned)
    }
}

fn validate_folder(raw: Option<&str>) -> ApiResult<Vec<String>> {
    let mut segments = Vec::new();
    for part in raw.unwrap_or("").split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".."
            || part.starts_with('.')
            || part.chars().count() > 128
            || part.chars().any(|c| c.is_control())
        {
            return Err(ApiError::unprocessable("Dossier de destination invalide."));
        }
        segments.push(part.to_string());
    }
    Ok(segments)
}

fn allowed_audio_name(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ALLOWED_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn unique_destination(dir: &Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(filename);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("musique");
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    for index in 1..=1000 {
        let name = if ext.is_empty() {
            format!("{stem}-{index}")
        } else {
            format!("{stem}-{index}.{ext}")
        };
        let candidate = dir.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{}-{}", uuid::Uuid::new_v4(), filename))
}

async fn music_import(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    Query(query): Query<HashMap<String, String>>,
    mut multipart: Multipart,
) -> ApiResult<Json<Value>> {
    auth.require("music.manage")?;
    ensure_enabled(&state)?;
    let folder_segments = validate_folder(query.get("folder").map(|s| s.as_str()))?;

    let root = state.settings.music_root.clone();
    tokio::fs::create_dir_all(&root)
        .await
        .map_err(|err| ApiError::bad_request(format!("Dossier musical inaccessible : {err}")))?;
    let root_canon = root
        .canonicalize()
        .map_err(|err| ApiError::bad_request(format!("Dossier musical inaccessible : {err}")))?;
    let mut destination_dir = root_canon.clone();
    for segment in &folder_segments {
        destination_dir.push(segment);
    }
    tokio::fs::create_dir_all(&destination_dir)
        .await
        .map_err(|err| ApiError::bad_request(format!("Création du dossier impossible : {err}")))?;
    let destination_canon = destination_dir
        .canonicalize()
        .map_err(|err| ApiError::bad_request(format!("Dossier de destination invalide : {err}")))?;
    if !destination_canon.starts_with(&root_canon) {
        return Err(ApiError::forbidden("Accès refusé en dehors du dossier musical."));
    }

    let limit_bytes = (state.settings.music_upload_max_mb.max(0.1) * 1024.0 * 1024.0) as u64;
    let mut saved: Option<PathBuf> = None;
    let mut saved_size: u64 = 0;
    let mut failure: Option<ApiError> = None;

    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(err) => {
                failure = Some(ApiError::bad_request(format!("Import invalide : {err}")));
                break;
            }
        };
        if field.name() != Some("file") {
            continue;
        }
        let mut field = field;
        let raw_name = field.file_name().unwrap_or("").to_string();
        let Some(filename) = sanitize_filename(&raw_name) else {
            failure = Some(ApiError::unprocessable("Nom de fichier invalide."));
            break;
        };
        if !allowed_audio_name(&filename) {
            failure = Some(ApiError::unprocessable(
                "Format audio non pris en charge (MP3, WAV, FLAC, OGG, OPUS, M4A, AAC).",
            ));
            break;
        }
        let final_path = unique_destination(&destination_canon, &filename);
        let temp_path = destination_canon.join(format!(".import-{}.part", uuid::Uuid::new_v4()));
        let mut file = match tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
            .await
        {
            Ok(file) => file,
            Err(err) => {
                failure = Some(ApiError::bad_request(format!("Écriture impossible : {err}")));
                break;
            }
        };
        let mut total: u64 = 0;
        loop {
            match field.chunk().await {
                Ok(Some(chunk)) => {
                    total += chunk.len() as u64;
                    if total > limit_bytes {
                        failure = Some(ApiError::new(
                            StatusCode::PAYLOAD_TOO_LARGE,
                            format!("Fichier trop volumineux ({} Mo maximum).", state.settings.music_upload_max_mb),
                        ));
                        break;
                    }
                    if let Err(err) = file.write_all(&chunk).await {
                        failure = Some(ApiError::bad_request(format!("Écriture impossible : {err}")));
                        break;
                    }
                }
                Ok(None) => break,
                Err(err) => {
                    failure = Some(ApiError::bad_request(format!("Import invalide : {err}")));
                    break;
                }
            }
        }
        let _ = file.flush().await;
        drop(file);
        if failure.is_some() {
            let _ = tokio::fs::remove_file(&temp_path).await;
            break;
        }
        if total == 0 {
            let _ = tokio::fs::remove_file(&temp_path).await;
            failure = Some(ApiError::unprocessable("Fichier vide."));
            break;
        }
        if let Err(err) = tokio::fs::rename(&temp_path, &final_path).await {
            let _ = tokio::fs::remove_file(&temp_path).await;
            failure = Some(ApiError::bad_request(format!("Enregistrement impossible : {err}")));
            break;
        }
        saved = Some(final_path);
        saved_size = total;
        break;
    }

    if let Some(err) = failure {
        return Err(err);
    }
    let Some(saved) = saved else {
        return Err(ApiError::unprocessable("Fichier manquant."));
    };
    let relative = saved
        .strip_prefix(&root_canon)
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();

    // Signale le nouveau fichier au moteur (échec ignoré : le fichier reste importé).
    let _ = proxy_json(&state, "POST", "/rescan", Some(json!({}))).await;
    if let Ok(conn) = state.db.connect() {
        write_audit(
            &conn,
            "music.import",
            Some(&auth.user),
            None,
            Some(&relative),
            Some(&json!({ "size": saved_size })),
            ip.as_deref(),
            true,
        );
    }
    Ok(Json(json!({ "ok": true, "path": relative })))
}
