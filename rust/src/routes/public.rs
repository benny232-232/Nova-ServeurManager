//! Statut public : la page `/statut` de NOVA, sans connexion.
//!
//! La route ne renvoie que version, état actif des services gérés et mode
//! maintenance. Aucun chemin, IP ni identifiant de compte.
use crate::db::now_iso;
use crate::error::{ApiError, ApiResult, APP_VERSION};
use crate::routes::system::build_service_cards;
use crate::services::maintenance;
use crate::state::SharedState;
use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};

pub fn router() -> Router<SharedState> {
    Router::new().route("/api/public/status", get(status))
}

async fn status(State(state): State<SharedState>) -> ApiResult<Json<Value>> {
    // Désactivé par défaut : il faut NOVA_PUBLIC_STATUS=true sur le serveur.
    if !state.settings.public_status {
        return Err(ApiError::not_found("Le statut public est désactivé."));
    }
    let services: Vec<Value> = build_service_cards(&state)
        .await
        .into_iter()
        .map(|card| {
            json!({
                "key": card.get("key").cloned().unwrap_or(Value::Null),
                "name": card.get("name").cloned().unwrap_or(Value::Null),
                "active": card.get("active").and_then(|v| v.as_bool()).unwrap_or(false),
                "failed": card.get("failed").and_then(|v| v.as_bool()).unwrap_or(false),
            })
        })
        .collect();
    let maintenance_state = maintenance::read_state(&state.settings);
    let maintenance_on = maintenance_state
        .get("enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let down = services
        .iter()
        .any(|service| !service.get("active").and_then(|v| v.as_bool()).unwrap_or(false));

    Ok(Json(json!({
        "app": "NOVA Server Manager",
        "version": APP_VERSION,
        "time": now_iso(),
        "maintenance": maintenance_state,
        "services": services,
        "healthy": !down || maintenance_on,
    })))
}
