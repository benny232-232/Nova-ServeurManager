//! Inventaire matériel du serveur et recommandation de modèles.
//!
//! Les valeurs sont lues sur la machine réelle (`/proc`, `/sys`, `nvidia-smi`,
//! `statvfs`). Aucune liste de modèles n'est codée en dur : la recommandation
//! part du catalogue réellement renvoyé par le moteur et le compare à la mémoire
//! disponible **après réservation pour Minecraft**.
#![allow(dead_code)]

use crate::ai::engine::LocalModel;
use serde::Serialize;
use std::path::Path;
use std::process::Command;

/// Mémoire réservée par défaut au serveur Minecraft (Mio).
pub const DEFAULT_MINECRAFT_RESERVE_MIB: u64 = 2048;
/// Mémoire minimale laissée au système (Mio).
pub const SYSTEM_RESERVE_MIB: u64 = 1024;
/// Marge de calcul (poids, contexte, fragmentation) appliquée à la taille du modèle.
pub const MODEL_OVERHEAD_RATIO: f64 = 1.25;

#[derive(Debug, Clone, Serialize)]
pub struct GpuInfo {
    pub vendor: String,
    pub name: String,
    pub memory_mib: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HardwareInfo {
    pub os: String,
    pub cpu_cores: usize,
    pub cpu_model: Option<String>,
    pub avx2: bool,
    pub ram_total_mib: u64,
    pub ram_available_mib: u64,
    pub swap_total_mib: u64,
    pub gpus: Vec<GpuInfo>,
    pub disk_free_mib: u64,
    pub minecraft_reserve_mib: u64,
}

/// Mémoire utilisable par le moteur une fois Minecraft et le système servis.
pub fn engine_budget_mib(hw: &HardwareInfo) -> u64 {
    hw.ram_available_mib
        .saturating_sub(hw.minecraft_reserve_mib)
        .saturating_sub(SYSTEM_RESERVE_MIB)
}

#[derive(Debug, Clone, Serialize)]
pub struct Recommendation {
    pub model: String,
    pub size_mib: u64,
    pub estimate_mib: u64,
    pub fits: bool,
    pub reason: String,
}

/// Estime la mémoire nécessaire à un modèle (poids + contexte + marge).
pub fn estimate_mib(size_bytes: u64) -> u64 {
    let mib = size_bytes as f64 / (1024.0 * 1024.0);
    (mib * MODEL_OVERHEAD_RATIO).ceil() as u64
}

/// Classe le catalogue réel selon la mémoire disponible.
///
/// Le serveur de jeu reste prioritaire : un modèle qui ne tient pas dans le
/// budget est marqué `fits: false` avec la raison, il n'est pas masqué.
pub fn recommend_models(catalog: &[LocalModel], hw: &HardwareInfo) -> Vec<Recommendation> {
    let budget = engine_budget_mib(hw);
    let mut out: Vec<Recommendation> = catalog
        .iter()
        .map(|model| {
            let estimate = estimate_mib(model.size_bytes);
            if model.size_bytes == 0 {
                return Recommendation {
                    model: model.name.clone(),
                    size_mib: 0,
                    estimate_mib: 0,
                    fits: false,
                    reason: "Taille inconnue : vérifiez le modèle avant de le charger.".to_string(),
                };
            }
            if estimate <= budget {
                Recommendation {
                    model: model.name.clone(),
                    size_mib: model.size_bytes / (1024 * 1024),
                    estimate_mib: estimate,
                    fits: true,
                    reason: format!("Tient dans {budget} Mio libres après réservation."),
                }
            } else {
                Recommendation {
                    model: model.name.clone(),
                    size_mib: model.size_bytes / (1024 * 1024),
                    estimate_mib: estimate,
                    fits: false,
                    reason: format!(
                        "Demande environ {estimate} Mio, budget {budget} Mio. Risque d'étouffer Minecraft."
                    ),
                }
            }
        })
        .collect();
    out.sort_by_key(|item| (std::cmp::Reverse(item.fits), item.estimate_mib));
    out
}

/// Lit une valeur de `/proc/meminfo` (kio) convertie en Mio.
fn meminfo_mib(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let mut parts = line.split(':');
        let name = parts.next()?.trim();
        if name != key {
            return None;
        }
        let value = parts.next()?.trim().split_whitespace().next()?.parse::<u64>().ok()?;
        Some(value / 1024)
    })
}

fn cpu_info(text: &str) -> (Option<String>, bool) {
    let mut model = None;
    let mut avx2 = false;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("model name") {
            if model.is_none() {
                model = rest.split(':').nth(1).map(|s| s.trim().to_string());
            }
        }
        if let Some(rest) = line.strip_prefix("flags") {
            if rest.split_whitespace().any(|flag| flag == "avx2") {
                avx2 = true;
            }
        }
    }
    (model, avx2)
}

/// GPU détectés : NVIDIA via `nvidia-smi`, AMD via `/sys/class/drm`.
fn detect_gpus() -> Vec<GpuInfo> {
    let mut gpus = Vec::new();
    if let Ok(output) = Command::new("/usr/bin/nvidia-smi")
        .args(["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"])
        .output()
    {
        if output.status.success() {
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let mut parts = line.split(',');
                let name = parts.next().unwrap_or("").trim().to_string();
                if name.is_empty() {
                    continue;
                }
                let memory = parts.next().and_then(|v| v.trim().parse::<u64>().ok());
                gpus.push(GpuInfo { vendor: "nvidia".into(), name, memory_mib: memory });
            }
        }
    }
    if gpus.is_empty() {
        if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.starts_with("card") || name.contains('-') {
                    continue;
                }
                let device = entry.path().join("device");
                let vendor = std::fs::read_to_string(device.join("vendor")).unwrap_or_default();
                if vendor.trim() == "0x1002" {
                    gpus.push(GpuInfo {
                        vendor: "amd".into(),
                        name: "GPU AMD (ROCm)".into(),
                        memory_mib: None,
                    });
                }
            }
        }
    }
    gpus
}

#[cfg(unix)]
fn disk_free_mib(path: &Path) -> u64 {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return 0;
    };
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(cpath.as_ptr(), &mut stat) };
    if rc != 0 {
        return 0;
    }
    let block = stat.f_frsize as u64;
    (stat.f_bavail as u64).saturating_mul(block) / (1024 * 1024)
}

#[cfg(not(unix))]
fn disk_free_mib(_path: &Path) -> u64 {
    0
}

/// Collecte l'inventaire réel. `data_dir` sert à mesurer l'espace libre.
pub fn collect(data_dir: &Path, minecraft_reserve_mib: u64) -> HardwareInfo {
    let meminfo = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let (cpu_model, avx2) = cpu_info(&cpuinfo);
    let os = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|text| {
            text.lines()
                .find(|line| line.starts_with("PRETTY_NAME="))
                .map(|line| line.trim_start_matches("PRETTY_NAME=").trim_matches('"').to_string())
        })
        .unwrap_or_else(|| std::env::consts::OS.to_string());
    HardwareInfo {
        os,
        cpu_cores: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        cpu_model,
        avx2,
        ram_total_mib: meminfo_mib(&meminfo, "MemTotal").unwrap_or(0),
        ram_available_mib: meminfo_mib(&meminfo, "MemAvailable").unwrap_or(0),
        swap_total_mib: meminfo_mib(&meminfo, "SwapTotal").unwrap_or(0),
        gpus: detect_gpus(),
        disk_free_mib: disk_free_mib(data_dir),
        minecraft_reserve_mib,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hardware(available: u64, reserve: u64) -> HardwareInfo {
        HardwareInfo {
            os: "Fedora".into(),
            cpu_cores: 8,
            cpu_model: Some("Test CPU".into()),
            avx2: true,
            ram_total_mib: 16384,
            ram_available_mib: available,
            swap_total_mib: 0,
            gpus: Vec::new(),
            disk_free_mib: 50000,
            minecraft_reserve_mib: reserve,
        }
    }

    fn model(name: &str, size_bytes: u64) -> LocalModel {
        LocalModel {
            name: name.into(),
            size_bytes,
            modified_at: None,
            family: None,
            parameter_size: None,
            quantization: None,
        }
    }

    #[test]
    fn lit_meminfo() {
        let text = "MemTotal:       16318128 kB\nMemAvailable:    8123456 kB\nSwapTotal:             0 kB\n";
        assert_eq!(meminfo_mib(text, "MemTotal"), Some(15935));
        assert_eq!(meminfo_mib(text, "MemAvailable"), Some(7933));
        assert_eq!(meminfo_mib(text, "SwapTotal"), Some(0));
        assert_eq!(meminfo_mib(text, "Absent"), None);
    }

    #[test]
    fn detecte_avx2_et_modele_cpu() {
        let text = "model name\t: AMD Ryzen 5 5600\nflags\t\t: fpu vme avx2 lm\n";
        let (model, avx2) = cpu_info(text);
        assert_eq!(model.as_deref(), Some("AMD Ryzen 5 5600"));
        assert!(avx2);
        let (_, sans) = cpu_info("flags\t\t: fpu lm\n");
        assert!(!sans);
    }

    #[test]
    fn budget_retire_minecraft_et_systeme() {
        let hw = hardware(10_000, 4_096);
        assert_eq!(engine_budget_mib(&hw), 10_000 - 4096 - SYSTEM_RESERVE_MIB);
        let petit = hardware(1_500, 2_048);
        assert_eq!(engine_budget_mib(&petit), 0);
    }

    #[test]
    fn estimation_avec_marge() {
        assert_eq!(estimate_mib(1024 * 1024 * 1024), 1280);
        assert_eq!(estimate_mib(0), 0);
    }

    #[test]
    fn filtre_quand_la_ram_manque() {
        let hw = hardware(8_192, 2_048);
        // Budget = 8192 - 2048 - 1024 = 5120 Mio.
        let catalog = vec![
            model("petit:1b", 700 * 1024 * 1024),
            model("gros:13b", 8_000 * 1024 * 1024),
            model("inconnu", 0),
        ];
        let result = recommend_models(&catalog, &hw);
        let petit = result.iter().find(|r| r.model == "petit:1b").expect("petit");
        let gros = result.iter().find(|r| r.model == "gros:13b").expect("gros");
        assert!(petit.fits);
        assert!(!gros.fits);
        assert!(gros.reason.contains("Minecraft"));
        // Les modèles qui tiennent passent devant.
        assert!(result[0].fits);
        let inconnu = result.iter().find(|r| r.model == "inconnu").expect("inconnu");
        assert!(!inconnu.fits);
        assert!(inconnu.reason.contains("Taille inconnue"));
    }

    #[test]
    fn aucun_modele_ne_tient_quand_le_budget_est_nul() {
        let hw = hardware(2_000, 2_048);
        let catalog = vec![model("petit:1b", 700 * 1024 * 1024)];
        let result = recommend_models(&catalog, &hw);
        assert_eq!(result.len(), 1);
        assert!(!result[0].fits);
    }
}
