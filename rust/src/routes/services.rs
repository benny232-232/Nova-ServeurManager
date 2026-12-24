//! Page systemd : liste, détails, actions contrôlées et journaux.
use crate::auth::{write_audit, Auth, ClientIp};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::routes::system::build_service_cards;
use crate::services::command::error_summary;
use crate::services::secrets_filter::redact_secrets;
use crate::services::{rcon_password, systemd};
use crate::state::SharedState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/services", get(list_services))
        .route("/api/services/managed", get(managed_services))
        .route("/api/services/{unit}", get(service_detail))
        .route("/api/services/{unit}/action", post(service_action))
        .route("/api/services/{unit}/logs", get(service_logs))
}

#[derive(Deserialize)]
pub struct ServiceActionRequest {
    pub action: String,
}

async fn list_services(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("services.view")?;
    let settings = &state.settings;
    let units = systemd::list_units(settings)
        .await
        .map_err(|exc| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, exc.to_string()))?;
    let count = units.len();
    let active = units.iter().filter(|u| u.get("active").and_then(|v| v.as_bool()).unwrap_or(false)).count();
    let failed = units.iter().filter(|u| u.get("failed").and_then(|v| v.as_bool()).unwrap_or(false)).count();
    Ok(Json(json!({
        "units": units,
        "managed_units": settings.managed_units(),
        "count": count,
        "active": active,
        "failed": failed,
    })))
}

async fn managed_services(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("services.view")?;
    Ok(Json(json!({ "services": build_service_cards(&state).await })))
}

async fn service_detail(
    State(state): State<SharedState>,
    auth: Auth,
    Path(unit): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("services.view")?;
    match systemd::get_unit(&state.settings, &unit).await {
        Ok(value) => Ok(Json(value)),
        Err(exc) => {
            let message = exc.to_string();
            let status = if message.to_lowercase().contains("introuvable") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            Err(ApiError::new(status, message))
        }
    }
}

async fn service_action(
    State(state): State<SharedState>,
    auth: Auth,
    Path(unit): Path<String>,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<ServiceActionRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("services.manage")?;
    let settings = &state.settings;
    let action = payload.action.trim().to_lowercase();
    if !systemd::ALLOWED_ACTIONS.contains(&action.as_str()) {
        return Err(ApiError::bad_request("Action non autorisée."));
    }
    if !settings.managed_units().iter().any(|u| u == &unit) {
        let conn = state.db.connect()?;
        write_audit(
            &conn,
            "services.action",
            Some(&auth.user),
            None,
            Some(&unit),
            Some(&json!({ "action": action })),
            ip.as_deref(),
            false,
        );
        return Err(ApiError::forbidden(
            "Ce service n'est pas dans la liste des unités gérées par NOVA (NOVA_MANAGED_UNITS).",
        ));
    }
    let res = systemd::unit_action(settings, &unit, &action)
        .await
        .map_err(|exc| ApiError::bad_request(exc.to_string()))?;
    let ok = res.ok();
    {
        let conn = state.db.connect()?;
        write_audit(
            &conn,
            "services.action",
            Some(&auth.user),
            None,
            Some(&unit),
            Some(&json!({ "action": action, "ok": ok, "returncode": res.returncode })),
            ip.as_deref(),
            ok,
        );
    }
    if !ok {
        let detail = redact_secrets(&error_summary(&res), &[]);
        let stderr_lower = res.stderr.to_lowercase();
        let status = if stderr_lower.contains("password is required") || stderr_lower.contains("not allowed") {
            StatusCode::FORBIDDEN
        } else {
            StatusCode::BAD_GATEWAY
        };
        return Err(ApiError::new(status, format!("Échec de l'action {action} sur {unit} : {detail}")));
    }
    let label = match action.as_str() {
        "start" => "démarré",
        "stop" => "arrêté",
        "restart" => "redémarré",
        "enable" => "activé au démarrage",
        "disable" => "désactivé au démarrage",
        other => other,
    };
    Ok(Json(json!({
        "ok": true,
        "unit": unit,
        "action": action,
        "message": format!("Service {unit} {label}."),
    })))
}

async fn service_logs(
    State(state): State<SharedState>,
    auth: Auth,
    Path(unit): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("logs.view")?;
    let lines = match query.get("lines") {
        Some(raw) => match raw.trim().parse::<i64>() {
            Ok(value) if (1..=2000).contains(&value) => value,
            _ => return Err(ApiError::unprocessable("Paramètre 'lines' invalide (1 à 2000).")),
        },
        None => 200,
    };
    let since = query.get("since").cloned().filter(|s| !s.is_empty());
    if let Some(value) = &since {
        if value.chars().count() > 64 {
            return Err(ApiError::unprocessable("Paramètre 'since' trop long (64 caractères maximum)."));
        }
    }
    let priority = query.get("priority").cloned().filter(|s| !s.is_empty());
    if let Some(value) = &priority {
        if value.chars().count() > 16 {
            return Err(ApiError::unprocessable("Paramètre 'priority' trop long (16 caractères maximum)."));
        }
    }
    let res = systemd::journal_logs(
        &state.settings,
        &unit,
        lines,
        since.as_deref(),
        priority.as_deref(),
        false,
        20.0,
    )
    .await
    .map_err(|exc| ApiError::bad_request(exc.to_string()))?;
    let valid_unit = systemd::validate_unit(&unit).map_err(|exc| ApiError::bad_request(exc.to_string()))?;
    let extra = vec![rcon_password(&state.settings).unwrap_or_default()];
    let text = redact_secrets(res.stdout.trim_end(), &extra);
    let log_lines: Vec<String> = if text.is_empty() {
        Vec::new()
    } else {
        text.lines().map(|line| line.to_string()).collect()
    };
    let error: Value = if res.ok() || !log_lines.is_empty() {
        Value::Null
    } else {
        json!(redact_secrets(&error_summary(&res), &extra))
    };
    Ok(Json(json!({
        "unit": valid_unit,
        "lines": log_lines,
        "text": text,
        "error": error,
    })))
}
