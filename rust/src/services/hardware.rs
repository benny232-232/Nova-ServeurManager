//! Composants du PC : processeur, mémoire, carte mère, disques, cartes graphiques.
//!
//! Lecture seule, sans privilège particulier : `/proc`, `/sys/class/dmi/id` et
//! les outils `lsblk`, `lspci`, `nvidia-smi` quand ils sont installés. Ce qui
//! manque reste `null` et la page affiche « — ».
use crate::monitoring::collector;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::process::Command;

fn read_trimmed(path: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn run(command: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(command).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).to_string())
}

fn as_u64(value: Option<&Value>) -> Option<u64> {
    match value {
        Some(Value::Number(number)) => number.as_u64(),
        Some(Value::String(text)) => text.trim().parse::<u64>().ok(),
        _ => None,
    }
}

fn cpu() -> Value {
    let text = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let mut model: Option<String> = None;
    let mut frequency: Option<f64> = None;
    let mut cache_kb: Option<u64> = None;
    let mut pairs: HashSet<(String, String)> = HashSet::new();
    let mut threads: usize = 0;

    for block in text.split("\n\n").filter(|block| !block.trim().is_empty()) {
        threads += 1;
        let mut physical: Option<String> = None;
        let mut core: Option<String> = None;
        for line in block.lines() {
            let Some((key, value)) = line.split_once(':') else { continue };
            let key = key.trim();
            let value = value.trim();
            match key {
                "model name" if model.is_none() => model = Some(value.to_string()),
                "cpu MHz" if frequency.is_none() => frequency = value.parse::<f64>().ok(),
                "cache size" if cache_kb.is_none() => {
                    let digits: String = value.chars().take_while(|c| c.is_ascii_digit()).collect();
                    cache_kb = digits.parse::<u64>().ok();
                }
                "physical id" => physical = Some(value.to_string()),
                "core id" => core = Some(value.to_string()),
                _ => {}
            }
        }
        if let (Some(p), Some(c)) = (physical, core) {
            pairs.insert((p, c));
        }
    }

    json!({
        "model": model,
        "cores": if pairs.is_empty() { Value::Null } else { Value::from(pairs.len()) },
        "threads": if threads == 0 { Value::Null } else { Value::from(threads) },
        "frequency_mhz": frequency,
        "cache_kb": cache_kb,
        "architecture": std::env::consts::ARCH,
        "temperature": collector::read_cpu_temperature(),
    })
}

fn memory() -> Value {
    let text = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mut values: HashMap<String, u64> = HashMap::new();
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else { continue };
        if let Some(number) = rest.split_whitespace().next().and_then(|v| v.parse::<u64>().ok()) {
            values.insert(key.trim().to_string(), number * 1024);
        }
    }
    let total = values.get("MemTotal").copied();
    let available = values.get("MemAvailable").copied();
    json!({
        "total_bytes": total,
        "available_bytes": available,
        "used_bytes": match (total, available) {
            (Some(t), Some(a)) => Some(t.saturating_sub(a)),
            _ => None,
        },
        "swap_total_bytes": values.get("SwapTotal").copied(),
    })
}

fn system() -> Value {
    let os_release = collector::read_os_release();
    json!({
        "os": os_release.get("PRETTY_NAME"),
        "kernel": collector::get_kernel(),
        "architecture": collector::get_architecture(),
        "hostname": read_trimmed("/proc/sys/kernel/hostname"),
        "machine_vendor": read_trimmed("/sys/class/dmi/id/sys_vendor"),
        "machine_model": read_trimmed("/sys/class/dmi/id/product_name"),
        "board_vendor": read_trimmed("/sys/class/dmi/id/board_vendor"),
        "board_name": read_trimmed("/sys/class/dmi/id/board_name"),
        "bios_vendor": read_trimmed("/sys/class/dmi/id/bios_vendor"),
        "bios_version": read_trimmed("/sys/class/dmi/id/bios_version"),
        "bios_date": read_trimmed("/sys/class/dmi/id/bios_date"),
    })
}

fn disks() -> Vec<Value> {
    let Some(text) = run("lsblk", &["-J", "-b", "-d", "-o", "NAME,MODEL,SIZE,ROTA"]) else {
        return Vec::new();
    };
    let Ok(data) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let Some(items) = data.get("blockdevices").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| {
            let model = item
                .get("model")
                .and_then(|v| v.as_str())
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty());
            json!({
                "name": item.get("name").cloned().unwrap_or(Value::Null),
                "model": model,
                "size_bytes": as_u64(item.get("size")),
                "rotational": item.get("rota").and_then(|v| v.as_bool()).unwrap_or(false),
            })
        })
        .collect()
}

fn gpus() -> Vec<Value> {
    let mut result: Vec<Value> = Vec::new();

    if let Some(text) = run("lspci", &[]) {
        for line in text.lines() {
            let lowered = line.to_lowercase();
            if !["vga compatible controller", "3d controller", "display controller"]
                .iter()
                .any(|key| lowered.contains(key))
            {
                continue;
            }
            let name = line
                .splitn(3, ": ")
                .nth(1)
                .map(|s| s.trim().to_string())
                .or_else(|| line.splitn(3, ": ").last().map(|s| s.trim().to_string()))
                .unwrap_or_else(|| line.trim().to_string());
            result.push(json!({
                "name": name,
                "memory_bytes": Value::Null,
                "driver": Value::Null,
                "source": "lspci",
            }));
        }
    }

    if let Some(text) = run(
        "nvidia-smi",
        &["--query-gpu=name,memory.total,driver_version", "--format=csv,noheader,nounits"],
    ) {
        for line in text.lines() {
            let parts: Vec<&str> = line.split(',').map(|part| part.trim()).collect();
            if parts.first().map(|name| name.is_empty()).unwrap_or(true) {
                continue;
            }
            let memory = parts
                .get(1)
                .and_then(|value| value.parse::<u64>().ok())
                .map(|mib| mib * 1024 * 1024);
            result.push(json!({
                "name": parts[0],
                "memory_bytes": memory,
                "driver": parts.get(2).map(|v| v.to_string()),
                "source": "nvidia-smi",
            }));
        }
    }

    result
}

/// Rassemble les composants du serveur.
pub fn collect() -> Value {
    json!({
        "cpu": cpu(),
        "memory": memory(),
        "system": system(),
        "disks": disks(),
        "gpus": gpus(),
        "network": collector::get_interfaces(),
    })
}
