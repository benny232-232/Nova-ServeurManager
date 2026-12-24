//! Gestion des fichiers, historique des versions, diagnostics et formatage Python (NOVA AI Studio).
use crate::ai::diff_utils::unified_diff;
use crate::ai::errors::AIError;
use crate::ai::paths::{
    atomic_write_text, check_writable_rel, file_sha1, is_internal_any, is_internal_top, is_secret_name,
    normalize_rel, project_dir, read_json, utcnow_iso, validate_entry_name, write_json,
};
use crate::ai::projects::append_event;
use crate::config::Settings;
use crate::services::command::run_command;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const HISTORY_DIR: &str = ".history";
const MAX_REVISIONS_PER_FILE: usize = 40;
const MAX_ENTRIES: usize = 3000;
const RUFF_TIMEOUT: f64 = 8.0;
const STANDARD_DIRS: [&str; 6] = ["data", "models", "results", "logs", "docs", "src"];
const CREATE_EXTENSIONS: [&str; 15] = [
    ".py", ".md", ".txt", ".json", ".csv", ".yaml", ".yml", ".toml", ".ini", ".cfg", ".html", ".css", ".js", ".ts",
    ".sh",
];
const TEXT_EXTENSIONS: [(&str, &str); 19] = [
    (".py", "python"),
    (".md", "markdown"),
    (".txt", "plaintext"),
    (".json", "json"),
    (".csv", "plaintext"),
    (".tsv", "plaintext"),
    (".yaml", "yaml"),
    (".yml", "yaml"),
    (".toml", "ini"),
    (".ini", "ini"),
    (".cfg", "ini"),
    (".conf", "ini"),
    (".html", "html"),
    (".css", "css"),
    (".js", "javascript"),
    (".ts", "typescript"),
    (".sh", "shell"),
    (".gitignore", "plaintext"),
    (".gitkeep", "plaintext"),
];

static REVISION_ID_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9T-]+-[0-9a-f]{6}$").unwrap());

// --------------------------------------------------------------------------- helpers

/// Suffixe façon `pathlib.Path(name).suffix` (point initial ignoré, point final ignoré), en minuscules.
fn suffix_of(name: &str) -> String {
    match name.rfind('.') {
        Some(idx) if idx > 0 && idx < name.len() - 1 => name[idx..].to_lowercase(),
        _ => String::new(),
    }
}

/// Coupe `nom` en (racine, suffixe avec point) comme `Path(name).stem` / `.suffix`.
fn split_stem_suffix(name: &str) -> (String, String) {
    match name.rfind('.') {
        Some(idx) if idx > 0 && idx < name.len() - 1 => (name[..idx].to_string(), name[idx..].to_string()),
        _ => (name.to_string(), String::new()),
    }
}

fn language_for(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    if lower == ".gitignore" || lower == ".gitkeep" {
        return "plaintext";
    }
    let suffix = suffix_of(&lower);
    TEXT_EXTENSIONS
        .iter()
        .find(|(ext, _)| *ext == suffix.as_str())
        .map(|(_, lang)| *lang)
        .unwrap_or("plaintext")
}

fn is_editable(name: &str) -> bool {
    let lower = name.to_lowercase();
    if lower == ".gitignore" || lower == ".gitkeep" {
        return true;
    }
    let suffix = suffix_of(&lower);
    if suffix.is_empty() {
        return true;
    }
    matches!(
        suffix.as_str(),
        ".py" | ".md"
            | ".txt"
            | ".json"
            | ".csv"
            | ".tsv"
            | ".yaml"
            | ".yml"
            | ".toml"
            | ".ini"
            | ".cfg"
            | ".conf"
            | ".html"
            | ".css"
            | ".js"
            | ".ts"
            | ".sh"
            | ".rst"
            | ".env.example"
    )
}

/// Équivalent de `check_secret_soft` : vrai si le nom est refusé par `check_not_secret`.
fn check_secret_soft(name: &str) -> bool {
    is_secret_name(name)
}

fn iso_from_system_time(time: std::time::SystemTime) -> String {
    let dt: chrono::DateTime<chrono::Utc> = time.into();
    crate::db::iso(dt)
}

fn mtime_iso(target: &Path) -> Option<String> {
    let modified = fs::metadata(target).ok()?.modified().ok()?;
    Some(iso_from_system_time(modified))
}

/// Résout un chemin normalisé sous `root` en vérifiant qu'aucun lien symbolique ne fait sortir du projet.
fn resolve_target(root: &Path, normalized: &str) -> Result<PathBuf, AIError> {
    let base = fs::canonicalize(root).map_err(|_| AIError::new("Projet introuvable.", 404))?;
    let candidate = base.join(normalized);
    let mut probe: &Path = candidate.as_path();
    loop {
        if probe.exists() {
            let canon = fs::canonicalize(probe).map_err(|_| AIError::new("Chemin invalide.", 400))?;
            if canon != base && !canon.starts_with(&base) {
                return Err(AIError::new("Chemin hors du périmètre autorisé.", 400));
            }
            break;
        }
        match probe.parent() {
            Some(parent) if parent != probe && parent != base.as_path() => probe = parent,
            _ => break,
        }
    }
    if candidate.exists() {
        let canon = fs::canonicalize(&candidate).map_err(|_| AIError::new("Chemin invalide.", 400))?;
        if canon != base && !canon.starts_with(&base) {
            return Err(AIError::new("Chemin hors du périmètre autorisé.", 400));
        }
        return Ok(canon);
    }
    Ok(candidate)
}

/// Chemin relatif POSIX de `target` sous `root` (chaîne vide si hors racine).
fn rel_posix(root: &Path, target: &Path) -> String {
    let base = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let relative = target.strip_prefix(&base).map(|p| p.to_path_buf()).unwrap_or_else(|_| target.to_path_buf());
    relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("/")
}

fn validate_content_size(settings: &Settings, content: &str) -> Result<(), AIError> {
    if content.len() > settings.ai_max_file_kb.saturating_mul(1024) {
        return Err(AIError::new(
            format!("Contenu trop volumineux pour l'éditeur ({} Kio maximum).", settings.ai_max_file_kb),
            413,
        ));
    }
    Ok(())
}

fn revision_id_of(revision: &Option<Value>) -> String {
    revision
        .as_ref()
        .and_then(|r| r.get("id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn copy_dir_filtered(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "__pycache__" || name.ends_with(".pyc") {
            continue;
        }
        let from = entry.path();
        let meta = fs::symlink_metadata(&from)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let to = dst.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_filtered(&from, &to)?;
        } else if meta.is_file() {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

// --------------------------------------------------------------------------- arborescence

fn build_tree(root: &Path, directory: &Path, counter: &mut usize) -> Vec<Value> {
    let mut nodes: Vec<Value> = Vec::new();
    let Ok(read_dir) = fs::read_dir(directory) else {
        return nodes;
    };
    let mut entries: Vec<(bool, String, PathBuf)> = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let is_dir = fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false);
        entries.push((!is_dir, name.to_lowercase(), path));
    }
    entries.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    for (_, _, path) in entries {
        if *counter >= MAX_ENTRIES {
            break;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if is_internal_top(&name) || is_internal_any(&name) || name.starts_with(".nova-tmp-") {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let rel = match path.strip_prefix(root) {
            Ok(p) => p
                .components()
                .map(|c| c.as_os_str().to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("/"),
            Err(_) => continue,
        };
        if rel.split('/').any(is_internal_any) {
            continue;
        }
        *counter += 1;
        if meta.is_dir() {
            let children = build_tree(root, &path, counter);
            nodes.push(json!({
                "name": name,
                "path": rel,
                "type": "dir",
                "children": children,
            }));
        } else if meta.is_file() {
            let size = meta.len();
            let modified = meta.modified().ok().map(iso_from_system_time);
            let protected = name == "project.json" || name == ".env";
            let editable = is_editable(&name) && !protected && !check_secret_soft(&name);
            nodes.push(json!({
                "name": name,
                "path": rel,
                "type": "file",
                "size": size,
                "modified_at": modified,
                "editable": editable,
                "language": language_for(&name),
                "protected": protected,
            }));
        }
    }
    nodes
}

/// Arborescence des fichiers du projet (dossiers internes et liens symboliques exclus, 3000 entrées max).
pub fn list_tree(settings: &Settings, project_id: &str) -> Result<Vec<Value>, AIError> {
    let root = project_dir(settings, project_id)?;
    let mut counter = 0usize;
    Ok(build_tree(&root, &root, &mut counter))
}

// --------------------------------------------------------------------------- lecture

fn check_readable(target: &Path, rel: &str, root: &Path) -> Result<(), AIError> {
    if rel.split('/').any(|p| is_internal_top(p) || is_internal_any(p)) {
        return Err(AIError::new("Ce fichier interne est protégé.", 403));
    }
    let root_c = fs::canonicalize(root).map_err(|_| AIError::new("Projet introuvable.", 404))?;
    let target_c = fs::canonicalize(target).map_err(|_| AIError::new("Fichier introuvable.", 404))?;
    if !target_c.ancestors().any(|p| p == root_c.as_path()) {
        return Err(AIError::new("Chemin hors du projet.", 400));
    }
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if name == "project.json" {
        return Err(AIError::new("Les métadonnées du projet ne sont pas modifiables ici.", 403));
    }
    if check_secret_soft(rel) {
        return Err(AIError::new("Fichier sensible refusé.", 403));
    }
    if !is_editable(&name) {
        return Err(AIError::new("Ce type de fichier n'est pas éditable dans NOVA AI Studio.", 415));
    }
    Ok(())
}

/// Lit un fichier texte du projet (refuse binaires, non UTF-8, fichiers sensibles et trop volumineux).
pub fn read_file(settings: &Settings, project_id: &str, rel: &str) -> Result<Value, AIError> {
    let root = project_dir(settings, project_id)?;
    let normalized = normalize_rel(rel, false)?;
    let target = resolve_target(&root, &normalized)?;
    if !target.is_file() {
        return Err(AIError::new("Fichier introuvable.", 404));
    }
    check_readable(&target, &normalized, &root)?;
    let meta = fs::metadata(&target).map_err(|_| AIError::new("Fichier illisible.", 500))?;
    let size = meta.len();
    if size > (settings.ai_max_file_kb as u64).saturating_mul(1024) {
        return Err(AIError::new(
            format!("Fichier trop volumineux pour l'éditeur ({} Kio maximum).", settings.ai_max_file_kb),
            413,
        ));
    }
    let raw = fs::read(&target).map_err(|_| AIError::new("Fichier illisible.", 500))?;
    if raw.iter().take(4096).any(|&b| b == 0) {
        return Err(AIError::new("Fichier binaire non éditable.", 415));
    }
    let content = String::from_utf8(raw).map_err(|_| AIError::new("Le fichier n'est pas encodé en UTF-8.", 415))?;
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    Ok(json!({
        "path": normalized,
        "content": content,
        "size": size,
        "modified_at": mtime_iso(&target),
        "language": language_for(&name),
        "editable": true,
        "sha1": file_sha1(&content),
    }))
}

// --------------------------------------------------------------------------- écriture / opérations

/// Enregistre un fichier texte du projet (révision + événement).
pub fn write_file(
    settings: &Settings,
    project_id: &str,
    rel: &str,
    content: &str,
    author: Option<&str>,
    message: Option<&str>,
) -> Result<Value, AIError> {
    let root = project_dir(settings, project_id)?;
    let normalized = normalize_rel(rel, false)?;
    check_writable_rel(&normalized)?;
    let target = resolve_target(&root, &normalized)?;
    if target.exists() && target.is_dir() {
        return Err(AIError::new("Ce chemin est un dossier.", 400));
    }
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let suffix = suffix_of(&name);
    if !suffix.is_empty() && !CREATE_EXTENSIONS.contains(&suffix.as_str()) && name != ".gitignore" {
        return Err(AIError::new(
            "Type de fichier non autorisé (Python, Markdown, texte, JSON, CSV, YAML, TOML, INI, HTML, CSS, JS, TS, SH).",
            415,
        ));
    }
    validate_content_size(settings, content)?;
    let existed = target.is_file();
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|_| AIError::new("Écriture impossible.", 500))?;
        if parent != root.as_path() {
            let parent_rel = rel_posix(&root, parent);
            if !parent_rel.is_empty() {
                for part in parent_rel.split('/') {
                    if is_internal_top(part) || is_internal_any(part) {
                        return Err(AIError::new("Dossier interne protégé.", 403));
                    }
                }
            }
        }
    }
    atomic_write_text(&target, content).map_err(|_| AIError::new("Écriture impossible.", 500))?;
    let rev_message = message.unwrap_or(if existed { "Enregistrement" } else { "Création" });
    let revision = record_revision(settings, project_id, &normalized, content, author, rev_message);
    let rev_id = revision_id_of(&revision);
    let size = content.len();
    append_event(
        settings,
        project_id,
        if existed { "file.saved" } else { "file.created" },
        &format!(
            "{} : {normalized}",
            if existed { "Fichier enregistré" } else { "Fichier créé" }
        ),
        None,
        author,
        Some(json!({"path": normalized, "revision": rev_id, "size": size})),
    );
    Ok(json!({
        "path": normalized,
        "size": size,
        "modified_at": mtime_iso(&target),
        "revision": rev_id,
        "sha1": file_sha1(content),
    }))
}

/// Crée un fichier ou un dossier dans le projet.
pub fn create_entry(
    settings: &Settings,
    project_id: &str,
    rel: &str,
    kind: &str,
    content: &str,
    author: Option<&str>,
) -> Result<Value, AIError> {
    let root = project_dir(settings, project_id)?;
    if kind != "file" && kind != "dir" {
        return Err(AIError::new("Type d'élément invalide.", 400));
    }
    let normalized = normalize_rel(rel, false)?;
    let name_part = normalized.rsplit_once('/').map(|(_, n)| n).unwrap_or(normalized.as_str());
    let name = validate_entry_name(name_part)?;
    check_writable_rel(&normalized)?;
    let target = resolve_target(&root, &normalized)?;
    if target.exists() {
        return Err(AIError::new("Un élément de ce nom existe déjà.", 409));
    }
    if kind == "dir" {
        fs::create_dir_all(&target).map_err(|_| AIError::new("Création du dossier impossible.", 500))?;
        append_event(
            settings,
            project_id,
            "folder.created",
            &format!("Dossier créé : {normalized}"),
            None,
            author,
            Some(json!({"path": normalized})),
        );
        return Ok(json!({"path": normalized, "type": "dir"}));
    }
    let suffix = suffix_of(&name);
    if !CREATE_EXTENSIONS.contains(&suffix.as_str()) && name != ".gitignore" {
        return Err(AIError::new("Extension non autorisée pour un nouveau fichier.", 415));
    }
    validate_content_size(settings, content)?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|_| AIError::new("Création du dossier impossible.", 500))?;
    }
    atomic_write_text(&target, content).map_err(|_| AIError::new("Écriture impossible.", 500))?;
    let revision = record_revision(settings, project_id, &normalized, content, author, "Création");
    let rev_id = revision_id_of(&revision);
    let size = content.len();
    append_event(
        settings,
        project_id,
        "file.created",
        &format!("Fichier créé : {normalized}"),
        None,
        author,
        Some(json!({"path": normalized, "revision": rev_id})),
    );
    Ok(json!({"path": normalized, "type": "file", "revision": rev_id, "size": size}))
}

/// Renomme un fichier ou un dossier du projet.
pub fn rename_entry(
    settings: &Settings,
    project_id: &str,
    rel: &str,
    new_name: &str,
    author: Option<&str>,
) -> Result<Value, AIError> {
    let root = project_dir(settings, project_id)?;
    let normalized = normalize_rel(rel, false)?;
    check_writable_rel(&normalized)?;
    let target = resolve_target(&root, &normalized)?;
    if !target.exists() {
        return Err(AIError::new("Élément introuvable.", 404));
    }
    if normalized == "project.json" {
        return Err(AIError::new("Cet élément est protégé.", 403));
    }
    if !normalized.contains('/') && STANDARD_DIRS.contains(&normalized.as_str()) {
        return Err(AIError::new("Les dossiers standards du projet ne peuvent pas être renommés.", 403));
    }
    let clean_name = validate_entry_name(new_name)?;
    let parent_part = normalized.rsplit_once('/').map(|(d, _)| d);
    let new_rel = match parent_part {
        Some(dir) => format!("{dir}/{clean_name}"),
        None => clean_name,
    };
    if target.is_file() {
        check_writable_rel(&new_rel)?;
    }
    let new_target = resolve_target(&root, &new_rel)?;
    if new_target.exists() {
        return Err(AIError::new("Un élément de ce nom existe déjà.", 409));
    }
    fs::rename(&target, &new_target).map_err(|_| AIError::new("Renommage impossible.", 500))?;
    append_event(
        settings,
        project_id,
        "file.renamed",
        &format!("Renommé : {normalized} → {new_rel}"),
        None,
        author,
        Some(json!({"from": normalized, "to": new_rel})),
    );
    Ok(json!({"from": normalized, "to": new_rel}))
}

/// Duplique un fichier ou un dossier du projet (nom en « -copie »).
pub fn duplicate_entry(settings: &Settings, project_id: &str, rel: &str, author: Option<&str>) -> Result<Value, AIError> {
    let root = project_dir(settings, project_id)?;
    let normalized = normalize_rel(rel, false)?;
    check_writable_rel(&normalized)?;
    let target = resolve_target(&root, &normalized)?;
    if !target.exists() {
        return Err(AIError::new("Élément introuvable.", 404));
    }
    let name = normalized
        .rsplit_once('/')
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| normalized.clone());
    let parent_rel = normalized.rsplit_once('/').map(|(d, _)| d.to_string());
    let join_rel = |base: &str| -> String {
        match &parent_rel {
            Some(dir) => format!("{dir}/{base}"),
            None => base.to_string(),
        }
    };
    let new_rel: String;
    if target.is_dir() {
        let mut candidate = join_rel(&format!("{name}-copie"));
        let mut index = 2usize;
        while resolve_target(&root, &candidate)?.exists() {
            candidate = join_rel(&format!("{name}-copie-{index}"));
            index += 1;
            if index > 10_000 {
                return Err(AIError::new("Copie impossible.", 500));
            }
        }
        let dest = resolve_target(&root, &candidate)?;
        copy_dir_filtered(&target, &dest).map_err(|_| AIError::new("Copie impossible.", 500))?;
        new_rel = candidate;
    } else {
        let (stem, suffix) = split_stem_suffix(&name);
        let mut index = 1usize;
        let mut candidate = String::new();
        loop {
            let new_name = if index == 1 {
                format!("{stem}-copie{suffix}")
            } else {
                format!("{stem}-copie-{index}{suffix}")
            };
            let current = join_rel(&new_name);
            if !resolve_target(&root, &current)?.exists() {
                candidate = current;
                break;
            }
            index += 1;
            if index > 10_000 {
                return Err(AIError::new("Copie impossible.", 500));
            }
        }
        let new_target = resolve_target(&root, &candidate)?;
        if let Some(parent) = new_target.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::copy(&target, &new_target).map_err(|_| AIError::new("Copie impossible.", 500))?;
        new_rel = candidate;
        let size = target.metadata().map(|m| m.len()).unwrap_or(0);
        if is_editable(&name)
            && !check_secret_soft(&name)
            && size <= (settings.ai_max_file_kb as u64).saturating_mul(1024)
        {
            if let Ok(content) = fs::read_to_string(&new_target) {
                record_revision(
                    settings,
                    project_id,
                    &new_rel,
                    &content,
                    author,
                    &format!("Copie de {normalized}"),
                );
            }
        }
    }
    append_event(
        settings,
        project_id,
        "file.duplicated",
        &format!("Copié : {normalized} → {new_rel}"),
        None,
        author,
        Some(json!({"from": normalized, "to": new_rel})),
    );
    Ok(json!({"from": normalized, "to": new_rel}))
}

/// Supprime un fichier ou un dossier du projet (dossiers standards interdits).
pub fn delete_entry(settings: &Settings, project_id: &str, rel: &str, author: Option<&str>) -> Result<(), AIError> {
    let root = project_dir(settings, project_id)?;
    let normalized = normalize_rel(rel, false)?;
    check_writable_rel(&normalized)?;
    let target = resolve_target(&root, &normalized)?;
    if !target.exists() {
        return Err(AIError::new("Élément introuvable.", 404));
    }
    if STANDARD_DIRS.contains(&normalized.as_str()) {
        return Err(AIError::new("Les dossiers standards du projet ne peuvent pas être supprimés.", 403));
    }
    if target.is_dir() {
        fs::remove_dir_all(&target).map_err(|_| AIError::new("Suppression impossible.", 500))?;
    } else {
        fs::remove_file(&target).map_err(|_| AIError::new("Suppression impossible.", 500))?;
    }
    append_event(
        settings,
        project_id,
        "file.deleted",
        &format!("Supprimé : {normalized}"),
        None,
        author,
        Some(json!({"path": normalized})),
    );
    Ok(())
}

// --------------------------------------------------------------------------- historique

fn history_root(settings: &Settings, project_id: &str) -> Result<PathBuf, AIError> {
    Ok(project_dir(settings, project_id)?.join(HISTORY_DIR))
}

fn history_dir_for(history_root: &Path, normalized: &str) -> PathBuf {
    let hash = file_sha1(normalized);
    let short: String = hash.chars().take(20).collect();
    history_root.join(short)
}

fn list_history_files(directory: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    if let Ok(rd) = fs::read_dir(directory) {
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") && path.is_file() {
                files.push(path);
            }
        }
    }
    files
}

/// Enregistre une révision du contenu d'un fichier (historique par fichier, 40 révisions max).
pub fn record_revision(
    settings: &Settings,
    project_id: &str,
    normalized: &str,
    content: &str,
    author: Option<&str>,
    message: &str,
) -> Option<Value> {
    let root = history_root(settings, project_id).ok()?;
    let directory = history_dir_for(&root, normalized);
    fs::create_dir_all(&directory).ok()?;
    let now = chrono::Utc::now();
    let ts = now.format("%Y%m%dT%H%M%S").to_string();
    let micros = now.timestamp_subsec_micros();
    let uuid_hex = uuid::Uuid::new_v4().simple().to_string();
    let short: String = uuid_hex.chars().take(6).collect();
    let revision_id = format!("{ts}{micros:06}-{short}");
    let msg: String = message.chars().take(160).collect();
    let sha1 = file_sha1(content);
    let revision = json!({
        "id": revision_id,
        "path": normalized,
        "created_at": utcnow_iso(),
        "author": author,
        "message": msg,
        "size": content.len(),
        "sha1": sha1,
        "content": content,
    });
    let meta_path = directory.join(format!("{revision_id}.json"));
    write_json(&meta_path, &revision).ok()?;
    // Purge : conserve les dernières révisions de ce fichier.
    let mut files = list_history_files(&directory);
    files.sort();
    if files.len() > MAX_REVISIONS_PER_FILE {
        for old in &files[..files.len() - MAX_REVISIONS_PER_FILE] {
            let _ = fs::remove_file(old);
        }
    }
    let mut meta = revision;
    if let Some(obj) = meta.as_object_mut() {
        obj.remove("content");
    }
    Some(meta)
}

fn revision_meta(path: &Path) -> Option<Value> {
    let data = read_json(path)?;
    let obj = data.as_object()?;
    Some(json!({
        "id": path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
        "path": obj.get("path").cloned().unwrap_or(Value::Null),
        "created_at": obj.get("created_at").cloned().unwrap_or(Value::Null),
        "author": obj.get("author").cloned().unwrap_or(Value::Null),
        "message": obj.get("message").cloned().unwrap_or_else(|| json!("")),
        "size": obj.get("size").cloned().unwrap_or_else(|| json!(0)),
        "sha1": obj.get("sha1").cloned().unwrap_or_else(|| json!("")),
    }))
}

fn revision_files(settings: &Settings, project_id: &str, path_filter: Option<&str>) -> Result<Vec<PathBuf>, AIError> {
    let base = history_root(settings, project_id)?;
    let mut files: Vec<PathBuf> = Vec::new();
    if let Some(filter) = path_filter {
        let normalized = normalize_rel(filter, false)?;
        let directory = history_dir_for(&base, &normalized);
        if directory.is_dir() {
            files.extend(list_history_files(&directory));
        }
    } else if base.is_dir() {
        if let Ok(rd) = fs::read_dir(&base) {
            for entry in rd.flatten() {
                let dir = entry.path();
                if !dir.is_dir() {
                    continue;
                }
                files.extend(list_history_files(&dir));
            }
        }
    }
    files.sort_by(|a, b| {
        let an = a.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let bn = b.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        bn.cmp(&an)
    });
    Ok(files)
}

/// Liste les révisions (les plus récentes d'abord), éventuellement filtrées sur un fichier.
pub fn list_history(settings: &Settings, project_id: &str, path: Option<&str>, limit: usize) -> Result<Vec<Value>, AIError> {
    let path_filter = path.filter(|p| !p.is_empty());
    let limit = limit.clamp(1, 300);
    let mut items: Vec<Value> = Vec::new();
    for file in revision_files(settings, project_id, path_filter)? {
        if let Some(meta) = revision_meta(&file) {
            items.push(meta);
        }
        if items.len() >= limit {
            break;
        }
    }
    Ok(items)
}

fn find_revision(settings: &Settings, project_id: &str, revision_id: &str) -> Result<(PathBuf, Value), AIError> {
    if revision_id.is_empty() || !REVISION_ID_RE.is_match(revision_id) {
        return Err(AIError::new("Révision invalide.", 400));
    }
    let root = history_root(settings, project_id)?;
    if root.is_dir() {
        if let Ok(rd) = fs::read_dir(&root) {
            for entry in rd.flatten() {
                let dir = entry.path();
                if !dir.is_dir() {
                    continue;
                }
                let candidate = dir.join(format!("{revision_id}.json"));
                if candidate.is_file() {
                    if let Some(data) = read_json(&candidate) {
                        if data.get("content").map(|v| v.is_string()).unwrap_or(false) {
                            return Ok((candidate, data));
                        }
                    }
                }
            }
        }
    }
    Err(AIError::new("Révision introuvable.", 404))
}

/// Contenu complet d'une révision (métadonnées + `content`).
pub fn get_revision(settings: &Settings, project_id: &str, revision_id: &str) -> Result<Value, AIError> {
    let (_, data) = find_revision(settings, project_id, revision_id)?;
    Ok(data)
}

/// Restaure une révision dans le fichier correspondant (crée une nouvelle révision).
pub fn restore_revision(settings: &Settings, project_id: &str, revision_id: &str, author: Option<&str>) -> Result<Value, AIError> {
    let (_, data) = find_revision(settings, project_id, revision_id)?;
    let rel = data.get("path").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let content = data.get("content").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let result = write_file(
        settings,
        project_id,
        &rel,
        &content,
        author,
        Some(&format!("Restauration de la révision {revision_id}")),
    )?;
    append_event(
        settings,
        project_id,
        "file.restored",
        &format!("Révision restaurée : {rel}"),
        Some(revision_id),
        author,
        Some(json!({"path": rel, "revision": revision_id})),
    );
    Ok(result)
}

/// Différence unifiée entre une révision et le fichier actuel (ou une autre révision).
pub fn diff_revisions(settings: &Settings, project_id: &str, from_id: &str, to: &str) -> Result<Value, AIError> {
    let (_, old) = find_revision(settings, project_id, from_id)?;
    let rel = old.get("path").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let old_content = old.get("content").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let (new_content, new_label) = if to.is_empty() || to == "current" {
        let current = read_file(settings, project_id, &rel)?;
        (
            current.get("content").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            "actuel".to_string(),
        )
    } else {
        let (_, new) = find_revision(settings, project_id, to)?;
        (
            new.get("content").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            to.to_string(),
        )
    };
    let diff = unified_diff(
        &old_content,
        &new_content,
        &format!("{rel} @ {from_id}"),
        &format!("{rel} @ {new_label}"),
        3,
    );
    Ok(json!({
        "path": rel,
        "from": from_id,
        "to": if to.is_empty() { "current" } else { to },
        "diff": diff,
    }))
}

// --------------------------------------------------------------------------- diagnostics / formatage / outils Python

const PY_SYNTAX_SCRIPT: &str = r#"import ast, json, sys
src = sys.stdin.read()
try:
    ast.parse(src)
    print("[]")
except SyntaxError as e:
    print(json.dumps([{
        "source": "python", "code": "SyntaxError", "severity": "error",
        "message": (e.msg or "Erreur de syntaxe"),
        "line": e.lineno or 1, "column": max(1, e.offset or 1),
        "end_line": getattr(e, "end_lineno", None) or (e.lineno or 1),
        "end_column": max(1, getattr(e, "end_offset", None) or ((e.offset or 1) + 1)),
        "fixable": False,
    }]))
except (ValueError, MemoryError) as e:
    print(json.dumps([{
        "source": "python", "code": "SyntaxError", "severity": "error", "message": str(e),
        "line": 1, "column": 1, "end_line": 1, "end_column": 1, "fixable": False,
    }]))
"#;

fn dedupe_commands(cmds: Vec<Vec<String>>) -> Vec<Vec<String>> {
    let mut seen: HashSet<String> = HashSet::new();
    cmds.into_iter().filter(|c| seen.insert(c.join(" \u{1f}"))).collect()
}

fn python_candidates() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Ok(py) = std::env::var("NOVA_PYTHON") {
        let py = py.trim().to_string();
        if !py.is_empty() {
            out.push(py);
        }
    }
    for rel in [".venv/bin/python", "../.venv/bin/python"] {
        let path = Path::new(rel);
        if path.is_file() {
            if let Ok(abs) = path.canonicalize() {
                out.push(abs.to_string_lossy().to_string());
            }
        }
    }
    out.push("/opt/nova/venv/bin/python".to_string());
    out.push("python3".to_string());
    out.push("python".to_string());
    let mut seen: HashSet<String> = HashSet::new();
    out.retain(|c| seen.insert(c.clone()));
    out
}

fn ruff_commands() -> Vec<Vec<String>> {
    let mut cmds: Vec<Vec<String>> = Vec::new();
    if let Ok(bin) = std::env::var("NOVA_RUFF_BIN") {
        let bin = bin.trim().to_string();
        if !bin.is_empty() {
            cmds.push(vec![bin]);
        }
    }
    if let Ok(venv) = std::env::var("VIRTUAL_ENV") {
        let venv = venv.trim().trim_end_matches('/').to_string();
        if !venv.is_empty() {
            let ruff = format!("{venv}/bin/ruff");
            if Path::new(&ruff).is_file() {
                cmds.push(vec![ruff]);
            }
            let py = format!("{venv}/bin/python");
            if Path::new(&py).is_file() {
                cmds.push(vec![py, "-m".to_string(), "ruff".to_string()]);
            }
        }
    }
    for rel in [".venv/bin/ruff", "../.venv/bin/ruff", "../../.venv/bin/ruff"] {
        let path = Path::new(rel);
        if path.is_file() {
            if let Ok(abs) = path.canonicalize() {
                cmds.push(vec![abs.to_string_lossy().to_string()]);
            }
        }
    }
    for rel in [".venv/bin/python", "../.venv/bin/python"] {
        let path = Path::new(rel);
        if path.is_file() {
            if let Ok(abs) = path.canonicalize() {
                cmds.push(vec![abs.to_string_lossy().to_string(), "-m".to_string(), "ruff".to_string()]);
            }
        }
    }
    if let Ok(py) = std::env::var("NOVA_PYTHON") {
        let py = py.trim().to_string();
        if !py.is_empty() {
            cmds.push(vec![py, "-m".to_string(), "ruff".to_string()]);
        }
    }
    cmds.push(vec!["/opt/nova/venv/bin/python".to_string(), "-m".to_string(), "ruff".to_string()]);
    cmds.push(vec!["python3".to_string(), "-m".to_string(), "ruff".to_string()]);
    cmds.push(vec!["python".to_string(), "-m".to_string(), "ruff".to_string()]);
    cmds.push(vec!["ruff".to_string()]);
    dedupe_commands(cmds)
}

async fn run_tool(args: &[String], input: Option<&str>, timeout: f64) -> (i32, String, String) {
    let res = run_command(args, timeout, input, None).await;
    if res.timed_out {
        return (124, String::new(), "Analyse dépassée dans le temps.".to_string());
    }
    if res.returncode == 127 || res.returncode == 126 {
        return (127, String::new(), format!("Outil indisponible : {}", res.stderr.trim()));
    }
    (res.returncode, res.stdout, res.stderr)
}

/// Contrôle de syntaxe Python via `ast.parse` (repli quand Ruff est indisponible).
async fn syntax_diagnostics(code: &str) -> Vec<Value> {
    for py in python_candidates() {
        let args = vec![py, "-c".to_string(), PY_SYNTAX_SCRIPT.to_string()];
        let (rc, out, _err) = run_tool(&args, Some(code), RUFF_TIMEOUT).await;
        if rc == 0 {
            if let Ok(Value::Array(items)) = serde_json::from_str::<Value>(out.trim()) {
                return items;
            }
        }
        if rc == 124 {
            break;
        }
    }
    Vec::new()
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|v| v != 0.0).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(_) => true,
    }
}

fn as_i64_value(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn ruff_items_from_json(data: &Value) -> Vec<Value> {
    let mut items: Vec<Value> = Vec::new();
    let Some(entries) = data.as_array() else {
        return items;
    };
    let empty = serde_json::Map::new();
    for entry in entries.iter().take(200) {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let code_name = obj
            .get("code")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("lint")
            .to_string();
        let location = obj.get("location").and_then(|v| v.as_object()).unwrap_or(&empty);
        let end = obj.get("end_location").and_then(|v| v.as_object()).unwrap_or(&empty);
        let message: String = obj
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("Avertissement")
            .replace('`', "")
            .chars()
            .take(300)
            .collect();
        let severity = if code_name == "invalid-syntax"
            || code_name == "syntax-error"
            || code_name.starts_with("E9")
            || ["F821", "F822", "F823", "F811", "F406", "F701", "F702"].contains(&code_name.as_str())
        {
            "error"
        } else {
            "warning"
        };
        let row = as_i64_value(location.get("row")).unwrap_or(1);
        let column = as_i64_value(location.get("column")).unwrap_or(1);
        let end_row = as_i64_value(end.get("row")).unwrap_or(row);
        let end_column = as_i64_value(end.get("column")).unwrap_or(column + 1);
        items.push(json!({
            "source": "ruff",
            "code": code_name,
            "severity": severity,
            "message": message,
            "line": row,
            "column": column,
            "end_line": end_row,
            "end_column": end_column,
            "fixable": obj.get("fix").map(truthy).unwrap_or(false),
        }));
    }
    items
}

/// Diagnostics Python d'un fichier (Ruff si disponible, sinon contrôle de syntaxe `ast.parse`).
pub async fn diagnostics(settings: &Settings, project_id: &str, path: &str, code: Option<&str>) -> Result<Value, AIError> {
    let root = project_dir(settings, project_id)?;
    let normalized = normalize_rel(path, false)?;
    let target = resolve_target(&root, &normalized)?;
    if suffix_of(&normalized) != ".py" {
        return Ok(json!({"path": normalized, "diagnostics": [], "ok": true}));
    }
    let code_owned: String = match code {
        Some(value) => {
            validate_content_size(settings, value)?;
            value.to_string()
        }
        None => {
            if !target.is_file() {
                return Err(AIError::new("Fichier introuvable.", 404));
            }
            check_readable(&target, &normalized, &root)?;
            fs::read_to_string(&target).unwrap_or_default()
        }
    };
    let code_text: &str = code_owned.as_str();
    let mut items: Vec<Value> = Vec::new();
    let mut ruff_ok = false;
    for base in ruff_commands() {
        let mut args = base.clone();
        for part in ["check", "--no-cache", "--output-format", "json", "--stdin-filename"] {
            args.push(part.to_string());
        }
        args.push(normalized.clone());
        args.push("-".to_string());
        let (rc, out, _err) = run_tool(&args, Some(code_text), RUFF_TIMEOUT).await;
        if rc == 127 || rc == 126 {
            continue;
        }
        if (rc == 0 || rc == 1) && out.trim_start().starts_with('[') {
            if let Ok(data) = serde_json::from_str::<Value>(out.trim()) {
                if data.is_array() {
                    ruff_ok = true;
                    items = ruff_items_from_json(&data);
                    break;
                }
            }
        }
        if rc == 124 {
            break;
        }
    }
    if items.is_empty() {
        items = syntax_diagnostics(code_text).await;
    }
    let ok = !items
        .iter()
        .any(|d| d.get("severity").and_then(|v| v.as_str()) == Some("error"));
    Ok(json!({"path": normalized, "diagnostics": items, "ok": ok, "ruff": ruff_ok}))
}

/// Formatage Python via Ruff (refuse les erreurs de syntaxe avec un code 422).
pub async fn format_code(settings: &Settings, project_id: &str, path: &str, code: &str) -> Result<Value, AIError> {
    let _root = project_dir(settings, project_id)?;
    let normalized = normalize_rel(path, false)?;
    if !normalized.ends_with(".py") {
        return Err(AIError::new("Le formatage Python ne s'applique qu'aux fichiers .py.", 415));
    }
    validate_content_size(settings, code)?;
    let syntax = syntax_diagnostics(code).await;
    if let Some(first) = syntax.first() {
        let line = first.get("line").and_then(|v| v.as_i64()).unwrap_or(1);
        let message = first.get("message").and_then(|v| v.as_str()).unwrap_or("Erreur de syntaxe");
        return Err(AIError::new(
            format!("Formatage impossible : erreur de syntaxe ligne {line} ({message})."),
            422,
        ));
    }
    let mut last_detail: Option<String> = None;
    for base in ruff_commands() {
        let mut args = base.clone();
        for part in ["format", "--no-cache", "--stdin-filename"] {
            args.push(part.to_string());
        }
        args.push(normalized.clone());
        args.push("-".to_string());
        let res = run_command(&args, RUFF_TIMEOUT, Some(code), None).await;
        if res.returncode == 0 && !res.timed_out {
            let out = res.stdout;
            let changed = out != code;
            return Ok(json!({"path": normalized, "content": out, "changed": changed}));
        }
        if res.returncode == 127 || res.returncode == 126 {
            continue;
        }
        let text = if !res.stderr.trim().is_empty() { res.stderr } else { res.stdout };
        let first_line = text
            .lines()
            .map(|l| l.trim())
            .find(|l| !l.is_empty())
            .map(|l| l.chars().take(200).collect::<String>());
        // Environnement Python sans Ruff : essayer le candidat suivant.
        if text.contains("No module named") || text.contains("module named ruff") {
            continue;
        }
        if let Some(line) = first_line {
            last_detail = Some(line);
        }
        // Ruff a réellement échoué (erreur de formatage) : on s'arrête comme le Python.
        break;
    }
    let detail = last_detail.unwrap_or_else(|| "outil Ruff indisponible.".to_string());
    Err(AIError::new(format!("Formatage impossible : {detail}"), 422))
}

