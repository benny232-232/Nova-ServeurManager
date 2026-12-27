//! Paramètres : préférences utilisateur et informations serveur.
use crate::auth::Auth;
use crate::db::now_db;
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::state::SharedState;
use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::sync::LazyLock;

const PREFERENCE_KEYS: &[&str] = &[
    "theme",
    "custom_colors",
    "language",
    "font_size",
    "notifications",
    "auto_refresh_seconds",
    "terminal",
    "dashboard_compact",
    "effects",
];
const COLOR_KEYS: &[&str] = &[
    "primary", "secondary", "success", "error", "warning", "background", "surface", "card", "border", "text", "muted",
];
const TERMINAL_KEYS: &[&str] = &["font_size", "cursor_style", "cursor_blink", "scrollback", "shell", "save_history"];

static HEX_COLOR_RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^#[0-9A-Fa-f]{6}$").unwrap());

#[derive(Deserialize)]
pub struct PreferencesRequest {
    #[serde(default)]
    pub preferences: Value,
}

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/settings/preferences", get(get_preferences).put(put_preferences))
        .route("/api/settings/server-info", get(server_info))
}

fn as_int_exact(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)),
        _ => None,
    }
}

fn validate_preferences(prefs: &Value) -> ApiResult<Map<String, Value>> {
    let Some(obj) = prefs.as_object() else {
        return Err(ApiError::bad_request("Préférences invalides."));
    };
    let allowed: HashSet<&str> = PREFERENCE_KEYS.iter().copied().collect();
    let mut unknown: Vec<&String> = obj.keys().filter(|k| !allowed.contains(k.as_str())).collect();
    unknown.sort();
    if let Some(key) = unknown.first() {
        return Err(ApiError::bad_request(format!("Clé de préférence inconnue : {key}.")));
    }
    let mut clean = Map::new();
    if let Some(theme) = obj.get("theme") {
        let Some(theme_s) = theme.as_str() else {
            return Err(ApiError::bad_request("Thème invalide."));
        };
        if ![
            "dark",
            "light",
            "midnight",
            "custom",
            "neon",
            "neon-light",
            "forest",
            "sunset",
            "ocean",
            "paper",
        ]
        .contains(&theme_s)
        {
            return Err(ApiError::bad_request("Thème invalide."));
        }
        clean.insert("theme".into(), json!(theme_s));
    }
    if let Some(effects) = obj.get("effects") {
        let Some(effects_s) = effects.as_str() else {
            return Err(ApiError::bad_request("Effets visuels invalides."));
        };
        if !["full", "reduced", "none"].contains(&effects_s) {
            return Err(ApiError::bad_request("Effets visuels invalides."));
        }
        clean.insert("effects".into(), json!(effects_s));
    }
    if let Some(colors) = obj.get("custom_colors") {
        let Some(colors_obj) = colors.as_object() else {
            return Err(ApiError::bad_request("Couleurs personnalisées invalides."));
        };
        if colors_obj.keys().any(|k| !COLOR_KEYS.contains(&k.as_str())) {
            return Err(ApiError::bad_request("Couleurs personnalisées invalides."));
        }
        for (key, value) in colors_obj {
            let Some(text) = value.as_str() else {
                return Err(ApiError::bad_request(format!("Couleur invalide pour {key} (format #RRGGBB).")));
            };
            if !HEX_COLOR_RE.is_match(text) {
                return Err(ApiError::bad_request(format!("Couleur invalide pour {key} (format #RRGGBB).")));
            }
        }
        clean.insert("custom_colors".into(), colors.clone());
    }
    if let Some(language) = obj.get("language") {
        let Some(lang) = language.as_str() else {
            return Err(ApiError::bad_request("Langue invalide."));
        };
        if !["fr", "en", "es", "de", "it", "pt", "nl", "pl", "tr", "ru", "uk", "ja", "zh"].contains(&lang) {
            return Err(ApiError::bad_request("Langue invalide."));
        }
        clean.insert("language".into(), json!(lang));
    }
    if let Some(value) = obj.get("font_size") {
        let n = as_int_exact(value).filter(|n| (11..=20).contains(n));
        match (value.is_number(), n) {
            (true, Some(n)) => {
                clean.insert("font_size".into(), json!(n));
            }
            _ => return Err(ApiError::bad_request("Taille de police invalide (11 à 20).")),
        }
    }
    if let Some(value) = obj.get("notifications") {
        let Some(b) = value.as_bool() else {
            return Err(ApiError::bad_request("Préférence de notifications invalide."));
        };
        clean.insert("notifications".into(), json!(b));
    }
    if let Some(value) = obj.get("auto_refresh_seconds") {
        let n = as_int_exact(value).filter(|n| (2..=120).contains(n));
        match (value.is_number(), n) {
            (true, Some(n)) => {
                clean.insert("auto_refresh_seconds".into(), json!(n));
            }
            _ => return Err(ApiError::bad_request("Intervalle d'actualisation invalide (2 à 120 secondes).")),
        }
    }
    if let Some(value) = obj.get("dashboard_compact") {
        let Some(b) = value.as_bool() else {
            return Err(ApiError::bad_request("Préférence invalide."));
        };
        clean.insert("dashboard_compact".into(), json!(b));
    }
    if let Some(term) = obj.get("terminal") {
        let Some(term_obj) = term.as_object() else {
            return Err(ApiError::bad_request("Préférences terminal invalides."));
        };
        if term_obj.keys().any(|k| !TERMINAL_KEYS.contains(&k.as_str())) {
            return Err(ApiError::bad_request("Préférences terminal invalides."));
        }
        let mut cleaned = Map::new();
        if let Some(value) = term_obj.get("font_size") {
            let n = as_int_exact(value).filter(|n| (10..=24).contains(n));
            match (value.is_number(), n) {
                (true, Some(n)) => {
                    cleaned.insert("font_size".into(), json!(n));
                }
                _ => return Err(ApiError::bad_request("Taille de police du terminal invalide (10 à 24).")),
            }
        }
        if let Some(value) = term_obj.get("cursor_style") {
            match value.as_str() {
                Some(s) if ["block", "underline", "bar"].contains(&s) => {
                    cleaned.insert("cursor_style".into(), json!(s));
                }
                _ => return Err(ApiError::bad_request("Style de curseur invalide.")),
            }
        }
        if let Some(value) = term_obj.get("cursor_blink") {
            let Some(b) = value.as_bool() else {
                return Err(ApiError::bad_request("Clignotement du curseur invalide."));
            };
            cleaned.insert("cursor_blink".into(), json!(b));
        }
        if let Some(value) = term_obj.get("scrollback") {
            let n = as_int_exact(value).filter(|n| (500..=20000).contains(n));
            match (value.is_number(), n) {
                (true, Some(n)) => {
                    cleaned.insert("scrollback".into(), json!(n));
                }
                _ => return Err(ApiError::bad_request("Taille d'historique du terminal invalide (500 à 20000 lignes).")),
            }
        }
        if let Some(value) = term_obj.get("shell") {
            match value.as_str() {
                Some(s) if s.chars().count() <= 64 => {
                    cleaned.insert("shell".into(), json!(s));
                }
                _ => return Err(ApiError::bad_request("Shell invalide.")),
            }
        }
        if let Some(value) = term_obj.get("save_history") {
            let Some(b) = value.as_bool() else {
                return Err(ApiError::bad_request("Préférence d'historique invalide."));
            };
            cleaned.insert("save_history".into(), json!(b));
        }
        clean.insert("terminal".into(), Value::Object(cleaned));
    }
    Ok(clean)
}

fn load_preferences(conn: &rusqlite::Connection, user_id: i64) -> Map<String, Value> {
    let row: Option<String> = conn
        .query_row("SELECT data FROM user_preferences WHERE user_id = ?1", params![user_id], |r| r.get(0))
        .optional()
        .ok()
        .flatten();
    match row.and_then(|data| serde_json::from_str::<Value>(&data).ok()) {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

async fn get_preferences(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    let conn = state.db.connect()?;
    let prefs = load_preferences(&conn, auth.user.id);
    Ok(Json(json!({ "preferences": Value::Object(prefs) })))
}

async fn put_preferences(
    State(state): State<SharedState>,
    auth: Auth,
    ApiJson(payload): ApiJson<PreferencesRequest>,
) -> ApiResult<Json<Value>> {
    let clean = validate_preferences(&payload.preferences)?;
    let conn = state.db.connect()?;
    let stored = serde_json::to_string(&Value::Object(clean.clone())).unwrap_or_else(|_| "{}".to_string());
    if stored.len() > 16384 {
        return Err(ApiError::new(
            axum::http::StatusCode::PAYLOAD_TOO_LARGE,
            "Préférences trop volumineuses.",
        ));
    }
    conn.execute(
        "INSERT INTO user_preferences (user_id, data, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(user_id) DO UPDATE SET data = excluded.data, updated_at = excluded.updated_at",
        params![auth.user.id, stored, now_db()],
    )?;
    Ok(Json(json!({ "preferences": Value::Object(clean) })))
}

async fn server_info(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    let _ = auth;
    let s = &state.settings;
    let hostname = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|h| h.trim().to_string())
        .unwrap_or_else(|_| "localhost".to_string());
    Ok(Json(json!({
        "app_name": s.app_name,
        "version": crate::error::APP_VERSION,
        "hostname": hostname,
        "port": s.port,
        "tls": s.tls_enabled(),
        "environment": s.environment,
        "managed_units": s.managed_units(),
        "minecraft_label": s.minecraft_label,
        "minecraft_unit": s.minecraft_unit,
    })))
}
