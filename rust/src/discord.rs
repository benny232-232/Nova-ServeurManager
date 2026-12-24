//! État du bot Discord (service systemd + processus Node.js + erreurs récentes).
use crate::config::Settings;
use crate::services::command as cr;
use crate::services::secrets_filter::redact_secrets;
use crate::services::systemd;
use serde_json::{json, Value};

async fn node_version(settings: &Settings) -> Option<String> {
    let args = vec![settings.node_bin.clone(), "--version".to_string()];
    let res = cr::run_command(&args, 5.0, None, None).await;
    if res.ok() {
        let version = res.stdout.trim().to_string();
        if version.is_empty() {
            None
        } else {
            Some(version)
        }
    } else {
        None
    }
}

fn looks_like_node(usage: &Value) -> bool {
    let mut names: Vec<String> = Vec::new();
    if let Some(name) = usage.get("process_name").and_then(|v| v.as_str()) {
        names.push(name.to_string());
    }
    if let Some(children) = usage.get("children").and_then(|v| v.as_array()) {
        for child in children {
            if let Some(name) = child.get("name").and_then(|v| v.as_str()) {
                names.push(name.to_string());
            }
        }
    }
    names.iter().any(|name| name.to_lowercase().contains("node"))
}

async fn recent_errors(settings: &Settings, unit: &str, lines: i64) -> Vec<String> {
    let res = match systemd::journal_logs(settings, unit, lines, None, Some("err"), false, 20.0).await {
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

/* --- Arbre de processus (/proc) : équivalent Rust de get_process_tree_usage (collector.py) --- */

fn proc_name(pid: i64) -> Option<String> {
    if pid <= 0 {
        return None;
    }
    std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|name| !name.is_empty())
}

fn proc_rss(pid: i64) -> Option<u64> {
    if pid <= 0 {
        return None;
    }
    let text = std::fs::read_to_string(format!("/proc/{pid}/statm")).ok()?;
    let resident: u64 = text.split_whitespace().nth(1)?.parse().ok()?;
    Some(resident * 4096)
}

fn proc_children(pid: i64) -> Vec<i64> {
    let mut children: Vec<i64> = Vec::new();
    let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) else {
        return children;
    };
    for task in tasks.flatten() {
        let path = task.path().join("children");
        if let Ok(text) = std::fs::read_to_string(path) {
            for token in text.split_whitespace() {
                if let Ok(child) = token.parse::<i64>() {
                    if !children.contains(&child) {
                        children.push(child);
                    }
                }
            }
        }
    }
    children
}

fn collect_tree(pid: i64, out: &mut Vec<i64>, depth: usize) {
    if depth > 8 || out.contains(&pid) {
        return;
    }
    out.push(pid);
    for child in proc_children(pid) {
        if std::path::Path::new(&format!("/proc/{child}")).exists() {
            collect_tree(child, out, depth + 1);
        }
    }
}

fn mem_total_bytes() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| {
            text.lines()
                .find(|line| line.starts_with("MemTotal:"))
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|value| value.parse::<u64>().ok())
        })
        .map(|kb| kb * 1024)
        .unwrap_or(1)
        .max(1)
}

fn empty_usage(pid: Option<i64>) -> Value {
    json!({
        "pid": pid,
        "cpu": 0.0,
        "memory": 0,
        "memory_percent": 0.0,
        "process_name": Value::Null,
        "children": Vec::<Value>::new(),
        "process_count": 0,
    })
}

fn process_tree_usage(pid: Option<i64>) -> Value {
    let Some(pid) = pid.filter(|value| *value > 0) else {
        return empty_usage(None);
    };
    if proc_name(pid).is_none() {
        return empty_usage(Some(pid));
    }
    let mut pids: Vec<i64> = Vec::new();
    collect_tree(pid, &mut pids, 0);
    let mut memory: u64 = 0;
    let mut children: Vec<Value> = Vec::new();
    let mut count: usize = 0;
    for current in &pids {
        let name = proc_name(*current);
        let Some(rss) = proc_rss(*current) else {
            continue;
        };
        count += 1;
        memory += rss;
        if *current != pid {
            children.push(json!({ "pid": current, "name": name }));
        }
    }
    let total = mem_total_bytes() as f64;
    let memory_percent = ((memory as f64 / total) * 10000.0).round() / 100.0;
    json!({
        "pid": pid,
        "cpu": 0.0,
        "memory": memory,
        "memory_percent": memory_percent,
        "process_name": proc_name(pid),
        "children": children,
        "process_count": count,
    })
}

pub async fn get_discord_status(settings: &Settings) -> Value {
    let mut units = systemd::get_many(settings, &[settings.discord_unit.clone()]).await;
    let unit = units.remove(&settings.discord_unit).unwrap_or_else(|| json!({}));
    let node_version = node_version(settings).await;
    let main_pid = unit.get("main_pid").and_then(|v| v.as_i64());
    let usage = process_tree_usage(main_pid);
    let errors = recent_errors(settings, &settings.discord_unit, 60).await;
    let active = unit.get("active").and_then(|v| v.as_bool()).unwrap_or(false);
    let failed = unit.get("failed").and_then(|v| v.as_bool()).unwrap_or(false);
    let process_name_missing = usage.get("process_name").map(|v| v.is_null()).unwrap_or(true);
    let mut node_running = active && looks_like_node(&usage);
    if active && process_name_missing && main_pid.is_some() {
        node_running = false;
    }
    let status = unit.get("active_state").and_then(|v| v.as_str()).unwrap_or("unknown").to_string();
    let uptime_seconds = unit.get("uptime_seconds").cloned().unwrap_or(Value::Null);
    let last_start = unit.get("active_since").cloned().unwrap_or(Value::Null);
    let last_activity = unit.get("last_change").cloned().unwrap_or(Value::Null);
    let main_pid_value = unit.get("main_pid").cloned().unwrap_or(Value::Null);
    let node = json!({
        "version": node_version,
        "running": node_running,
        "process_name": usage.get("process_name").cloned().unwrap_or(Value::Null),
        "process_count": usage.get("process_count").cloned().unwrap_or(json!(0)),
        "cpu": usage.get("cpu").cloned().unwrap_or(json!(0.0)),
        "memory": usage.get("memory").cloned().unwrap_or(json!(0)),
    });
    json!({
        "service": settings.discord_unit,
        "directory": settings.discord_dir.to_string_lossy(),
        "directory_exists": settings.discord_dir.is_dir(),
        "unit": unit,
        "status": status,
        "active": active,
        "failed": failed,
        "uptime_seconds": uptime_seconds,
        "last_start": last_start,
        "last_activity": last_activity,
        "main_pid": main_pid_value,
        "node": node,
        "recent_errors": errors,
        "secrets_policy": "Le contenu de .env et les jetons Discord ne sont jamais exposés.",
    })
}
