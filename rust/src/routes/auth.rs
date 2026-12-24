//! Authentification : connexion, sessions, mot de passe.
use crate::auth::{
    clear_auth_cookies, create_session, hash_password, header_str, needs_rehash, origin_is_allowed, request_origin,
    revoke_all_user_sessions, revoke_session, set_auth_cookies, validate_password_strength, verify_password,
    write_audit, Auth, ClientIp, UserCtx, LOGIN_LIMITER,
};
use crate::db::{iso_from_db, now_db, to_db};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::state::SharedState;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::{Duration, Utc};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::LazyLock;

static DUMMY_HASH: LazyLock<String> = LazyLock::new(|| hash_password("nova-dummy-password-for-timing-only"));

#[derive(Deserialize)]
pub struct LoginRequest {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
}

#[derive(Deserialize)]
pub struct PasswordChangeRequest {
    #[serde(default)]
    pub current_password: String,
    #[serde(default)]
    pub new_password: String,
}

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/me", get(me))
        .route("/api/auth/password", post(change_password))
        .route("/api/auth/sessions", get(list_own_sessions))
        .route("/api/auth/sessions/{session_id}", delete(revoke_own_session))
}

async fn login(
    State(state): State<SharedState>,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<LoginRequest>,
) -> ApiResult<Response> {
    let settings = state.settings.clone();
    if !origin_is_allowed(
        request_origin(&headers).as_deref(),
        header_str(&headers, "host").as_deref(),
        &settings.cors_origins(),
    ) {
        return Err(ApiError::forbidden("Origine non autorisée."));
    }
    if payload.username.is_empty() || payload.username.len() > 64 || payload.password.is_empty() || payload.password.len() > 256 {
        return Err(ApiError::unprocessable("Identifiants invalides."));
    }
    let username = payload.username.trim().to_string();
    let key = format!("{}|{}", ip.as_deref().unwrap_or("unknown"), username.to_lowercase());
    let conn = state.db.connect()?;

    let retry = {
        let mut limiter = LOGIN_LIMITER.lock().unwrap();
        limiter.retry_after(&key, settings.login_window_seconds, None)
    };
    if retry > 0 {
        write_audit(&conn, "auth.login", None, Some(&username), None, Some(&json!("Trop de tentatives")), ip.as_deref(), false);
        return Err(ApiError::too_many(format!("Trop de tentatives. Réessayez dans {retry} secondes."))
            .with_header("Retry-After", retry.to_string()));
    }

    let row = conn
        .query_row(
            "SELECT id, username, role, is_active, password_hash, created_at, last_login_at FROM users WHERE username = ?1",
            params![username],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<String>>(6)?,
                ))
            },
        )
        .optional()?;

    let mut valid = false;
    let mut user_row = None;
    match row {
        Some((id, uname, role, is_active, password_hash, created_at, last_login_at)) => {
            valid = verify_password(&password_hash, &payload.password);
            user_row = Some((id, uname, role, is_active, password_hash, created_at, last_login_at));
        }
        None => {
            let _ = verify_password(&DUMMY_HASH, &payload.password);
        }
    }

    let user_ok = match &user_row {
        Some((_, _, _, is_active, _, _, _)) => valid && *is_active != 0,
        None => false,
    };

    if !user_ok {
        let lock = {
            let mut limiter = LOGIN_LIMITER.lock().unwrap();
            limiter.record_failure(
                &key,
                settings.login_max_attempts,
                settings.login_window_seconds,
                settings.login_lockout_seconds,
                None,
            )
        };
        let ctx_for_audit = user_row.as_ref().map(|r| UserCtx {
            id: r.0,
            username: r.1.clone(),
            role: r.2.clone(),
            is_active: r.3 != 0,
            created_at: iso_from_db(r.5.clone()),
            last_login_at: iso_from_db(r.6.clone()),
        });
        write_audit(&conn, "auth.login", ctx_for_audit.as_ref(), Some(&username), None, None, ip.as_deref(), false);
        if lock > 0 {
            return Err(
                ApiError::too_many(format!("Identifiants invalides. Compte temporairement bloqué pendant {lock} secondes."))
                    .with_header("Retry-After", lock.to_string()),
            );
        }
        return Err(ApiError::unauthorized("Identifiants invalides."));
    }

    let (user_id, uname, role, _, password_hash, created_at, _) = user_row.expect("utilisateur présent");
    {
        let mut limiter = LOGIN_LIMITER.lock().unwrap();
        limiter.reset(&key);
    }
    if needs_rehash(&password_hash) {
        let new_hash = hash_password(&payload.password);
        conn.execute("UPDATE users SET password_hash = ?1 WHERE id = ?2", params![new_hash, user_id])?;
    }
    let now = now_db();
    conn.execute("UPDATE users SET last_login_at = ?1, updated_at = ?1 WHERE id = ?2", params![now, user_id])?;
    let ua = header_str(&headers, "user-agent");
    let session = create_session(&conn, &settings, user_id, ip.as_deref(), ua.as_deref())?;
    let user = UserCtx {
        id: user_id,
        username: uname,
        role,
        is_active: true,
        created_at: iso_from_db(created_at),
        last_login_at: Some(crate::db::now_iso()),
    };
    write_audit(&conn, "auth.login", Some(&user), None, None, None, ip.as_deref(), true);

    let mut response = Json(json!({ "user": user.public_json(), "csrf_token": session.csrf_token })).into_response();
    set_auth_cookies(response.headers_mut(), &settings, &session.token, &session.csrf_token);
    Ok(response)
}

async fn logout(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
) -> ApiResult<Response> {
    let conn = state.db.connect()?;
    revoke_session(&conn, &auth.session_id)?;
    write_audit(&conn, "auth.logout", Some(&auth.user), None, None, None, ip.as_deref(), true);
    let mut response = Json(json!({ "ok": true })).into_response();
    clear_auth_cookies(response.headers_mut(), &state.settings);
    Ok(response)
}

async fn me(auth: Auth) -> ApiResult<Json<Value>> {
    Ok(Json(json!({ "user": auth.user.public_json(), "csrf_token": auth.csrf_token })))
}

async fn change_password(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<PasswordChangeRequest>,
) -> ApiResult<Json<Value>> {
    let conn = state.db.connect()?;
    let password_hash: Option<String> = conn
        .query_row("SELECT password_hash FROM users WHERE id = ?1", params![auth.user.id], |row| row.get(0))
        .optional()?;
    let Some(password_hash) = password_hash else {
        return Err(ApiError::unauthorized("Utilisateur introuvable."));
    };
    if !verify_password(&password_hash, &payload.current_password) {
        write_audit(&conn, "auth.password.change", Some(&auth.user), None, None, None, ip.as_deref(), false);
        return Err(ApiError::bad_request("Mot de passe actuel incorrect."));
    }
    let issues = validate_password_strength(&payload.new_password, Some(&auth.user.username));
    if !issues.is_empty() {
        return Err(ApiError::bad_request(issues.join(" ")));
    }
    if payload.new_password == payload.current_password {
        return Err(ApiError::bad_request("Le nouveau mot de passe doit être différent de l'actuel."));
    }
    let new_hash = hash_password(&payload.new_password);
    conn.execute(
        "UPDATE users SET password_hash = ?1, updated_at = ?2 WHERE id = ?3",
        params![new_hash, now_db(), auth.user.id],
    )?;
    let revoked = revoke_all_user_sessions(&conn, auth.user.id, Some(&auth.session_id))?;
    write_audit(
        &conn,
        "auth.password.change",
        Some(&auth.user),
        None,
        None,
        Some(&json!({ "revoked_sessions": revoked })),
        ip.as_deref(),
        true,
    );
    Ok(Json(json!({
        "ok": true,
        "message": "Mot de passe modifié. Les autres sessions ont été déconnectées.",
        "revoked_sessions": revoked,
    })))
}

async fn list_own_sessions(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    let conn = state.db.connect()?;
    let now = Utc::now();
    let now_s = to_db(now);
    let idle_cutoff = to_db(now - Duration::minutes(state.settings.session_idle_minutes));
    let mut stmt = conn.prepare(
        "SELECT id, ip_address, user_agent, created_at, last_seen_at, expires_at
         FROM user_sessions WHERE user_id = ?1 AND revoked_at IS NULL ORDER BY created_at DESC",
    )?;
    let rows = stmt.query_map(params![auth.user.id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, String>(5)?,
        ))
    })?;
    let mut sessions = Vec::new();
    for row in rows {
        let (id, ip_address, user_agent, created_at, last_seen_at, expires_at) = row?;
        if expires_at <= now_s || last_seen_at < idle_cutoff {
            continue;
        }
        sessions.push(json!({
            "id": id,
            "current": id == auth.session_id,
            "ip_address": ip_address,
            "user_agent": user_agent,
            "created_at": iso_from_db(Some(created_at)),
            "last_seen_at": iso_from_db(Some(last_seen_at)),
            "expires_at": iso_from_db(Some(expires_at)),
        }));
    }
    Ok(Json(json!({ "sessions": sessions })))
}

async fn revoke_own_session(
    State(state): State<SharedState>,
    auth: Auth,
    Path(session_id): Path<String>,
    ClientIp(ip): ClientIp,
) -> ApiResult<Response> {
    let conn = state.db.connect()?;
    let row = conn
        .query_row(
            "SELECT user_id, revoked_at FROM user_sessions WHERE id = ?1",
            params![session_id],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?)),
        )
        .optional()?;
    let Some((user_id, revoked_at)) = row else {
        return Err(ApiError::not_found("Session introuvable."));
    };
    if user_id != auth.user.id || revoked_at.is_some() {
        return Err(ApiError::not_found("Session introuvable."));
    }
    conn.execute("UPDATE user_sessions SET revoked_at = ?1 WHERE id = ?2", params![now_db(), session_id])?;
    write_audit(
        &conn,
        "auth.session.revoke",
        Some(&auth.user),
        None,
        Some(&session_id.chars().take(8).collect::<String>()),
        None,
        ip.as_deref(),
        true,
    );
    let mut response = Json(json!({ "ok": true })).into_response();
    if session_id == auth.session_id {
        clear_auth_cookies(response.headers_mut(), &state.settings);
    }
    Ok(response)
}

