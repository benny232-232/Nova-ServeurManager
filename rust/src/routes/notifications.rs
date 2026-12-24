//! Centre de notifications : liste, lecture, suppression.
use crate::auth::Auth;
use crate::error::{ApiError, ApiResult};
use crate::services::notifications as notif_service;
use crate::state::SharedState;
use axum::extract::{Path, Query, State};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/notifications", get(list_notifications).delete(clear_all))
        .route("/api/notifications/read-all", post(read_all))
        .route("/api/notifications/{notification_id}/read", post(read_one))
        .route("/api/notifications/{notification_id}", delete(delete_one))
}

fn parse_bool(value: &str) -> bool {
    matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
}

async fn list_notifications(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("notifications.view")?;
    let unread_only = query.get("unread_only").map(|v| parse_bool(v)).unwrap_or(false);
    let limit: i64 = match query.get("limit") {
        None => 100,
        Some(raw) => raw
            .parse::<i64>()
            .ok()
            .filter(|v| (1..=300).contains(v))
            .ok_or_else(|| ApiError::unprocessable("Limite invalide (1 à 300)."))?,
    };
    let conn = state.db.connect()?;
    let listing = notif_service::list_notifications(&conn, unread_only, limit)?;
    Ok(Json(listing))
}

async fn read_all(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("notifications.view")?;
    let conn = state.db.connect()?;
    let updated = notif_service::mark_all_read(&conn)?;
    Ok(Json(json!({ "ok": true, "updated": updated })))
}

async fn read_one(
    State(state): State<SharedState>,
    auth: Auth,
    Path(notification_id): Path<i64>,
) -> ApiResult<Json<Value>> {
    auth.require("notifications.view")?;
    let conn = state.db.connect()?;
    match notif_service::mark_read(&conn, notification_id)? {
        Some(payload) => Ok(Json(payload)),
        None => Err(ApiError::not_found("Notification introuvable.")),
    }
}

async fn delete_one(
    State(state): State<SharedState>,
    auth: Auth,
    Path(notification_id): Path<i64>,
) -> ApiResult<Json<Value>> {
    auth.require("notifications.manage")?;
    let conn = state.db.connect()?;
    if !notif_service::delete_notification(&conn, notification_id)? {
        return Err(ApiError::not_found("Notification introuvable."));
    }
    Ok(Json(json!({ "ok": true })))
}

async fn clear_all(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("notifications.manage")?;
    let conn = state.db.connect()?;
    let deleted = notif_service::clear_notifications(&conn)?;
    Ok(Json(json!({ "ok": true, "deleted": deleted })))
}
