//! Route du mode maintenance : lecture pour tous, changement pour les admins.
use crate::auth::Auth;
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::services::maintenance;
use crate::state::SharedState;
use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::Value;

pub fn router() -> Router<SharedState> {
    Router::new().route("/api/maintenance", get(status).post(set_status))
}

#[derive(Deserialize)]
pub struct MaintenanceRequest {
    pub enabled: bool,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub minutes: Option<i64>,
}

async fn status(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("system.view")?;
    Ok(Json(maintenance::read_state(&state.settings)))
}

async fn set_status(
    State(state): State<SharedState>,
    auth: Auth,
    ApiJson(payload): ApiJson<MaintenanceRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("settings.manage")?;
    let message = payload.message.unwrap_or_default();
    let next = maintenance::write_state(&state.settings, payload.enabled, &message, payload.minutes)
        .map_err(|err| {
            tracing::warn!("Mode maintenance non enregistré : {err}");
            ApiError::internal("Impossible d'enregistrer le mode maintenance.")
        })?;
    Ok(Json(next))
}
