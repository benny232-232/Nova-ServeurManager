//! Routes REST des modèles NOVA AI Studio (`/api/ai/projects/{project_id}/models...`).
use crate::ai::errors::AIError;
use crate::ai::models as models_service;
use crate::auth::Auth;
use crate::config::Settings;
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::state::SharedState;
use axum::body::Bytes;
use axum::extract::{Multipart, Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
struct ModelSaveRequest {
    #[serde(default)]
    run_id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    notes: String,
}

#[derive(Deserialize)]
struct ModelCompareRequest {
    #[serde(default)]
    ids: Vec<String>,
}

fn default_split() -> String {
    "test".to_string()
}

#[derive(Deserialize)]
struct ModelEvaluateRequest {
    #[serde(default)]
    dataset_id: String,
    #[serde(default = "default_split")]
    split: String,
}

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/ai/projects/{project_id}/models", get(list_models))
        .route(
            "/api/ai/projects/{project_id}/models/from-run",
            post(save_model),
        )
        .route(
            "/api/ai/projects/{project_id}/models/import",
            post(import_model),
        )
        .route(
            "/api/ai/projects/{project_id}/models/compare",
            post(compare_models),
        )
        .route(
            "/api/ai/projects/{project_id}/models/{model_id}",
            get(get_model).delete(delete_model),
        )
        .route(
            "/api/ai/projects/{project_id}/models/{model_id}/duplicate",
            post(duplicate_model),
        )
        .route(
            "/api/ai/projects/{project_id}/models/{model_id}/export",
            get(export_model),
        )
        .route(
            "/api/ai/projects/{project_id}/models/{model_id}/network",
            get(model_network),
        )
        .route(
            "/api/ai/projects/{project_id}/models/{model_id}/evaluate",
            post(evaluate_model),
        )
}

fn require_enabled(settings: &Settings) -> Result<(), AIError> {
    if !settings.ai_enabled {
        return Err(AIError::new(
            "NOVA AI Studio est désactivé (NOVA_AI_ENABLED=false).",
            403,
        ));
    }
    Ok(())
}

async fn list_models(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let items = models_service::list_models(&state.settings, &project_id)?;
    Ok(Json(json!({ "models": items })))
}

async fn save_model(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    ApiJson(payload): ApiJson<ModelSaveRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let run_id_len = payload.run_id.chars().count();
    if !(3..=120).contains(&run_id_len) {
        return Err(ApiError::unprocessable(
            "Le champ « run_id » doit contenir entre 3 et 120 caractères.",
        ));
    }
    if let Some(name) = &payload.name {
        if name.chars().count() > 60 {
            return Err(ApiError::unprocessable(
                "Le nom du modèle ne doit pas dépasser 60 caractères.",
            ));
        }
    }
    if payload.notes.chars().count() > 500 {
        return Err(ApiError::unprocessable(
            "Le champ « notes » ne doit pas dépasser 500 caractères.",
        ));
    }
    let model = models_service::save_model_from_run(
        &state.settings,
        &project_id,
        &payload.run_id,
        payload.name.as_deref(),
        &payload.notes,
        Some(auth.user.username.as_str()),
    )?;
    Ok(Json(model))
}

async fn import_model(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    mut multipart: Multipart,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    require_enabled(&state.settings)?;
    let mut filename: Option<String> = None;
    let mut data: Option<Vec<u8>> = None;
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(err) => {
                return Err(ApiError::bad_request(format!(
                    "Téléversement invalide : {err}"
                )))
            }
        };
        if field.name() == Some("file") {
            let fname = field.file_name().map(|s| s.to_string());
            let bytes = field
                .bytes()
                .await
                .map_err(|err| ApiError::bad_request(format!("Téléversement invalide : {err}")))?;
            filename = Some(
                fname
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| "modele.novamodel".to_string()),
            );
            data = Some(bytes.to_vec());
        }
    }
    let Some(data) = data else {
        return Err(ApiError::unprocessable("Fichier manquant."));
    };
    let filename = filename.unwrap_or_else(|| "modele.novamodel".to_string());
    let model = models_service::import_model(
        &state.settings,
        &project_id,
        &data,
        &filename,
        Some(auth.user.username.as_str()),
    )?;
    Ok(Json(model))
}

async fn compare_models(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    ApiJson(payload): ApiJson<ModelCompareRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    if payload.ids.len() < 2 || payload.ids.len() > 4 {
        return Err(ApiError::unprocessable(
            "Sélectionnez 2 à 4 modèles à comparer.",
        ));
    }
    let result = models_service::compare_models(&state.settings, &project_id, &payload.ids)?;
    Ok(Json(result))
}

async fn get_model(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, model_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let model = models_service::get_model(&state.settings, &project_id, &model_id)?;
    Ok(Json(model))
}

async fn delete_model(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, model_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    models_service::delete_model(
        &state.settings,
        &project_id,
        &model_id,
        Some(auth.user.username.as_str()),
    )?;
    Ok(Json(json!({ "ok": true })))
}

async fn duplicate_model(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, model_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let mut name: Option<String> = None;
    if !body.iter().all(|byte| byte.is_ascii_whitespace()) {
        let parsed: Value = serde_json::from_slice(&body)
            .map_err(|_| ApiError::unprocessable("Corps JSON invalide."))?;
        if !parsed.is_null() {
            let Some(obj) = parsed.as_object() else {
                return Err(ApiError::unprocessable("Corps JSON invalide."));
            };
            if let Some(value) = obj.get("name") {
                if !value.is_null() {
                    let Some(text) = value.as_str() else {
                        return Err(ApiError::unprocessable(
                            "Le champ « name » doit être une chaîne de caractères.",
                        ));
                    };
                    if text.chars().count() > 60 {
                        return Err(ApiError::unprocessable(
                            "Le nom du modèle ne doit pas dépasser 60 caractères.",
                        ));
                    }
                    name = Some(text.to_string());
                }
            }
        }
    }
    let model = models_service::duplicate_model(
        &state.settings,
        &project_id,
        &model_id,
        name.as_deref(),
        Some(auth.user.username.as_str()),
    )?;
    Ok(Json(model))
}

async fn export_model(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, model_id)): Path<(String, String)>,
) -> ApiResult<Response> {
    auth.require("ai.view")?;
    let (data, filename) = models_service::export_model(&state.settings, &project_id, &model_id)?;
    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream".to_string()),
        (
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        ),
        (header::CACHE_CONTROL, "no-store".to_string()),
    ];
    Ok((headers, data).into_response())
}

async fn model_network(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, model_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let result = models_service::model_network(&state.settings, &project_id, &model_id)?;
    Ok(Json(result))
}

async fn evaluate_model(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, model_id)): Path<(String, String)>,
    ApiJson(payload): ApiJson<ModelEvaluateRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let dataset_len = payload.dataset_id.chars().count();
    if !(1..=80).contains(&dataset_len) {
        return Err(ApiError::unprocessable(
            "Le champ « dataset_id » est invalide.",
        ));
    }
    if !["all", "train", "val", "test"].contains(&payload.split.as_str()) {
        return Err(ApiError::unprocessable("Le champ « split » est invalide."));
    }
    let result = models_service::evaluate_model(
        &state.settings,
        &project_id,
        &model_id,
        &payload.dataset_id,
        &payload.split,
    )?;
    Ok(Json(result))
}
