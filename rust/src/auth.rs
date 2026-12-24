//! Authentification, sessions, permissions, cookies, limitation de débit et audit.
use crate::config::Settings;
use crate::db::{iso_from_db, now_db, to_db};
use crate::error::{ApiError, ApiResult};
use crate::state::{AppState, SharedState};
use argon2::password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::header::{self, HeaderMap, HeaderValue};
use axum::http::request::Parts;
use base64::Engine;
use chrono::{Duration, Utc};
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

pub const SESSION_COOKIE: &str = "nova_session";
pub const CSRF_COOKIE: &str = "nova_csrf";
pub const CSRF_HEADER: &str = "x-csrf-token";

/* ------------------------------------------------------------------ Rôles et permissions */
pub const ROLES: [&str; 3] = ["admin", "operator", "viewer"];

fn role_inherits(role: &str) -> &'static [&'static str] {
    match role {
        "admin" => &["operator"],
        "operator" => &["viewer"],
        _ => &[],
    }
}

fn role_direct_permissions(role: &str) -> &'static [&'static str] {
    match role {
        "viewer" => &[
            "system.view",
            "metrics.view",
            "services.view",
            "logs.view",
            "files.view",
            "apps.view",
            "network.view",
            "updates.view",
            "backups.view",
            "notifications.view",
            "minecraft.files.view",
            "terminal.view",
            "ai.view",
            "ai.chat",
            "music.view",
        ],
        "operator" => &[
            "terminal.use",
            "services.manage",
            "apps.manage",
            "minecraft.console",
            "minecraft.files.manage",
            "files.manage",
            "process.manage",
            "updates.manage",
            "backups.manage",
            "network.tools",
            "power.manage",
            "notifications.manage",
            "ai.use",
            "ai.build",
            "music.manage",
        ],
        "admin" => &["users.manage", "audit.view", "settings.manage", "ai.manage"],
        _ => &[],
    }
}

fn collect_permissions(role: &str, perms: &mut BTreeSet<&'static str>, seen: &mut BTreeSet<String>) {
    if !seen.insert(role.to_string()) {
        return;
    }
    for p in role_direct_permissions(role) {
        perms.insert(p);
    }
    for parent in role_inherits(role) {
        collect_permissions(parent, perms, seen);
    }
}

/// Permissions triées par ordre alphabétique (comme `sorted(permissions_for(role))`).
pub fn permissions_for(role: &str) -> Vec<String> {
    let mut perms = BTreeSet::new();
    let mut seen = BTreeSet::new();
    collect_permissions(role, &mut perms, &mut seen);
    perms.into_iter().map(|s| s.to_string()).collect()
}

pub fn has_permission(role: &str, permission: &str) -> bool {
    let mut perms = BTreeSet::new();
    let mut seen = BTreeSet::new();
    collect_permissions(role, &mut perms, &mut seen);
    perms.contains(permission)
}

/* ------------------------------------------------------------------ Mots de passe (Argon2id) */
const COMMON_PASSWORDS: &[&str] = &[
    "password",
    "password123",
    "motdepasse",
    "admin",
    "admin123",
    "nova",
    "nova123",
    "123456789",
    "1234567890",
    "qwertyuiop",
    "azertyuiop",
    "changeme",
    "letmein",
    "administrator",
    "root",
    "toor",
    "bonjour",
    "soleil",
    "1111111111",
];

/// Paramètres identiques à la version Python : Argon2id, 64 Mio, 3 itérations, parallélisme 4.
fn argon2_hasher() -> Argon2<'static> {
    Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(65536, 3, 4, Some(32)).expect("paramètres Argon2 valides"),
    )
}

pub fn hash_password(password: &str) -> String {
    let salt = SaltString::generate(&mut OsRng);
    argon2_hasher()
        .hash_password(password.as_bytes(), &salt)
        .expect("hachage Argon2")
        .to_string()
}

pub fn verify_password(password_hash: &str, password: &str) -> bool {
    match PasswordHash::new(password_hash) {
        Ok(parsed) => Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok(),
        Err(_) => false,
    }
}

pub fn needs_rehash(password_hash: &str) -> bool {
    !password_hash.starts_with("$argon2id$v=19$m=65536,t=3,p=4$") || PasswordHash::new(password_hash).is_err()
}

static HAS_LOWER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[a-z]").unwrap());
static HAS_UPPER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Z]").unwrap());
static HAS_DIGIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d").unwrap());
static HAS_SPECIAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^A-Za-z0-9]").unwrap());

pub fn validate_password_strength(password: &str, username: Option<&str>) -> Vec<String> {
    let mut issues: Vec<String> = Vec::new();
    let len = password.chars().count();
    if len < 10 {
        issues.push("Le mot de passe doit contenir au moins 10 caractères.".to_string());
    }
    if len > 256 {
        issues.push("Le mot de passe est trop long (256 caractères maximum).".to_string());
    }
    if COMMON_PASSWORDS.contains(&password.to_lowercase().as_str()) {
        issues.push("Ce mot de passe est trop courant.".to_string());
    }
    if let Some(username) = username {
        if !username.is_empty() && password.to_lowercase().contains(&username.to_lowercase()) {
            issues.push("Le mot de passe ne doit pas contenir le nom d'utilisateur.".to_string());
        }
    }
    let classes = [
        HAS_LOWER.is_match(password),
        HAS_UPPER.is_match(password),
        HAS_DIGIT.is_match(password),
        HAS_SPECIAL.is_match(password),
    ]
    .iter()
    .filter(|b| **b)
    .count();
    if classes < 3 {
        issues.push(
            "Utilisez au moins trois types de caractères (minuscules, majuscules, chiffres, symboles)."
                .to_string(),
        );
    }
    issues
}

/* ------------------------------------------------------------------ Jetons, hachage, sessions */
pub fn generate_token(nbytes: usize) -> String {
    use rand::RngCore;
    let mut buf = vec![0u8; nbytes];
    rand::thread_rng().fill_bytes(&mut buf);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
}

pub fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn constant_time_equals(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() && a.len() == b.len() => {
            let mut diff = 0u8;
            for (x, y) in a.as_bytes().iter().zip(b.as_bytes().iter()) {
                diff |= x ^ y;
            }
            diff == 0
        }
        _ => false,
    }
}

#[derive(Debug, Clone)]
pub struct UserCtx {
    pub id: i64,
    pub username: String,
    pub role: String,
    pub is_active: bool,
    pub created_at: Option<String>,
    pub last_login_at: Option<String>,
}

impl UserCtx {
    pub fn public_json(&self) -> Value {
        json!({
            "id": self.id,
            "username": self.username,
            "role": self.role,
            "is_active": self.is_active,
            "permissions": permissions_for(&self.role),
            "created_at": self.created_at,
            "last_login_at": self.last_login_at,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Auth {
    pub user: UserCtx,
    pub session_id: String,
    pub csrf_token: String,
}

impl Auth {
    pub fn has_perm(&self, permission: &str) -> bool {
        has_permission(&self.user.role, permission)
    }
    pub fn require(&self, permission: &str) -> ApiResult<()> {
        if self.has_perm(permission) {
            Ok(())
        } else {
            Err(ApiError::forbidden(format!("Permission refusée : {permission}.")))
        }
    }
    pub fn is_admin(&self) -> bool {
        self.user.role == "admin"
    }
}

/// Charge un utilisateur par id (infos de contexte).
pub fn load_user_ctx(conn: &Connection, user_id: i64) -> rusqlite::Result<Option<UserCtx>> {
    let row = conn
        .query_row(
            "SELECT id, username, role, is_active, created_at, last_login_at FROM users WHERE id = ?1",
            params![user_id],
            |row| {
                let created: Option<String> = row.get(4)?;
                let last: Option<String> = row.get(5)?;
                Ok(UserCtx {
                    id: row.get(0)?,
                    username: row.get(1)?,
                    role: row.get(2)?,
                    is_active: row.get::<_, i64>(3)? != 0,
                    created_at: iso_from_db(created),
                    last_login_at: iso_from_db(last),
                })
            },
        )
        .optional()?;
    Ok(row)
}

/// Résout une session valide à partir du jeton brut (cookie).
pub fn resolve_session(state: &AppState, token: &str) -> Option<Auth> {
    let conn = state.db.connect().ok()?;
    resolve_session_conn(&conn, &state.settings, token).ok().flatten()
}

pub fn resolve_session_conn(conn: &Connection, settings: &Settings, token: &str) -> rusqlite::Result<Option<Auth>> {
    if token.is_empty() {
        return Ok(None);
    }
    let token_hash = hash_token(token);
    let now = Utc::now();
    let now_s = to_db(now);
    let idle_cutoff = to_db(now - Duration::minutes(settings.session_idle_minutes));
    let row = conn
        .query_row(
            "SELECT s.id, s.csrf_token, s.last_seen_at, s.expires_at, s.revoked_at,
                    u.id, u.username, u.role, u.is_active, u.created_at, u.last_login_at
             FROM user_sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = ?1",
            params![token_hash],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, i64>(8)?,
                    row.get::<_, Option<String>>(9)?,
                    row.get::<_, Option<String>>(10)?,
                ))
            },
        )
        .optional()?;
    let Some((session_id, csrf_token, last_seen_at, expires_at, revoked_at, user_id, username, role, is_active, created_at, last_login_at)) = row else {
        return Ok(None);
    };
    if revoked_at.is_some() || expires_at <= now_s || last_seen_at < idle_cutoff || is_active == 0 {
        return Ok(None);
    }
    if last_seen_at < to_db(now - Duration::seconds(60)) {
        let _ = conn.execute(
            "UPDATE user_sessions SET last_seen_at = ?1 WHERE id = ?2",
            params![now_s, session_id],
        );
    }
    Ok(Some(Auth {
        user: UserCtx {
            id: user_id,
            username,
            role,
            is_active: true,
            created_at: iso_from_db(created_at),
            last_login_at: iso_from_db(last_login_at),
        },
        session_id,
        csrf_token,
    }))
}

pub struct NewSession {
    pub id: String,
    pub token: String,
    pub csrf_token: String,
}

/// Crée une session en base et retourne (id, jeton brut, jeton CSRF).
pub fn create_session(
    conn: &Connection,
    settings: &Settings,
    user_id: i64,
    ip: Option<&str>,
    user_agent: Option<&str>,
) -> rusqlite::Result<NewSession> {
    let token = generate_token(32);
    let csrf_token = generate_token(24);
    let id = uuid::Uuid::new_v4().to_string();
    let now = Utc::now();
    let now_s = to_db(now);
    let expires = to_db(now + Duration::hours(settings.session_ttl_hours));
    let ua: Option<String> = user_agent.map(|u| u.chars().take(255).collect());
    conn.execute(
        "INSERT INTO user_sessions (id, user_id, token_hash, csrf_token, ip_address, user_agent, created_at, last_seen_at, expires_at, revoked_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?8, NULL)",
        params![id, user_id, hash_token(&token), csrf_token, ip, ua, now_s, expires],
    )?;
    Ok(NewSession { id, token, csrf_token })
}

pub fn revoke_session(conn: &Connection, session_id: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE user_sessions SET revoked_at = ?1 WHERE id = ?2",
        params![now_db(), session_id],
    )?;
    Ok(())
}

pub fn revoke_all_user_sessions(conn: &Connection, user_id: i64, except_session_id: Option<&str>) -> rusqlite::Result<usize> {
    let now = now_db();
    let count = match except_session_id {
        Some(except) => conn.execute(
            "UPDATE user_sessions SET revoked_at = ?1 WHERE user_id = ?2 AND revoked_at IS NULL AND id != ?3",
            params![now, user_id, except],
        )?,
        None => conn.execute(
            "UPDATE user_sessions SET revoked_at = ?1 WHERE user_id = ?2 AND revoked_at IS NULL",
            params![now, user_id],
        )?,
    };
    Ok(count)
}

/* ------------------------------------------------------------------ Audit */
#[allow(clippy::too_many_arguments)]
pub fn write_audit(
    conn: &Connection,
    action: &str,
    user: Option<&UserCtx>,
    username: Option<&str>,
    target: Option<&str>,
    detail: Option<&Value>,
    ip_address: Option<&str>,
    success: bool,
) {
    let user_id = user.map(|u| u.id);
    let uname = user.map(|u| u.username.clone()).or_else(|| username.map(|s| s.to_string()));
    let detail_text: Option<String> = match detail {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(other) => Some(other.to_string()),
    };
    let detail_text = detail_text.map(|s| s.chars().take(4000).collect::<String>());
    let result = conn.execute(
        "INSERT INTO audit_logs (created_at, user_id, username, action, target, detail, ip_address, success)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![now_db(), user_id, uname, action, target, detail_text, ip_address, if success { 1 } else { 0 }],
    );
    if let Err(err) = result {
        tracing::warn!("Audit non enregistré : {err}");
    }
}

/* ------------------------------------------------------------------ Limitation de débit (login) */
#[derive(Default)]
struct Bucket {
    failures: Vec<f64>,
    locked_until: f64,
}

#[derive(Default)]
pub struct LoginRateLimiter {
    buckets: HashMap<String, Bucket>,
}

fn mono_now() -> f64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_secs_f64()
}

impl LoginRateLimiter {
    fn prune(&mut self, now: f64) {
        self.buckets.retain(|_, bucket| {
            bucket.locked_until >= now || bucket.failures.last().is_some_and(|t| now - *t <= 3600.0)
        });
    }

    pub fn retry_after(&mut self, key: &str, window_seconds: i64, now: Option<f64>) -> i64 {
        let now = now.unwrap_or_else(mono_now);
        self.prune(now);
        let Some(bucket) = self.buckets.get_mut(key) else {
            return 0;
        };
        if bucket.locked_until > now {
            return ((bucket.locked_until - now) as i64 + 1).max(1);
        }
        let window = window_seconds as f64;
        bucket.failures.retain(|t| now - *t < window);
        0
    }

    pub fn record_failure(
        &mut self,
        key: &str,
        max_attempts: i64,
        window_seconds: i64,
        lockout_seconds: i64,
        now: Option<f64>,
    ) -> i64 {
        let now = now.unwrap_or_else(mono_now);
        let window = window_seconds as f64;
        let bucket = self.buckets.entry(key.to_string()).or_default();
        bucket.failures.retain(|t| now - *t < window);
        bucket.failures.push(now);
        if bucket.failures.len() as i64 >= max_attempts {
            bucket.locked_until = now + lockout_seconds as f64;
            bucket.failures.clear();
            return lockout_seconds;
        }
        0
    }

    pub fn reset(&mut self, key: &str) {
        self.buckets.remove(key);
    }

    pub fn clear(&mut self) {
        self.buckets.clear();
    }
}

pub static LOGIN_LIMITER: LazyLock<Mutex<LoginRateLimiter>> = LazyLock::new(|| Mutex::new(LoginRateLimiter::default()));

/* ------------------------------------------------------------------ Cookies, en-têtes, origines */
pub fn header_str(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get(name).and_then(|v| v.to_str().ok()).map(|s| s.to_string())
}

pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    for value in headers.get_all(header::COOKIE).iter() {
        let Ok(text) = value.to_str() else { continue };
        for part in text.split(';') {
            if let Some((key, val)) = part.trim().split_once('=') {
                if key.trim() == name {
                    return Some(val.trim().to_string());
                }
            }
        }
    }
    None
}

pub fn request_origin(headers: &HeaderMap) -> Option<String> {
    if let Some(origin) = header_str(headers, "origin") {
        if !origin.is_empty() {
            return Some(origin.trim_end_matches('/').to_string());
        }
    }
    if let Some(referer) = header_str(headers, "referer") {
        if !referer.is_empty() {
            let parts: Vec<&str> = referer.split('/').collect();
            if parts.len() >= 3 {
                return Some(format!("{}//{}", parts[0], parts[2]).trim_end_matches('/').to_string());
            }
        }
    }
    None
}

pub fn origin_is_allowed(origin: Option<&str>, host: Option<&str>, allowed_origins: &[String]) -> bool {
    let Some(origin) = origin else {
        return true;
    };
    if origin.is_empty() {
        return true;
    }
    let normalized = origin.trim_end_matches('/');
    if allowed_origins.iter().any(|o| o.trim_end_matches('/') == normalized) {
        return true;
    }
    if let Some(host) = host {
        let proto = if normalized.starts_with("https://") { "https" } else { "http" };
        if normalized == format!("{proto}://{host}").trim_end_matches('/') {
            return true;
        }
        if normalized.split_once("://").map(|(_, rest)| rest) == Some(host) {
            return true;
        }
    }
    false
}

fn cookie_header_value(value: String) -> Option<HeaderValue> {
    HeaderValue::from_str(&value).ok()
}

pub fn set_auth_cookies(headers: &mut HeaderMap, settings: &Settings, token: &str, csrf_token: &str) {
    let max_age = settings.session_ttl_hours * 3600;
    let secure = if settings.cookie_secure_effective() { "; Secure" } else { "" };
    if let Some(v) = cookie_header_value(format!(
        "{SESSION_COOKIE}={token}; Max-Age={max_age}; HttpOnly; Path=/; SameSite=lax{secure}"
    )) {
        headers.append(header::SET_COOKIE, v);
    }
    if let Some(v) = cookie_header_value(format!(
        "{CSRF_COOKIE}={csrf_token}; Max-Age={max_age}; Path=/; SameSite=lax{secure}"
    )) {
        headers.append(header::SET_COOKIE, v);
    }
}

pub fn clear_auth_cookies(headers: &mut HeaderMap, settings: &Settings) {
    let secure = if settings.cookie_secure_effective() { "; Secure" } else { "" };
    if let Some(v) = cookie_header_value(format!(
        "{SESSION_COOKIE}=; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT; HttpOnly; Path=/; SameSite=lax{secure}"
    )) {
        headers.append(header::SET_COOKIE, v);
    }
    if let Some(v) = cookie_header_value(format!(
        "{CSRF_COOKIE}=; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Path=/; SameSite=lax{secure}"
    )) {
        headers.append(header::SET_COOKIE, v);
    }
}

pub fn client_ip_from_parts(parts: &Parts) -> Option<String> {
    let peer: Option<IpAddr> = parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|ci| ci.0.ip());
    client_ip_from_headers(&parts.headers, peer)
}

pub fn client_ip_from_headers(headers: &HeaderMap, peer: Option<IpAddr>) -> Option<String> {
    let mut ip = peer.map(|p| p.to_string());
    if let Some(peer_ip) = peer {
        if peer_ip.is_loopback() {
            if let Some(xff) = header_str(headers, "x-forwarded-for") {
                if let Some(first) = xff.split(',').next() {
                    let trimmed = first.trim();
                    if !trimmed.is_empty() {
                        ip = Some(trimmed.to_string());
                    }
                }
            }
        }
    }
    ip
}

/// IP du client, extracteur pratique pour les handlers (valeur optionnelle, jamais d'erreur).
pub struct ClientIp(pub Option<String>);

impl FromRequestParts<SharedState> for ClientIp {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &SharedState) -> Result<Self, Self::Rejection> {
        Ok(ClientIp(client_ip_from_parts(parts)))
    }
}

/* ------------------------------------------------------------------ Extracteur Auth */
impl FromRequestParts<SharedState> for Auth {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &SharedState) -> Result<Self, Self::Rejection> {
        let unauthorized = || {
            ApiError::unauthorized("Authentification requise.").with_header("WWW-Authenticate", "Session")
        };
        let token = cookie_value(&parts.headers, SESSION_COOKIE).ok_or_else(unauthorized)?;
        resolve_session(state, &token).ok_or_else(unauthorized)
    }
}

/// Authentifie une connexion WebSocket (origine + cookie de session + permission).
/// Retourne le code de fermeture (4401/4403) en cas de refus.
pub fn authenticate_ws(state: &SharedState, headers: &HeaderMap, permission: &str) -> Result<Auth, u16> {
    let origin = header_str(headers, "origin");
    let host = header_str(headers, "host");
    if !origin_is_allowed(origin.as_deref(), host.as_deref(), &state.settings.cors_origins()) {
        return Err(4403);
    }
    let token = cookie_value(headers, SESSION_COOKIE).ok_or(4401u16)?;
    let auth = resolve_session(state, &token).ok_or(4401u16)?;
    if !auth.has_perm(permission) {
        return Err(4403);
    }
    Ok(auth)
}
