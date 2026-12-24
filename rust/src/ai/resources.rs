//! Ressources matérielles utilisées par NOVA AI Studio (CPU, RAM, GPU, stockage, limites).
use crate::ai::paths;
use crate::config::Settings;
use crate::services::command::run_command_sync;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn round_to(value: f64, digits: i32) -> f64 {
    let factor = 10f64.powi(digits);
    (value * factor).round() / factor
}

fn find_binary(binary: &str) -> Option<PathBuf> {
    let mut dirs: Vec<String> = Vec::new();
    if let Ok(path) = std::env::var("PATH") {
        dirs.extend(path.split(':').filter(|s| !s.is_empty()).map(|s| s.to_string()));
    }
    for dir in ["/usr/local/sbin", "/usr/local/bin", "/usr/sbin", "/usr/bin", "/sbin", "/bin"] {
        dirs.push(dir.to_string());
    }
    for dir in dirs {
        let candidate = Path::new(&dir).join(binary);
        if let Ok(meta) = fs::metadata(&candidate) {
            if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
                return Some(candidate);
            }
        }
    }
    None
}

fn hostname() -> String {
    fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "localhost".to_string())
}

fn os_pretty_name() -> String {
    if let Ok(text) = fs::read_to_string("/etc/os-release") {
        for key in ["PRETTY_NAME", "NAME"] {
            for line in text.lines() {
                if let Some(rest) = line.strip_prefix(&format!("{key}=")) {
                    let value = rest.trim().trim_matches('"').to_string();
                    if !value.is_empty() {
                        return value;
                    }
                }
            }
        }
    }
    std::env::consts::OS.to_string()
}

fn kernel_release() -> String {
    fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| kernel_fallback())
}

fn kernel_fallback() -> String {
    "Linux".to_string()
}

fn read_cpu_times() -> Vec<(String, u64, u64)> {
    let mut out: Vec<(String, u64, u64)> = Vec::new();
    let Ok(text) = fs::read_to_string("/proc/stat") else {
        return out;
    };
    for line in text.lines() {
        if !line.starts_with("cpu") {
            continue;
        }
        let mut parts = line.split_whitespace();
        let label = parts.next().unwrap_or("cpu").to_string();
        let nums: Vec<u64> = parts.filter_map(|p| p.parse::<u64>().ok()).collect();
        if nums.len() < 4 {
            continue;
        }
        let total: u64 = nums.iter().sum();
        let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
        out.push((label, total, idle));
    }
    out
}

fn cpu_percentages(prev: &[(String, u64, u64)], cur: &[(String, u64, u64)]) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = Vec::new();
    for (index, (label, total, idle)) in cur.iter().enumerate() {
        let percent = match prev.get(index) {
            Some((_, prev_total, prev_idle)) => {
                let delta_total = total.saturating_sub(*prev_total) as f64;
                let delta_idle = idle.saturating_sub(*prev_idle) as f64;
                if delta_total > 0.0 {
                    (((delta_total - delta_idle) / delta_total) * 100.0).clamp(0.0, 100.0)
                } else {
                    0.0
                }
            }
            None => 0.0,
        };
        out.push((label.clone(), percent));
    }
    out
}

fn physical_cores() -> usize {
    let Ok(text) = fs::read_to_string("/proc/cpuinfo") else {
        return 0;
    };
    let mut pairs: HashSet<(String, String)> = HashSet::new();
    let mut physical = String::new();
    let mut core = String::new();
    let mut logical = 0usize;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !physical.is_empty() || !core.is_empty() {
                pairs.insert((physical.clone(), core.clone()));
            }
            physical.clear();
            core.clear();
            continue;
        }
        if let Some((key, value)) = trimmed.split_once(':') {
            let key = key.trim();
            let value = value.trim().to_string();
            match key {
                "processor" => logical += 1,
                "physical id" => physical = value,
                "core id" => core = value,
                _ => {}
            }
        }
    }
    if !physical.is_empty() || !core.is_empty() {
        pairs.insert((physical, core));
    }
    if pairs.is_empty() {
        logical
    } else {
        pairs.len()
    }
}

fn load_average() -> Vec<f64> {
    let text = fs::read_to_string("/proc/loadavg").unwrap_or_default();
    let values: Vec<f64> = text
        .split_whitespace()
        .take(3)
        .filter_map(|p| p.parse::<f64>().ok())
        .map(|v| round_to(v, 2))
        .collect();
    if values.len() == 3 {
        values
    } else {
        vec![0.0, 0.0, 0.0]
    }
}

fn read_meminfo() -> HashMap<String, u64> {
    let mut map: HashMap<String, u64> = HashMap::new();
    if let Ok(text) = fs::read_to_string("/proc/meminfo") {
        for line in text.lines() {
            if let Some((key, rest)) = line.split_once(':') {
                let value = rest
                    .trim()
                    .split_whitespace()
                    .next()
                    .and_then(|n| n.parse::<u64>().ok())
                    .unwrap_or(0);
                map.insert(key.trim().to_string(), value);
            }
        }
    }
    map
}

fn zero_disk(path: &str) -> Value {
    json!({ "path": path, "total": 0, "used": 0, "free": 0, "percent": 0.0 })
}

fn disk_usage(path: &Path) -> Value {
    use std::os::unix::ffi::OsStrExt;
    let path_text = path.to_string_lossy().to_string();
    let Ok(cpath) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return zero_disk(&path_text);
    };
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(cpath.as_ptr(), &mut stat) };
    if rc != 0 {
        return zero_disk(&path_text);
    }
    let frsize = if stat.f_frsize > 0 { stat.f_frsize as u64 } else { stat.f_bsize as u64 };
    let total = (stat.f_blocks as u64).saturating_mul(frsize);
    let free = (stat.f_bavail as u64).saturating_mul(frsize);
    let used = total.saturating_sub((stat.f_bfree as u64).saturating_mul(frsize));
    let percent = if total > 0 { round_to(used as f64 / total as f64 * 100.0, 1) } else { 0.0 };
    json!({ "path": path_text, "total": total, "used": used, "free": free, "percent": percent })
}

fn gpu_info() -> Vec<Value> {
    let Some(binary) = find_binary("nvidia-smi") else {
        return Vec::new();
    };
    let args = vec![
        binary.to_string_lossy().to_string(),
        "--query-gpu=name,memory.total,memory.used,utilization.gpu".into(),
        "--format=csv,noheader,nounits".into(),
    ];
    let res = run_command_sync(&args, 2.5, None, None);
    if !res.ok() {
        return Vec::new();
    }
    let mut gpus: Vec<Value> = Vec::new();
    for line in res.stdout.trim().lines().take(4) {
        let parts: Vec<&str> = line.split(',').map(|p| p.trim()).collect();
        if parts.len() < 4 {
            continue;
        }
        let (Ok(total), Ok(used), Ok(util)) = (
            parts[1].parse::<f64>(),
            parts[2].parse::<f64>(),
            parts[3].parse::<f64>(),
        ) else {
            continue;
        };
        gpus.push(json!({
            "name": parts[0],
            "memory_total_mb": round_to(total, 1),
            "memory_used_mb": round_to(used, 1),
            "memory_percent": if total > 0.0 { round_to(used / total * 100.0, 1) } else { 0.0 },
            "utilization_percent": round_to(util, 1),
        }));
    }
    gpus
}

fn process_info() -> Value {
    let pid = std::process::id();
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    let page_size = if page_size > 0 { page_size as u64 } else { 4096 };
    let rss_bytes = fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|text| text.split_whitespace().nth(1).and_then(|v| v.parse::<u64>().ok()))
        .map(|pages| pages.saturating_mul(page_size))
        .unwrap_or(0);
    let threads = fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|text| {
            text.lines()
                .find(|l| l.starts_with("Threads:"))
                .and_then(|l| l.split_whitespace().nth(1).and_then(|v| v.parse::<i64>().ok()))
        })
        .unwrap_or(1);
    let mut nice = unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) } as i64;
    if nice < -20 || nice > 19 {
        nice = 0;
    }
    json!({
        "pid": pid,
        "rss_bytes": rss_bytes,
        "cpu_percent": 0.0,
        "threads": threads,
        "nice": nice,
    })
}

pub async fn resources_snapshot(settings: &Settings) -> Value {
    let root = paths::ai_root(settings);

    let prev = read_cpu_times();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let cur = read_cpu_times();
    let percentages = cpu_percentages(&prev, &cur);
    let overall = percentages
        .iter()
        .find(|(label, _)| label == "cpu")
        .map(|(_, value)| *value)
        .unwrap_or(0.0);
    let per_core: Vec<f64> = percentages
        .iter()
        .filter(|(label, _)| label != "cpu")
        .map(|(_, value)| round_to(*value, 1))
        .collect();
    let cores_logical = if per_core.is_empty() {
        let fallback = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        fallback
    } else {
        per_core.len()
    };
    let cores_physical = {
        let physical = physical_cores();
        if physical > 0 {
            physical
        } else {
            cores_logical
        }
    };

    let meminfo = read_meminfo();
    let mem_total = meminfo.get("MemTotal").copied().unwrap_or(0) * 1024;
    let mem_available = match meminfo.get("MemAvailable").copied() {
        Some(value) => value * 1024,
        None => {
            (meminfo.get("MemFree").copied().unwrap_or(0)
                + meminfo.get("Buffers").copied().unwrap_or(0)
                + meminfo.get("Cached").copied().unwrap_or(0))
                * 1024
        }
    };
    let mem_used = mem_total.saturating_sub(mem_available);
    let mem_percent = if mem_total > 0 { round_to(mem_used as f64 / mem_total as f64 * 100.0, 1) } else { 0.0 };
    let swap_total = meminfo.get("SwapTotal").copied().unwrap_or(0) * 1024;
    let swap_free = meminfo.get("SwapFree").copied().unwrap_or(0) * 1024;
    let swap_used = swap_total.saturating_sub(swap_free);

    let disk_info = disk_usage(&root);
    let storage_used = paths::dir_size_bytes(&root, &[".venv", "node_modules", "__pycache__"], 20000);
    let storage_total = paths::dir_size_bytes(&root, &[], 50000);
    let gpus = gpu_info();

    let active_jobs: Vec<Value> = crate::ai::runner::runner().active_jobs_summary();
    let active_runs: Vec<Value> = crate::ai::training::manager().active_runs_summary();
    let running_jobs: Vec<Value> = active_jobs
        .iter()
        .chain(active_runs.iter())
        .filter_map(|item| item.get("id").cloned())
        .collect();
    let active_total = active_jobs.len() + active_runs.len();

    let platform = format!("{} {}", os_pretty_name(), kernel_release());
    let recommendations = vec![
        "Serveur cible : Intel Core i5-6200, 16 Go de RAM, SSD 256 Go, sans GPU CUDA supposé.".to_string(),
        format!(
            "Les scripts et entraînements sont limités à {} Mio de RAM, {} thread(s) BLAS et une priorité réduite (nice {}) pour préserver Minecraft.",
            settings.ai_max_memory_mb, settings.ai_max_threads, settings.ai_nice
        ),
        "Commencez par de petits réseaux (quelques centaines à quelques milliers de paramètres) et des datasets de moins de 10 000 lignes.".to_string(),
    ];

    json!({
        "hostname": hostname(),
        "platform": platform,
        "cpu": {
            "percent": round_to(overall, 1),
            "per_core": per_core,
            "cores_logical": cores_logical,
            "cores_physical": cores_physical,
            "load_average": load_average(),
        },
        "memory": {
            "total": mem_total,
            "available": mem_available,
            "used": mem_used,
            "percent": mem_percent,
            "swap_total": swap_total,
            "swap_used": swap_used,
        },
        "gpu": {
            "available": !gpus.is_empty(),
            "devices": gpus,
            "reason": if gpus.is_empty() { Some("Aucun GPU NVIDIA/CUDA détecté : les calculs utilisent le processeur (NumPy).") } else { None },
        },
        "storage": {
            "ai_dir": root.to_string_lossy().to_string(),
            "ai_used_bytes": storage_used,
            "ai_total_bytes": storage_total,
            "disk": disk_info,
        },
        "process": process_info(),
        "tasks": {
            "active_scripts": active_jobs,
            "active_trainings": active_runs,
            "active_total": active_total,
            "running_jobs": running_jobs,
        },
        "limits": {
            "max_concurrent_jobs": settings.ai_max_concurrent_jobs,
            "max_memory_mb": settings.ai_max_memory_mb,
            "job_cpu_seconds": settings.ai_job_cpu_seconds,
            "job_timeout_seconds": settings.ai_job_timeout_seconds,
            "max_threads": settings.ai_max_threads,
            "nice": settings.ai_nice,
            "max_file_kb": settings.ai_max_file_kb,
            "max_upload_mb": settings.ai_max_upload_mb,
            "max_dataset_rows": settings.ai_max_dataset_rows,
            "max_epochs": settings.ai_max_epochs,
        },
        "recommendations": recommendations,
    })
}
