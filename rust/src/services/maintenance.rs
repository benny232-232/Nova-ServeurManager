//! Mode maintenance : état partagé stocké dans `$NOVA_DATA_DIR/maintenance.json`.
//!
//! Même fichier que la version Python : les deux backends lisent la même chose.
//! Une date de fin (`until`) coupe la maintenance automatiquement.
use crate::config::Settings;
use serde_json::{json, Value};
use std::path::PathBuf;

const MAX_MESSAGE: usize = 280;

fn path(settings: &Settings) -> PathBuf {
    settings.data_dir.join("maintenance.json")
}

fn empty_state() -> Value {
    json!({ "enabled": false, "message": "", "until": Value::Null, "updated_at": Value::Null })
}

/// État courant ; une date de fin dépassée renvoie `enabled: false`.
pub fn read_state(settings: &Settings) -> Value {
    let text = match std::fs::read_to_string(path(settings)) {
        Ok(text) => text,
        Err(_) => return empty_state(),
    };
    let data: Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(_) => return empty_state(),
    };

    let mut enabled = data.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
    let until = data
        .get("until")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    if let Some(deadline) = until.as_deref() {
        if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(deadline) {
            if parsed <= chrono::Utc::now() {
                enabled = false;
            }
        }
    }

    let message: String = data
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .chars()
        .take(MAX_MESSAGE)
        .collect();
    let updated_at = data
        .get("updated_at")
        .cloned()
        .filter(|v| v.is_string())
        .unwrap_or(Value::Null);

    json!({
        "enabled": enabled,
        "message": message,
        "until": until.map(Value::from).unwrap_or(Value::Null),
        "updated_at": updated_at,
    })
}

/// Vrai quand la maintenance est en cours (utilisé pour couper les alertes).
pub fn is_active(settings: &Settings) -> bool {
    read_state(settings)
        .get("enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

/// Enregistre l'état ; `minutes` fixe la fin automatique (None = sans fin).
pub fn write_state(
    settings: &Settings,
    enabled: bool,
    message: &str,
    minutes: Option<i64>,
) -> std::io::Result<Value> {
    std::fs::create_dir_all(&settings.data_dir)?;
    let now = chrono::Utc::now();
    let until = match minutes {
        Some(value) if enabled && value > 0 => Some(
            (now + chrono::Duration::minutes(value.min(10080)))
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        ),
        _ => None,
    };
    let message: String = message.trim().chars().take(MAX_MESSAGE).collect();
    let payload = json!({
        "enabled": enabled,
        "message": message,
        "until": until,
        "updated_at": now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    });

    let target = path(settings);
    let temp = target.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string());
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, &target)?;
    Ok(read_state(settings))
}
