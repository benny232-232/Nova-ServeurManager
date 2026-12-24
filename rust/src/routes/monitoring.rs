//! Monitoring : métriques en direct, historique, processus et signaux.
use crate::auth::{write_audit, Auth, ClientIp};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::monitoring::collector::{collect_processes, read_proc_stat, read_process_uid};
use crate::state::SharedState;
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/monitoring/latest", get(latest_metrics))
        .route("/api/monitoring/history", get(metrics_history))
        .route("/api/monitoring/processes", get(list_processes))
        .route("/api/monitoring/processes/{pid}/signal", post(signal_process))
}

async fn latest_metrics(auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("metrics.view")?;
    Ok(Json(crate::monitoring::latest_metrics().await))
}

async fn metrics_history(
    State(state): State<SharedState>,
    auth: Auth,
    Query(query): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    auth.require("metrics.view")?;
    let hours = match query.get("hours") {
        None => 1.0,
        Some(raw) => raw
            .parse::<f64>()
            .ok()
            .filter(|h| h.is_finite() && *h >= 0.05 && *h <= 168.0)
            .ok_or_else(|| ApiError::unprocessable("Valeur invalide pour hours (0.05 à 168)."))?,
    };
    let points = crate::monitoring::MONITORING.history(&state, hours);
    Ok(Json(json!({ "hours": hours, "points": points })))
}

/// PIDs de NOVA et de tous ses parents (protégés contre les signaux).
fn own_ancestors() -> HashSet<i32> {
    let mut pids: HashSet<i32> = HashSet::new();
    let mut current = std::process::id() as i32;
    for _ in 0..128 {
        if current <= 1 || !pids.insert(current) {
            break;
        }
        match read_proc_stat(current) {
            Some(stat) if stat.ppid > 0 => current = stat.ppid,
            _ => break,
        }
    }
    pids
}

fn process_owned_by(uid: u32, pid: i32) -> bool {
    read_process_uid(pid).map(|real| real == uid).unwrap_or(false)
}

fn parse_pid_value(value: &Value) -> i64 {
    value.as_i64().unwrap_or(0)
}

async fn list_processes(auth: Auth, Query(query): Query<HashMap<String, String>>) -> ApiResult<Json<Value>> {
    auth.require("metrics.view")?;
    let sort = query.get("sort").cloned().unwrap_or_else(|| "cpu".to_string());
    if !["cpu", "memory", "name", "pid"].contains(&sort.as_str()) {
        return Err(ApiError::unprocessable("Tri invalide (cpu, memory, name ou pid)."));
    }
    let limit: i64 = match query.get("limit") {
        None => 200,
        Some(raw) => raw
            .parse::<i64>()
            .ok()
            .filter(|v| (1..=1000).contains(v))
            .ok_or_else(|| ApiError::unprocessable("Limite invalide (1 à 1000)."))?,
    };
    let search = query.get("search").cloned().filter(|s| !s.is_empty());
    if let Some(text) = &search {
        if text.chars().count() > 100 {
            return Err(ApiError::unprocessable("Recherche trop longue (100 caractères maximum)."));
        }
    }

    let mut processes = tokio::task::spawn_blocking(collect_processes)
        .await
        .map_err(|_| ApiError::internal("Erreur interne du serveur."))?;
    let total = processes.len();

    if let Some(text) = &search {
        let needle = text.trim().to_lowercase();
        processes.retain(|p| {
            let name = p["name"].as_str().unwrap_or("").to_lowercase();
            let pid_text = p["pid"].as_i64().map(|v| v.to_string()).unwrap_or_default();
            let username = p["username"].as_str().unwrap_or("").to_lowercase();
            let cmdline = p["cmdline"].as_str().unwrap_or("").to_lowercase();
            name.contains(&needle) || pid_text.contains(&needle) || username.contains(&needle) || cmdline.contains(&needle)
        });
    }

    match sort.as_str() {
        "memory" => processes.sort_by(|a, b| {
            parse_pid_value(&b["memory_rss"])
                .cmp(&parse_pid_value(&a["memory_rss"]))
                .then_with(|| {
                    let ca = a["cpu"].as_f64().unwrap_or(0.0);
                    let cb = b["cpu"].as_f64().unwrap_or(0.0);
                    cb.partial_cmp(&ca).unwrap_or(std::cmp::Ordering::Equal)
                })
        }),
        "name" => processes.sort_by(|a, b| {
            a["name"]
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .cmp(&b["name"].as_str().unwrap_or("").to_lowercase())
        }),
        "pid" => processes.sort_by_key(|p| p["pid"].as_i64().unwrap_or(0)),
        _ => processes.sort_by(|a, b| {
            let ca = a["cpu"].as_f64().unwrap_or(0.0);
            let cb = b["cpu"].as_f64().unwrap_or(0.0);
            cb.partial_cmp(&ca)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| parse_pid_value(&b["memory_rss"]).cmp(&parse_pid_value(&a["memory_rss"])))
        }),
    }

    let uid = unsafe { libc::getuid() };
    let current_pid = std::process::id() as i32;
    let ancestors = own_ancestors();
    let limit_usize = limit as usize;
    let mut selected: Vec<Value> = Vec::new();
    for process in processes.iter().take(limit_usize) {
        let mut process = process.clone();
        let pid = process["pid"].as_i64().unwrap_or(0) as i32;
        let can_signal = pid > 1 && !ancestors.contains(&pid) && process_owned_by(uid, pid);
        if let Some(obj) = process.as_object_mut() {
            obj.insert("can_signal".to_string(), json!(can_signal));
        }
        selected.push(process);
    }

    Ok(Json(json!({
        "processes": selected,
        "total": total,
        "filtered": processes.len(),
        "current_uid": uid,
        "current_pid": current_pid,
        "sort": sort,
    })))
}

fn default_signal() -> String {
    "TERM".to_string()
}

#[derive(Deserialize)]
struct ProcessSignalRequest {
    #[serde(default = "default_signal")]
    signal: String,
    #[serde(default)]
    confirm: bool,
}

async fn signal_process(
    State(state): State<SharedState>,
    auth: Auth,
    Path(pid): Path<i64>,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<ProcessSignalRequest>,
) -> ApiResult<Json<Value>> {
    auth.require("process.manage")?;
    if !payload.confirm {
        return Err(ApiError::bad_request(
            "Confirmation requise pour envoyer un signal à un processus.",
        ));
    }
    let sig_name = payload.signal.trim().to_uppercase();
    if sig_name != "TERM" && sig_name != "KILL" {
        return Err(ApiError::bad_request("Signal non autorisé (TERM ou KILL)."));
    }
    if pid <= 1 {
        return Err(ApiError::forbidden("Refus : ce processus système est protégé."));
    }
    let pid_i32 = match i32::try_from(pid) {
        Ok(value) => value,
        Err(_) => return Err(ApiError::not_found("Processus introuvable.")),
    };
    let ancestors = own_ancestors();
    if ancestors.contains(&pid_i32) {
        return Err(ApiError::forbidden("Refus : ce processus fait partie de NOVA ou de ses parents."));
    }
    let Some(stat) = read_proc_stat(pid_i32) else {
        return Err(ApiError::not_found("Processus introuvable."));
    };
    let proc_name = stat.comm;
    let uid = unsafe { libc::getuid() };
    match read_process_uid(pid_i32) {
        Some(real_uid) if real_uid == uid => {}
        Some(_) => {
            return Err(ApiError::forbidden(
                "Refus : NOVA ne peut agir que sur les processus de son propre compte de service.",
            ))
        }
        None => return Err(ApiError::not_found("Processus introuvable.")),
    }
    let sig = if sig_name == "TERM" { libc::SIGTERM } else { libc::SIGKILL };
    let rc = unsafe { libc::kill(pid_i32, sig) };
    if rc != 0 {
        let err = std::io::Error::last_os_error();
        return match err.raw_os_error() {
            Some(code) if code == libc::EPERM => {
                Err(ApiError::forbidden("Permission refusée par le système pour ce processus."))
            }
            Some(code) if code == libc::ESRCH => Err(ApiError::not_found("Processus introuvable.")),
            _ => Err(ApiError::internal("Erreur interne du serveur.")),
        };
    }
    let conn = state.db.connect()?;
    let target = pid.to_string();
    let detail = json!({ "name": &proc_name, "signal": &sig_name });
    write_audit(
        &conn,
        "process.signal",
        Some(&auth.user),
        None,
        Some(&target),
        Some(&detail),
        ip.as_deref(),
        true,
    );
    let label = if sig_name == "TERM" { "arrêt demandé (SIGTERM)" } else { "arrêt forcé (SIGKILL)" };
    Ok(Json(json!({
        "ok": true,
        "pid": pid,
        "name": &proc_name,
        "signal": &sig_name,
        "message": format!("Processus {pid} ({proc_name}) : {label}."),
    })))
}
