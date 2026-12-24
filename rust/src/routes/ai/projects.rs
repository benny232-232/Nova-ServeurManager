//! Routes NOVA AI Studio : état, ressources, projets, historique et Git.
use crate::ai::errors::AIError;
use crate::ai::{files, models, projects, resources, training};
use crate::auth::Auth;
use crate::config::Settings;
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::services::command::run_command_sync;
use crate::state::SharedState;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

static PYTHON_INFO: LazyLock<Mutex<Option<(Instant, Value)>>> = LazyLock::new(|| Mutex::new(None));

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/ai/status", get(ai_status))
        .route("/api/ai/resources", get(ai_resources))
        .route("/api/ai/projects", get(ai_list_projects).post(ai_create_project))
        .route("/api/ai/projects/import", post(ai_import_project))
        .route(
            "/api/ai/projects/{project_id}",
            get(ai_get_project).patch(ai_update_project).delete(ai_delete_project),
        )
        .route("/api/ai/projects/{project_id}/duplicate", post(ai_duplicate_project))
        .route("/api/ai/projects/{project_id}/archive", post(ai_archive_project))
        .route("/api/ai/projects/{project_id}/export", get(ai_export_project))
        .route("/api/ai/projects/{project_id}/events", get(ai_project_events))
        .route("/api/ai/projects/{project_id}/history", get(ai_history))
        .route("/api/ai/projects/{project_id}/git/status", get(ai_git_status))
        .route("/api/ai/projects/{project_id}/git/commit", post(ai_git_commit))
        .route("/api/ai/projects/{project_id}/git/log", get(ai_git_log))
        .route("/api/ai/projects/{project_id}/git/diff", get(ai_git_diff))
}

#[derive(Deserialize)]
struct ProjectCreate {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default = "default_template")]
    template: String,
}

fn default_template() -> String {
    "nova".to_string()
}

#[derive(Deserialize)]
struct ProjectUpdate {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Deserialize)]
struct ArchiveRequest {
    #[serde(default)]
    archived: bool,
}

fn require_enabled(settings: &Settings) -> Result<(), AIError> {
    if !settings.ai_enabled {
        return Err(AIError::new("NOVA AI Studio est désactivé (NOVA_AI_ENABLED=false).", 403));
    }
    Ok(())
}

fn find_binary(binary: &str) -> Option<PathBuf> {
    let mut dirs: Vec<String> = Vec::new();
    if let Ok(path) = std::env::var("PATH") {
        dirs.extend(path.split(':').filter(|s| !s.is_empty()).map(|s| s.to_string()));
    }
    for dir in ["/usr/local/sbin", "/usr/local/bin", "/usr/sbin", "/usr/bin", "/sbin", "/bin"] {
        dirs.push(dir.to_string());
    }
    for dir in dirs {
        let candidate = FsPath::new(&dir).join(binary);
        if let Ok(meta) = std::fs::metadata(&candidate) {
            if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
                return Some(candidate);
            }
        }
    }
    None
}

fn python_info() -> Value {
    if let Ok(guard) = PYTHON_INFO.lock() {
        if let Some((at, value)) = guard.as_ref() {
            if at.elapsed().as_secs() < 60 {
                return value.clone();
            }
        }
    }
    let executable = find_binary("python3")
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "python3".to_string());
    let version_res = run_command_sync(&[executable.clone(), "--version".into()], 5.0, None, None);
    let raw_version = version_res.output().trim().to_string();
    let version = raw_version.strip_prefix("Python ").unwrap_or(&raw_version).trim().to_string();
    let numpy_res = run_command_sync(
        &[executable.clone(), "-c".into(), "import numpy; print(numpy.__version__)".into()],
        8.0,
        None,
        None,
    );
    let numpy: Option<String> = if numpy_res.ok() {
        let text = numpy_res.stdout.trim().to_string();
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    } else {
        None
    };
    let ruff: Option<String> = find_binary("ruff").and_then(|binary| {
        let res = run_command_sync(&[binary.to_string_lossy().to_string(), "--version".into()], 5.0, None, None);
        if !res.ok() {
            return None;
        }
        let text = res.stdout.trim().to_string();
        text.split_whitespace().last().map(|s| s.to_string())
    });
    let info = json!({
        "executable": executable,
        "version": if version.is_empty() { "unknown".to_string() } else { version },
        "numpy": numpy,
        "ruff": ruff,
        "host_has_numpy": numpy.is_some(),
    });
    if let Ok(mut guard) = PYTHON_INFO.lock() {
        *guard = Some((Instant::now(), info.clone()));
    }
    info
}

fn query_limit(query: &HashMap<String, String>, default: usize, min: usize, max: usize) -> usize {
    query
        .get("limit")
        .and_then(|v| v.trim().parse::<i64>().ok())
        .map(|v| v.clamp(min as i64, max as i64) as usize)
        .unwrap_or(default)
}

// --------------------------------------------------------------------------- état / ressources
async fn ai_status(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let settings = &state.settings;
    let all_projects = projects::list_projects(settings, true);
    let default_project_id = all_projects
        .iter()
        .find(|p| p.get("default").and_then(|v| v.as_bool()).unwrap_or(false))
        .and_then(|p| p.get("id").cloned())
        .unwrap_or(Value::Null);
    let count = all_projects.len();
    Ok(Json(json!({
        "enabled": settings.ai_enabled,
        "python": python_info(),
        "git_available": projects::git_available(),
        "default_project_id": default_project_id,
        "projects_count": count,
        "permissions": {
            "view": true,
            "use": auth.has_perm("ai.use"),
        },
        "role": auth.user.role,
        "limits": {
            "max_concurrent_jobs": settings.ai_max_concurrent_jobs,
            "max_memory_mb": settings.ai_max_memory_mb,
            "max_file_kb": settings.ai_max_file_kb,
            "max_upload_mb": settings.ai_max_upload_mb,
            "max_dataset_rows": settings.ai_max_dataset_rows,
            "max_epochs": settings.ai_max_epochs,
            "max_threads": settings.ai_max_threads,
            "job_timeout_seconds": settings.ai_job_timeout_seconds,
        },
    })))
}

async fn ai_resources(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    Ok(Json(resources::resources_snapshot(&state.settings).await))
}

// --------------------------------------------------------------------------- projets
async fn ai_list_projects(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let include_archived = query
        .get("include_archived")
        .map(|v| !matches!(v.trim().to_lowercase().as_str(), "false" | "0" | "no"))
        .unwrap_or(true);
    let items = projects::list_projects(&state.settings, include_archived);
    Ok(Json(json!({
        "projects": items,
        "templates": [
            {
                "id": "nova",
                "name": "Projet NOVA (recommandé)",
                "description": "Neurone, réseau, entraînement, datasets jouets et guide pour construire NOVA progressivement.",
            },
            {
                "id": "blank",
                "name": "Projet vierge",
                "description": "Un simple main.py pour partir de zéro.",
            },
        ],
    })))
}

async fn ai_create_project(
    State(state): State<SharedState>,
    auth: Auth,
    ApiJson(payload): ApiJson<ProjectCreate>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    require_enabled(&state.settings)?;
    let project = projects::create_project(
        &state.settings,
        &payload.name,
        &payload.description,
        &payload.template,
        Some(&auth.user.username),
    )
    .await?;
    Ok(Json(project))
}

async fn ai_import_project(
    State(state): State<SharedState>,
    auth: Auth,
    mut multipart: Multipart,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    require_enabled(&state.settings)?;
    let mut file_data: Option<(String, axum::body::Bytes)> = None;
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(err) => return Err(ApiError::bad_request(format!("Requête multipart invalide : {err}"))),
        };
        if field.name() == Some("file") {
            let filename = field.file_name().unwrap_or("projet.novaproject.zip").to_string();
            let data = field
                .bytes()
                .await
                .map_err(|err| ApiError::bad_request(format!("Lecture du fichier impossible : {err}")))?;
            file_data = Some((filename, data));
            break;
        }
    }
    let Some((filename, data)) = file_data else {
        return Err(AIError::new("Fichier requis.", 400).into());
    };
    let project = projects::import_project(&state.settings, &data, &filename, Some(&auth.user.username)).await?;
    Ok(Json(project))
}

async fn ai_get_project(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    Ok(Json(projects::get_project(&state.settings, &project_id)?))
}

async fn ai_update_project(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    ApiJson(payload): ApiJson<ProjectUpdate>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let project = projects::update_project(
        &state.settings,
        &project_id,
        payload.name.as_deref(),
        payload.description.as_deref(),
    )
    .await?;
    Ok(Json(project))
}

async fn ai_delete_project(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    projects::delete_project(&state.settings, &project_id, Some(&auth.user.username)).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn ai_duplicate_project(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    require_enabled(&state.settings)?;
    let project = projects::duplicate_project(&state.settings, &project_id, Some(&auth.user.username)).await?;
    Ok(Json(project))
}

async fn ai_archive_project(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    ApiJson(payload): ApiJson<ArchiveRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let project = projects::set_archived(&state.settings, &project_id, payload.archived, Some(&auth.user.username)).await?;
    Ok(Json(project))
}

async fn ai_export_project(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
) -> ApiResult<Response> {
    auth.require("ai.view")?;
    let (data, filename) = projects::export_project(&state.settings, &project_id).await?;
    let headers = [
        (header::CONTENT_TYPE, "application/zip".to_string()),
        (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{filename}\"")),
        (header::CACHE_CONTROL, "no-store".to_string()),
    ];
    Ok((headers, data).into_response())
}

async fn ai_project_events(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let limit = query_limit(&query, 150, 1, 1000);
    let events = projects::read_events(&state.settings, &project_id, limit)?;
    Ok(Json(json!({ "events": events })))
}

// --------------------------------------------------------------------------- historique / Git
async fn ai_history(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let settings = &state.settings;
    let limit = query_limit(&query, 60, 1, 300);
    let revisions = files::list_history(settings, &project_id, None, limit)?;
    let events = projects::read_events(settings, &project_id, limit)?;
    let runs = training::manager().list_runs(settings, &project_id, 30)?;
    let model_items = models::list_models(settings, &project_id)?;
    let git_status = projects::git_status(settings, &project_id).await?;
    let git_log = projects::git_log(settings, &project_id, 30).await?;
    Ok(Json(json!({
        "revisions": revisions,
        "events": events,
        "runs": runs,
        "models": model_items,
        "git": { "status": git_status, "log": git_log },
    })))
}

async fn ai_git_status(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    Ok(Json(projects::git_status(&state.settings, &project_id).await?))
}

async fn ai_git_commit(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    ApiJson(payload): ApiJson<Value>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let message = payload
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if message.is_empty() {
        return Err(AIError::new("Message de commit requis.", 400).into());
    }
    if message.chars().count() > 200 {
        return Err(AIError::new("Message de commit trop long (200 caractères maximum).", 400).into());
    }
    let commit = projects::git_commit(&state.settings, &project_id, &message, Some(&auth.user.username)).await?;
    Ok(Json(commit))
}

async fn ai_git_log(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let limit = query_limit(&query, 30, 1, 100);
    let commits = projects::git_log(&state.settings, &project_id, limit).await?;
    Ok(Json(json!({ "commits": commits })))
}

async fn ai_git_diff(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    Ok(Json(projects::git_diff(&state.settings, &project_id).await?))
}
