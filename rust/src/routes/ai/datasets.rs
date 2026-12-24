//! Routes REST des datasets NOVA AI Studio (`/api/ai/projects/{project_id}/datasets...`).
use crate::ai::datasets as datasets_service;
use crate::ai::errors::AIError;
use crate::auth::Auth;
use crate::config::Settings;
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::state::SharedState;
use axum::extract::{Multipart, Path, Query, State};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

#[derive(Deserialize)]
struct DatasetCreateRequest {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    columns: Value,
    #[serde(default)]
    rows: Value,
    #[serde(default)]
    split: Option<Value>,
}

#[derive(Deserialize)]
struct RowPayload {
    #[serde(default)]
    values: Option<Value>,
    #[serde(default)]
    row: Option<Value>,
    #[serde(default)]
    rows: Option<Value>,
}

impl RowPayload {
    fn into_map(self, include_rows: bool) -> Map<String, Value> {
        let mut map = Map::new();
        if let Some(value) = self.values {
            if !value.is_null() {
                map.insert("values".to_string(), value);
            }
        }
        if let Some(value) = self.row {
            if !value.is_null() {
                map.insert("row".to_string(), value);
            }
        }
        if include_rows {
            if let Some(value) = self.rows {
                if !value.is_null() {
                    map.insert("rows".to_string(), value);
                }
            }
        }
        map
    }
}

pub fn router() -> Router<SharedState> {
    Router::new()
        .route(
            "/api/ai/projects/{project_id}/datasets",
            get(list_datasets).post(create_dataset),
        )
        .route("/api/ai/projects/{project_id}/datasets/import", post(import_dataset))
        .route(
            "/api/ai/projects/{project_id}/datasets/{dataset_id}",
            get(get_dataset).patch(update_dataset).delete(delete_dataset),
        )
        .route(
            "/api/ai/projects/{project_id}/datasets/{dataset_id}/rows",
            get(dataset_rows).post(add_dataset_rows),
        )
        .route(
            "/api/ai/projects/{project_id}/datasets/{dataset_id}/rows/{index}",
            patch(update_dataset_row).delete(delete_dataset_row),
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

async fn list_datasets(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let datasets = datasets_service::list_datasets(&state.settings, &project_id)?;
    Ok(Json(json!({ "datasets": datasets })))
}

async fn import_dataset(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    mut multipart: Multipart,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    require_enabled(&state.settings)?;
    let mut filename: Option<String> = None;
    let mut data: Option<Vec<u8>> = None;
    let mut name: Option<String> = None;
    let mut description = String::new();
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(err) => return Err(ApiError::bad_request(format!("Téléversement invalide : {err}"))),
        };
        let field_name = field.name().unwrap_or("").to_string();
        match field_name.as_str() {
            "file" => {
                let fname = field.file_name().map(|s| s.to_string());
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|err| ApiError::bad_request(format!("Téléversement invalide : {err}")))?;
                filename = Some(fname.filter(|n| !n.is_empty()).unwrap_or_else(|| "dataset.csv".to_string()));
                data = Some(bytes.to_vec());
            }
            "name" => {
                let text = field
                    .text()
                    .await
                    .map_err(|err| ApiError::bad_request(format!("Formulaire invalide : {err}")))?;
                if !text.is_empty() {
                    name = Some(text);
                }
            }
            "description" => {
                description = field
                    .text()
                    .await
                    .map_err(|err| ApiError::bad_request(format!("Formulaire invalide : {err}")))?;
            }
            _ => {}
        }
    }
    let Some(data) = data else {
        return Err(ApiError::unprocessable("Fichier manquant."));
    };
    let filename = filename.unwrap_or_else(|| "dataset.csv".to_string());
    let dataset = datasets_service::import_dataset(
        &state.settings,
        &project_id,
        &filename,
        &data,
        name.as_deref(),
        &description,
        Some(auth.user.username.as_str()),
    )?;
    Ok(Json(dataset))
}

async fn create_dataset(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    ApiJson(payload): ApiJson<DatasetCreateRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    require_enabled(&state.settings)?;
    let dataset = datasets_service::create_manual_dataset(
        &state.settings,
        &project_id,
        &payload.name,
        payload.columns,
        payload.rows,
        &payload.description,
        payload.split,
        Some(auth.user.username.as_str()),
    )?;
    Ok(Json(dataset))
}

async fn get_dataset(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, dataset_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let dataset = datasets_service::get_dataset(&state.settings, &project_id, &dataset_id)?;
    Ok(Json(dataset))
}

async fn update_dataset(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, dataset_id)): Path<(String, String)>,
    ApiJson(payload): ApiJson<Value>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let Some(object) = payload.as_object() else {
        return Err(ApiError::unprocessable("Corps JSON invalide."));
    };
    let mut update = Map::new();
    for key in ["name", "description", "split", "columns"] {
        if let Some(value) = object.get(key) {
            if !value.is_null() {
                update.insert(key.to_string(), value.clone());
            }
        }
    }
    let dataset = datasets_service::update_dataset(
        &state.settings,
        &project_id,
        &dataset_id,
        &update,
        Some(auth.user.username.as_str()),
    )?;
    Ok(Json(dataset))
}

async fn delete_dataset(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, dataset_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    datasets_service::delete_dataset(
        &state.settings,
        &project_id,
        &dataset_id,
        Some(auth.user.username.as_str()),
    )?;
    Ok(Json(json!({ "ok": true })))
}

async fn dataset_rows(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, dataset_id)): Path<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    let split = query.get("split").cloned().unwrap_or_else(|| "all".to_string());
    if !["all", "train", "val", "test"].contains(&split.as_str()) {
        return Err(ApiError::unprocessable("Paramètre 'split' invalide."));
    }
    let offset: i64 = match query.get("offset") {
        Some(raw) => raw
            .parse::<i64>()
            .map_err(|_| ApiError::unprocessable("Paramètre 'offset' invalide."))?,
        None => 0,
    };
    if offset < 0 {
        return Err(ApiError::unprocessable("Paramètre 'offset' invalide."));
    }
    let limit: i64 = match query.get("limit") {
        Some(raw) => raw
            .parse::<i64>()
            .map_err(|_| ApiError::unprocessable("Paramètre 'limit' invalide."))?,
        None => 100,
    };
    if !(1..=1000).contains(&limit) {
        return Err(ApiError::unprocessable("Paramètre 'limit' invalide."));
    }
    let page = datasets_service::preview_dataset(
        &state.settings,
        &project_id,
        &dataset_id,
        &split,
        offset as usize,
        limit as usize,
    )?;
    Ok(Json(page))
}

async fn add_dataset_rows(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, dataset_id)): Path<(String, String)>,
    ApiJson(payload): ApiJson<RowPayload>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let body = payload.into_map(true);
    let dataset = datasets_service::add_rows(
        &state.settings,
        &project_id,
        &dataset_id,
        &body,
        Some(auth.user.username.as_str()),
    )?;
    Ok(Json(dataset))
}

async fn update_dataset_row(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, dataset_id, index)): Path<(String, String, i64)>,
    ApiJson(payload): ApiJson<RowPayload>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let body = payload.into_map(false);
    let dataset = datasets_service::update_row(
        &state.settings,
        &project_id,
        &dataset_id,
        index,
        &body,
        Some(auth.user.username.as_str()),
    )?;
    Ok(Json(dataset))
}

async fn delete_dataset_row(
    State(state): State<SharedState>,
    auth: Auth,
    Path((project_id, dataset_id, index)): Path<(String, String, i64)>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.use")?;
    let dataset = datasets_service::delete_row(&state.settings, &project_id, &dataset_id, index)?;
    Ok(Json(dataset))
}
