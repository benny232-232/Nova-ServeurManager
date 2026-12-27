//! Chemins, noms et écritures sécurisées pour NOVA AI Studio.
use crate::ai::errors::AIError;
use crate::config::Settings;
use chrono::Utc;
use regex::Regex;
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static PROJECT_ID_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9-]{0,47}$").unwrap());
static ENTRY_NAME_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[A-Za-z0-9À-ÖØ-öø-ÿ_][A-Za-z0-9À-ÖØ-öø-ÿ_.\- ]{0,79}$").unwrap()
});
static SLUG_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z0-9]+").unwrap());

// Éléments internes jamais exposés ni modifiables via l'explorateur.
pub const INTERNAL_TOP_DIRS: [&str; 7] = [
    ".venv",
    ".git",
    ".history",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
];
pub const INTERNAL_ANY_DIRS: [&str; 4] = ["__pycache__", ".pytest_cache", ".mypy_cache", ".ruff_cache"];
pub const DENIED_BASENAMES: [&str; 3] = [".git", ".history", ".venv"];
pub const SECRET_SUFFIXES: [&str; 6] = [".pem", ".key", ".p12", ".pfx", ".crt", ".env"];
pub const SECRET_NAMES: [&str; 7] = [
    ".env",
    ".env.local",
    ".env.production",
    "credentials.json",
    "secrets.json",
    "tokens.json",
    "token.json",
];

pub fn is_internal_top(name: &str) -> bool {
    INTERNAL_TOP_DIRS.contains(&name)
}

pub fn is_internal_any(name: &str) -> bool {
    INTERNAL_ANY_DIRS.contains(&name)
}

pub fn utcnow_iso() -> String {
    crate::db::now_iso()
}

pub fn compact_ts() -> String {
    Utc::now().format("%Y%m%dT%H%M%S").to_string()
}

fn ascii_fold_char(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => "a",
        'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => "A",
        'æ' | 'Æ' => "ae",
        'ç' | 'Ç' => "c",
        'è' | 'é' | 'ê' | 'ë' => "e",
        'È' | 'É' | 'Ê' | 'Ë' => "E",
        'ì' | 'í' | 'î' | 'ï' => "i",
        'Ì' | 'Í' | 'Î' | 'Ï' => "I",
        'ñ' | 'Ñ' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => "o",
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' => "O",
        'œ' | 'Œ' => "oe",
        'ß' => "ss",
        'ù' | 'ú' | 'û' | 'ü' => "u",
        'Ù' | 'Ú' | 'Û' | 'Ü' => "U",
        'ý' | 'ÿ' => "y",
        'Ý' | 'Ÿ' => "Y",
        _ => return None,
    })
}

pub fn slugify(value: &str, fallback: &str, max_len: usize) -> String {
    let mut folded = String::with_capacity(value.len());
    for c in value.chars() {
        if let Some(rep) = ascii_fold_char(c) {
            folded.push_str(rep);
        } else if c.is_ascii() {
            folded.push(c.to_ascii_lowercase());
        } else if c.is_alphanumeric() {
            folded.push(c.to_lowercase().next().unwrap_or(c));
        }
    }
    let text = SLUG_REGEX.replace_all(&folded, "-");
    let text = text.trim_matches('-');
    let text: String = text.chars().take(max_len).collect();
    let text = text.trim_matches('-');
    if text.is_empty() {
        fallback.to_string()
    } else {
        text.to_string()
    }
}

pub fn ai_root(settings: &Settings) -> PathBuf {
    let root = settings.resolved_ai_dir();
    let _ = fs::create_dir_all(root.join("projects"));
    root
}

pub fn projects_root(settings: &Settings) -> PathBuf {
    ai_root(settings).join("projects")
}

pub fn validate_project_id(project_id: &str) -> Result<String, AIError> {
    if !PROJECT_ID_REGEX.is_match(project_id) {
        return Err(AIError::new("Identifiant de projet invalide.", 400));
    }
    Ok(project_id.to_string())
}

pub fn project_dir(settings: &Settings, project_id: &str) -> Result<PathBuf, AIError> {
    let pid = validate_project_id(project_id)?;
    let root = projects_root(settings);
    let root_c = fs::canonicalize(&root).unwrap_or(root);
    let candidate = root_c.join(&pid);
    let path = fs::canonicalize(&candidate).map_err(|_| AIError::not_found("Projet introuvable."))?;
    if path.parent() != Some(root_c.as_path()) || !path.is_dir() {
        return Err(AIError::not_found("Projet introuvable."));
    }
    Ok(path)
}

pub fn validate_entry_name(name: &str) -> Result<String, AIError> {
    let name = name.trim();
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.contains('\0')
    {
        return Err(AIError::new("Nom de fichier invalide.", 400));
    }
    if name.starts_with('.') && name != ".gitignore" && name != ".gitkeep" {
        return Err(AIError::new("Les fichiers cachés ne sont pas autorisés.", 400));
    }
    if !ENTRY_NAME_REGEX.is_match(name) {
        return Err(AIError::new(
            "Nom invalide (lettres, chiffres, espaces, . _ - ; 80 caractères maximum).",
            400,
        ));
    }
    Ok(name.to_string())
}

pub fn is_secret_name(name: &str) -> bool {
    let low = name.to_lowercase();
    if SECRET_NAMES.contains(&low.as_str()) || low.starts_with(".env") || low.ends_with(".env") {
        return true;
    }
    SECRET_SUFFIXES.iter().any(|suffix| low.ends_with(suffix))
}

pub fn check_not_secret(name: &str) -> Result<(), AIError> {
    if is_secret_name(name) {
        return Err(AIError::new("Ce nom correspond à un fichier sensible et est refusé.", 400));
    }
    Ok(())
}

/// Normalise un chemin relatif de projet en chemin POSIX sûr (sans `..`).
pub fn normalize_rel(rel: &str, allow_empty: bool) -> Result<String, AIError> {
    let raw = rel.replace('\\', "/");
    let mut raw = raw.trim().to_string();
    if raw.contains('\0') {
        return Err(AIError::new("Chemin invalide.", 400));
    }
    while let Some(rest) = raw.strip_prefix("./") {
        raw = rest.to_string();
    }
    let raw = raw.trim_matches('/');
    if raw.is_empty() || raw == "." {
        return if allow_empty {
            Ok(String::new())
        } else {
            Err(AIError::new("Chemin requis.", 400))
        };
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in raw.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(AIError::new("Chemin remontant interdit.", 400));
        }
        if part.contains(':') || part.contains('\0') {
            return Err(AIError::new("Chemin invalide.", 400));
        }
        parts.push(part);
    }
    if parts.is_empty() {
        return if allow_empty {
            Ok(String::new())
        } else {
            Err(AIError::new("Chemin requis.", 400))
        };
    }
    Ok(parts.join("/"))
}

/// Résout un chemin même si le fichier final n'existe pas encore (canonicalise le préfixe existant).
pub fn resolve_lenient(path: &Path) -> PathBuf {
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut current = path.to_path_buf();
    loop {
        if let Ok(canon) = fs::canonicalize(&current) {
            let mut out = canon;
            for part in tail.iter().rev() {
                out.push(part);
            }
            return out;
        }
        match current.file_name() {
            Some(name) => {
                tail.push(name.to_os_string());
                if !current.pop() {
                    break;
                }
            }
            None => break,
        }
    }
    path.to_path_buf()
}

/// Résout un chemin relatif dans root et vérifie qu'il ne sort pas de root.
pub fn resolve_in(root: &Path, rel: &str, allow_root: bool) -> Result<PathBuf, AIError> {
    let base = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let normalized = normalize_rel(rel, allow_root)?;
    let target = if normalized.is_empty() {
        base.clone()
    } else {
        resolve_lenient(&base.join(&normalized))
    };
    if target != base && !target.starts_with(&base) {
        return Err(AIError::new("Chemin hors du périmètre autorisé.", 400));
    }
    Ok(target)
}

pub fn project_rel(
    settings: &Settings,
    project_id: &str,
    rel: &str,
    allow_empty: bool,
) -> Result<(PathBuf, String), AIError> {
    let root = project_dir(settings, project_id)?;
    let normalized = normalize_rel(rel, allow_empty)?;
    let target = resolve_in(&root, &normalized, allow_empty)?;
    if target == root && !allow_empty {
        return Err(AIError::new("Chemin requis.", 400));
    }
    Ok((target, normalized))
}

/// Interdit l'écriture dans les dossiers internes et sur les fichiers sensibles.
pub fn check_writable_rel(normalized: &str) -> Result<(), AIError> {
    if normalized.is_empty() {
        return Err(AIError::new("Chemin requis.", 400));
    }
    let parts: Vec<&str> = normalized.split('/').collect();
    if DENIED_BASENAMES.contains(&parts[0]) || parts[..parts.len() - 1].iter().any(|p| INTERNAL_ANY_DIRS.contains(p)) {
        return Err(AIError::new("Ce dossier interne est protégé.", 403));
    }
    if parts[..parts.len() - 1].iter().any(|p| p.starts_with('.')) {
        return Err(AIError::new("Les dossiers cachés ne sont pas autorisés.", 400));
    }
    if parts[0] == "project.json" || normalized == "project.json" {
        return Err(AIError::new("Les métadonnées du projet sont protégées.", 403));
    }
    check_not_secret(parts[parts.len() - 1])
}

#[allow(dead_code)]
pub fn rel_from_root(root: &Path, target: &Path) -> String {
    let base = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let full = fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    full.strip_prefix(&base).unwrap_or(&full).to_string_lossy().replace('\\', "/")
}

#[allow(dead_code)]
pub fn human_size(num: f64) -> String {
    let mut value = num;
    let units = ["o", "Kio", "Mio", "Gio", "Tio"];
    for (index, unit) in units.iter().enumerate() {
        if value < 1024.0 || index == units.len() - 1 {
            return if *unit == "o" {
                format!("{value:.0} {unit}")
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1024.0;
    }
    format!("{value:.1} Tio")
}

pub fn atomic_write_bytes(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let tmp = parent.join(format!(".nova-tmp-{}", uuid::Uuid::new_v4().simple()));
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub fn atomic_write_text(path: &Path, content: &str) -> std::io::Result<()> {
    atomic_write_bytes(path, content.as_bytes())
}

pub fn read_json(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str::<Value>(&text).ok()
}

pub fn write_json(path: &Path, data: &Value) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(data).map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    atomic_write_text(path, &text)
}

fn dir_size_walk(dir: &Path, skip: &[&str], max_files: usize, total: &mut u64, count: &mut usize) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return true;
    };
    let mut subdirs: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            if skip.contains(&name.as_str()) {
                continue;
            }
            subdirs.push(entry.path());
        } else if ft.is_file() {
            *count += 1;
            if *count > max_files {
                return false;
            }
            if let Ok(meta) = entry.metadata() {
                *total += meta.len();
            }
        }
    }
    for sub in subdirs {
        if !dir_size_walk(&sub, skip, max_files, total, count) {
            return false;
        }
    }
    true
}

pub fn dir_size_bytes(path: &Path, skip: &[&str], max_files: usize) -> u64 {
    if !path.exists() {
        return 0;
    }
    let mut total = 0u64;
    let mut count = 0usize;
    dir_size_walk(path, skip, max_files, &mut total, &mut count);
    total
}

fn copy_dir_filtered(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        let ft = entry.file_type()?;
        if ft.is_symlink() {
            continue;
        }
        if name == "__pycache__" || name == ".history" || name == ".venv" || name.ends_with(".pyc") {
            continue;
        }
        let target = dst.join(&name);
        if ft.is_dir() {
            copy_dir_filtered(&entry.path(), &target)?;
        } else if ft.is_file() {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Copie un projet sans les éléments internes lourds.
pub fn copy_project_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        let ft = entry.file_type()?;
        if is_internal_top(&name) || name == "logs" || ft.is_symlink() {
            continue;
        }
        let target = dst.join(&name);
        if ft.is_dir() {
            copy_dir_filtered(&entry.path(), &target)?;
        } else if ft.is_file() {
            fs::copy(entry.path(), &target)?;
        }
    }
    fs::create_dir_all(dst.join("logs"))?;
    Ok(())
}

pub fn file_sha1(text: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(text.as_bytes());
    hex::encode(hasher.finalize())
}
