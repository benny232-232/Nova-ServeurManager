//! Aide IA : passe la question au service `nova-help-ai` (hors de NOVA).
use crate::auth::Auth;
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::state::SharedState;
use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

const MAX_QUESTION: usize = 500;

pub fn router() -> Router<SharedState> {
    Router::new().route("/api/help/ask", post(ask))
}

#[derive(Deserialize)]
pub struct AskRequest {
    pub question: String,
    pub lang: Option<String>,
}

async fn ask(
    State(state): State<SharedState>,
    auth: Auth,
    ApiJson(payload): ApiJson<AskRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("system.view")?;

    let question = payload.question.trim().to_string();
    if question.is_empty() {
        return Err(ApiError::unprocessable("Question vide."));
    }
    if question.chars().count() > MAX_QUESTION {
        return Err(ApiError::unprocessable("Question trop longue (500 caractères maximum)."));
    }

    let base = state
        .settings
        .help_ai_url
        .trim()
        .trim_end_matches('/')
        .to_string();
    if base.is_empty() {
        return Err(ApiError::service_unavailable(
            "L'aide IA n'est pas configurée sur ce serveur (NOVA_HELP_AI_URL).",
        ));
    }

    let lang = match payload.lang.as_deref() {
        Some("en") => "en",
        _ => "fr",
    };

    let timeout = Duration::from_secs_f64(state.settings.help_ai_timeout_seconds.max(1.0));
    let client = reqwest::Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|_| ApiError::internal("Client HTTP indisponible."))?;

    let mut request = client
        .post(format!("{base}/v1/chat"))
        .json(&json!({ "question": question, "lang": lang }));
    if !state.settings.help_ai_key.is_empty() {
        request = request.header("X-Api-Key", &state.settings.help_ai_key);
    }

    let response = request
        .send()
        .await
        .map_err(|_| ApiError::bad_gateway("Le service d'aide ne répond pas."))?;

    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(ApiError::bad_gateway(
            "Clé du service d'aide refusée (NOVA_HELP_AI_KEY).",
        ));
    }
    if !response.status().is_success() {
        return Err(ApiError::bad_gateway("Le service d'aide a renvoyé une erreur."));
    }

    let body: Value = response
        .json()
        .await
        .map_err(|_| ApiError::bad_gateway("Réponse du service d'aide illisible."))?;
    Ok(Json(body))
}
