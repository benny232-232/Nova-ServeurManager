//! Page alimentation : extinction, redémarrage, annulation (confirmation forte + mot de passe).
use crate::auth::{verify_password, write_audit, Auth, ClientIp};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::services::power as power_service;
use crate::state::SharedState;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

pub fn router() -> Router<SharedState> {
    Router::new().route("/api/power/action", post(power_action))
}

#[derive(Deserialize)]
pub struct PowerRequest {
    pub action: String,
    #[serde(default)]
    pub delay_minutes: i64,
    pub confirm_text: String,
    pub password: String,
}

async fn power_action(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<PowerRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("power.manage")?;
    let action = payload.action.as_str();
    let Some(expected) = power_service::confirm_text(action) else {
        return Err(ApiError::unprocessable("Action d'alimentation invalide."));
    };
    if payload.confirm_text.chars().count() > 32 {
        return Err(ApiError::unprocessable("Texte de confirmation trop long."));
    }
    if payload.password.is_empty() || payload.password.chars().count() > 256 {
        return Err(ApiError::unprocessable("Mot de passe invalide."));
    }
    if payload.confirm_text.trim().to_uppercase() != expected {
        return Err(ApiError::bad_request(format!(
            "Texte de confirmation incorrect. Saisissez « {expected} » pour confirmer."
        )));
    }

    let password_hash: Option<String> = {
        let conn = state.db.connect()?;
        conn.query_row("SELECT password_hash FROM users WHERE id = ?1", params![auth.user.id], |row| row.get(0))
            .optional()?
    };
    let valid = password_hash.map(|hash| verify_password(&hash, &payload.password)).unwrap_or(false);
    if !valid {
        let action_name = format!("power.{action}");
        if let Ok(conn) = state.db.connect() {
            write_audit(
                &conn,
                action_name.as_str(),
                Some(&auth.user),
                None,
                Some(action),
                Some(&json!({ "reason": "mot de passe incorrect" })),
                ip.as_deref(),
                false,
            );
        }
        return Err(ApiError::unauthorized("Mot de passe incorrect. Opération annulée."));
    }

    let action_name = format!("power.{action}");
    match power_service::execute_power_action(&state.settings, action, payload.delay_minutes).await {
        Err(exc) => {
            if let Ok(conn) = state.db.connect() {
                write_audit(
                    &conn,
                    action_name.as_str(),
                    Some(&auth.user),
                    None,
                    Some(action),
                    Some(&json!({ "error": &exc.message })),
                    ip.as_deref(),
                    false,
                );
            }
            Err(ApiError::new(
                StatusCode::from_u16(exc.status_code).unwrap_or(StatusCode::BAD_REQUEST),
                exc.message,
            ))
        }
        Ok(result) => {
            if let Ok(conn) = state.db.connect() {
                write_audit(
                    &conn,
                    action_name.as_str(),
                    Some(&auth.user),
                    None,
                    Some(action),
                    Some(&json!({ "delay_minutes": payload.delay_minutes })),
                    ip.as_deref(),
                    true,
                );
            }
            Ok(Json(result))
        }
    }
}
