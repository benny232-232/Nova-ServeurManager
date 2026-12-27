//! Centre de notifications : stockage SQLite, diffusion WebSocket et moniteur d'alertes.
use crate::config::Settings;
use crate::db::{iso_from_db, now_db};
use crate::services::systemd;
use crate::state::SharedState;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Instant;

const SELECT_COLS: &str = "id, created_at, kind, severity, title, message, data, read_at";

fn row_payload(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let id: i64 = row.get(0)?;
    let created_at: Option<String> = row.get(1)?;
    let kind: String = row.get(2)?;
    let severity: String = row.get(3)?;
    let title: String = row.get(4)?;
    let message: String = row.get(5)?;
    let data_text: Option<String> = row.get(6)?;
    let read_at: Option<String> = row.get(7)?;
    let data = data_text.and_then(|text| serde_json::from_str::<Value>(&text).ok());
    Ok(json!({
        "id": id,
        "created_at": iso_from_db(created_at),
        "kind": kind,
        "severity": severity,
        "title": title,
        "message": message,
        "data": data,
        "read": read_at.is_some(),
        "read_at": iso_from_db(read_at),
    }))
}

/// Crée une notification, la diffuse sur le hub et retourne son payload sérialisé.
pub async fn create_notification(
    state: &SharedState,
    kind: &str,
    severity: &str,
    title: &str,
    message: &str,
    data: Option<Value>,
) -> Option<Value> {
    let conn = match state.db.connect() {
        Ok(conn) => conn,
        Err(err) => {
            tracing::warn!("Notification non enregistrée : {err}");
            return None;
        }
    };
    let severity = if ["info", "success", "warning", "critical"].contains(&severity) {
        severity
    } else {
        "info"
    };
    let title: String = title.chars().take(200).collect();
    let message: String = message.chars().take(4000).collect();
    let data_text: Option<String> = match &data {
        None | Some(Value::Null) => None,
        Some(Value::Object(map)) if map.is_empty() => None,
        Some(value) => Some(value.to_string()),
    };
    let created_at = now_db();
    if let Err(err) = conn.execute(
        "INSERT INTO notifications (created_at, kind, severity, title, message, data, read_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
        params![created_at, kind, severity, title, message, data_text],
    ) {
        tracing::warn!("Notification non enregistrée : {err}");
        return None;
    }
    let id = conn.last_insert_rowid();
    let sql = format!("SELECT {SELECT_COLS} FROM notifications WHERE id = ?1");
    let payload = conn
        .query_row(&sql, params![id], row_payload)
        .optional()
        .ok()
        .flatten()?;
    state.hub.broadcast(json!({ "type": "notification", "data": &payload }));
    Some(payload)
}

pub fn unread_count(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT COUNT(*) FROM notifications WHERE read_at IS NULL", [], |row| row.get(0))
}

pub fn list_notifications(conn: &Connection, unread_only: bool, limit: i64) -> rusqlite::Result<Value> {
    let limit = limit.clamp(1, 300);
    let mut notifications: Vec<Value> = Vec::new();
    if unread_only {
        let sql = format!(
            "SELECT {SELECT_COLS} FROM notifications WHERE read_at IS NULL ORDER BY created_at DESC, id DESC LIMIT ?1"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![limit], row_payload)?;
        for row in rows {
            notifications.push(row?);
        }
    } else {
        let sql = format!(
            "SELECT {SELECT_COLS} FROM notifications ORDER BY created_at DESC, id DESC LIMIT ?1"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![limit], row_payload)?;
        for row in rows {
            notifications.push(row?);
        }
    }
    Ok(json!({
        "notifications": notifications,
        "unread_count": unread_count(conn)?,
    }))
}

/// Marque une notification comme lue ; `None` si elle n'existe pas.
pub fn mark_read(conn: &Connection, notification_id: i64) -> rusqlite::Result<Option<Value>> {
    let existing: Option<Option<String>> = conn
        .query_row(
            "SELECT read_at FROM notifications WHERE id = ?1",
            params![notification_id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(read_at) = existing else {
        return Ok(None);
    };
    if read_at.is_none() {
        conn.execute(
            "UPDATE notifications SET read_at = ?1 WHERE id = ?2",
            params![now_db(), notification_id],
        )?;
    }
    let sql = format!("SELECT {SELECT_COLS} FROM notifications WHERE id = ?1");
    let payload = conn.query_row(&sql, params![notification_id], row_payload)?;
    Ok(Some(payload))
}

pub fn mark_all_read(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE notifications SET read_at = ?1 WHERE read_at IS NULL",
        params![now_db()],
    )
}

pub fn delete_notification(conn: &Connection, notification_id: i64) -> rusqlite::Result<bool> {
    let count = conn.execute("DELETE FROM notifications WHERE id = ?1", params![notification_id])?;
    Ok(count > 0)
}

pub fn clear_notifications(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute("DELETE FROM notifications", [])
}

/* ------------------------------------------------------------------ moniteur d'alertes */

fn app_info(settings: &Settings, unit: &str) -> (&'static str, String) {
    if unit == settings.minecraft_unit {
        ("minecraft", format!("Serveur Minecraft {}", settings.minecraft_label))
    } else if unit == settings.discord_unit {
        ("discord", "Bot Discord".to_string())
    } else if unit == settings.playit_unit {
        ("playit", "Playit".to_string())
    } else {
        ("service", unit.to_string())
    }
}

fn cooldown_ok(
    kind: &'static str,
    cooldowns: &mut HashMap<&'static str, f64>,
    now: f64,
    cooldown: f64,
) -> bool {
    // Aucun envoi précédent : la première alerte part toujours, même si
    // l'horloge monotone est plus jeune que le délai anti-doublon.
    if let Some(last) = cooldowns.get(kind).copied() {
        if now - last < cooldown {
            return false;
        }
    }
    cooldowns.insert(kind, now);
    true
}

async fn check_once(
    state: &SharedState,
    last_states: &mut HashMap<String, String>,
    cooldowns: &mut HashMap<&'static str, f64>,
    start: &Instant,
) {
    let settings = state.settings.clone();
    // Pendant une maintenance planifiée, on suit les états mais on n'alerte pas.
    let paused = crate::services::maintenance::is_active(&settings);
    let units = systemd::get_many(&settings, &settings.managed_units()).await;
    for unit in settings.managed_units() {
        let Some(info) = units.get(&unit) else { continue };
        let active_state = match info.get("active_state").and_then(|v| v.as_str()) {
            Some(value) if value != "unknown" => value,
            _ => continue,
        };
        let _ = active_state;
        let is_active = info.get("active").and_then(|v| v.as_bool()).unwrap_or(false);
        let is_failed = info.get("failed").and_then(|v| v.as_bool()).unwrap_or(false);
        let state_name = if is_active {
            "active"
        } else if is_failed {
            "failed"
        } else {
            "inactive"
        };
        let previous = last_states.insert(unit.clone(), state_name.to_string());
        if paused {
            continue;
        }
        if previous.is_none() || previous.as_deref() == Some(state_name) {
            continue;
        }
        let (app_key, label) = app_info(&settings, &unit);
        let data = Some(json!({ "unit": &unit, "state": state_name }));
        match state_name {
            "active" => {
                create_notification(
                    state,
                    &format!("{app_key}.started"),
                    "success",
                    &format!("{label} démarré"),
                    &format!("Le service {unit} est actif."),
                    data,
                )
                .await;
            }
            "failed" => {
                create_notification(
                    state,
                    &format!("{app_key}.stopped"),
                    "warning",
                    &format!("{label} arrêté"),
                    &format!("Le service {unit} s'est arrêté en échec."),
                    data.clone(),
                )
                .await;
                create_notification(
                    state,
                    "service.failed",
                    "critical",
                    "Service en échec",
                    &format!("Le service {unit} est en état d'échec (failed)."),
                    data,
                )
                .await;
            }
            _ => {
                create_notification(
                    state,
                    &format!("{app_key}.stopped"),
                    "warning",
                    &format!("{label} arrêté"),
                    &format!("Le service {unit} n'est plus actif."),
                    data,
                )
                .await;
            }
        }
    }
    if !paused {
        check_thresholds(state, cooldowns, start).await;
    }
}

async fn check_thresholds(
    state: &SharedState,
    cooldowns: &mut HashMap<&'static str, f64>,
    start: &Instant,
) {
    let Some(metrics) = crate::monitoring::MONITORING.cached_latest() else { return };
    let settings = &state.settings;
    let cooldown = settings.alert_cooldown_seconds as f64;
    let now = start.elapsed().as_secs_f64();

    let ram = metrics
        .get("ram")
        .and_then(|v| v.get("percent"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    if ram >= settings.threshold_ram_percent && cooldown_ok("ram.high", cooldowns, now, cooldown) {
        create_notification(
            state,
            "ram.high",
            "warning",
            "Utilisation mémoire élevée",
            &format!(
                "La RAM est utilisée à {:.1} % (seuil {:.0} %).",
                ram, settings.threshold_ram_percent
            ),
            Some(json!({ "percent": ram })),
        )
        .await;
    }

    let disk = metrics
        .get("disk")
        .and_then(|v| v.get("percent"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    if disk >= settings.threshold_disk_percent && cooldown_ok("disk.low", cooldowns, now, cooldown) {
        create_notification(
            state,
            "disk.low",
            "warning",
            "Espace disque faible",
            &format!(
                "Le disque principal est utilisé à {:.1} % (seuil {:.0} %).",
                disk, settings.threshold_disk_percent
            ),
            Some(json!({ "percent": disk })),
        )
        .await;
    }

    let temp = metrics
        .get("cpu")
        .and_then(|v| v.get("temperature"))
        .and_then(|v| v.as_f64());
    if let Some(temp) = temp {
        if temp >= 90.0 && cooldown_ok("cpu.temperature", cooldowns, now, cooldown) {
            create_notification(
                state,
                "system.error",
                "warning",
                "Température CPU élevée",
                &format!("La température du processeur atteint {:.0} °C.", temp),
                Some(json!({ "temperature": temp })),
            )
            .await;
        }
    }
}

/// Lance le moniteur de notifications en tâche de fond (services gérés + seuils ressources).
pub fn start_monitor(state: SharedState) {
    tokio::spawn(async move {
        let mut last_states: HashMap<String, String> = HashMap::new();
        let mut cooldowns: HashMap<&'static str, f64> = HashMap::new();
        let start = Instant::now();
        loop {
            check_once(&state, &mut last_states, &mut cooldowns, &start).await;
            let interval = state.settings.monitor_interval_seconds.max(5.0);
            tokio::time::sleep(std::time::Duration::from_secs_f64(interval)).await;
        }
    });
}
