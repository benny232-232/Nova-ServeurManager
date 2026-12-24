//! Assistant de développement NOVA AI Studio : POST /api/ai/projects/{project_id}/assistant
use crate::ai::errors::AIError;
use crate::ai::{assistant as assistant_service, files as files_service, paths::project_rel, projects::append_event};
use crate::auth::Auth;
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::state::SharedState;
use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

const MAX_MODE: usize = 40;
const MAX_QUESTION: usize = 4000;
const MAX_CODE: usize = 1_000_000;
const MAX_ERROR: usize = 12_000;
const MAX_PATH: usize = 500;
const MAX_FUNCTION_NAME: usize = 120;

fn default_mode() -> String {
    "general".to_string()
}

#[derive(Deserialize)]
pub struct AssistantRequest {
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default)]
    pub question: String,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub function_name: Option<String>,
}

pub fn router() -> Router<SharedState> {
    Router::new().route("/api/ai/projects/{project_id}/assistant", post(ai_assistant))
}

fn too_long(field: &str) -> ApiError {
    ApiError::unprocessable(format!("Le champ « {field} » est trop long."))
}

fn validate(payload: &AssistantRequest) -> ApiResult<()> {
    if payload.mode.chars().count() > MAX_MODE {
        return Err(too_long("mode"));
    }
    if payload.question.chars().count() > MAX_QUESTION {
        return Err(too_long("question"));
    }
    if payload.code.chars().count() > MAX_CODE {
        return Err(too_long("code"));
    }
    if payload.error.chars().count() > MAX_ERROR {
        return Err(too_long("error"));
    }
    if let Some(path) = &payload.path {
        if path.chars().count() > MAX_PATH {
            return Err(too_long("path"));
        }
    }
    if let Some(name) = &payload.function_name {
        if name.chars().count() > MAX_FUNCTION_NAME {
            return Err(too_long("function_name"));
        }
    }
    Ok(())
}

async fn ai_assistant(
    State(state): State<SharedState>,
    auth: Auth,
    Path(project_id): Path<String>,
    ApiJson(payload): ApiJson<AssistantRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.view")?;
    validate(&payload)?;
    let settings = &state.settings;
    let mut code = payload.code.clone();
    let mut filename = "script.py".to_string();
    if let Some(path) = payload.path.as_deref().filter(|p| !p.is_empty()) {
        let (target, normalized) = project_rel(settings, &project_id, path, false)?;
        filename = normalized;
        if code.is_empty() {
            if target.is_file() {
                match files_service::read_file(settings, &project_id, path) {
                    Ok(value) => {
                        code = value.get("content").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    }
                    Err(_) => code = String::new(),
                }
            }
            if code.is_empty() {
                return Err(AIError::new("Fichier introuvable ou illisible pour l'assistant.", 404).into());
            }
        }
    }
    let mode = payload.mode.clone();
    let mut result = if mode == "improve" {
        assistant_service::improve_code(&code, &filename)
    } else if (mode == "analyze" || mode == "analyze_code") && !code.is_empty() {
        assistant_service::analyze_code(&code, &filename)
    } else if mode == "explain_function" && !code.is_empty() {
        assistant_service::explain_function(&code, payload.function_name.as_deref())
    } else {
        assistant_service::run_assistant(
            &mode,
            &payload.question,
            &code,
            &payload.error,
            &filename,
            payload.function_name.as_deref(),
        )
    };
    if !code.is_empty() {
        if let Some(analysis) = result.get_mut("analysis").and_then(|v| v.as_object_mut()) {
            analysis.insert("filename".to_string(), json!(filename));
        }
    }
    if let Some(obj) = result.as_object_mut() {
        let suggestions = obj.get("suggestions").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        obj.insert("suggestions".to_string(), Value::Array(suggestions));
        obj.insert("applied".to_string(), json!(false));
    }
    let result_mode = result.get("mode").and_then(|v| v.as_str()).map(|s| s.to_string());
    let event_mode = result_mode.unwrap_or_else(|| mode.clone());
    let title = format!("Assistant : {event_mode}");
    append_event(
        settings,
        &project_id,
        "assistant.used",
        &title,
        None,
        Some(auth.user.username.as_str()),
        Some(json!({ "mode": event_mode })),
    );
    Ok(Json(result))
}
