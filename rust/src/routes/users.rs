//! Gestion des comptes utilisateurs et journal d'audit (administrateurs).
use crate::auth::{
    hash_password, permissions_for, validate_password_strength, write_audit, Auth, ClientIp, ROLES,
};
use crate::db::{iso_from_db, now_db};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::state::SharedState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, patch};
use axum::{Json, Router};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::LazyLock;

static USERNAME_RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^[A-Za-z0-9_.-]{3,32}$").unwrap());

#[derive(Deserialize)]
pub struct UserCreateRequest {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default = "default_role")]
    pub role: String,
}

fn default_role() -> String {
    "viewer".to_string()
}

#[derive(Deserialize)]
pub struct UserUpdateRequest {
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub is_active: Option<bool>,
    #[serde(default)]
    pub password: Option<String>,
}

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/users", get(list_users).post(create_user))
        .route("/api/users/{user_id}", patch(update_user).delete(delete_user))
        .route("/api/audit", get(list_audit))
}

fn row_to_public(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let id: i64 = row.get(0)?;
    let username: String = row.get(1)?;
    let role: String = row.get(2)?;
    let is_active: i64 = row.get(3)?;
    let created_at: Option<String> = row.get(4)?;
    let last_login_at: Option<String> = row.get(5)?;
    Ok(json!({
        "id": id,
        "username": username,
        "role": role,
        "is_active": is_active != 0,
        "permissions": permissions_for(&role),
        "created_at": iso_from_db(created_at),
        "last_login_at": iso_from_db(last_login_at),
    }))
}

fn active_admin_count(conn: &rusqlite::Connection, exclude_id: Option<i64>) -> rusqlite::Result<i64> {
    match exclude_id {
        Some(exclude) => conn.query_row(
            "SELECT COUNT(*) FROM users WHERE role = 'admin' AND is_active = 1 AND id != ?1",
            params![exclude],
            |row| row.get(0),
        ),
        None => conn.query_row(
            "SELECT COUNT(*) FROM users WHERE role = 'admin' AND is_active = 1",
            [],
            |row| row.get(0),
        ),
    }
}

async fn list_users(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("users.manage")?;
    let conn = state.db.connect()?;
    let mut stmt = conn.prepare(
        "SELECT id, username, role, is_active, created_at, last_login_at FROM users ORDER BY username ASC",
    )?;
    let rows = stmt.query_map([], row_to_public)?;
    let mut users = Vec::new();
    for row in rows {
        users.push(row?);
    }
    Ok(Json(json!({ "users": users })))
}

async fn create_user(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<UserCreateRequest>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require("users.manage")?;
    let username = payload.username.trim().to_string();
    if !USERNAME_RE.is_match(&username) {
        return Err(ApiError::bad_request(
            "Nom d'utilisateur invalide (3 à 32 caractères : lettres, chiffres, . _ -).",
        ));
    }
    if !ROLES.contains(&payload.role.as_str()) {
        return Err(ApiError::bad_request("Rôle invalide."));
    }
    let conn = state.db.connect()?;
    let exists: Option<i64> = conn
        .query_row("SELECT id FROM users WHERE username = ?1", params![username], |r| r.get(0))
        .optional()?;
    if exists.is_some() {
        return Err(ApiError::conflict("Ce nom d'utilisateur existe déjà."));
    }
    let issues = validate_password_strength(&payload.password, Some(&username));
    if !issues.is_empty() {
        return Err(ApiError::bad_request(issues.join(" ")));
    }
    let hash = hash_password(&payload.password);
    let now = now_db();
    conn.execute(
        "INSERT INTO users (username, password_hash, role, is_active, created_at, updated_at, last_login_at)
         VALUES (?1, ?2, ?3, 1, ?4, ?4, NULL)",
        params![username, hash, payload.role, now],
    )?;
    let user_id = conn.last_insert_rowid();
    let user = conn.query_row(
        "SELECT id, username, role, is_active, created_at, last_login_at FROM users WHERE id = ?1",
        params![user_id],
        row_to_public,
    )?;
    write_audit(
        &conn,
        "users.create",
        Some(&auth.user),
        None,
        Some(&username),
        Some(&json!({ "role": payload.role })),
        ip.as_deref(),
        true,
    );
    Ok((StatusCode::CREATED, Json(json!({ "user": user }))))
}

async fn update_user(
    State(state): State<SharedState>,
    auth: Auth,
    Path(user_id): Path<i64>,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<UserUpdateRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("users.manage")?;
    let conn = state.db.connect()?;
    let row = conn
        .query_row(
            "SELECT id, username, role, is_active, password_hash FROM users WHERE id = ?1",
            params![user_id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?;
    let Some((id, username, mut role, mut is_active, mut password_hash)) = row else {
        return Err(ApiError::not_found("Utilisateur introuvable."));
    };
    let mut changes = serde_json::Map::new();

    if let Some(new_role) = &payload.role {
        if new_role != &role {
            if !ROLES.contains(&new_role.as_str()) {
                return Err(ApiError::bad_request("Rôle invalide."));
            }
            if role == "admin" && new_role != "admin" && active_admin_count(&conn, Some(id))? == 0 {
                return Err(ApiError::bad_request("Impossible de retirer le dernier administrateur actif."));
            }
            role = new_role.clone();
            changes.insert("role".into(), json!(new_role));
        }
    }
    if let Some(new_active) = payload.is_active {
        if new_active != (is_active != 0) {
            if !new_active && id == auth.user.id {
                return Err(ApiError::bad_request("Vous ne pouvez pas désactiver votre propre compte."));
            }
            if !new_active && role == "admin" && active_admin_count(&conn, Some(id))? == 0 {
                return Err(ApiError::bad_request("Impossible de désactiver le dernier administrateur actif."));
            }
            is_active = if new_active { 1 } else { 0 };
            changes.insert("is_active".into(), json!(new_active));
            if !new_active {
                crate::auth::revoke_all_user_sessions(&conn, id, None)?;
            }
        }
    }
    if let Some(new_password) = &payload.password {
        let issues = validate_password_strength(new_password, Some(&username));
        if !issues.is_empty() {
            return Err(ApiError::bad_request(issues.join(" ")));
        }
        password_hash = hash_password(new_password);
        changes.insert("password".into(), json!("modifié"));
        if id != auth.user.id {
            crate::auth::revoke_all_user_sessions(&conn, id, None)?;
        }
    }
    conn.execute(
        "UPDATE users SET role = ?1, is_active = ?2, password_hash = ?3, updated_at = ?4 WHERE id = ?5",
        params![role, is_active, password_hash, now_db(), id],
    )?;
    let user = conn.query_row(
        "SELECT id, username, role, is_active, created_at, last_login_at FROM users WHERE id = ?1",
        params![id],
        row_to_public,
    )?;
    write_audit(
        &conn,
        "users.update",
        Some(&auth.user),
        None,
        Some(&username),
        Some(&Value::Object(changes)),
        ip.as_deref(),
        true,
    );
    Ok(Json(json!({ "user": user })))
}

async fn delete_user(
    State(state): State<SharedState>,
    auth: Auth,
    Path(user_id): Path<i64>,
    ClientIp(ip): ClientIp,
) -> ApiResult<Json<Value>> {
    auth.require("users.manage")?;
    let conn = state.db.connect()?;
    let row = conn
        .query_row(
            "SELECT username, role, is_active FROM users WHERE id = ?1",
            params![user_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, i64>(2)?)),
        )
        .optional()?;
    let Some((username, role, is_active)) = row else {
        return Err(ApiError::not_found("Utilisateur introuvable."));
    };
    if user_id == auth.user.id {
        return Err(ApiError::bad_request("Vous ne pouvez pas supprimer votre propre compte."));
    }
    if role == "admin" && is_active != 0 && active_admin_count(&conn, Some(user_id))? == 0 {
        return Err(ApiError::bad_request("Impossible de supprimer le dernier administrateur actif."));
    }
    conn.execute("DELETE FROM users WHERE id = ?1", params![user_id])?;
    write_audit(&conn, "users.delete", Some(&auth.user), None, Some(&username), None, ip.as_deref(), true);
    Ok(Json(json!({ "ok": true })))
}

async fn list_audit(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("audit.view")?;
    let limit: i64 = query.get("limit").and_then(|v| v.parse().ok()).unwrap_or(100).clamp(1, 500);
    let offset: i64 = query.get("offset").and_then(|v| v.parse().ok()).unwrap_or(0).max(0);
    let action = query.get("action").cloned().filter(|a| !a.is_empty());
    let conn = state.db.connect()?;
    let total: i64 = conn.query_row("SELECT COUNT(*) FROM audit_logs", [], |row| row.get(0))?;
    let mut entries = Vec::new();
    let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<Value> {
        let created_at: Option<String> = row.get(1)?;
        let success: i64 = row.get(7)?;
        Ok(json!({
            "id": row.get::<_, i64>(0)?,
            "created_at": iso_from_db(created_at),
            "username": row.get::<_, Option<String>>(2)?,
            "action": row.get::<_, String>(3)?,
            "target": row.get::<_, Option<String>>(4)?,
            "detail": row.get::<_, Option<String>>(5)?,
            "ip_address": row.get::<_, Option<String>>(6)?,
            "success": success != 0,
        }))
    };
    if let Some(action) = action {
        let mut stmt = conn.prepare(
            "SELECT id, created_at, username, action, target, detail, ip_address, success
             FROM audit_logs WHERE action = ?1 ORDER BY created_at DESC, id DESC LIMIT ?2 OFFSET ?3",
        )?;
        let rows = stmt.query_map(params![action, limit, offset], map_row)?;
        for row in rows {
            entries.push(row?);
        }
    } else {
        let mut stmt = conn.prepare(
            "SELECT id, created_at, username, action, target, detail, ip_address, success
             FROM audit_logs ORDER BY created_at DESC, id DESC LIMIT ?1 OFFSET ?2",
        )?;
        let rows = stmt.query_map(params![limit, offset], map_row)?;
        for row in rows {
            entries.push(row?);
        }
    }
    Ok(Json(json!({ "total": total, "entries": entries })))
}

