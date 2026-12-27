//! Informations système et cartes de services du tableau de bord.
use crate::auth::Auth;
use crate::error::{ApiResult, APP_VERSION};
use crate::services::systemd;
use crate::state::SharedState;
use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/system/overview", get(overview))
        .route("/api/system/info", get(system_info))
}

/// Cartes des services gérés affichées sur le tableau de bord (Minecraft, Discord, Playit, NOVA).
pub async fn build_service_cards(state: &SharedState) -> Vec<Value> {
    let settings = &state.settings;
    let entries: [(&str, String, String, String); 4] = [
        (
            "minecraft",
            format!("Minecraft · {}", settings.minecraft_label),
            settings.minecraft_unit.clone(),
            "/minecraft".to_string(),
        ),
        ("discord", "Bot Discord".to_string(), settings.discord_unit.clone(), "/discord".to_string()),
        ("playit", "Playit".to_string(), settings.playit_unit.clone(), "/playit".to_string()),
        (
            "nova",
            "NOVA Server Manager".to_string(),
            settings.self_unit.clone(),
            format!("/services?unit={}", settings.self_unit),
        ),
    ];
    let unit_names: Vec<String> = entries.iter().map(|e| e.2.clone()).collect();
    let units = systemd::get_many(settings, &unit_names).await;
    let managed = settings.managed_units();
    let mut cards: Vec<Value> = Vec::new();
    for (key, label, unit, href) in entries {
        let empty = json!({});
        let info = units.get(&unit).unwrap_or(&empty);
        let description = info.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let active = info.get("active").and_then(|v| v.as_bool()).unwrap_or(false);
        let failed = info.get("failed").and_then(|v| v.as_bool()).unwrap_or(false);
        let state = info.get("active_state").and_then(|v| v.as_str()).unwrap_or("unknown").to_string();
        let sub_state = info.get("sub_state").and_then(|v| v.as_str()).unwrap_or("unknown").to_string();
        let load_state = info.get("load_state").and_then(|v| v.as_str()).unwrap_or("unknown").to_string();
        let uptime_seconds = info.get("uptime_seconds").cloned().unwrap_or(Value::Null);
        let active_since = info.get("active_since").cloned().unwrap_or(Value::Null);
        let last_change = info.get("last_change").cloned().unwrap_or(Value::Null);
        let last_activity = if last_change.is_null() { active_since.clone() } else { last_change };
        let main_pid = info.get("main_pid").cloned().unwrap_or(Value::Null);
        let error = info.get("error").cloned().unwrap_or(Value::Null);
        let is_managed = managed.iter().any(|u| u == &unit);
        cards.push(json!({
            "key": key,
            "name": label,
            "unit": unit,
            "href": href,
            "description": description,
            "active": active,
            "failed": failed,
            "state": state,
            "sub_state": sub_state,
            "load_state": load_state,
            "uptime_seconds": uptime_seconds,
            "last_activity": last_activity,
            "active_since": active_since,
            "main_pid": main_pid,
            "managed": is_managed,
            "error": error,
        }));
    }
    cards
}

async fn overview(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("system.view")?;
    let info = crate::monitoring::collector::get_system_info();
    let metrics = crate::monitoring::latest_metrics().await;
    let cards = build_service_cards(&state).await;
    Ok(Json(json!({
        "info": info,
        "metrics": metrics,
        "services": cards,
        "maintenance": crate::services::maintenance::read_state(&state.settings),
        "server_time": crate::db::now_iso(),
        "version": APP_VERSION,
    })))
}

async fn system_info(State(_state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("system.view")?;
    Ok(Json(crate::monitoring::collector::get_system_info()))
}
