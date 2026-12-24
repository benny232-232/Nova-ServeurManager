//! Collecte des métriques système (`/proc`, `/sys`, libc) — portage de `backend/app/monitoring/collector.py`.
use crate::db::{iso, now_iso};
use chrono::{TimeZone, Utc};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::CStr;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

/* ------------------------------------------------------------------ utilitaires */

pub fn round_to(value: f64, digits: i32) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    let factor = 10f64.powi(digits);
    (value * factor).round() / factor
}

fn mono_now() -> f64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_secs_f64()
}

fn read_text(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

fn read_trimmed(path: &str) -> Option<String> {
    read_text(path).map(|s| s.trim().to_string())
}

/* ------------------------------------------------------------------ infos OS / CPU */

pub fn read_os_release() -> HashMap<String, String> {
    let mut data = HashMap::new();
    if let Some(text) = read_text("/etc/os-release") {
        for line in text.lines() {
            if line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                let value = value.trim().trim_matches('"');
                data.insert(key.trim().to_string(), value.to_string());
            }
        }
    }
    data
}

pub fn get_os_name() -> String {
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

pub fn get_fedora_version() -> String {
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

pub fn get_kernel() -> String {
    read_trimmed("/proc/sys/kernel/osrelease").filter(|s| !s.is_empty()).unwrap_or_else(|| "Inconnu".to_string())
}

fn uname_field(machine: bool) -> Option<String> {
    let mut uts: libc::utsname = unsafe { std::mem::zeroed() };
    if unsafe { libc::uname(&mut uts) } != 0 {
        return None;
    }
    let field = if machine { &uts.machine } else { &uts.nodename };
    let ptr = field.as_ptr() as *const u8;
    let mut len = 0usize;
    while len < field.len() {
        let byte = unsafe { *ptr.add(len) };
        if byte == 0 {
            break;
        }
        len += 1;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    let text = String::from_utf8_lossy(bytes).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

pub fn get_architecture() -> String {
    uname_field(true).unwrap_or_else(|| std::env::consts::ARCH.to_string())
}

fn hostname() -> String {
    uname_field(false).unwrap_or_else(|| "localhost".to_string())
}

pub fn get_cpu_model() -> String {
    if let Some(text) = read_text("/proc/cpuinfo") {
        for line in text.lines() {
            let lower = line.to_lowercase();
            if lower.starts_with("model name") || lower.starts_with("hardware") || lower.starts_with("processor\t:") {
                if let Some((_, value)) = line.split_once(':') {
                    let value = value.trim();
                    if !value.is_empty() && !value.chars().all(|c| c.is_ascii_digit()) {
                        return value.to_string();
                    }
                }
            }
        }
        for line in text.lines() {
            if line.to_lowercase().starts_with("model name") {
                if let Some((_, value)) = line.split_once(':') {
                    let value = value.trim();
                    if !value.is_empty() {
                        return value.to_string();
                    }
                }
            }
        }
    }
    "Inconnu".to_string()
}

/// Retourne `(logiques, physiques)`.
pub fn cpu_core_counts() -> (usize, usize) {
    let mut logical = 0usize;
    if let Some(text) = read_text("/proc/cpuinfo") {
        logical = text.lines().filter(|l| l.to_lowercase().starts_with("processor")).count();
    }
    if logical == 0 {
        logical = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0);
    }
    let mut physical: BTreeSet<(String, String)> = BTreeSet::new();
    if let Ok(entries) = std::fs::read_dir("/sys/devices/system/cpu") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(num) = name.strip_prefix("cpu") else { continue };
            if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let base = entry.path().join("topology");
            let pkg = read_trimmed(base.join("physical_package_id").to_string_lossy().as_ref()).unwrap_or_default();
            let core = read_trimmed(base.join("core_id").to_string_lossy().as_ref()).unwrap_or_default();
            if !core.is_empty() {
                physical.insert((pkg, core));
            }
        }
    }
    (logical, physical.len())
}

/* ------------------------------------------------------------------ températures */

fn valid_temp(raw: f64) -> Option<f64> {
    let value = if raw > 500.0 { raw / 1000.0 } else { raw };
    if value > 0.0 && value < 150.0 {
        Some(value)
    } else {
        None
    }
}

pub fn read_cpu_temperature() -> Option<f64> {
    // 1) /sys/class/hwmon (coretemp, k10temp, zenpower, ...)
    let mut sensors: Vec<(String, Vec<f64>)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/hwmon") {
        let mut dirs: Vec<std::path::PathBuf> = entries.flatten().map(|e| e.path()).collect();
        dirs.sort();
        for dir in dirs {
            let name = read_trimmed(dir.join("name").to_string_lossy().as_ref()).unwrap_or_default().to_lowercase();
            let mut values: Vec<f64> = Vec::new();
            if let Ok(files) = std::fs::read_dir(&dir) {
                let mut inputs: Vec<std::path::PathBuf> = files
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        let n = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                        n.starts_with("temp") && n.ends_with("_input")
                    })
                    .collect();
                inputs.sort();
                for file in inputs {
                    if let Some(raw) = read_trimmed(file.to_string_lossy().as_ref()).and_then(|s| s.parse::<f64>().ok()) {
                        if let Some(value) = valid_temp(raw) {
                            values.push(value);
                        }
                    }
                }
            }
            if !values.is_empty() {
                sensors.push((name, values));
            }
        }
    }
    let preferred = ["coretemp", "k10temp", "zenpower", "cpu_thermal", "soc_thermal", "acpitz"];
    for wanted in preferred {
        if let Some((_, values)) = sensors.iter().find(|(name, _)| name == wanted) {
            let max = values.iter().cloned().fold(f64::MIN, f64::max);
            return Some(round_to(max, 1));
        }
    }
    if let Some((_, values)) = sensors.first() {
        let max = values.iter().cloned().fold(f64::MIN, f64::max);
        return Some(round_to(max, 1));
    }
    // 2) /sys/class/thermal
    if let Ok(entries) = std::fs::read_dir("/sys/class/thermal") {
        let mut zones: Vec<std::path::PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .map(|f| f.to_string_lossy().starts_with("thermal_zone"))
                    .unwrap_or(false)
            })
            .collect();
        zones.sort();
        for zone in zones {
            let ztype = read_trimmed(zone.join("type").to_string_lossy().as_ref()).unwrap_or_default().to_lowercase();
            let Some(raw) = read_trimmed(zone.join("temp").to_string_lossy().as_ref()).and_then(|s| s.parse::<f64>().ok()) else {
                continue;
            };
            if ["cpu", "x86_pkg_temp", "coretemp", "k10temp", "soc"].iter().any(|k| ztype.contains(k)) {
                if let Some(value) = valid_temp(raw) {
                    return Some(round_to(value, 1));
                }
            }
        }
    }
    None
}

/* ------------------------------------------------------------------ mémoire / disques / uptime */

fn read_meminfo() -> HashMap<String, u64> {
    let mut map = HashMap::new();
    if let Some(text) = read_text("/proc/meminfo") {
        for line in text.lines() {
            if let Some((key, rest)) = line.split_once(':') {
                let value = rest.split_whitespace().next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
                map.insert(key.trim().to_string(), value);
            }
        }
    }
    map
}

#[derive(Clone, Copy, Default)]
struct MemStats {
    total: u64,
    available: u64,
    used: u64,
    percent: f64,
    swap_total: u64,
    swap_used: u64,
    swap_free: u64,
    swap_percent: f64,
}

fn memory_stats() -> MemStats {
    let mem = read_meminfo();
    let kb = |key: &str| mem.get(key).copied().unwrap_or(0).saturating_mul(1024);
    let total = kb("MemTotal");
    let free = kb("MemFree");
    let buffers = kb("Buffers");
    let cached = (kb("Cached") + kb("SReclaimable")).saturating_sub(kb("Shmem"));
    let used = total.saturating_sub(free).saturating_sub(buffers).saturating_sub(cached);
    let available = if mem.contains_key("MemAvailable") { kb("MemAvailable") } else { free + buffers + cached };
    let percent = if total > 0 { round_to(used as f64 / total as f64 * 100.0, 1) } else { 0.0 };
    let swap_total = kb("SwapTotal");
    let swap_free = kb("SwapFree");
    let swap_used = swap_total.saturating_sub(swap_free);
    let swap_percent = if swap_total > 0 { round_to(swap_used as f64 / swap_total as f64 * 100.0, 1) } else { 0.0 };
    MemStats { total, available, used, percent, swap_total, swap_used, swap_free, swap_percent }
}

/// `(total, used, free, percent)` pour un point de montage.
fn disk_usage(path: &str) -> Option<(u64, u64, u64, f64)> {
    let c_path = std::ffi::CString::new(path).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let frsize = if st.f_frsize > 0 { st.f_frsize as u64 } else { st.f_bsize as u64 };
    let total = (st.f_blocks as u64).saturating_mul(frsize);
    let free = (st.f_bavail as u64).saturating_mul(frsize);
    let bfree = (st.f_bfree as u64).saturating_mul(frsize);
    let used = total.saturating_sub(bfree);
    let denom = used + free;
    let percent = if denom > 0 { round_to(used as f64 / denom as f64 * 100.0, 1) } else { 0.0 };
    Some((total, used, free, percent))
}

pub fn read_uptime() -> f64 {
    read_trimmed("/proc/uptime")
        .and_then(|text| text.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()))
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
}

fn boot_time_secs() -> f64 {
    if let Some(text) = read_text("/proc/stat") {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("btime ") {
                if let Ok(value) = rest.trim().parse::<f64>() {
                    return value;
                }
            }
        }
    }
    Utc::now().timestamp() as f64 - read_uptime()
}

fn load_avg() -> [f64; 3] {
    if let Some(text) = read_trimmed("/proc/loadavg") {
        let parts: Vec<f64> = text.split_whitespace().take(3).filter_map(|p| p.parse::<f64>().ok()).collect();
        if parts.len() == 3 {
            return [parts[0], parts[1], parts[2]];
        }
    }
    [0.0, 0.0, 0.0]
}

pub fn get_partitions() -> Vec<Value> {
    let mut parts: Vec<Value> = Vec::new();
    let mut seen_devices: HashSet<String> = HashSet::new();
    let virtual_fs = [
        "proc", "sysfs", "devtmpfs", "devpts", "tmpfs", "cgroup", "cgroup2", "pstore", "securityfs", "debugfs",
        "tracefs", "configfs", "fusectl", "mqueue", "hugetlbfs", "autofs", "binfmt_misc", "rpc_pipefs", "nsfs",
        "overlay", "squashfs", "iso9660", "efivarfs", "bpf", "ramfs", "selinuxfs", "fuse.portal", "fuse.gvfsd-fuse",
        "fuse.lxcfs", "fuse.portal", "fuse.doc",
    ];
    let Some(text) = read_text("/proc/mounts") else { return parts };
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 3 {
            continue;
        }
        let device = fields[0].replace("\\040", " ");
        let mountpoint = fields[1].replace("\\040", " ");
        let fstype = fields[2];
        if !device.starts_with('/') || virtual_fs.contains(&fstype) {
            continue;
        }
        if !seen_devices.insert(device.clone()) {
            continue;
        }
        let usage = disk_usage(&mountpoint);
        parts.push(json!({
            "device": device,
            "mountpoint": mountpoint,
            "fstype": fstype,
            "total": usage.map(|u| u.0),
            "used": usage.map(|u| u.1),
            "free": usage.map(|u| u.2),
            "percent": usage.map(|u| u.3),
        }));
    }
    parts
}

/* ------------------------------------------------------------------ interfaces réseau */

pub fn get_interfaces() -> Vec<Value> {
    let mut map: HashMap<String, (Vec<String>, Vec<String>, Option<String>)> = HashMap::new();
    unsafe {
        let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifap) == 0 {
            let mut cur = ifap;
            while !cur.is_null() {
                let ifa = &*cur;
                if !ifa.ifa_name.is_null() && !ifa.ifa_addr.is_null() {
                    let name = CStr::from_ptr(ifa.ifa_name).to_string_lossy().to_string();
                    let entry = map.entry(name).or_insert_with(|| (Vec::new(), Vec::new(), None));
                    let family = (*ifa.ifa_addr).sa_family as i32;
                    if family == libc::AF_INET {
                        let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                        let ip = u32::from_be(sin.sin_addr.s_addr);
                        let addr = format!("{}.{}.{}.{}", (ip >> 24) & 0xff, (ip >> 16) & 0xff, (ip >> 8) & 0xff, ip & 0xff);
                        if !entry.0.contains(&addr) {
                            entry.0.push(addr);
                        }
                    } else if family == libc::AF_INET6 {
                        let sin6 = &*(ifa.ifa_addr as *const libc::sockaddr_in6);
                        let addr = std::net::Ipv6Addr::from(sin6.sin6_addr.s6_addr).to_string();
                        if !entry.1.contains(&addr) {
                            entry.1.push(addr);
                        }
                    } else if family == libc::AF_PACKET {
                        let sll = &*(ifa.ifa_addr as *const libc::sockaddr_ll);
                        if sll.sll_halen == 6 {
                            let a = &sll.sll_addr[..6];
                            let mac = format!(
                                "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                                a[0], a[1], a[2], a[3], a[4], a[5]
                            );
                            if entry.2.is_none() {
                                entry.2 = Some(mac);
                            }
                        }
                    }
                }
                cur = (*cur).ifa_next;
            }
            libc::freeifaddrs(ifap);
        }
    }
    // Interfaces présentes dans sysfs mais sans adresse.
    if let Ok(entries) = std::fs::read_dir("/sys/class/net") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            map.entry(name).or_insert_with(|| (Vec::new(), Vec::new(), None));
        }
    }
    let mut names: Vec<String> = map.keys().cloned().collect();
    names.sort();
    let mut result: Vec<Value> = Vec::new();
    for name in names {
        let (ipv4, ipv6, mac) = map.remove(&name).unwrap_or_default();
        let base = format!("/sys/class/net/{name}");
        let flags = read_trimmed(&format!("{base}/flags"))
            .and_then(|s| u32::from_str_radix(s.trim_start_matches("0x"), 16).ok())
            .unwrap_or(0);
        let is_up = if flags != 0 {
            flags & 0x1 != 0
        } else {
            read_trimmed(&format!("{base}/operstate")).map(|s| s == "up").unwrap_or(false)
        };
        let speed = read_trimmed(&format!("{base}/speed")).and_then(|s| s.parse::<i64>().ok()).filter(|v| *v >= 0).unwrap_or(0);
        let mtu = read_trimmed(&format!("{base}/mtu")).and_then(|s| s.parse::<i64>().ok());
        let mac = mac.filter(|m| !m.is_empty());
        result.push(json!({
            "name": name,
            "ipv4": ipv4,
            "ipv6": ipv6,
            "mac": mac,
            "is_up": is_up,
            "speed_mbps": speed,
            "mtu": mtu,
        }));
    }
    result.sort_by(|a, b| {
        let au = a["is_up"].as_bool().unwrap_or(false);
        let bu = b["is_up"].as_bool().unwrap_or(false);
        (!au).cmp(&(!bu)).then_with(|| {
            a["name"].as_str().unwrap_or("").cmp(b["name"].as_str().unwrap_or(""))
        })
    });
    result
}

pub fn get_primary_ips() -> Value {
    let mut ipv4: Option<String> = None;
    let mut ipv6: Option<String> = None;
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
        let _ = sock.set_write_timeout(Some(std::time::Duration::from_millis(300)));
        // Adresse de documentation : aucun paquet n'est envoyé.
        if sock.connect("192.0.2.1:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                if let std::net::IpAddr::V4(v4) = addr.ip() {
                    if !v4.is_unspecified() {
                        ipv4 = Some(v4.to_string());
                    }
                }
            }
        }
    }
    let ifaces = get_interfaces();
    if ipv4.is_none() {
        for iface in &ifaces {
            if iface["is_up"].as_bool().unwrap_or(false) {
                if let Some(list) = iface["ipv4"].as_array() {
                    if let Some(first) = list.first().and_then(|v| v.as_str()) {
                        let chosen = list
                            .iter()
                            .filter_map(|v| v.as_str())
                            .find(|a| !a.starts_with("127."))
                            .unwrap_or(first);
                        ipv4 = Some(chosen.to_string());
                        break;
                    }
                }
            }
        }
    }
    for iface in &ifaces {
        if iface["is_up"].as_bool().unwrap_or(false) && iface["name"].as_str() != Some("lo") {
            if let Some(list) = iface["ipv6"].as_array() {
                if let Some(candidate) = list
                    .iter()
                    .filter_map(|v| v.as_str())
                    .find(|a| !a.starts_with("fe80") && *a != "::1")
                {
                    ipv6 = Some(candidate.to_string());
                    break;
                }
            }
        }
    }
    json!({ "ipv4": ipv4, "ipv6": ipv6 })
}

/* ------------------------------------------------------------------ processus */

#[derive(Debug, Clone)]
pub struct ProcStat {
    pub comm: String,
    pub state: String,
    pub ppid: i32,
    pub utime: u64,
    pub stime: u64,
    pub starttime: u64,
}

pub fn read_proc_stat(pid: i32) -> Option<ProcStat> {
    let content = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let open = content.find('(')?;
    let close = content.rfind(')')?;
    if close <= open {
        return None;
    }
    let comm = content[open + 1..close].to_string();
    let rest: Vec<&str> = content[close + 1..].split_whitespace().collect();
    let state = rest.first().copied().unwrap_or("?").to_string();
    let ppid = rest.get(1).and_then(|v| v.parse().ok()).unwrap_or(0);
    let utime = rest.get(11).and_then(|v| v.parse().ok()).unwrap_or(0);
    let stime = rest.get(12).and_then(|v| v.parse().ok()).unwrap_or(0);
    let starttime = rest.get(19).and_then(|v| v.parse().ok()).unwrap_or(0);
    Some(ProcStat { comm, state, ppid, utime, stime, starttime })
}

pub fn read_process_uid(pid: i32) -> Option<u32> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            return rest.split_whitespace().next().and_then(|v| v.parse::<u32>().ok());
        }
    }
    None
}

/// `(uid réel, mémoire résidente en octets)`.
fn read_status_info(pid: i32) -> (Option<u32>, u64) {
    let mut uid: Option<u32> = None;
    let mut rss = 0u64;
    if let Ok(text) = std::fs::read_to_string(format!("/proc/{pid}/status")) {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("Uid:") {
                uid = rest.split_whitespace().next().and_then(|v| v.parse::<u32>().ok());
            } else if let Some(rest) = line.strip_prefix("VmRSS:") {
                let kb = rest.split_whitespace().next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
                rss = kb.saturating_mul(1024);
            }
        }
    }
    (uid, rss)
}

fn read_passwd() -> HashMap<u32, String> {
    let mut users = HashMap::new();
    if let Some(text) = read_text("/etc/passwd") {
        for line in text.lines() {
            let fields: Vec<&str> = line.split(':').collect();
            if fields.len() >= 3 {
                if let Ok(uid) = fields[2].parse::<u32>() {
                    users.entry(uid).or_insert_with(|| fields[0].to_string());
                }
            }
        }
    }
    users
}

fn status_label(state: &str) -> &'static str {
    match state {
        "R" => "running",
        "S" => "sleeping",
        "D" => "disk-sleep",
        "Z" => "zombie",
        "T" => "stopped",
        "t" => "tracing-stop",
        "I" => "idle",
        "X" | "x" => "dead",
        "W" => "waking",
        "K" => "wake-kill",
        "P" => "parked",
        _ => "unknown",
    }
}

static PROC_CPU: LazyLock<Mutex<HashMap<i32, (u64, Instant)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Liste des processus (pour la page Monitoring).
pub fn collect_processes() -> Vec<Value> {
    let clk_tck = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let clk_tck = if clk_tck > 0 { clk_tck as f64 } else { 100.0 };
    let mem_total = memory_stats().total as f64;
    let users = read_passwd();
    let boot = boot_time_secs();
    let now = Instant::now();
    let mut seen: HashSet<i32> = HashSet::new();
    let mut processes: Vec<Value> = Vec::new();

    let mut pids: Vec<i32> = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            if let Ok(pid) = entry.file_name().to_string_lossy().parse::<i32>() {
                pids.push(pid);
            }
        }
    }
    pids.sort();

    for pid in pids {
        let Some(stat) = read_proc_stat(pid) else { continue };
        let ticks = stat.utime.saturating_add(stat.stime);
        let cpu = {
            let mut cache = PROC_CPU.lock().unwrap();
            let value = match cache.get(&pid) {
                Some((prev_ticks, prev_instant)) => {
                    let dt = now.duration_since(*prev_instant).as_secs_f64();
                    if dt > 0.0005 {
                        (ticks.saturating_sub(*prev_ticks)) as f64 / clk_tck / dt * 100.0
                    } else {
                        0.0
                    }
                }
                None => 0.0,
            };
            cache.insert(pid, (ticks, now));
            value
        };
        seen.insert(pid);
        let (uid, rss) = read_status_info(pid);
        let username = uid
            .map(|u| users.get(&u).cloned().unwrap_or_else(|| u.to_string()))
            .unwrap_or_default();
        let mem_percent = if mem_total > 0.0 { round_to(rss as f64 / mem_total * 100.0, 2) } else { 0.0 };
        let cmdline = read_cmdline(pid, &stat.comm);
        let created = boot + stat.starttime as f64 / clk_tck;
        processes.push(json!({
            "pid": pid,
            "ppid": stat.ppid,
            "name": stat.comm,
            "username": username,
            "cpu": round_to(cpu.max(0.0), 1),
            "memory": mem_percent,
            "memory_rss": rss,
            "status": status_label(&stat.state),
            "created": created,
            "cmdline": cmdline,
        }));
    }
    {
        let mut cache = PROC_CPU.lock().unwrap();
        cache.retain(|pid, _| seen.contains(pid));
    }
    processes.sort_by(|a, b| {
        let ca = a["cpu"].as_f64().unwrap_or(0.0);
        let cb = b["cpu"].as_f64().unwrap_or(0.0);
        cb.partial_cmp(&ca)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                b["memory_rss"]
                    .as_i64()
                    .unwrap_or(0)
                    .cmp(&a["memory_rss"].as_i64().unwrap_or(0))
            })
    });
    processes
}

fn read_cmdline(pid: i32, fallback: &str) -> String {
    let Ok(bytes) = std::fs::read(format!("/proc/{pid}/cmdline")) else {
        return fallback.to_string();
    };
    let parts: Vec<String> = bytes
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).to_string())
        .collect();
    if parts.is_empty() {
        return fallback.to_string();
    }
    let joined = parts.join(" ");
    joined.chars().take(300).collect()
}

/// CPU et RAM agrégés d'un processus et de ses enfants.
#[allow(dead_code)]
pub fn get_process_tree_usage(pid: Option<i32>) -> Value {
    let empty = |pid_value: Option<i32>| {
        json!({
            "pid": pid_value,
            "cpu": 0.0,
            "memory": 0,
            "memory_percent": 0.0,
            "process_name": null,
            "children": [],
            "process_count": 0,
        })
    };
    let Some(root_pid) = pid.filter(|p| *p > 0) else { return empty(None) };
    let Some(root_stat) = read_proc_stat(root_pid) else { return empty(Some(root_pid)) };

    let mut stats: HashMap<i32, ProcStat> = HashMap::new();
    let mut rss_map: HashMap<i32, u64> = HashMap::new();
    let mut children_map: HashMap<i32, Vec<i32>> = HashMap::new();
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let Ok(p) = entry.file_name().to_string_lossy().parse::<i32>() else { continue };
            if let Some(st) = read_proc_stat(p) {
                children_map.entry(st.ppid).or_default().push(p);
                stats.insert(p, st);
            }
            rss_map.insert(p, read_status_info(p).1);
        }
    }
    let mut members: Vec<i32> = Vec::new();
    let mut seen: BTreeSet<i32> = BTreeSet::new();
    let mut stack = vec![root_pid];
    while let Some(current) = stack.pop() {
        if !seen.insert(current) {
            continue;
        }
        if !stats.contains_key(&current) {
            continue;
        }
        members.push(current);
        if let Some(kids) = children_map.get(&current) {
            for kid in kids {
                stack.push(*kid);
            }
        }
    }
    let mem = memory_stats();
    let mut memory = 0u64;
    let mut children: Vec<Value> = Vec::new();
    for member in &members {
        memory = memory.saturating_add(rss_map.get(member).copied().unwrap_or(0));
        if *member != root_pid {
            if let Some(st) = stats.get(member) {
                children.push(json!({ "pid": member, "name": st.comm }));
            }
        }
    }
    let memory_percent = if mem.total > 0 {
        round_to(memory as f64 / mem.total as f64 * 100.0, 2)
    } else {
        0.0
    };
    json!({
        "pid": root_pid,
        "cpu": 0.0,
        "memory": memory,
        "memory_percent": memory_percent,
        "process_name": root_stat.comm,
        "children": children,
        "process_count": members.len(),
    })
}

/* ------------------------------------------------------------------ informations système */

pub fn get_system_info() -> Value {
    let mem = memory_stats();
    let (disk_total, disk_used, disk_free, disk_percent) = disk_usage("/").unwrap_or((0, 0, 0, 0.0));
    let (cores_logical, cores_physical) = cpu_core_counts();
    let uptime = read_uptime();
    let boot = boot_time_secs();
    let boot_iso = Utc
        .timestamp_opt(boot as i64, 0)
        .single()
        .map(iso)
        .unwrap_or_else(now_iso);
    json!({
        "hostname": hostname(),
        "os": get_os_name(),
        "kernel": get_kernel(),
        "architecture": get_architecture(),
        "cpu_model": get_cpu_model(),
        "cpu_cores_physical": cores_physical,
        "cpu_cores_logical": cores_logical,
        "ram_total": mem.total,
        "ram_available": mem.available,
        "ram_used": mem.used,
        "ram_percent": mem.percent,
        "swap_total": mem.swap_total,
        "swap_used": mem.swap_used,
        "disk_total": disk_total,
        "disk_available": disk_free,
        "disk_used": disk_used,
        "disk_percent": disk_percent,
        "ip_addresses": get_primary_ips(),
        "interfaces": get_interfaces(),
        "uptime_seconds": uptime,
        "boot_time": boot_iso,
        "fedora_version": get_fedora_version(),
        "temperature": read_cpu_temperature(),
    })
}

/* ------------------------------------------------------------------ collecteur de métriques */

type CpuTimes = (Vec<(u64, u64)>, (u64, u64));

fn read_cpu_times() -> Option<CpuTimes> {
    let text = read_text("/proc/stat")?;
    let mut per_core: Vec<(u64, u64)> = Vec::new();
    let mut agg: Option<(u64, u64)> = None;
    for line in text.lines() {
        let (is_agg, rest) = if let Some(rest) = line.strip_prefix("cpu ") {
            (true, rest)
        } else if let Some(rest) = line.strip_prefix("cpu") {
            if rest.starts_with(|c: char| c.is_ascii_digit()) {
                (false, rest)
            } else {
                continue;
            }
        } else {
            continue;
        };
        let fields: Vec<u64> = rest.split_whitespace().filter_map(|p| p.parse::<u64>().ok()).collect();
        if fields.len() < 4 {
            continue;
        }
        let idle = fields[3] + fields.get(4).copied().unwrap_or(0);
        let total: u64 = fields.iter().take(8).sum();
        if is_agg {
            agg = Some((total, idle));
        } else {
            per_core.push((total, idle));
        }
    }
    agg.map(|a| (per_core, a))
}

fn cpu_delta_percent(prev_total: u64, prev_idle: u64, total: u64, idle: u64) -> f64 {
    let delta_total = total.saturating_sub(prev_total);
    let delta_idle = idle.saturating_sub(prev_idle);
    if delta_total == 0 {
        return 0.0;
    }
    ((delta_total.saturating_sub(delta_idle) as f64 / delta_total as f64) * 100.0).clamp(0.0, 100.0)
}

fn net_totals() -> (u64, u64) {
    let mut rx = 0u64;
    let mut tx = 0u64;
    if let Ok(entries) = std::fs::read_dir("/sys/class/net") {
        for entry in entries.flatten() {
            let base = entry.path().join("statistics");
            rx = rx.saturating_add(
                read_trimmed(base.join("rx_bytes").to_string_lossy().as_ref())
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0),
            );
            tx = tx.saturating_add(
                read_trimmed(base.join("tx_bytes").to_string_lossy().as_ref())
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0),
            );
        }
    }
    (rx, tx)
}

pub struct MetricsCollector {
    last_cpu: Option<CpuTimes>,
    last_net: Option<(u64, u64)>,
    last_net_ts: Option<f64>,
    last_parts_ts: f64,
    cached_parts: Vec<Value>,
}

impl Default for MetricsCollector {
    fn default() -> Self {
        Self::new()
    }
}

impl MetricsCollector {
    /// Crée le collecteur et amorce les compteurs (comme le `__init__` Python).
    pub fn new() -> Self {
        let mut collector = Self {
            last_cpu: None,
            last_net: None,
            last_net_ts: None,
            last_parts_ts: -1_000_000.0,
            cached_parts: Vec::new(),
        };
        let _ = collector.collect();
        collector
    }

    pub fn collect(&mut self) -> Value {
        let now = mono_now();
        let mem = memory_stats();
        let (cores_logical, cores_physical) = cpu_core_counts();

        let mut cpu_percent = 0.0f64;
        let mut per_core: Vec<f64> = Vec::new();
        match read_cpu_times() {
            Some((times, agg)) => {
                if let Some((prev_cores, (prev_total, prev_idle))) = &self.last_cpu {
                    cpu_percent = cpu_delta_percent(*prev_total, *prev_idle, agg.0, agg.1);
                    for (idx, (total, idle)) in times.iter().enumerate() {
                        let value = match prev_cores.get(idx) {
                            Some((p_total, p_idle)) => round_to(cpu_delta_percent(*p_total, *p_idle, *total, *idle), 1),
                            None => 0.0,
                        };
                        per_core.push(value);
                    }
                } else {
                    per_core = vec![0.0; times.len()];
                }
                self.last_cpu = Some((times, agg));
            }
            None => {}
        }

        let (disk_total, disk_used, disk_free, disk_percent) = disk_usage("/").unwrap_or((0, 0, 0, 0.0));

        let (total_in, total_out) = net_totals();
        let mut in_bps = 0.0f64;
        let mut out_bps = 0.0f64;
        if let (Some((last_in, last_out)), Some(last_ts)) = (self.last_net, self.last_net_ts) {
            let dt = (now - last_ts).max(1e-6);
            in_bps = (total_in.saturating_sub(last_in) as f64 / dt).max(0.0);
            out_bps = (total_out.saturating_sub(last_out) as f64 / dt).max(0.0);
        }
        self.last_net = Some((total_in, total_out));
        self.last_net_ts = Some(now);

        if self.cached_parts.is_empty() || now - self.last_parts_ts > 15.0 {
            self.cached_parts = get_partitions();
            self.last_parts_ts = now;
        }
        let load = load_avg();
        let uptime = read_uptime();
        let per_core_rounded: Vec<f64> = per_core.iter().map(|v| round_to(*v, 1)).collect();

        json!({
            "ts": now_iso(),
            "cpu": {
                "percent": round_to(cpu_percent, 1),
                "per_core": per_core_rounded,
                "count": if cores_logical > 0 { cores_logical } else { per_core.len() },
                "physical": cores_physical,
                "model": get_cpu_model(),
                "load": load.iter().map(|x| round_to(*x, 2)).collect::<Vec<f64>>(),
                "temperature": read_cpu_temperature(),
            },
            "ram": {
                "total": mem.total,
                "used": mem.used,
                "available": mem.available,
                "percent": mem.percent,
                "swap_total": mem.swap_total,
                "swap_used": mem.swap_used,
                "swap_free": mem.swap_free,
                "swap_percent": mem.swap_percent,
            },
            "disk": {
                "total": disk_total,
                "used": disk_used,
                "free": disk_free,
                "percent": round_to(disk_percent, 1),
                "partitions": self.cached_parts.clone(),
            },
            "network": {
                "in_bps": round_to(in_bps, 1),
                "out_bps": round_to(out_bps, 1),
                "total_in": total_in,
                "total_out": total_out,
                "interfaces": get_interfaces(),
            },
            "uptime_seconds": uptime,
        })
    }
}
