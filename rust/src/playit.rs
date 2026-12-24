//! État du service Playit (systemd + journaux récents).
use crate::config::Settings;
use crate::services::secrets_filter::redact_secrets;
use crate::services::systemd;
use serde_json::{json, Value};

async fn journal_lines(
    settings: &Settings,
    unit: &str,
    lines: i64,
    priority: Option<&str>,
) -> Vec<String> {
    let res = match systemd::journal_logs(settings, unit, lines, None, priority, false, 20.0).await {
        Ok(res) => res,
        Err(_) => return Vec::new(),
    };
    let text = res.stdout.trim();
    if text.is_empty() {
        return Vec::new();
    }
    let extra: Vec<String> = Vec::new();
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(25);
    all[start..].iter().map(|line| redact_secrets(line, &extra)).collect()
}

pub async fn get_playit_status(settings: &Settings) -> Value {
    let mut units = systemd::get_many(settings, &[settings.playit_unit.clone()]).await;
    let unit = units.remove(&settings.playit_unit).unwrap_or_else(|| json!({}));
    let errors = journal_lines(settings, &settings.playit_unit, 60, Some("err")).await;
    let recent = journal_lines(settings, &settings.playit_unit, 25, None).await;
    let active = unit.get("active").and_then(|v| v.as_bool()).unwrap_or(false);
    let failed = unit.get("failed").and_then(|v| v.as_bool()).unwrap_or(false);
    let status = unit.get("active_state").and_then(|v| v.as_str()).unwrap_or("unknown").to_string();
    let uptime_seconds = unit.get("uptime_seconds").cloned().unwrap_or(Value::Null);
    let last_start = unit.get("active_since").cloned().unwrap_or(Value::Null);
    let last_activity = unit.get("last_change").cloned().unwrap_or(Value::Null);
    let main_pid = unit.get("main_pid").cloned().unwrap_or(Value::Null);
    json!({
        "service": settings.playit_unit,
        "unit": unit,
        "status": status,
        "active": active,
        "failed": failed,
        "uptime_seconds": uptime_seconds,
        "last_start": last_start,
        "last_activity": last_activity,
        "main_pid": main_pid,
        "recent_errors": errors,
        "recent_logs": recent,
        "secrets_policy": "Les clés et identifiants Playit ne sont jamais exposés.",
    })
}
