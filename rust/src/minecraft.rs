//! Serveur Minecraft : client RCON (protocole Source), statut, console et fichiers.
//! Les commandes console passent uniquement par RCON, jamais par le shell Linux.
use crate::config::Settings;
use crate::db::iso;
use crate::error::ApiError;
use crate::services::secrets_filter::redact_secrets;
use crate::services::systemd;
use crate::state::SharedState;
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::fmt;
use std::io::{self, Write as _};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub const PASSWORD_MASK: &str = "••••••••";
const TEMP_PREFIX: &str = ".nova-tmp-";
const MAX_SEARCH_SECONDS: f64 = 4.0;

/* ====================================================================== Erreurs */

#[derive(Debug, Clone)]
pub struct MinecraftError {
    pub message: String,
    pub status: u16,
}

impl MinecraftError {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), status: 400 }
    }
}

impl fmt::Display for MinecraftError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}
impl std::error::Error for MinecraftError {}

impl From<MinecraftError> for ApiError {
    fn from(err: MinecraftError) -> Self {
        ApiError::new(StatusCode::from_u16(err.status).unwrap_or(StatusCode::BAD_REQUEST), err.message)
    }
}

#[derive(Debug, Clone)]
pub struct RconError {
    pub message: String,
}

impl RconError {
    fn new(message: impl Into<String>) -> Self {
        Self { message: message.into() }
    }
}

impl fmt::Display for RconError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}
impl std::error::Error for RconError {}

#[derive(Debug, Clone)]
pub struct McFileError {
    pub message: String,
    pub status: u16,
}

impl McFileError {
    pub fn new(message: impl Into<String>, status: u16) -> Self {
        Self { message: message.into(), status }
    }
}

impl fmt::Display for McFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}
impl std::error::Error for McFileError {}

impl From<McFileError> for ApiError {
    fn from(err: McFileError) -> Self {
        ApiError::new(StatusCode::from_u16(err.status).unwrap_or(StatusCode::BAD_REQUEST), err.message)
    }
}

/* ====================================================================== RCON */

const SERVERDATA_AUTH: i32 = 3;
const SERVERDATA_AUTH_RESPONSE: i32 = 2;
const SERVERDATA_EXECCOMMAND: i32 = 2;
const SERVERDATA_RESPONSE_VALUE: i32 = 0;

fn encode_packet(request_id: i32, packet_type: i32, body: &str) -> Vec<u8> {
    let mut payload = Vec::with_capacity(10 + body.len());
    payload.extend_from_slice(&request_id.to_le_bytes());
    payload.extend_from_slice(&packet_type.to_le_bytes());
    payload.extend_from_slice(body.as_bytes());
    payload.push(0);
    payload.push(0);
    let mut packet = Vec::with_capacity(4 + payload.len());
    packet.extend_from_slice(&(payload.len() as i32).to_le_bytes());
    packet.extend(payload);
    packet
}

fn recv_err(err: io::Error) -> RconError {
    if err.kind() == io::ErrorKind::UnexpectedEof {
        RconError::new("Connexion RCON fermée par le serveur.")
    } else {
        RconError::new(format!("Erreur de communication RCON : {err}"))
    }
}

async fn read_packet_raw(stream: &mut tokio::net::TcpStream) -> Result<Vec<u8>, RconError> {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).await.map_err(recv_err)?;
    let length = i32::from_le_bytes(len_buf);
    if !(10..=1024 * 1024).contains(&length) {
        return Err(RconError::new("Paquet RCON invalide."));
    }
    let mut payload = vec![0u8; length as usize];
    stream.read_exact(&mut payload).await.map_err(recv_err)?;
    Ok(payload)
}

async fn read_packet(stream: &mut tokio::net::TcpStream, timeout: Duration) -> Result<(i32, i32, String), RconError> {
    let payload = match tokio::time::timeout(timeout, read_packet_raw(stream)).await {
        Err(_) => return Err(RconError::new("Délai d'attente RCON dépassé.")),
        Ok(result) => result?,
    };
    let request_id = i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
    let packet_type = i32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
    let body = String::from_utf8_lossy(&payload[8..payload.len() - 2]).into_owned();
    Ok((request_id, packet_type, body))
}

async fn send_packet(stream: &mut tokio::net::TcpStream, request_id: i32, packet_type: i32, body: &str) -> Result<(), RconError> {
    stream
        .write_all(&encode_packet(request_id, packet_type, body))
        .await
        .map_err(|err| RconError::new(format!("Erreur de communication RCON : {err}")))
}

/// Exécute une commande via le protocole RCON Source (authentification + commande).
pub async fn rcon_execute(host: &str, port: u16, password: &str, command: &str, timeout: f64) -> Result<String, RconError> {
    if command.is_empty() || command.contains('\0') {
        return Err(RconError::new("Commande RCON invalide."));
    }
    let timeout_dur = Duration::from_secs_f64(timeout.max(0.05));
    let mut stream = match tokio::time::timeout(timeout_dur, tokio::net::TcpStream::connect((host, port))).await {
        Err(_) => {
            return Err(RconError::new(format!(
                "Impossible de joindre RCON sur {host}:{port} (délai dépassé)."
            )))
        }
        Ok(Err(exc)) => return Err(RconError::new(format!("Impossible de joindre RCON sur {host}:{port} ({exc})."))),
        Ok(Ok(stream)) => stream,
    };
    let _ = stream.set_nodelay(true);

    // --- Authentification ---
    let auth_id = 1;
    send_packet(&mut stream, auth_id, SERVERDATA_AUTH, password).await?;
    let mut authenticated = false;
    for _ in 0..3 {
        let (rid, rtype, _body) = read_packet(&mut stream, timeout_dur).await?;
        if rid == -1 {
            return Err(RconError::new("Authentification RCON refusée (mot de passe incorrect)."));
        }
        if rid == auth_id && (rtype == SERVERDATA_AUTH_RESPONSE || rtype == SERVERDATA_RESPONSE_VALUE) {
            authenticated = true;
            break;
        }
    }
    if !authenticated {
        return Err(RconError::new("Réponse d'authentification RCON invalide."));
    }

    // --- Commande ---
    let cmd_id = 2;
    send_packet(&mut stream, cmd_id, SERVERDATA_EXECCOMMAND, command).await?;
    let mut chunks: Vec<String> = Vec::new();
    match read_packet(&mut stream, timeout_dur).await {
        Ok((rid, _rtype, body)) => {
            if rid == -1 {
                return Err(RconError::new("Commande RCON refusée."));
            }
            chunks.push(body);
            // Certains serveurs envoient la réponse en plusieurs paquets.
            loop {
                match tokio::time::timeout(Duration::from_millis(150), read_packet(&mut stream, timeout_dur)).await {
                    Err(_) => break,
                    Ok(Ok((rid, _rtype, body))) => {
                        if rid != cmd_id {
                            break;
                        }
                        chunks.push(body);
                    }
                    Ok(Err(_)) => break,
                }
            }
        }
        Err(err) if err.message == "Délai d'attente RCON dépassé." => chunks.push(String::new()),
        Err(err) => return Err(err),
    }
    Ok(chunks.concat())
}

/* ====================================================================== Configuration RCON / propriétés */

#[derive(Debug, Clone)]
pub struct RconConfig {
    pub configured: bool,
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub password: String,
    pub source: String,
    pub reason: Option<String>,
}

impl RconConfig {
    pub fn public_json(&self) -> Value {
        json!({
            "configured": self.configured,
            "enabled": self.enabled,
            "host": self.host,
            "port": self.port,
            "password_configured": !self.password.is_empty(),
            "source": self.source,
            "reason": self.reason,
        })
    }
}

pub fn properties_path(settings: &Settings) -> PathBuf {
    settings.minecraft_dir.join("server.properties")
}

pub fn read_server_properties(settings: &Settings) -> HashMap<String, String> {
    let mut props = HashMap::new();
    let Ok(text) = std::fs::read_to_string(properties_path(settings)) else {
        return props;
    };
    for line in text.lines() {
        let stripped = line.trim();
        if stripped.is_empty() || stripped.starts_with('#') {
            continue;
        }
        let Some((key, value)) = stripped.split_once('=') else { continue };
        props.insert(key.trim().to_string(), value.trim().to_string());
    }
    props
}

pub fn read_rcon_config(settings: &Settings) -> RconConfig {
    let props = read_server_properties(settings);
    if let Some(password) = settings.rcon_password.as_ref().filter(|p| !p.is_empty()) {
        return RconConfig {
            configured: true,
            enabled: true,
            host: settings.rcon_host.clone(),
            port: settings.rcon_port,
            password: password.clone(),
            source: "env".into(),
            reason: None,
        };
    }
    let enabled = props.get("enable-rcon").map(|v| v.to_lowercase() == "true").unwrap_or(false);
    let password = props.get("rcon.password").cloned().unwrap_or_default();
    let port = props
        .get("rcon.port")
        .and_then(|v| v.trim().parse::<i64>().ok())
        .and_then(|p| u16::try_from(p).ok())
        .unwrap_or(settings.rcon_port);
    let host = settings.rcon_host.clone();
    let mut reason: Option<String> = None;
    if !enabled {
        reason = Some("RCON est désactivé dans server.properties (enable-rcon=false).".into());
    } else if password.is_empty() {
        reason = Some("Aucun mot de passe RCON n'est défini dans server.properties.".into());
    }
    let configured = enabled && !password.is_empty();
    RconConfig { configured, enabled, host, port, password, source: "server.properties".into(), reason }
}

/// Mot de passe RCON effectif (env puis server.properties).
pub fn read_rcon_password(settings: &Settings) -> Option<String> {
    let cfg = read_rcon_config(settings);
    if cfg.password.is_empty() {
        None
    } else {
        Some(cfg.password)
    }
}

pub fn rcon_public_config(settings: &Settings) -> Value {
    read_rcon_config(settings).public_json()
}

static MASK_LINE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*rcon\.password\s*=").unwrap());

pub fn mask_server_properties(content: &str) -> String {
    let mut lines = String::with_capacity(content.len());
    for line in content.split_inclusive('\n') {
        if MASK_LINE_RE.is_match(line) {
            let newline = if line.ends_with('\n') { "\n" } else { "" };
            lines.push_str(&format!("rcon.password={PASSWORD_MASK}{newline}"));
        } else {
            lines.push_str(line);
        }
    }
    lines
}

static UNMASK_LINE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\s*rcon\.password\s*=\s*)(.*)$").unwrap());

/// Si le masque n'a pas été modifié, restaure le vrai mot de passe RCON.
pub fn unmask_server_properties(settings: &Settings, content: &str) -> String {
    let password = read_server_properties(settings).get("rcon.password").cloned().unwrap_or_default();
    if password.is_empty() {
        return content.to_string();
    }
    let mut lines = String::with_capacity(content.len());
    for line in content.split_inclusive('\n') {
        let (body, newline) = if let Some(b) = line.strip_suffix("\r\n") {
            (b, "\r\n")
        } else if let Some(b) = line.strip_suffix('\n') {
            (b, "\n")
        } else {
            (line, "")
        };
        if let Some(caps) = UNMASK_LINE_RE.captures(body) {
            if caps.get(2).map(|m| m.as_str().trim()) == Some(PASSWORD_MASK) {
                lines.push_str(&caps[1]);
                lines.push_str(&password);
                lines.push_str(newline);
                continue;
            }
        }
        lines.push_str(line);
    }
    lines
}

pub fn allowed_commands_help() -> Vec<&'static str> {
    vec![
        "list",
        "say <message>",
        "time set day",
        "weather clear",
        "save-all",
        "difficulty <niveau>",
        "gamemode <mode> <joueur>",
        "whitelist list|add|remove",
        "op <joueur>",
        "deop <joueur>",
        "ban <joueur> <raison>",
        "pardon <joueur>",
        "stop",
        "status",
    ]
}

static PLAYERS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)There are\s+(\d+)\s*(?:of a max of|/)\s*(\d+)\s+players online:?\s*(.*)").unwrap()
});

fn parse_players(output: &str, default_max: Option<i64>) -> Value {
    if let Some(caps) = PLAYERS_RE.captures(output) {
        let online: i64 = caps[1].parse().unwrap_or(0);
        let maximum: i64 = caps[2].parse().unwrap_or(0);
        let raw_names = caps.get(3).map(|m| m.as_str()).unwrap_or("");
        let names: Vec<String> = raw_names.split(',').map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect();
        return json!({
            "available": true,
            "online": online,
            "max": maximum,
            "names": names,
            "error": null,
        });
    }
    json!({
        "available": false,
        "online": null,
        "max": default_max,
        "names": [],
        "error": "Réponse du serveur Minecraft non reconnue.",
    })
}

/// Envoie une commande à la console Minecraft via RCON.
pub async fn execute_console(settings: &Settings, command: &str) -> Result<String, MinecraftError> {
    let cmd = command.trim();
    if cmd.is_empty() {
        return Err(MinecraftError::new("La commande est vide."));
    }
    if cmd.chars().count() > 1000 {
        return Err(MinecraftError::new("Commande trop longue (1000 caractères maximum)."));
    }
    if cmd.contains('\n') || cmd.contains('\r') || cmd.contains('\0') {
        return Err(MinecraftError::new("La commande ne doit pas contenir de saut de ligne."));
    }
    let cfg = read_rcon_config(settings);
    if !cfg.configured {
        let reason = cfg.reason.filter(|r| !r.is_empty()).unwrap_or_else(|| "RCON n'est pas configuré.".to_string());
        return Err(MinecraftError::new(format!(
            "La console Minecraft n'est pas disponible : {reason} Activez RCON dans server.properties \
             (enable-rcon=true, rcon.password, rcon.port=25575) puis redémarrez le service {}.",
            settings.minecraft_unit.trim_end_matches(".service")
        )));
    }
    rcon_execute(&cfg.host, cfg.port, &cfg.password, cmd, settings.rcon_timeout_seconds)
        .await
        .map_err(|exc| MinecraftError::new(exc.message))
}

/* ====================================================================== Processus (arbre) */

fn proc_stat(pid: i64) -> Option<(String, i64)> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let close = text.rfind(')')?;
    let name = text[..close].split_once('(').map(|(_, n)| n.to_string()).unwrap_or_default();
    let rest: Vec<&str> = text[close + 1..].split_whitespace().collect();
    let ppid = rest.get(1)?.parse::<i64>().ok()?;
    Some((name, ppid))
}

fn proc_comm(pid: i64) -> String {
    std::fs::read_to_string(format!("/proc/{pid}/comm")).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn proc_rss(pid: i64) -> u64 {
    let Ok(text) = std::fs::read_to_string(format!("/proc/{pid}/status")) else {
        return 0;
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: u64 = rest.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
            return kb * 1024;
        }
    }
    0
}

fn mem_total() -> u64 {
    let Ok(text) = std::fs::read_to_string("/proc/meminfo") else {
        return 0;
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kb: u64 = rest.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
            return kb * 1024;
        }
    }
    0
}

/// CPU/RAM agrégés d'un processus et de ses enfants (lecture /proc).
pub fn process_tree_usage(pid: Option<i64>) -> Value {
    let Some(pid) = pid.filter(|p| *p > 0) else {
        return json!({
            "pid": null, "cpu": 0.0, "memory": 0, "memory_percent": 0.0,
            "process_name": null, "children": [],
        });
    };
    let mut children_map: HashMap<i64, Vec<i64>> = HashMap::new();
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let Some(pid_str) = entry.file_name().to_str().map(|s| s.to_string()) else { continue };
            let Ok(other) = pid_str.parse::<i64>() else { continue };
            if let Some((_, ppid)) = proc_stat(other) {
                children_map.entry(ppid).or_default().push(other);
            }
        }
    }
    if proc_stat(pid).is_none() {
        return json!({
            "pid": pid, "cpu": 0.0, "memory": 0, "memory_percent": 0.0,
            "process_name": null, "children": [], "process_count": 0,
        });
    }
    let mut tree: Vec<i64> = vec![pid];
    let mut idx = 0usize;
    while idx < tree.len() {
        let current = tree[idx];
        idx += 1;
        if let Some(kids) = children_map.get(&current) {
            for kid in kids {
                if !tree.contains(kid) {
                    tree.push(*kid);
                }
            }
        }
    }
    let mut memory: u64 = 0;
    let mut children: Vec<Value> = Vec::new();
    for p in &tree {
        memory += proc_rss(*p);
        if *p != pid {
            children.push(json!({"pid": p, "name": proc_comm(*p)}));
        }
    }
    let total = mem_total().max(1);
    let memory_percent = ((memory as f64 / total as f64 * 100.0) * 100.0).round() / 100.0;
    json!({
        "pid": pid,
        "cpu": 0.0,
        "memory": memory,
        "memory_percent": memory_percent,
        "process_name": proc_comm(pid),
        "children": children,
        "process_count": tree.len(),
    })
}

/* ====================================================================== Statut */

static XMX_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-Xmx(\d+)([mMgG])").unwrap());

pub async fn get_status(state: &SharedState) -> Value {
    let settings = &state.settings;
    let units = systemd::get_many(settings, std::slice::from_ref(&settings.minecraft_unit)).await;
    let unit = units.get(&settings.minecraft_unit).cloned().unwrap_or_else(|| json!({}));
    let main_pid = unit.get("main_pid").and_then(|v| v.as_i64());
    let usage = process_tree_usage(main_pid);
    let rcon_cfg = rcon_public_config(settings);
    let props = read_server_properties(settings);
    let default_max: Option<i64> = props.get("max-players").filter(|v| !v.is_empty()).and_then(|v| v.trim().parse::<i64>().ok());

    let configured = rcon_cfg.get("configured").and_then(|v| v.as_bool()).unwrap_or(false);
    let active = unit.get("active").and_then(|v| v.as_bool()).unwrap_or(false);
    let mut players = json!({
        "available": false, "online": null, "max": default_max, "names": [], "error": null
    });
    if !configured {
        let reason = rcon_cfg
            .get("reason")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("RCON non configuré.");
        players["error"] = json!(reason);
    } else if !active {
        players["error"] = json!("Serveur arrêté.");
    } else {
        match execute_console(settings, "list").await {
            Ok(output) => players = parse_players(&output, default_max),
            Err(exc) => {
                let extra: Vec<String> = read_rcon_password(settings).into_iter().collect();
                players["error"] = json!(redact_secrets(&exc.message, &extra));
            }
        }
    }

    let directory = &settings.minecraft_dir;
    let key_paths = ["mods", "config", "world", "logs", "defaultconfigs", "server.properties", "eula.txt", "user_jvm_args.txt"];
    let files: Vec<Value> = key_paths
        .iter()
        .map(|name| {
            let path = directory.join(name);
            json!({"name": name, "path": path.to_string_lossy(), "exists": path.exists()})
        })
        .collect();

    let java_version = settings.minecraft_java_version.clone();
    let mut mem_mb: Option<i64> = None;
    if let Ok(jvm_args) = std::fs::read_to_string(directory.join("user_jvm_args.txt")) {
        if let Some(caps) = XMX_RE.captures(&jvm_args) {
            if let Ok(amount) = caps[1].parse::<i64>() {
                let unit_letter = caps[2].to_lowercase();
                mem_mb = Some(if unit_letter == "g" { amount * 1024 } else { amount });
            }
        }
    }

    json!({
        "name": settings.minecraft_label,
        "service": settings.minecraft_unit,
        "directory": directory.to_string_lossy(),
        "directory_exists": directory.is_dir(),
        "version": {
            "minecraft": settings.minecraft_version,
            "neoforge": settings.minecraft_neoforge_version,
            "java": java_version,
        },
        "max_memory_mb": mem_mb,
        "unit": unit,
        "status": unit.get("active_state").and_then(|v| v.as_str()).unwrap_or("unknown"),
        "active": active,
        "failed": unit.get("failed").and_then(|v| v.as_bool()).unwrap_or(false),
        "uptime_seconds": unit.get("uptime_seconds").cloned().unwrap_or(Value::Null),
        "last_start": unit.get("active_since").cloned().unwrap_or(Value::Null),
        "last_activity": unit.get("last_change").cloned().unwrap_or(Value::Null),
        "main_pid": main_pid,
        "cpu": usage.get("cpu").cloned().unwrap_or(json!(0.0)),
        "ram_used": usage.get("memory").cloned().unwrap_or(json!(0)),
        "ram_percent": usage.get("memory_percent").cloned().unwrap_or(json!(0.0)),
        "process_count": usage.get("process_count").cloned().unwrap_or(json!(0)),
        "players": players,
        "rcon": rcon_cfg,
        "files": files,
        "console_help": allowed_commands_help(),
    })
}

#[allow(dead_code)]
pub fn missing_key_paths(settings: &Settings) -> Vec<String> {
    let names = ["mods", "config", "world", "logs", "defaultconfigs", "server.properties", "eula.txt", "user_jvm_args.txt"];
    names.iter().filter(|n| !settings.minecraft_dir.join(n).exists()).map(|n| n.to_string()).collect()
}

/* ====================================================================== Gestionnaire de fichiers (confiné à minecraft_dir) */

const DENIED_EXACT: &[&str] = &[
    ".ssh", ".gnupg", ".aws", ".kube", ".azure", ".password-store", ".docker", ".config", ".env", ".netrc", ".npmrc",
    ".pypirc", ".git-credentials", ".htpasswd", ".pgpass", "id_rsa", "id_dsa", "id_ecdsa", "id_ed25519",
    "authorized_keys", "known_hosts", "shadow", "shadow-", "gshadow", "gshadow-", "sudoers", "master.key",
    "credentials.json", "token.json", "tokens.json", "secrets.json", ".bash_history", ".zsh_history",
    ".python_history", ".mysql_history", ".psql_history",
];
const DENIED_SUFFIXES: &[&str] = &[".pem", ".key", ".p12", ".pfx", ".jks", ".keystore", ".kdbx", ".ppk"];
const DENIED_PREFIXES: &[&str] = &[".env.", "credentials.", "secret.", "secrets."];

pub fn is_denied_name(name: &str) -> bool {
    let lowered = name.to_lowercase();
    if DENIED_EXACT.contains(&lowered.as_str()) {
        return true;
    }
    if DENIED_PREFIXES.iter().any(|p| lowered.starts_with(p)) {
        return true;
    }
    if DENIED_SUFFIXES.iter().any(|s| lowered.ends_with(s)) {
        return true;
    }
    false
}

fn validate_new_name(name: &str) -> Result<String, McFileError> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." {
        return Err(McFileError::new("Nom de fichier invalide.", 400));
    }
    if name.contains('/') || name.contains('\\') || name.contains('\0') {
        return Err(McFileError::new("Le nom ne doit pas contenir de séparateur de dossier.", 400));
    }
    if name.chars().count() > 255 {
        return Err(McFileError::new("Nom trop long.", 400));
    }
    if is_denied_name(name) {
        return Err(McFileError::new("Ce nom de fichier est protégé pour des raisons de sécurité.", 403));
    }
    Ok(name.to_string())
}

fn realpath_lax(path: &Path) -> PathBuf {
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut current = path.to_path_buf();
    loop {
        if let Ok(canon) = std::fs::canonicalize(&current) {
            let mut result = canon;
            for part in tail.iter().rev() {
                match part.to_str() {
                    Some("..") => {
                        result.pop();
                    }
                    Some(".") => {}
                    _ => result.push(part),
                }
            }
            return result;
        }
        match (current.file_name(), current.parent()) {
            (Some(name), Some(parent)) => {
                tail.push(name.to_os_string());
                current = parent.to_path_buf();
            }
            _ => return path.to_path_buf(),
        }
    }
}

fn iso_ts(secs: i64, nanos: i64) -> String {
    let nanos = nanos.clamp(0, 999_999_999) as u32;
    DateTime::<Utc>::from_timestamp(secs, nanos).map(iso).unwrap_or_else(|| iso(Utc::now()))
}

fn owner_name(uid: u32) -> String {
    unsafe {
        let pw = libc::getpwuid(uid);
        if !pw.is_null() && !(*pw).pw_name.is_null() {
            return CStr::from_ptr((*pw).pw_name).to_string_lossy().into_owned();
        }
    }
    uid.to_string()
}

fn group_name(gid: u32) -> String {
    unsafe {
        let gr = libc::getgrgid(gid);
        if !gr.is_null() && !(*gr).gr_name.is_null() {
            return CStr::from_ptr((*gr).gr_name).to_string_lossy().into_owned();
        }
    }
    gid.to_string()
}

fn filemode(mode: u32) -> String {
    let mut out = String::with_capacity(10);
    let fmt = mode & (libc::S_IFMT as u32);
    out.push(match fmt {
        x if x == libc::S_IFDIR as u32 => 'd',
        x if x == libc::S_IFLNK as u32 => 'l',
        x if x == libc::S_IFCHR as u32 => 'c',
        x if x == libc::S_IFBLK as u32 => 'b',
        x if x == libc::S_IFIFO as u32 => 'p',
        x if x == libc::S_IFSOCK as u32 => 's',
        _ => '-',
    });
    let bits: [(u32, char); 9] = [
        (0o400, 'r'), (0o200, 'w'), (0o100, 'x'),
        (0o040, 'r'), (0o020, 'w'), (0o010, 'x'),
        (0o004, 'r'), (0o002, 'w'), (0o001, 'x'),
    ];
    let mut chars: Vec<char> = bits.iter().map(|(bit, ch)| if mode & bit != 0 { *ch } else { '-' }).collect();
    if mode & 0o4000 != 0 {
        chars[2] = if mode & 0o100 != 0 { 's' } else { 'S' };
    }
    if mode & 0o2000 != 0 {
        chars[5] = if mode & 0o010 != 0 { 's' } else { 'S' };
    }
    if mode & 0o1000 != 0 {
        chars[8] = if mode & 0o001 != 0 { 't' } else { 'T' };
    }
    out.extend(chars);
    out
}

fn access_ok(path: &Path, mode: libc::c_int) -> bool {
    let Ok(c_path) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    unsafe { libc::access(c_path.as_ptr(), mode) == 0 }
}

struct Entry {
    name: String,
    path: String,
    real_path: String,
    kind: String,
    is_dir: bool,
    size: i64,
    modified: String,
    modified_ts: f64,
    created: String,
    permissions: String,
    mode: String,
    owner: String,
    group: String,
    is_hidden: bool,
    is_symlink: bool,
    link_target: Option<String>,
    link_valid: bool,
}

impl Entry {
    fn to_value(&self) -> Value {
        json!({
            "name": self.name,
            "path": self.path,
            "real_path": self.real_path,
            "type": self.kind,
            "is_dir": self.is_dir,
            "size": self.size,
            "modified": self.modified,
            "modified_ts": self.modified_ts,
            "created": self.created,
            "permissions": self.permissions,
            "mode": self.mode,
            "owner": self.owner,
            "group": self.group,
            "is_hidden": self.is_hidden,
            "is_symlink": self.is_symlink,
            "link_target": self.link_target,
            "link_valid": self.link_valid,
        })
    }
}

/// Opérations fichiers limitées au dossier du serveur Minecraft.
pub struct McFiles {
    root: PathBuf,
}

impl McFiles {
    pub fn new(settings: &Settings) -> Result<Self, McFileError> {
        let dir = &settings.minecraft_dir;
        if !dir.is_dir() {
            return Err(McFileError::new(format!("Dossier Minecraft introuvable : {}", dir.display()), 404));
        }
        let root = std::fs::canonicalize(dir).unwrap_or_else(|_| realpath_lax(dir));
        Ok(Self { root })
    }

    fn match_root(&self, real: &Path) -> Result<PathBuf, McFileError> {
        if real == self.root || real.starts_with(&self.root) {
            Ok(self.root.clone())
        } else {
            Err(McFileError::new("Accès refusé : chemin hors des dossiers autorisés.", 403))
        }
    }

    fn check_components(&self, path: &Path, root: &Path) -> Result<(), McFileError> {
        let rel = path
            .strip_prefix(root)
            .map_err(|_| McFileError::new("Accès refusé : chemin hors des dossiers autorisés.", 403))?;
        for part in rel.components() {
            match part {
                Component::Normal(name) => {
                    let text = name.to_string_lossy();
                    if is_denied_name(&text) {
                        return Err(McFileError::new("Accès refusé : fichier ou dossier sensible.", 403));
                    }
                }
                Component::ParentDir => {
                    return Err(McFileError::new("Accès refusé : traversée de répertoire interdite.", 403));
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn resolve(&self, path: &str, must_exist: bool, allow_root: bool) -> Result<(PathBuf, PathBuf), McFileError> {
        if path.trim().is_empty() || path.contains('\0') {
            return Err(McFileError::new("Chemin invalide.", 400));
        }
        let raw = Path::new(path);
        if !raw.is_absolute() {
            return Err(McFileError::new("Le chemin doit être absolu.", 400));
        }
        let real = realpath_lax(raw);
        let root = self.match_root(&real)?;
        if !allow_root && real == root {
            return Err(McFileError::new("Opération interdite sur la racine elle-même.", 403));
        }
        self.check_components(&real, &root)?;
        if must_exist && !real.exists() && raw.symlink_metadata().is_err() {
            return Err(McFileError::new("Fichier ou dossier introuvable.", 404));
        }
        if !must_exist {
            if let Some(parent) = real.parent() {
                let parent_root = self.match_root(parent)?;
                self.check_components(parent, &parent_root)?;
                if real != parent_root {
                    self.check_components(&real, &parent_root)?;
                }
            }
        }
        Ok((real, root))
    }

    fn resolve_new(&self, path: &str) -> Result<PathBuf, McFileError> {
        if path.trim().is_empty() || path.contains('\0') {
            return Err(McFileError::new("Chemin invalide.", 400));
        }
        let raw = Path::new(path);
        if !raw.is_absolute() {
            return Err(McFileError::new("Chemin invalide.", 400));
        }
        let Some(name_os) = raw.file_name() else {
            return Err(McFileError::new("Nom invalide.", 400));
        };
        let name_str = name_os.to_string_lossy().to_string();
        let name = validate_new_name(&name_str)?;
        let Some(parent_raw) = raw.parent() else {
            return Err(McFileError::new("Chemin invalide.", 400));
        };
        let parent_real = realpath_lax(parent_raw);
        let parent_root = self.match_root(&parent_real)?;
        self.check_components(&parent_real, &parent_root)?;
        let target = parent_real.join(&name);
        self.check_components(&target, &parent_root)?;
        Ok(target)
    }

    fn make_entry(&self, path: &Path, virtual_path: Option<&str>) -> Result<Entry, McFileError> {
        let lst = std::fs::symlink_metadata(path)
            .map_err(|err| McFileError::new(format!("Impossible de lire les métadonnées : {err}"), 400))?;
        let is_link = lst.file_type().is_symlink();
        let is_dir = lst.is_dir();
        let is_file = lst.is_file();
        let resolved = realpath_lax(path);
        let link_target = if is_link {
            std::fs::read_link(path).ok().map(|p| p.to_string_lossy().into_owned())
        } else {
            None
        };
        let mut link_valid = true;
        if is_link {
            match self.match_root(&resolved) {
                Ok(root) => {
                    if resolved.exists() && self.check_components(&resolved, &root).is_err() {
                        link_valid = false;
                    }
                }
                Err(_) => link_valid = false,
            }
        }
        let resolved_meta = if is_link && resolved.exists() { std::fs::metadata(&resolved).ok() } else { None };
        let st: &std::fs::Metadata = resolved_meta.as_ref().unwrap_or(&lst);
        let is_dir_value = is_dir || (is_link && resolved.is_dir());
        let kind = if is_dir {
            "dir"
        } else if is_link {
            "symlink"
        } else if is_file {
            "file"
        } else {
            "other"
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let mtime = st.mtime();
        let mtime_nsec = st.mtime_nsec();
        Ok(Entry {
            name,
            path: virtual_path.map(|v| v.to_string()).unwrap_or_else(|| path.to_string_lossy().into_owned()),
            real_path: resolved.to_string_lossy().into_owned(),
            kind: kind.to_string(),
            is_dir: is_dir_value,
            size: if is_dir_value { 0 } else { st.size() as i64 },
            modified: iso_ts(mtime, mtime_nsec),
            modified_ts: mtime as f64 + mtime_nsec as f64 / 1e9,
            created: iso_ts(lst.ctime(), lst.ctime_nsec()),
            permissions: filemode(lst.mode()),
            mode: format!("{:#o}", lst.mode() & 0o7777),
            owner: owner_name(lst.uid()),
            group: group_name(lst.gid()),
            is_hidden: path.file_name().map(|n| n.to_string_lossy().starts_with('.')).unwrap_or(false),
            is_symlink: is_link,
            link_target,
            link_valid,
        })
    }

    pub fn stat_path(&self, path: &str) -> Result<Value, McFileError> {
        let (real, root) = self.resolve(path, true, true)?;
        let entry = self.make_entry(&real, None)?;
        let mut value = entry.to_value();
        if let Some(obj) = value.as_object_mut() {
            obj.insert("root".into(), json!(root.to_string_lossy()));
            obj.insert("readable".into(), json!(access_ok(&real, libc::R_OK)));
            obj.insert("writable".into(), json!(access_ok(&real, libc::W_OK)));
        }
        Ok(value)
    }

    fn search_entries(&self, settings: &Settings, base: &Path, query: &str, show_hidden: bool) -> Vec<Entry> {
        let max_results = settings.file_search_max_results;
        let needle = query.to_lowercase();
        let mut results: Vec<Entry> = Vec::new();
        let started = Instant::now();
        let walker = walkdir::WalkDir::new(base).follow_links(false).into_iter().filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            let name = e.file_name().to_string_lossy();
            if name.starts_with(TEMP_PREFIX) {
                return false;
            }
            if e.file_type().is_dir() {
                if is_denied_name(&name) || name == "__pycache__" || (!show_hidden && name.starts_with('.')) {
                    return false;
                }
            }
            true
        });
        for item in walker {
            if started.elapsed().as_secs_f64() > MAX_SEARCH_SECONDS || results.len() >= max_results {
                break;
            }
            let Ok(item) = item else { continue };
            if item.depth() == 0 {
                continue;
            }
            let name = item.file_name().to_string_lossy().to_string();
            if !show_hidden && name.starts_with('.') {
                continue;
            }
            if is_denied_name(&name) {
                continue;
            }
            if name.to_lowercase().contains(&needle) {
                if let Ok(entry) = self.make_entry(item.path(), None) {
                    results.push(entry);
                }
            }
        }
        results.sort_by(|a, b| {
            (b.is_dir, a.path.to_lowercase()).cmp(&(a.is_dir, b.path.to_lowercase()))
        });
        results
    }

    pub fn list_dir(
        &self,
        settings: &Settings,
        path: Option<&str>,
        show_hidden: bool,
        sort: &str,
        order: &str,
        search: Option<&str>,
    ) -> Result<Value, McFileError> {
        let root_str = self.root.to_string_lossy().to_string();
        if path.map(|p| p.is_empty() || p == "/").unwrap_or(true) {
            let mut entries: Vec<Entry> = Vec::new();
            if self.root.exists() {
                if let Ok(entry) = self.make_entry(&self.root, Some(&root_str)) {
                    entries.push(entry);
                }
            }
            entries.sort_by(|a, b| a.name.cmp(&b.name));
            let values: Vec<Value> = entries.iter().map(|e| {
                let mut v = e.to_value();
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("name".into(), json!(root_str.as_str()));
                    obj.insert("virtual".into(), json!(true));
                }
                v
            }).collect();
            let total = values.len();
            return Ok(json!({
                "path": "/",
                "virtual": true,
                "parent": null,
                "roots": [root_str],
                "entries": values,
                "total": total,
                "search": null,
            }));
        }
        let raw_path = path.unwrap_or("");
        let (real, root) = self.resolve(raw_path, true, true)?;
        if !real.exists() {
            return Err(McFileError::new("Dossier introuvable.", 404));
        }
        if !real.is_dir() {
            return Err(McFileError::new("Ce chemin n'est pas un dossier.", 400));
        }
        let parent = if real != root {
            real.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into())
        } else {
            "/".to_string()
        };
        let trimmed_search = search.map(|s| s.trim()).filter(|s| !s.is_empty());
        let entries: Vec<Entry> = if let Some(query) = trimmed_search {
            self.search_entries(settings, &real, query, show_hidden)
        } else {
            let mut entries: Vec<Entry> = Vec::new();
            let read_dir = match std::fs::read_dir(&real) {
                Ok(rd) => rd,
                Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
                    return Err(McFileError::new("Permission refusée pour lire ce dossier.", 403));
                }
                Err(err) => {
                    return Err(McFileError::new(format!("Impossible de lire le dossier : {err}"), 400));
                }
            };
            for item in read_dir {
                let Ok(item) = item else { continue };
                let name = item.file_name().to_string_lossy().to_string();
                if name.starts_with(TEMP_PREFIX) {
                    continue;
                }
                if !show_hidden && name.starts_with('.') {
                    continue;
                }
                if is_denied_name(&name) {
                    continue;
                }
                if let Ok(entry) = self.make_entry(&item.path(), None) {
                    entries.push(entry);
                }
            }
            let reverse = order.eq_ignore_ascii_case("desc");
            let sort_key = match sort {
                "modified" => "modified",
                "size" => "size",
                "type" => "type",
                _ => "name",
            };
            entries.sort_by(|a, b| {
                let dir_ord = b.is_dir.cmp(&a.is_dir);
                if dir_ord != std::cmp::Ordering::Equal {
                    return dir_ord;
                }
                let ord = match sort_key {
                    "modified" => a.modified_ts.partial_cmp(&b.modified_ts).unwrap_or(std::cmp::Ordering::Equal),
                    "size" => a.size.cmp(&b.size),
                    "type" => (a.kind.as_str(), a.name.to_lowercase()).cmp(&(b.kind.as_str(), b.name.to_lowercase())),
                    _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                };
                if reverse { ord.reverse() } else { ord }
            });
            entries
        };
        let values: Vec<Value> = entries.iter().map(|e| e.to_value()).collect();
        let total = values.len();
        Ok(json!({
            "path": real.to_string_lossy(),
            "virtual": false,
            "parent": parent,
            "roots": [root_str],
            "entries": values,
            "total": total,
            "search": trimmed_search,
        }))
    }

    pub fn read_text(&self, settings: &Settings, path: &str) -> Result<Value, McFileError> {
        let (real, _root) = self.resolve(path, true, true)?;
        if !real.exists() {
            return Err(McFileError::new("Fichier introuvable.", 404));
        }
        if !real.is_file() {
            return Err(McFileError::new("Ce chemin n'est pas un fichier.", 400));
        }
        let limit = settings.file_text_max_mb * 1024.0 * 1024.0;
        let st = std::fs::metadata(&real).map_err(|err| McFileError::new(format!("Fichier introuvable : {err}"), 404))?;
        let size = st.size() as i64;
        if size as f64 > limit {
            let limit_mb = (limit / (1024.0 * 1024.0)).floor() as i64;
            let limit_mb = if limit_mb == 0 { 1 } else { limit_mb };
            return Err(McFileError::new(
                format!(
                    "Fichier trop volumineux pour l'éditeur ({} Kio, limite {} Mio). Téléchargez-le à la place.",
                    size / 1024,
                    limit_mb
                ),
                413,
            ));
        }
        let raw = match std::fs::read(&real) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
                return Err(McFileError::new("Permission refusée pour lire ce fichier.", 403));
            }
            Err(err) => return Err(McFileError::new(format!("Impossible de lire le fichier : {err}"), 400)),
        };
        let head_len = raw.len().min(8192);
        if raw[..head_len].contains(&0) {
            return Err(McFileError::new(
                "Ce fichier semble binaire et ne peut pas être édité comme du texte.",
                415,
            ));
        }
        let content = match String::from_utf8(raw) {
            Ok(text) => text,
            Err(err) => err.into_bytes().iter().map(|b| *b as char).collect::<String>(),
        };
        let name = real.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(json!({
            "path": real.to_string_lossy(),
            "name": name,
            "content": content,
            "size": size,
            "encoding": "utf-8",
            "modified": iso_ts(st.mtime(), st.mtime_nsec()),
            "permissions": filemode(st.mode()),
        }))
    }

    pub fn write_text(
        &self,
        settings: &Settings,
        path: &str,
        content: &str,
        snapshot_label: &str,
    ) -> Result<Value, McFileError> {
        let limit = settings.file_text_max_mb * 1024.0 * 1024.0;
        let raw = content.as_bytes();
        if raw.len() as f64 > limit {
            return Err(McFileError::new("Contenu trop volumineux.", 413));
        }
        let raw_path = Path::new(path);
        let link_meta = raw_path.symlink_metadata().ok();
        let lexists = link_meta.is_some();
        let is_link = link_meta.as_ref().map(|m| m.file_type().is_symlink()).unwrap_or(false);
        let real = if lexists && !is_link {
            let (resolved, _root) = self.resolve(path, true, true)?;
            if !resolved.exists() {
                self.resolve_new(path)?
            } else if resolved.is_dir() {
                return Err(McFileError::new("Impossible d'écrire : ce chemin est un dossier.", 400));
            } else {
                resolved
            }
        } else {
            let target = self.resolve_new(path)?;
            if is_link {
                return Err(McFileError::new("Écriture à travers un lien symbolique interdite.", 403));
            }
            target
        };
        let Some(parent) = real.parent() else {
            return Err(McFileError::new("Le dossier parent n'existe pas.", 404));
        };
        if !parent.is_dir() {
            return Err(McFileError::new("Le dossier parent n'existe pas.", 404));
        }
        if !access_ok(parent, libc::W_OK) {
            return Err(McFileError::new("Permission refusée pour écrire dans ce dossier.", 403));
        }
        let existed = real.exists();
        if existed {
            let _ = crate::services::backups::snapshot_paths_sync(settings, &[real.to_string_lossy().to_string()], snapshot_label);
        }
        let mode = if existed {
            std::fs::metadata(&real).map(|m| m.permissions().mode() & 0o7777).unwrap_or(0o640)
        } else {
            0o640
        };
        let mut tmp = tempfile::Builder::new()
            .prefix(TEMP_PREFIX)
            .tempfile_in(parent)
            .map_err(|err| McFileError::new(format!("Écriture impossible : {err}"), 400))?;
        tmp.write_all(raw).map_err(|err| McFileError::new(format!("Écriture impossible : {err}"), 400))?;
        tmp.flush().map_err(|err| McFileError::new(format!("Écriture impossible : {err}"), 400))?;
        tmp.as_file().sync_all().map_err(|err| McFileError::new(format!("Écriture impossible : {err}"), 400))?;
        let _ = std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(mode));
        tmp.persist(&real).map_err(|err| McFileError::new(format!("Écriture impossible : {}", err.error), 400))?;
        let st = std::fs::metadata(&real).map_err(|err| McFileError::new(format!("Écriture impossible : {err}"), 400))?;
        let name = real.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(json!({
            "path": real.to_string_lossy(),
            "name": name,
            "size": st.size() as i64,
            "modified": iso_ts(st.mtime(), st.mtime_nsec()),
        }))
    }

    pub fn create_dir(&self, path: &str) -> Result<Value, McFileError> {
        let target = self.resolve_new(path)?;
        if target.exists() {
            return Err(McFileError::new("Un fichier ou dossier porte déjà ce nom.", 409));
        }
        let Some(parent) = target.parent() else {
            return Err(McFileError::new("Le dossier parent n'existe pas.", 404));
        };
        if !parent.is_dir() {
            return Err(McFileError::new("Le dossier parent n'existe pas.", 404));
        }
        match std::fs::create_dir(&target) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
                return Err(McFileError::new("Permission refusée pour créer ce dossier.", 403));
            }
            Err(err) => return Err(McFileError::new(format!("Impossible de créer le dossier : {err}"), 400)),
        }
        Ok(self.make_entry(&target, None)?.to_value())
    }

    pub fn delete(&self, settings: &Settings, path: &str, snapshot_label: &str) -> Result<(), McFileError> {
        let (real, _root) = self.resolve(path, true, false)?;
        let Ok(meta) = real.symlink_metadata() else {
            return Err(McFileError::new("Fichier ou dossier introuvable.", 404));
        };
        let _ = crate::services::backups::snapshot_paths_sync(settings, &[real.to_string_lossy().to_string()], snapshot_label);
        let ft = meta.file_type();
        let result = if ft.is_symlink() || ft.is_file() {
            std::fs::remove_file(&real)
        } else if ft.is_dir() {
            std::fs::remove_dir_all(&real)
        } else {
            std::fs::remove_file(&real)
        };
        match result {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
                Err(McFileError::new("Permission refusée pour supprimer cet élément.", 403))
            }
            Err(err) => Err(McFileError::new(format!("Suppression impossible : {err}"), 400)),
        }
    }

    pub fn save_upload(
        &self,
        settings: &Settings,
        directory: &str,
        filename: &str,
        data: &[u8],
        snapshot_label: &str,
    ) -> Result<Value, McFileError> {
        let (real_dir, _root) = self.resolve(directory, true, true)?;
        if !real_dir.is_dir() {
            return Err(McFileError::new("Le dossier de destination est invalide.", 400));
        }
        let replaced = filename.replace('\\', "/");
        let base_name = replaced.rsplit('/').next().unwrap_or("").to_string();
        let clean = validate_new_name(&base_name)?;
        if !access_ok(&real_dir, libc::W_OK) {
            return Err(McFileError::new("Permission refusée pour écrire dans ce dossier.", 403));
        }
        let limit = settings.file_upload_max_mb * 1024.0 * 1024.0;
        if data.len() as f64 > limit {
            return Err(McFileError::new(
                format!("Fichier trop volumineux (limite {:?} Mio).", settings.file_upload_max_mb),
                413,
            ));
        }
        let target = real_dir.join(&clean);
        if target.exists() {
            let _ = crate::services::backups::snapshot_paths_sync(settings, &[target.to_string_lossy().to_string()], snapshot_label);
        }
        let mut tmp = tempfile::Builder::new()
            .prefix(TEMP_PREFIX)
            .tempfile_in(&real_dir)
            .map_err(|err| McFileError::new(format!("Téléversement impossible : {err}"), 400))?;
        tmp.write_all(data).map_err(|err| McFileError::new(format!("Téléversement impossible : {err}"), 400))?;
        tmp.flush().map_err(|err| McFileError::new(format!("Téléversement impossible : {err}"), 400))?;
        tmp.as_file().sync_all().map_err(|err| McFileError::new(format!("Téléversement impossible : {err}"), 400))?;
        let _ = std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o640));
        tmp.persist(&target)
            .map_err(|err| McFileError::new(format!("Téléversement impossible : {}", err.error), 400))?;
        Ok(self.make_entry(&target, None)?.to_value())
    }

    pub fn download_path(&self, path: &str) -> Result<(PathBuf, String), McFileError> {
        let (real, _root) = self.resolve(path, true, true)?;
        if !real.exists() {
            return Err(McFileError::new("Fichier introuvable.", 404));
        }
        if real.is_dir() {
            return Err(McFileError::new("Impossible de télécharger un dossier. Sélectionnez un fichier.", 400));
        }
        let name = real.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "fichier".into());
        Ok((real, name))
    }
}
