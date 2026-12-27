//! Adaptateur systemd : lecture des unités, actions contrôlées, journaux.
use crate::config::Settings;
use crate::db::{now_iso, parse_db};
use crate::services::command::{self as cr, CommandResult};
use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt;
use std::sync::LazyLock;

static UNIT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.@:\\-]+\.service$").unwrap());
pub const ALLOWED_ACTIONS: [&str; 5] = ["start", "stop", "restart", "enable", "disable"];

pub const SHOW_PROPERTIES: &str = "Id,Description,LoadState,ActiveState,SubState,UnitFileState,MainPID,ActiveEnterTimestamp,ActiveEnterTimestampMonotonic,StateChangeTimestamp,StateChangeTimestampMonotonic,ExecMainStartTimestamp,FragmentPath,WorkingDirectory,MemoryCurrent,TasksCurrent";

#[derive(Debug, Clone)]
pub struct SystemdError(pub String);

impl fmt::Display for SystemdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for SystemdError {}

pub fn validate_unit(unit: &str) -> Result<String, SystemdError> {
    if unit.is_empty() || !UNIT_RE.is_match(unit) {
        return Err(SystemdError("Nom d'unité systemd invalide.".into()));
    }
    Ok(unit.to_string())
}

fn mono_now_seconds() -> f64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe {
        libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts);
    }
    ts.tv_sec as f64 + ts.tv_nsec as f64 / 1e9
}

fn mono_to_seconds(value: Option<&String>) -> Option<f64> {
    let v = value?;
    let trimmed = v.trim();
    if trimmed.is_empty() || trimmed == "0" || trimmed == "[not set]" {
        return None;
    }
    let micros: i64 = trimmed.parse().ok()?;
    let mono = micros as f64 / 1_000_000.0;
    if mono > 0.0 {
        Some((mono_now_seconds() - mono).max(0.0))
    } else {
        None
    }
}

fn parse_systemd_timestamp(value: Option<&String>) -> Option<String> {
    let v = value?;
    let text = v.trim();
    if text.is_empty() || text == "n/a" || text == "[not set]" {
        return None;
    }
    static TS_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[A-Za-z]{3}\s+(\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2})\s+(\S+)$").unwrap());
    if let Some(caps) = TS_RE.captures(text) {
        let stamp = &caps[1];
        let zone = &caps[2];
        if zone == "UTC" || zone == "GMT" {
            let naive = NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M:%S").ok()?;
            let dt = DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc);
            return Some(crate::db::iso(dt));
        }
        return None;
    }
    let normalized = text.replace('Z', "+00:00");
    if let Some(dt) = parse_db(&normalized) {
        return Some(crate::db::iso(dt));
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(&normalized) {
        return Some(crate::db::iso(dt.with_timezone(&Utc)));
    }
    None
}

pub fn parse_show_blocks(text: &str) -> Vec<HashMap<String, String>> {
    let mut blocks: Vec<HashMap<String, String>> = Vec::new();
    let mut current: HashMap<String, String> = HashMap::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                blocks.push(std::mem::take(&mut current));
            }
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if current.contains_key(key) && !current.is_empty() {
                blocks.push(std::mem::take(&mut current));
            }
            current.insert(key.to_string(), value.to_string());
        }
    }
    if !current.is_empty() {
        blocks.push(current);
    }
    blocks
}

pub fn parse_list_units(text: &str) -> Vec<HashMap<String, String>> {
    let mut units = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with("UNIT ")
            || line.starts_with("LOAD ")
            || line.starts_with('●')
            || line.starts_with("To show")
            || line.starts_with("Legend")
        {
            continue;
        }
        let line = line.trim_start_matches('●').trim();
        let parts: Vec<&str> = line.splitn(5, char::is_whitespace).filter(|p| !p.is_empty()).collect();
        if parts.len() < 4 {
            continue;
        }
        let unit = parts[0];
        if !unit.ends_with(".service") {
            continue;
        }
        let description = if parts.len() > 4 { parts[4].trim().to_string() } else { String::new() };
        let mut map = HashMap::new();
        map.insert("unit".to_string(), unit.to_string());
        map.insert("load".to_string(), parts[1].to_string());
        map.insert("active".to_string(), parts[2].to_string());
        map.insert("sub".to_string(), parts[3].to_string());
        map.insert("description".to_string(), description);
        units.push(map);
    }
    units
}

fn block_to_unit(block: &HashMap<String, String>, fallback: Option<&HashMap<String, String>>, managed: &[String]) -> Value {
    let get_block = |key: &str| block.get(key).filter(|v| !v.is_empty());
    let get_fallback = |key: &str| fallback.and_then(|f| f.get(key));
    let name = get_block("Id")
        .cloned()
        .or_else(|| get_fallback("unit").cloned())
        .unwrap_or_default();
    let uptime = mono_to_seconds(block.get("ActiveEnterTimestampMonotonic"));
    let last_change_secs = mono_to_seconds(block.get("StateChangeTimestampMonotonic"));
    let now = Utc::now();
    let mut active_enter = parse_systemd_timestamp(block.get("ActiveEnterTimestamp"));
    if let Some(up) = uptime {
        active_enter = Some(crate::db::iso(now - Duration::milliseconds((up * 1000.0) as i64)));
    }
    let mut state_change = parse_systemd_timestamp(block.get("StateChangeTimestamp"));
    if let Some(lc) = last_change_secs {
        state_change = Some(crate::db::iso(now - Duration::milliseconds((lc * 1000.0) as i64)));
    }
    let active_state = get_block("ActiveState")
        .cloned()
        .or_else(|| get_fallback("active").cloned())
        .unwrap_or_else(|| "unknown".into());
    let main_pid = get_block("MainPID").cloned().unwrap_or_else(|| "0".into());
    let main_pid_int: Option<i64> = if main_pid.is_empty() || main_pid == "0" { None } else { main_pid.parse().ok() };
    let memory_current = get_block("MemoryCurrent").and_then(|v| v.parse::<i64>().ok());
    let tasks_current = get_block("TasksCurrent").and_then(|v| v.parse::<i64>().ok());
    let unit_file_state = get_block("UnitFileState")
        .cloned()
        .unwrap_or_else(|| if active_state == "inactive" { "disabled".into() } else { "static".into() });
    json!({
        "name": name,
        "unit": name,
        "description": get_block("Description").cloned().or_else(|| get_fallback("description").cloned()).unwrap_or_default(),
        "load_state": get_block("LoadState").cloned().or_else(|| get_fallback("load").cloned()).unwrap_or_else(|| "unknown".into()),
        "active_state": active_state,
        "sub_state": get_block("SubState").cloned().or_else(|| get_fallback("sub").cloned()).unwrap_or_else(|| "unknown".into()),
        "unit_file_state": unit_file_state,
        "active": active_state == "active",
        "failed": active_state == "failed",
        "main_pid": main_pid_int,
        "uptime_seconds": if active_state == "active" { uptime.map(|u| (u * 10.0).round() / 10.0) } else { None },
        "active_since": active_enter,
        "last_change": state_change,
        "fragment_path": get_block("FragmentPath").cloned(),
        "working_directory": get_block("WorkingDirectory").cloned(),
        "memory_current": memory_current,
        "tasks_current": tasks_current,
        "managed": managed.iter().any(|u| u == &name),
    })
}

#[allow(dead_code)]
fn fallback_unit(unit: &str, active: &str, sub: &str, load: &str, description: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    map.insert("unit".into(), unit.into());
    map.insert("active".into(), active.into());
    map.insert("sub".into(), sub.into());
    map.insert("load".into(), load.into());
    map.insert("description".into(), description.into());
    map
}

pub async fn list_units(settings: &Settings) -> Result<Vec<Value>, SystemdError> {
    let args = vec![
        settings.systemctl_bin.clone(),
        "list-units".into(),
        "--type=service".into(),
        "--all".into(),
        "--plain".into(),
        "--no-legend".into(),
        "--no-pager".into(),
    ];
    let res = cr::run_command(&args, 20.0, None, None).await;
    if !res.ok() {
        return Err(SystemdError(format!("Impossible de lister les services : {}", cr::error_summary(&res))));
    }
    let base_units = parse_list_units(&res.stdout);
    let names: Vec<String> = base_units.iter().filter_map(|u| u.get("unit").cloned()).collect();
    let mut details: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut show_ok = true;
    for chunk in names.chunks(40) {
        let mut cmd = vec![settings.systemctl_bin.clone(), "show".into()];
        cmd.extend(chunk.iter().cloned());
        cmd.push(format!("--property={SHOW_PROPERTIES}"));
        cmd.push("--no-pager".into());
        let show = cr::run_command(&cmd, 20.0, None, None).await;
        if !show.ok() {
            show_ok = false;
            break;
        }
        for block in parse_show_blocks(&show.stdout) {
            if let Some(unit_id) = block.get("Id") {
                details.insert(unit_id.clone(), block);
            }
        }
    }
    let managed = settings.managed_units();
    let mut units: Vec<Value> = Vec::new();
    for u in &base_units {
        let unit_name = u.get("unit").cloned().unwrap_or_default();
        let block = details.get(&unit_name);
        if show_ok {
            if let Some(block) = block {
                units.push(block_to_unit(block, Some(u), &managed));
                continue;
            }
        }
        let empty: HashMap<String, String> = HashMap::new();
        units.push(block_to_unit(&empty, Some(u), &managed));
    }
    units.sort_by(|a, b| {
        a.get("name").and_then(|v| v.as_str()).unwrap_or("").cmp(b.get("name").and_then(|v| v.as_str()).unwrap_or(""))
    });
    Ok(units)
}

pub async fn get_unit(settings: &Settings, unit: &str) -> Result<Value, SystemdError> {
    let unit = validate_unit(unit)?;
    let args = vec![
        settings.systemctl_bin.clone(),
        "show".into(),
        unit.clone(),
        format!("--property={SHOW_PROPERTIES}"),
        "--no-pager".into(),
    ];
    let res = cr::run_command(&args, 15.0, None, None).await;
    if !res.ok() {
        return Err(SystemdError(format!("Service introuvable ou systemd indisponible : {}", cr::error_summary(&res))));
    }
    let blocks = parse_show_blocks(&res.stdout);
    let Some(mut block) = blocks.into_iter().next() else {
        return Err(SystemdError("Service introuvable.".into()));
    };
    block.entry("Id".into()).or_insert_with(|| unit.clone());
    if block.get("LoadState").map(|s| s.as_str()) == Some("not-found")
        && block.get("Description").map(|s| s.is_empty()).unwrap_or(true)
    {
        block.insert("Id".into(), unit.clone());
    }
    Ok(block_to_unit(&block, None, &settings.managed_units()))
}

pub async fn get_many(settings: &Settings, units: &[String]) -> HashMap<String, Value> {
    let mut result = HashMap::new();
    for unit in units {
        match get_unit(settings, unit).await {
            Ok(value) => {
                result.insert(unit.clone(), value);
            }
            Err(exc) => {
                result.insert(
                    unit.clone(),
                    json!({
                        "name": unit,
                        "unit": unit,
                        "description": "",
                        "load_state": "not-found",
                        "active_state": "unknown",
                        "sub_state": "unknown",
                        "unit_file_state": "unknown",
                        "active": false,
                        "failed": false,
                        "main_pid": null,
                        "uptime_seconds": null,
                        "active_since": null,
                        "last_change": null,
                        "fragment_path": null,
                        "working_directory": null,
                        "memory_current": null,
                        "tasks_current": null,
                        "managed": settings.managed_units().iter().any(|u| u == unit),
                        "error": exc.to_string(),
                    }),
                );
            }
        }
    }
    result
}

pub async fn unit_action(settings: &Settings, unit: &str, action: &str) -> Result<CommandResult, SystemdError> {
    let unit = validate_unit(unit)?;
    if !ALLOWED_ACTIONS.contains(&action) {
        return Err(SystemdError("Action non autorisée.".into()));
    }
    if !settings.managed_units().iter().any(|u| u == &unit) {
        return Err(SystemdError(
            "Ce service n'est pas dans la liste des unités gérées par NOVA. Ajoutez-le à NOVA_MANAGED_UNITS et à /etc/nova/managed-units.".into(),
        ));
    }
    let args = cr::helper_command(settings, "nova-ctl", &[action, &unit]);
    Ok(cr::run_command(&args, 60.0, None, None).await)
}

#[allow(clippy::too_many_arguments)]
pub async fn journal_logs(
    settings: &Settings,
    unit: &str,
    lines: i64,
    since: Option<&str>,
    priority: Option<&str>,
    follow: bool,
    timeout: f64,
) -> Result<CommandResult, SystemdError> {
    let unit = validate_unit(unit)?;
    let lines = lines.clamp(1, 2000);
    let mut args = vec![
        settings.journalctl_bin.clone(),
        "-u".into(),
        unit,
        "-n".into(),
        lines.to_string(),
        "--no-pager".into(),
        "-o".into(),
        "short-iso".into(),
    ];
    if follow {
        args.push("-f".into());
    }
    if let Some(since) = since {
        static SINCE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9 :._@+-]{1,64}$").unwrap());
        if !SINCE_RE.is_match(since) {
            return Err(SystemdError("Paramètre 'since' invalide.".into()));
        }
        args.push("--since".into());
        args.push(since.to_string());
    }
    if let Some(priority) = priority {
        if !["emerg", "alert", "crit", "err", "warning", "notice", "info", "debug"].contains(&priority) {
            return Err(SystemdError("Priorité de journal invalide.".into()));
        }
        args.push("-p".into());
        args.push(priority.to_string());
    }
    let res = cr::run_command(&args, timeout, None, None).await;
    let stderr_lower = res.stderr.to_lowercase();
    if !res.ok() && (stderr_lower.contains("permission") || stderr_lower.contains("access denied") || res.returncode == 1) {
        let mut retry_args = cr::sudo_prefix(settings);
        retry_args.extend(args);
        let retry = cr::run_command(&retry_args, timeout, None, None).await;
        if retry.ok() || (res.stdout.is_empty() && !retry.stdout.is_empty()) {
            return Ok(retry);
        }
    }
    Ok(res)
}

pub fn journal_args_for_stream(settings: &Settings, unit: &str, lines: i64) -> Result<Vec<String>, SystemdError> {
    let unit = validate_unit(unit)?;
    Ok(vec![
        settings.journalctl_bin.clone(),
        "-u".into(),
        unit,
        "-f".into(),
        "-n".into(),
        lines.clamp(1, 500).to_string(),
        "--no-pager".into(),
        "-o".into(),
        "short-iso".into(),
    ])
}

#[allow(dead_code)]
fn _keep_now_iso() -> String {
    now_iso()
}
