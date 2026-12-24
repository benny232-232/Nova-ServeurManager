//! Outils réseau : état des interfaces, pare-feu, Tailscale, ping, DNS, HTTP, TCP.
use crate::config::Settings;
use crate::services::command::{self as cr, error_summary};
use crate::services::secrets_filter::redact_secrets;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::sync::LazyLock;
use std::time::Instant;

static HOST_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9](?:[A-Za-z0-9._-]*[A-Za-z0-9])?$").unwrap());

#[derive(Debug, Clone)]
pub struct NetworkToolError {
    pub message: String,
    pub status_code: u16,
}

impl NetworkToolError {
    pub fn new(message: impl Into<String>, status_code: u16) -> Self {
        Self { message: message.into(), status_code }
    }
}

impl std::fmt::Display for NetworkToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for NetworkToolError {}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn truncate_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn hostname() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|h| h.trim().to_string())
        .ok()
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "localhost".to_string())
}

/// Cherche un exécutable dans PATH (ou vérifie un chemin absolu).
fn find_binary(name: &str) -> Option<String> {
    if name.contains('/') {
        return if Path::new(name).is_file() { Some(name.to_string()) } else { None };
    }
    let mut dirs: Vec<String> = std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();
    for fallback in ["/usr/local/sbin", "/usr/local/bin", "/usr/sbin", "/usr/bin", "/sbin", "/bin"] {
        if !dirs.iter().any(|d| d == fallback) {
            dirs.push(fallback.to_string());
        }
    }
    for dir in dirs {
        let candidate = Path::new(&dir).join(name);
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().to_string());
        }
    }
    None
}

pub fn validate_host(target: &str) -> Result<String, NetworkToolError> {
    let target = target.trim();
    if target.is_empty() || target.chars().count() > 253 || target.starts_with('-') {
        return Err(NetworkToolError::new("Cible invalide.", 400));
    }
    if target.parse::<std::net::IpAddr>().is_ok() {
        return Ok(target.to_string());
    }
    if !HOST_RE.is_match(target) || target.contains("..") {
        return Err(NetworkToolError::new("Nom d'hôte ou adresse IP invalide.", 400));
    }
    Ok(target.to_string())
}

pub fn default_gateway() -> Option<String> {
    let text = std::fs::read_to_string("/proc/net/route").ok()?;
    for line in text.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() >= 3 && fields[1] == "00000000" {
            let raw = fields[2];
            if raw.len() == 8 {
                let mut octets: Vec<String> = Vec::new();
                let mut ok = true;
                for idx in [6usize, 4, 2, 0] {
                    match u8::from_str_radix(&raw[idx..idx + 2], 16) {
                        Ok(value) => octets.push(value.to_string()),
                        Err(_) => {
                            ok = false;
                            break;
                        }
                    }
                }
                if ok {
                    return Some(octets.join("."));
                }
            }
        }
    }
    None
}

pub fn dns_servers() -> Vec<String> {
    let mut servers: Vec<String> = Vec::new();
    if let Ok(text) = std::fs::read_to_string("/etc/resolv.conf") {
        for line in text.lines() {
            let stripped = line.trim();
            if stripped.starts_with("nameserver") {
                let parts: Vec<&str> = stripped.split_whitespace().collect();
                if parts.len() >= 2 && !servers.iter().any(|s| s == parts[1]) {
                    servers.push(parts[1].to_string());
                }
            }
        }
    }
    servers
}

fn extract_tailscale(data: &Value) -> Value {
    let self_info = data.get("Self").cloned().unwrap_or_else(|| json!({}));
    let peers = data.get("Peer").cloned().unwrap_or_else(|| json!({}));
    let mut online_peers = 0i64;
    if let Some(peers_obj) = peers.as_object() {
        for peer in peers_obj.values() {
            if peer.get("Online").and_then(|v| v.as_bool()).unwrap_or(false) {
                online_peers += 1;
            }
        }
    }
    let get_str = |value: &Value, key: &str| -> Value {
        value.get(key).cloned().unwrap_or(Value::Null)
    };
    let backend_state = data
        .get("BackendState")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown")
        .to_string();
    let ips = self_info
        .get("TailscaleIPs")
        .filter(|v| v.is_array())
        .cloned()
        .unwrap_or_else(|| json!([]));
    json!({
        "installed": true,
        "connected": data.get("BackendState").and_then(|v| v.as_str()) == Some("Running"),
        "backend_state": backend_state,
        "hostname": get_str(&self_info, "HostName"),
        "dns_name": get_str(&self_info, "DNSName"),
        "ips": ips,
        "online_peers": online_peers,
        "peer_count": peers.as_object().map(|o| o.len()).unwrap_or(0),
        "magic_dns": get_str(data, "MagicDNSSuffix"),
    })
}

pub async fn tailscale_status(settings: &Settings) -> Value {
    let Some(binary) = find_binary(&settings.tailscale_bin) else {
        return json!({
            "installed": false,
            "connected": false,
            "error": "Tailscale n'est pas installé sur ce serveur."
        });
    };
    let mut with_sudo = cr::sudo_prefix(settings);
    with_sudo.push(binary.clone());
    with_sudo.push("status".into());
    with_sudo.push("--json".into());
    let without_sudo = vec![binary, "status".into(), "--json".into()];
    let attempts = [with_sudo, without_sudo];
    let mut last_error = "Réponse Tailscale illisible.".to_string();
    for (idx, args) in attempts.iter().enumerate() {
        let res = cr::run_command(args, 6.0, None, None).await;
        if res.ok() && res.stdout.trim_start().starts_with('{') {
            if let Ok(data) = serde_json::from_str::<Value>(&res.stdout) {
                let mut result = extract_tailscale(&data);
                result["error"] = Value::Null;
                return result;
            }
        }
        last_error = redact_secrets(&error_summary(&res), &[]);
        let stderr_lower = res.stderr.to_lowercase();
        let sudo_problem = stderr_lower.contains("password is required") || stderr_lower.contains("sudo:");
        if idx + 1 < attempts.len() && sudo_problem {
            continue;
        }
        break;
    }
    json!({ "installed": true, "connected": false, "error": last_error })
}

pub async fn firewall_overview(settings: &Settings) -> Value {
    let Some(binary) = find_binary(&settings.firewall_cmd_bin) else {
        return json!({
            "available": false,
            "running": false,
            "state": "absent",
            "output": Value::Null,
            "error": "firewall-cmd n'est pas installé."
        });
    };
    let mut state_args = cr::sudo_prefix(settings);
    state_args.push(binary.clone());
    state_args.push("--state".into());
    let state = cr::run_command(&state_args, 8.0, None, None).await;
    if !state.ok() {
        return json!({
            "available": true,
            "running": false,
            "state": "unknown",
            "output": Value::Null,
            "error": redact_secrets(&error_summary(&state), &[]),
        });
    }
    let state_text = state.stdout.trim().to_string();
    let running = state_text.to_lowercase() == "running";
    let mut output = Value::Null;
    if running {
        let mut list_args = cr::sudo_prefix(settings);
        list_args.push(binary);
        list_args.push("--list-all".into());
        let listing = cr::run_command(&list_args, 8.0, None, None).await;
        let text = if listing.ok() {
            truncate_chars(&redact_secrets(listing.stdout.trim(), &[]), 6000)
        } else {
            redact_secrets(&error_summary(&listing), &[])
        };
        output = json!(text);
    }
    json!({
        "available": true,
        "running": running,
        "state": state_text,
        "output": output,
        "error": Value::Null,
    })
}

pub async fn run_diagnostic(settings: &Settings, key: &str) -> Result<Value, NetworkToolError> {
    let sudo = cr::sudo_prefix(settings);
    let mut commands: HashMap<&str, Vec<String>> = HashMap::new();
    commands.insert("ip_addr", vec!["ip".into(), "-color=never".into(), "addr".into()]);
    commands.insert("ip_route", vec!["ip".into(), "-color=never".into(), "route".into()]);
    commands.insert("nmcli", vec!["nmcli".into(), "device".into(), "status".into()]);
    let mut ss_args = sudo.clone();
    ss_args.push(settings.ss_bin.clone());
    ss_args.push("-tulpn".into());
    commands.insert("ss", ss_args);
    let mut fw_args = sudo.clone();
    fw_args.push(settings.firewall_cmd_bin.clone());
    fw_args.push("--list-all".into());
    commands.insert("firewall", fw_args);
    commands.insert("resolvectl", vec!["resolvectl".into(), "status".into()]);
    let mut ts_args = sudo.clone();
    ts_args.push(settings.tailscale_bin.clone());
    ts_args.push("status".into());
    commands.insert("tailscale", ts_args);

    let Some(args) = commands.get(key).cloned() else {
        return Err(NetworkToolError::new("Diagnostic inconnu.", 400));
    };
    let started = Instant::now();
    if key == "tailscale" {
        let ts = tailscale_status(settings).await;
        let installed = ts.get("installed").and_then(|v| v.as_bool()).unwrap_or(false);
        let ts_error = ts.get("error").and_then(|v| v.as_str()).map(|s| s.to_string());
        let ok = installed && ts_error.is_none();
        let pretty = serde_json::to_string_pretty(&ts).unwrap_or_else(|_| "{}".to_string());
        return Ok(json!({
            "command": key,
            "ok": ok,
            "output": redact_secrets(&pretty, &[]),
            "error": ts_error,
            "duration_ms": round1(started.elapsed().as_secs_f64() * 1000.0),
        }));
    }

    let res = cr::run_command(&args, 15.0, None, None).await;
    let mut output = truncate_chars(&redact_secrets(res.stdout.trim_end(), &[]), 15000);
    let mut error: Option<String> = None;
    if !res.ok() {
        error = Some(redact_secrets(&error_summary(&res), &[]));
        let stderr_lower = res.stderr.to_lowercase();
        if (key == "ss" || key == "firewall") && stderr_lower.contains("password is required") {
            let fallback_args: Vec<String> = if settings.use_sudo {
                args.iter().skip(2).cloned().collect()
            } else {
                args.clone()
            };
            let fallback = cr::run_command(&fallback_args, 15.0, None, None).await;
            if fallback.ok() || !fallback.stdout.is_empty() {
                output = truncate_chars(&redact_secrets(fallback.stdout.trim_end(), &[]), 15000);
                if fallback.ok() {
                    error = None;
                }
            }
        }
    }
    let ok = res.ok() || (!output.is_empty() && error.is_none());
    Ok(json!({
        "command": key,
        "ok": ok,
        "output": output,
        "error": error,
        "duration_ms": round1(started.elapsed().as_secs_f64() * 1000.0),
    }))
}

/* ------------------------------------------------------------------ Connexions actives (/proc) */

fn decode_ipv4(hex: &str) -> Option<String> {
    if hex.len() != 8 {
        return None;
    }
    let mut bytes = [0u8; 4];
    for i in 0..4 {
        let byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
        bytes[3 - i] = byte;
    }
    Some(Ipv4Addr::from(bytes).to_string())
}

fn decode_ipv6(hex: &str) -> Option<String> {
    if hex.len() != 32 {
        return None;
    }
    let mut bytes = [0u8; 16];
    for word in 0..4 {
        for i in 0..4 {
            let byte = u8::from_str_radix(&hex[word * 8 + i * 2..word * 8 + i * 2 + 2], 16).ok()?;
            bytes[word * 4 + (3 - i)] = byte;
        }
    }
    Some(Ipv6Addr::from(bytes).to_string())
}

fn parse_proc_addr(addr: &str, ipv6: bool) -> Option<String> {
    let (ip_hex, port_hex) = addr.split_once(':')?;
    let port = u16::from_str_radix(port_hex, 16).ok()?;
    let ip = if ipv6 { decode_ipv6(ip_hex)? } else { decode_ipv4(ip_hex)? };
    Some(format!("{ip}:{port}"))
}

fn tcp_state(code: &str) -> &'static str {
    match code {
        "01" => "ESTABLISHED",
        "02" => "SYN_SENT",
        "03" => "SYN_RECV",
        "04" => "FIN_WAIT1",
        "05" => "FIN_WAIT2",
        "06" => "TIME_WAIT",
        "07" => "CLOSE",
        "08" => "CLOSE_WAIT",
        "09" => "LAST_ACK",
        "0A" => "LISTEN",
        "0B" => "CLOSING",
        "0C" => "NEW_SYN_RECV",
        _ => "UNKNOWN",
    }
}

/// Table inode de socket -> PID propriétaire (lecture de /proc/<pid>/fd).
fn socket_inode_pids() -> HashMap<String, i64> {
    let mut map: HashMap<String, i64> = HashMap::new();
    let Ok(procs) = std::fs::read_dir("/proc") else {
        return map;
    };
    for proc_entry in procs.flatten() {
        let name = proc_entry.file_name();
        let Some(name_str) = name.to_str() else { continue };
        let Ok(pid) = name_str.parse::<i64>() else { continue };
        let fd_dir = proc_entry.path().join("fd");
        let Ok(fds) = std::fs::read_dir(&fd_dir) else { continue };
        for fd in fds.flatten() {
            let Ok(target) = std::fs::read_link(fd.path()) else { continue };
            let target_str = target.to_string_lossy();
            if let Some(inode) = target_str.strip_prefix("socket:[").and_then(|s| s.strip_suffix(']')) {
                map.entry(inode.to_string()).or_insert(pid);
            }
        }
    }
    map
}

fn parse_proc_net(path: &str, ipv6: bool, tcp: bool, inode_pids: &HashMap<String, i64>, out: &mut Vec<Value>) {
    let Ok(text) = std::fs::read_to_string(path) else { return };
    for line in text.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 10 {
            continue;
        }
        let Some(local) = parse_proc_addr(fields[1], ipv6) else { continue };
        let remote = parse_proc_addr(fields[2], ipv6).filter(|r| !r.ends_with(":0"));
        let status = if tcp { tcp_state(fields[3]) } else { "NONE" };
        let pid = inode_pids.get(fields[9]).copied();
        out.push(json!({
            "fd": Value::Null,
            "type": if tcp { "tcp" } else { "udp" },
            "local": local,
            "remote": remote,
            "status": status,
            "pid": pid,
        }));
    }
}

fn collect_connections() -> Vec<Value> {
    let inode_pids = socket_inode_pids();
    let mut items: Vec<Value> = Vec::new();
    parse_proc_net("/proc/net/tcp", false, true, &inode_pids, &mut items);
    parse_proc_net("/proc/net/tcp6", true, true, &inode_pids, &mut items);
    parse_proc_net("/proc/net/udp", false, false, &inode_pids, &mut items);
    parse_proc_net("/proc/net/udp6", true, false, &inode_pids, &mut items);
    items.sort_by(|a, b| {
        let a_listen = a.get("status").and_then(|v| v.as_str()) == Some("LISTEN");
        let b_listen = b.get("status").and_then(|v| v.as_str()) == Some("LISTEN");
        let a_local = a.get("local").and_then(|v| v.as_str()).unwrap_or("");
        let b_local = b.get("local").and_then(|v| v.as_str()).unwrap_or("");
        (!a_listen).cmp(&(!b_listen)).then_with(|| a_local.cmp(b_local))
    });
    items
}

pub async fn active_connections() -> Vec<Value> {
    tokio::task::spawn_blocking(collect_connections).await.unwrap_or_default()
}

pub async fn get_network_overview(settings: &Settings) -> Value {
    let ips = crate::monitoring::collector::get_primary_ips();
    let interfaces = crate::monitoring::collector::get_interfaces();
    let gateway = default_gateway();
    let dns = dns_servers();
    let conns = active_connections().await;
    let firewall = firewall_overview(settings).await;
    let tailscale = tailscale_status(settings).await;

    let ethernet: Vec<Value> = interfaces
        .iter()
        .filter(|i| {
            let name = i.get("name").and_then(|v| v.as_str()).unwrap_or("");
            name != "lo"
                && !["docker", "veth", "br-", "virbr", "tailscale"].iter().any(|prefix| name.starts_with(*prefix))
        })
        .map(|i| {
            let name = i.get("name").cloned().unwrap_or(Value::Null);
            json!({
                "name": name,
                "is_up": i.get("is_up").cloned().unwrap_or(Value::Bool(false)),
                "speed_mbps": i.get("speed_mbps").cloned().unwrap_or(Value::Null),
                "ipv4": i.get("ipv4").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();

    let listening_ports = conns
        .iter()
        .filter(|c| c.get("status").and_then(|v| v.as_str()) == Some("LISTEN"))
        .count();

    json!({
        "hostname": hostname(),
        "ipv4": ips.get("ipv4").cloned().unwrap_or(Value::Null),
        "ipv6": ips.get("ipv6").cloned().unwrap_or(Value::Null),
        "gateway": gateway,
        "dns": dns,
        "interfaces": interfaces,
        "ethernet": ethernet,
        "active_connections_count": conns.len(),
        "listening_ports": listening_ports,
        "firewall": firewall,
        "tailscale": tailscale,
    })
}

/* ------------------------------------------------------------------ Outils réseau */

fn validate_http_url(target: &str) -> Result<String, NetworkToolError> {
    let url = target.trim();
    if url.is_empty() {
        return Err(NetworkToolError::new("URL requise.", 400));
    }
    let invalid = || NetworkToolError::new("URL invalide (http:// ou https:// uniquement, sans identifiants).", 400);
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err(invalid());
    };
    let scheme_lower = scheme.to_lowercase();
    if scheme_lower != "http" && scheme_lower != "https" {
        return Err(invalid());
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(invalid());
    }
    Ok(url.to_string())
}

async fn http_tool(url: &str, started: Instant) -> Value {
    let fail = |message: String| -> Value {
        json!({
            "tool": "http",
            "target": url,
            "ok": false,
            "output": "",
            "error": message,
            "duration_ms": round1(started.elapsed().as_secs_f64() * 1000.0),
        })
    };
    let tmp = match tempfile::tempdir() {
        Ok(t) => t,
        Err(err) => return fail(format!("Échec de la requête HTTP : {err}")),
    };
    let body_path = tmp.path().join("body");
    let headers_path = tmp.path().join("headers");
    let curl = find_binary("curl").unwrap_or_else(|| "curl".to_string());
    let args: Vec<String> = vec![
        curl,
        "-sS".into(),
        "-L".into(),
        "--max-redirs".into(),
        "4".into(),
        "--max-time".into(),
        "10".into(),
        "--connect-timeout".into(),
        "6".into(),
        "-o".into(),
        body_path.to_string_lossy().to_string(),
        "-D".into(),
        headers_path.to_string_lossy().to_string(),
        "-w".into(),
        "%{http_code}\n%{url_effective}\n%{time_total}\n%{content_type}".into(),
        url.to_string(),
    ];
    let res = cr::run_command(&args, 25.0, None, None).await;
    if !res.ok() {
        let err_text = if !res.stderr.trim().is_empty() { res.stderr.trim().to_string() } else { error_summary(&res) };
        return fail(format!("Échec de la requête HTTP : {}", redact_secrets(&err_text, &[])));
    }
    let lines: Vec<&str> = res.stdout.lines().collect();
    let status: u16 = lines.first().and_then(|s| s.trim().parse::<u16>().ok()).unwrap_or(0);
    if status == 0 {
        return fail("Échec de la requête HTTP : réponse illisible.".to_string());
    }
    let final_url = lines.get(1).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| url.to_string());
    let time_total: f64 = lines.get(2).and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(0.0);
    let content_type_w = lines.get(3).map(|s| s.trim().to_string()).unwrap_or_default();

    let raw_headers = std::fs::read_to_string(&headers_path).unwrap_or_default();
    let mut reason = String::new();
    let mut headers: HashMap<String, String> = HashMap::new();
    for line in raw_headers.lines() {
        if line.starts_with("HTTP/") {
            headers.clear();
            let parts: Vec<&str> = line.splitn(3, ' ').collect();
            reason = parts.get(2).map(|s| s.trim().to_string()).unwrap_or_default();
        } else if let Some((key, value)) = line.split_once(':') {
            headers.insert(key.trim().to_lowercase(), value.trim().to_string());
        }
    }
    let content_type = headers
        .get("content-type")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or(content_type_w);
    let server = headers.get("server").cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| "n/a".to_string());
    let type_display = if content_type.is_empty() { "n/a".to_string() } else { content_type.clone() };

    let content_lower = content_type.to_lowercase();
    let mut preview = String::new();
    if ["text", "json", "xml", "javascript"].iter().any(|k| content_lower.contains(k)) {
        if let Ok(file) = std::fs::File::open(&body_path) {
            let mut buffer = Vec::new();
            let _ = file.take(4096).read_to_end(&mut buffer);
            let raw_preview = String::from_utf8_lossy(&buffer[..buffer.len().min(1500)]).to_string();
            preview = redact_secrets(&raw_preview, &[]);
        }
    }

    let ok = status < 500;
    let output = format!(
        "HTTP {status} {reason}\nURL finale : {final_url}\nDurée : {:.0} ms\nServeur : {server}\nType : {type_display}\n\n{preview}",
        time_total * 1000.0
    );
    json!({
        "tool": "http",
        "target": url,
        "ok": ok,
        "output": output,
        "error": if ok { Value::Null } else { json!(format!("Le serveur a répondu avec le code HTTP {status}.")) },
        "duration_ms": round1(started.elapsed().as_secs_f64() * 1000.0),
        "status_code": status,
    })
}

pub async fn run_tool(settings: &Settings, tool: &str, target: &str, port: Option<i64>) -> Result<Value, NetworkToolError> {
    let started = Instant::now();
    match tool {
        "ping" => {
            let host = validate_host(target)?;
            let Some(ping_bin) = find_binary("ping") else {
                return Err(NetworkToolError::new("La commande ping n'est pas installée sur le serveur.", 503));
            };
            let args: Vec<String> = vec![ping_bin, "-c".into(), "4".into(), "-W".into(), "2".into(), host.clone()];
            let res = cr::run_command(&args, 20.0, None, None).await;
            let ok = res.ok();
            Ok(json!({
                "tool": "ping",
                "target": host,
                "ok": ok,
                "output": truncate_chars(&redact_secrets(res.output().trim(), &[]), 8000),
                "error": if ok { Value::Null } else { json!(redact_secrets(&error_summary(&res), &[])) },
                "duration_ms": round1(started.elapsed().as_secs_f64() * 1000.0),
            }))
        }
        "dns" => {
            let host = validate_host(target)?;
            let lookup = tokio::net::lookup_host((host.as_str(), 0)).await;
            let result = match lookup {
                Err(err) => Ok(json!({
                    "tool": "dns",
                    "target": host,
                    "ok": false,
                    "output": "",
                    "error": format!("Résolution DNS impossible : {err}"),
                    "duration_ms": round1(started.elapsed().as_secs_f64() * 1000.0),
                    "addresses": [],
                })),
                Ok(addrs) => {
                    let mut addresses: Vec<String> = Vec::new();
                    let mut seen: HashSet<String> = HashSet::new();
                    for addr in addrs {
                        let ip = addr.ip();
                        let ip_text = ip.to_string();
                        if !seen.insert(ip_text.clone()) {
                            continue;
                        }
                        let family = if ip.is_ipv4() { "IPv4" } else { "IPv6" };
                        addresses.push(format!("{family} : {ip_text}"));
                    }
                    let mut output_lines = vec![format!("{host} :")];
                    output_lines.extend(addresses.iter().cloned());
                    Ok(json!({
                        "tool": "dns",
                        "target": host,
                        "ok": true,
                        "output": output_lines.join("\n"),
                        "error": Value::Null,
                        "duration_ms": round1(started.elapsed().as_secs_f64() * 1000.0),
                        "addresses": addresses,
                    }))
                }
            };
            result
        }
        "http" => {
            if target.trim().is_empty() {
                return Err(NetworkToolError::new("URL requise.", 400));
            }
            let url = validate_http_url(target)?;
            let _ = settings;
            Ok(http_tool(&url, started).await)
        }
        "tcp" => {
            let host = validate_host(target)?;
            let port_int = port.unwrap_or(0);
            if !(1..=65535).contains(&port_int) {
                return Err(NetworkToolError::new("Le port doit être compris entre 1 et 65535.", 400));
            }
            let port_u16 = port_int as u16;
            let target_label = format!("{host}:{port_u16}");
            let connect = tokio::time::timeout(
                std::time::Duration::from_secs(6),
                tokio::net::TcpStream::connect((host.as_str(), port_u16)),
            )
            .await;
            match connect {
                Ok(Ok(stream)) => {
                    drop(stream);
                    let ms = round1(started.elapsed().as_secs_f64() * 1000.0);
                    Ok(json!({
                        "tool": "tcp",
                        "target": target_label,
                        "ok": true,
                        "output": format!("Connexion TCP réussie vers {host}:{port_u16} en {ms} ms."),
                        "error": Value::Null,
                        "duration_ms": ms,
                    }))
                }
                Ok(Err(err)) => {
                    let ms = round1(started.elapsed().as_secs_f64() * 1000.0);
                    Ok(json!({
                        "tool": "tcp",
                        "target": target_label,
                        "ok": false,
                        "output": "",
                        "error": format!("Connexion impossible : {err}"),
                        "duration_ms": ms,
                    }))
                }
                Err(_) => {
                    let ms = round1(started.elapsed().as_secs_f64() * 1000.0);
                    Ok(json!({
                        "tool": "tcp",
                        "target": target_label,
                        "ok": false,
                        "output": "",
                        "error": "Connexion impossible : délai dépassé",
                        "duration_ms": ms,
                    }))
                }
            }
        }
        _ => Err(NetworkToolError::new("Outil réseau inconnu.", 400)),
    }
}
