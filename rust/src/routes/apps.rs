//! Pages Discord et Playit : statut, actions et journaux récents.
use crate::auth::{write_audit, Auth, ClientIp};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::services::command::error_summary;
use crate::services::secrets_filter::redact_secrets;
use crate::services::systemd;
use crate::state::SharedState;
use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/apps/discord/status", get(discord_status))
        .route("/api/apps/discord/action", post(discord_action))
        .route("/api/apps/playit/status", get(playit_status))
        .route("/api/apps/playit/action", post(playit_action))
}

#[derive(Deserialize)]
pub struct AppActionRequest {
    pub action: String,
}

async fn do_action(
    state: &SharedState,
    which: &str,
    unit: &str,
    action: &str,
    auth: &Auth,
    ip: Option<&str>,
) -> ApiResult<Json<Value>> {
    if !["start", "stop", "restart"].contains(&action) {
        return Err(ApiError::bad_request("Action non autorisée (start, stop ou restart)."));
    }
    let res = systemd::unit_action(&state.settings, unit, action)
        .await
        .map_err(|exc| ApiError::bad_request(exc.to_string()))?;
    let ok = res.ok();
    {
        let conn = state.db.connect()?;
        write_audit(
            &conn,
            &format!("{which}.action"),
            Some(&auth.user),
            None,
            Some(unit),
            Some(&json!({ "action": action, "ok": ok })),
            ip,
            ok,
        );
    }
    if !ok {
        let detail = redact_secrets(&error_summary(&res), &[]);
        return Err(ApiError::bad_gateway(format!("Échec de l'action {action} : {detail}")));
    }
    let label = match action {
        "start" => "démarré",
        "stop" => "arrêté",
        _ => "redémarré",
    };
    Ok(Json(json!({
        "ok": true,
        "action": action,
        "message": format!("Service {unit} {label}."),
    })))
}

async fn discord_status(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("apps.view")?;
    Ok(Json(crate::discord::get_discord_status(&state.settings).await))
}

async fn discord_action(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<AppActionRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("apps.manage")?;
    let action = payload.action.trim().to_lowercase();
    let unit = state.settings.discord_unit.clone();
    do_action(&state, "discord", &unit, &action, &auth, ip.as_deref()).await
}

async fn playit_status(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("apps.view")?;
    Ok(Json(crate::playit::get_playit_status(&state.settings).await))
}

async fn playit_action(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<AppActionRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("apps.manage")?;
    let action = payload.action.trim().to_lowercase();
    let unit = state.settings.playit_unit.clone();
    do_action(&state, "playit", &unit, &action, &auth, ip.as_deref()).await
}
