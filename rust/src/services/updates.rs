//! Mises à jour Fedora via le helper root nova-dnf (dnf check-update, upgrade, history...).
use crate::config::Settings;
use crate::services::command::{self as cr, error_summary};
use crate::services::secrets_filter::redact_secrets;
use chrono::Utc;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::Instant;

static UPDATE_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([A-Za-z0-9_.+-]+)\.([A-Za-z0-9_]+)\s+(\S+)\s+(\S+)\s*$").unwrap()
});
static SEARCH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._+*? -]{0,63}$").unwrap());
static DIGITS_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)").unwrap());

const SKIP_PREFIXES: &[&str] = &[
    "Last metadata",
    "Updating",
    "Loaded plugins",
    "Metadata cache",
    "Security:",
    "Obsoleting",
    "Excluding",
    "Modular",
    "Waiting",
    "Downloading",
    "Running transaction",
    "Complete!",
    "Dependencies resolved",
    "Package",
    "====",
    "Name",
    "Installed",
    "Available",
    "There are",
    "No updates",
    "No match",
    "Failed",
    "Error",
    "warning",
    "Warning",
    "This system is",
    "Determining",
    "Repositories loaded",
    "Extra",
];

const CACHE_SECONDS: f64 = 60.0;

#[derive(Debug, Clone)]
pub struct UpdatesError {
    pub message: String,
    pub status_code: u16,
}

impl UpdatesError {
    pub fn new(message: impl Into<String>, status_code: u16) -> Self {
        Self { message: message.into(), status_code }
    }
}

impl std::fmt::Display for UpdatesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for UpdatesError {}

struct UpdatesCache {
    check: Option<Value>,
    check_ts: Option<Instant>,
    installed: Option<Value>,
    installed_ts: Option<Instant>,
    history: Option<Value>,
    history_ts: Option<Instant>,
}

static CACHE: LazyLock<Mutex<UpdatesCache>> = LazyLock::new(|| {
    Mutex::new(UpdatesCache {
        check: None,
        check_ts: None,
        installed: None,
        installed_ts: None,
        history: None,
        history_ts: None,
    })
});

fn cache_lock() -> MutexGuard<'static, UpdatesCache> {
    CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn cache_fresh(ts: Option<Instant>, max_age: f64) -> bool {
    ts.map(|instant| instant.elapsed().as_secs_f64() < max_age).unwrap_or(false)
}

fn now_unix() -> f64 {
    Utc::now().timestamp() as f64
}

/* ------------------------------------------------------------------ Infos OS (locales) */

fn read_os_release() -> HashMap<String, String> {
    let mut data: HashMap<String, String> = HashMap::new();
    if let Ok(text) = std::fs::read_to_string("/etc/os-release") {
        for line in text.lines() {
            if line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                data.insert(key.trim().to_string(), value.trim().trim_matches('"').to_string());
            }
        }
    }
    data
}

fn os_name() -> String {
    let release = read_os_release();
    for key in ["PRETTY_NAME", "NAME"] {
        if let Some(value) = release.get(key) {
            if !value.is_empty() {
                return value.clone();
            }
        }
    }
    "Linux".to_string()
}

fn fedora_version() -> String {
    let release = read_os_release();
    for key in ["VERSION_ID", "VERSION", "PRETTY_NAME"] {
        if let Some(value) = release.get(key) {
            if !value.is_empty() {
                return value.clone();
            }
        }
    }
    "Inconnu".to_string()
}

fn kernel() -> String {
    std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Inconnu".to_string())
}

/* ------------------------------------------------------------------ Parsing */

pub fn parse_check_update(text: &str) -> Vec<Value> {
    let mut updates: Vec<Value> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty()
            || SKIP_PREFIXES.iter().any(|prefix| line.starts_with(*prefix))
            || line.starts_with(' ')
            || line.starts_with('=')
        {
            continue;
        }
        let Some(caps) = UPDATE_LINE_RE.captures(line) else {
            continue;
        };
        let name = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        let arch = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let version = caps.get(3).map(|m| m.as_str()).unwrap_or("");
        let repo = caps.get(4).map(|m| m.as_str()).unwrap_or("");
        if !version.chars().any(|c| c.is_ascii_digit()) || repo.starts_with('(') || repo.starts_with('@') {
            continue;
        }
        let key = format!("{name}.{arch}");
        if !seen.insert(key.clone()) {
            continue;
        }
        updates.push(json!({
            "name": name,
            "arch": arch,
            "package": key,
            "version": version,
            "repo": repo,
        }));
    }
    updates.sort_by(|a, b| {
        let an = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let bn = b.get("name").and_then(|v| v.as_str()).unwrap_or("");
        an.cmp(bn)
    });
    updates
}

/* ------------------------------------------------------------------ Requêtes DNF */

pub async fn check_updates(settings: &Settings, force: bool) -> Value {
    if !force {
        let guard = cache_lock();
        if cache_fresh(guard.check_ts, CACHE_SECONDS) {
            if let Some(cached) = &guard.check {
                return cached.clone();
            }
        }
    }
    let now = Instant::now();
    let args = cr::helper_command(settings, "nova-dnf", &["check-update"]);
    let res = cr::run_command(&args, 180.0, None, None).await;
    let text = format!("{}\n{}", res.stdout, res.stderr);
    let result = if res.returncode == 124 {
        json!({
            "ok": false,
            "updates": [],
            "count": 0,
            "checked_at": now_unix(),
            "error": "dnf check-update a dépassé le délai.",
        })
    } else if res.returncode != 0 && res.returncode != 100 {
        json!({
            "ok": false,
            "updates": [],
            "count": 0,
            "checked_at": now_unix(),
            "error": redact_secrets(&error_summary(&res), &[]),
        })
    } else {
        let updates = parse_check_update(&text);
        let count = updates.len();
        json!({
            "ok": true,
            "updates": updates,
            "count": count,
            "checked_at": now_unix(),
            "error": Value::Null,
        })
    };
    {
        let mut guard = cache_lock();
        guard.check = Some(result.clone());
        guard.check_ts = Some(now);
    }
    result
}

pub async fn installed_count(settings: &Settings, force: bool) -> Value {
    if !force {
        let guard = cache_lock();
        if cache_fresh(guard.installed_ts, CACHE_SECONDS * 5.0) {
            if let Some(cached) = &guard.installed {
                return cached.clone();
            }
        }
    }
    let now = Instant::now();
    let args = cr::helper_command(settings, "nova-dnf", &["installed-count"]);
    let res = cr::run_command(&args, 60.0, None, None).await;
    let mut count: Option<i64> = None;
    if res.ok() {
        let trimmed = res.stdout.trim();
        let last_line = trimmed.lines().last().unwrap_or("");
        if let Some(m) = DIGITS_RE.captures(last_line) {
            count = m.get(1).and_then(|g| g.as_str().parse::<i64>().ok());
        }
    }
    let error: Option<String> = if res.ok() { None } else { Some(redact_secrets(&error_summary(&res), &[])) };
    let result = json!({ "count": count, "error": error });
    {
        let mut guard = cache_lock();
        guard.installed = Some(result.clone());
        guard.installed_ts = Some(now);
    }
    result
}

pub async fn get_status(settings: &Settings, force: bool) -> Value {
    let check = check_updates(settings, force).await;
    let installed = installed_count(settings, force).await;
    json!({
        "fedora_version": fedora_version(),
        "os": os_name(),
        "kernel": kernel(),
        "updates": check.get("updates").cloned().unwrap_or_else(|| json!([])),
        "updates_count": check.get("count").cloned().unwrap_or_else(|| json!(0)),
        "updates_ok": check.get("ok").cloned().unwrap_or(Value::Bool(false)),
        "updates_error": check.get("error").cloned().unwrap_or(Value::Null),
        "checked_at": check.get("checked_at").cloned().unwrap_or(Value::Null),
        "installed_packages": installed.get("count").cloned().unwrap_or(Value::Null),
        "installed_error": installed.get("error").cloned().unwrap_or(Value::Null),
    })
}

pub async fn get_history(settings: &Settings, force: bool) -> Value {
    if !force {
        let guard = cache_lock();
        if cache_fresh(guard.history_ts, CACHE_SECONDS) {
            if let Some(cached) = &guard.history {
                return cached.clone();
            }
        }
    }
    let now = Instant::now();
    let args = cr::helper_command(settings, "nova-dnf", &["history"]);
    let res = cr::run_command(&args, 60.0, None, None).await;
    let trimmed = res.stdout.trim();
    let all: Vec<&str> = if trimmed.is_empty() { Vec::new() } else { trimmed.lines().collect() };
    let start = all.len().saturating_sub(60);
    let lines: Vec<String> = all[start..].iter().map(|line| redact_secrets(*line, &[])).collect();
    let error: Option<String> = if res.ok() { None } else { Some(redact_secrets(&error_summary(&res), &[])) };
    let result = json!({ "ok": res.ok(), "lines": lines, "error": error });
    {
        let mut guard = cache_lock();
        guard.history = Some(result.clone());
        guard.history_ts = Some(now);
    }
    result
}

pub async fn search_packages(settings: &Settings, query: &str) -> Result<Value, UpdatesError> {
    let trimmed = query.trim();
    if !SEARCH_RE.is_match(trimmed) {
        return Err(UpdatesError::new(
            "Terme de recherche invalide (lettres, chiffres, . _ + - * ? uniquement).",
            400,
        ));
    }
    let args = cr::helper_command(settings, "nova-dnf", &["search", trimmed]);
    let res = cr::run_command(&args, 120.0, None, None).await;
    let trimmed_out = res.stdout.trim();
    let all: Vec<&str> = if trimmed_out.is_empty() { Vec::new() } else { trimmed_out.lines().collect() };
    let lines: Vec<String> = all.iter().take(80).map(|line| redact_secrets(*line, &[])).collect();
    let error: Option<String> = if res.ok() { None } else { Some(redact_secrets(&error_summary(&res), &[])) };
    Ok(json!({ "ok": res.ok(), "query": trimmed, "lines": lines, "error": error }))
}

pub fn invalidate_cache() {
    let mut guard = cache_lock();
    guard.check_ts = None;
    guard.history_ts = None;
}
