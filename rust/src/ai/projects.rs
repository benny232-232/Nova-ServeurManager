//! Gestion des projets NOVA AI Studio : création, import/export, Git, événements.
use crate::ai::errors::AIError;
use crate::ai::paths;
use crate::ai::templates::NOVA_FILES;
use crate::config::Settings;
use serde_json::{json, Map, Value};
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

pub const NAME_MAX: usize = 60;
const GIT_MAX_OUTPUT: usize = 60_000;
const EXPORT_EXCLUDE_TOP: [&str; 7] = [".venv", ".git", ".history", "__pycache__", ".pytest_cache", ".mypy_cache", ".ruff_cache"];

fn truncate_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn find_in_path(binary: &str) -> Option<PathBuf> {
    if binary.contains('/') {
        let path = PathBuf::from(binary);
        return if path.is_file() { Some(path) } else { None };
    }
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

// --------------------------------------------------------------------------- helpers
fn project_paths(base: &Path) {
    for sub in ["data", "models", "results", "logs", "docs", "src"] {
        let _ = fs::create_dir_all(base.join(sub));
    }
}

pub fn append_event(
    settings: &Settings,
    project_id: &str,
    event_type: &str,
    title: &str,
    detail: Option<&str>,
    username: Option<&str>,
    data: Option<Value>,
) -> Value {
    let event = json!({
        "ts": paths::utcnow_iso(),
        "type": event_type,
        "title": truncate_chars(title, 200),
        "detail": truncate_chars(detail.unwrap_or(""), 1000),
        "username": username,
        "data": match data { Some(Value::Null) | None => json!({}), Some(v) => v },
    });
    if let Ok(root) = paths::project_dir(settings, project_id) {
        let logs_dir = root.join("logs");
        let _ = fs::create_dir_all(&logs_dir);
        if let Ok(mut handle) = fs::OpenOptions::new().create(true).append(true).open(logs_dir.join("ai-events.jsonl")) {
            let line = serde_json::to_string(&event).unwrap_or_else(|_| "{}".to_string());
            let _ = writeln!(handle, "{line}");
        }
    }
    event
}

pub fn read_events(settings: &Settings, project_id: &str, limit: usize) -> Result<Vec<Value>, AIError> {
    let root = paths::project_dir(settings, project_id)?;
    let path = root.join("logs").join("ai-events.jsonl");
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(Vec::new());
    };
    let mut events: Vec<Value> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(item) = serde_json::from_str::<Value>(line) {
            if item.is_object() {
                events.push(item);
            }
        }
    }
    let limit = limit.clamp(1, 1000);
    if events.len() > limit {
        events.drain(0..events.len() - limit);
    }
    events.reverse();
    Ok(events)
}

// --------------------------------------------------------------------------- Git
pub fn git_available() -> bool {
    find_in_path("git").is_some()
}

fn git_env(project_path: &Path) -> HashMap<String, String> {
    let mut env: HashMap<String, String> = HashMap::new();
    env.insert("PATH".into(), "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".into());
    env.insert("HOME".into(), project_path.to_string_lossy().to_string());
    env.insert("LANG".into(), "C.UTF-8".into());
    env.insert("LC_ALL".into(), "C.UTF-8".into());
    env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
    env.insert("GIT_AUTHOR_NAME".into(), "NOVA AI Studio".into());
    env.insert("GIT_AUTHOR_EMAIL".into(), "ai@nova.local".into());
    env.insert("GIT_COMMITTER_NAME".into(), "NOVA AI Studio".into());
    env.insert("GIT_COMMITTER_EMAIL".into(), "ai@nova.local".into());
    env
}

pub async fn git_run(project_path: &Path, args: &[String], timeout: f64) -> (i32, String, String) {
    let Some(binary) = find_in_path("git") else {
        return (127, String::new(), "git n'est pas installé sur ce serveur.".into());
    };
    let mut cmd = tokio::process::Command::new(binary);
    cmd.arg("-c").arg("core.quotepath=false");
    for arg in args {
        cmd.arg(arg);
    }
    cmd.current_dir(project_path)
        .env_clear()
        .envs(git_env(project_path))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    match tokio::time::timeout(Duration::from_secs_f64(timeout.max(0.001)), cmd.output()).await {
        Ok(Ok(output)) => (
            output.status.code().unwrap_or(1),
            truncate_chars(&String::from_utf8_lossy(&output.stdout), GIT_MAX_OUTPUT),
            truncate_chars(&String::from_utf8_lossy(&output.stderr), GIT_MAX_OUTPUT),
        ),
        Ok(Err(err)) => (127, String::new(), format!("Impossible de lancer git : {err}")),
        Err(_) => (124, String::new(), "git a dépassé le délai autorisé.".into()),
    }
}

fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Initialise un dépôt Git local et crée le premier commit si possible.
pub async fn git_init(project_path: &Path, message: &str) -> bool {
    if !git_available() {
        return false;
    }
    let (rc, _, _) = git_run(project_path, &svec(&["rev-parse", "--is-inside-work-tree"]), 20.0).await;
    if rc == 0 {
        return true;
    }
    let (rc, _, _) = git_run(project_path, &svec(&["init", "-q"]), 20.0).await;
    if rc != 0 {
        return false;
    }
    // Éléments internes exclus de Git (journal d'activité, historique de révisions, environnements).
    let exclude_file = project_path.join(".git").join("info").join("exclude");
    if let Some(parent) = exclude_file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let existing = fs::read_to_string(&exclude_file).unwrap_or_default();
    let patterns = ["logs/", ".history/", ".venv/", "__pycache__/", "*.pyc", ".ruff_cache/", ".pytest_cache/"];
    let lines: Vec<&str> = existing.lines().collect();
    let missing: Vec<&str> = patterns.iter().copied().filter(|p| !lines.contains(p)).collect();
    if !missing.is_empty() {
        let mut content = existing.trim_end_matches('\n').to_string();
        if !existing.trim().is_empty() {
            content.push('\n');
        }
        content.push_str(&missing.join("\n"));
        content.push('\n');
        let _ = fs::write(&exclude_file, content);
    }
    git_run(project_path, &svec(&["config", "user.name", "NOVA AI Studio"]), 20.0).await;
    git_run(project_path, &svec(&["config", "user.email", "ai@nova.local"]), 20.0).await;
    git_run(project_path, &svec(&["add", "-A"]), 20.0).await;
    git_run(project_path, &svec(&["commit", "-q", "-m", message]), 20.0).await;
    true
}

pub async fn git_status(settings: &Settings, project_id: &str) -> Result<Value, AIError> {
    let root = paths::project_dir(settings, project_id)?;
    if !root.join(".git").exists() {
        return Ok(json!({
            "available": git_available(),
            "initialized": false,
            "branch": Value::Null,
            "clean": true,
            "changes": [],
            "last_commit": Value::Null,
        }));
    }
    let (rc, out, err) = git_run(&root, &svec(&["status", "--porcelain=v1", "-b"]), 20.0).await;
    if rc != 0 {
        let message = if err.trim().is_empty() { "État Git indisponible.".to_string() } else { err.trim().to_string() };
        return Ok(json!({
            "available": true,
            "initialized": true,
            "branch": Value::Null,
            "clean": true,
            "changes": [],
            "error": message,
        }));
    }
    let mut branch: Option<String> = None;
    let mut changes: Vec<Value> = Vec::new();
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            let head = rest.trim();
            let head = head.split("...").next().unwrap_or("").trim();
            let mut parsed = if let Some(rest) = head.strip_prefix("No commits yet on ") {
                rest.trim().to_string()
            } else if let Some(rest) = head.strip_prefix("Initial commit on ") {
                rest.trim().to_string()
            } else {
                head.split_whitespace().next().unwrap_or("").to_string()
            };
            if parsed.starts_with("No commits yet on") {
                parsed = parsed["No commits yet on".len()..].trim().to_string();
            }
            branch = if parsed.is_empty() { None } else { Some(parsed) };
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        if chars.len() >= 4 {
            let status: String = chars[..2].iter().collect();
            let path: String = chars[3..].iter().collect::<String>().trim().to_string();
            changes.push(json!({ "status": status, "path": path }));
        }
    }
    let mut last: Value = Value::Null;
    let (lrc, lout, _) = git_run(&root, &svec(&["log", "-1", "--pretty=format:%h%x1f%ad%x1f%s", "--date=iso"]), 20.0).await;
    if lrc == 0 && !lout.trim().is_empty() {
        let parts: Vec<&str> = lout.trim().split('\u{1f}').collect();
        if parts.len() == 3 {
            last = json!({ "hash": parts[0], "date": parts[1], "subject": parts[2] });
        }
    }
    let mut shown = changes;
    if shown.len() > 200 {
        shown.truncate(200);
    }
    Ok(json!({
        "available": true,
        "initialized": true,
        "branch": branch,
        "clean": shown.is_empty(),
        "changes": shown,
        "last_commit": last,
    }))
}

pub async fn git_commit(settings: &Settings, project_id: &str, message: &str, username: Option<&str>) -> Result<Value, AIError> {
    let root = paths::project_dir(settings, project_id)?;
    if !git_available() {
        return Err(AIError::new("Git n'est pas installé sur ce serveur.", 400));
    }
    if !root.join(".git").exists() {
        git_init(&root, "Initialisation du projet").await;
    }
    let trimmed = message.trim();
    let clean_msg = if trimmed.is_empty() {
        "Mise à jour du projet".to_string()
    } else {
        truncate_chars(trimmed, 200)
    };
    git_run(&root, &svec(&["config", "user.name", "NOVA AI Studio"]), 20.0).await;
    git_run(&root, &svec(&["config", "user.email", "ai@nova.local"]), 20.0).await;
    git_run(&root, &svec(&["add", "-A"]), 20.0).await;
    let msg_arg: &str = clean_msg.as_str();
    let (rc, out, err) = git_run(&root, &svec(&["commit", "-q", "-m", msg_arg]), 20.0).await;
    if rc != 0 {
        let combined = format!("{out}\n{err}").to_lowercase();
        if combined.contains("nothing to commit") || combined.contains("rien à valider") {
            return Err(AIError::new("Aucune modification à valider depuis le dernier commit.", 400));
        }
        let detail = if err.trim().is_empty() { out.trim().to_string() } else { err.trim().to_string() };
        return Err(AIError::new(format!("Échec du commit Git : {}", truncate_chars(&detail, 300)), 400));
    }
    let (_, log_out, _) =
        git_run(&root, &svec(&["log", "-1", "--pretty=format:%H%x1f%h%x1f%an%x1f%ad%x1f%s", "--date=iso"]), 20.0).await;
    let parts: Vec<&str> = log_out.trim().split('\u{1f}').collect();
    let get = |index: usize, default: &str| parts.get(index).copied().unwrap_or(default).to_string();
    let commit = json!({
        "hash": get(0, ""),
        "short": get(1, ""),
        "author": get(2, ""),
        "date": get(3, ""),
        "subject": if parts.len() > 4 { parts[4].to_string() } else { clean_msg.clone() },
    });
    let short = commit.get("short").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let author = commit.get("author").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let hash = commit.get("hash").and_then(|v| v.as_str()).unwrap_or("").to_string();
    append_event(
        settings,
        project_id,
        "git.commit",
        &format!("Commit Git : {clean_msg}"),
        Some(&format!("{short} par {author}")),
        username,
        Some(json!({ "hash": hash })),
    );
    Ok(commit)
}

pub async fn git_log(settings: &Settings, project_id: &str, limit: usize) -> Result<Vec<Value>, AIError> {
    let root = paths::project_dir(settings, project_id)?;
    let limit = limit.clamp(1, 100);
    if !root.join(".git").exists() {
        return Ok(Vec::new());
    }
    let n_arg = format!("-n{limit}");
    let (rc, out, _) = git_run(
        &root,
        &svec(&["log", &n_arg, "--pretty=format:%H%x1f%h%x1f%an%x1f%ad%x1f%s%x1e", "--date=iso"]),
        20.0,
    )
    .await;
    if rc != 0 {
        return Ok(Vec::new());
    }
    let mut commits: Vec<Value> = Vec::new();
    for chunk in out.split('\u{1e}') {
        let chunk = chunk.trim();
        if chunk.is_empty() {
            continue;
        }
        let parts: Vec<&str> = chunk.split('\u{1f}').collect();
        if parts.len() < 5 {
            continue;
        }
        commits.push(json!({
            "hash": parts[0],
            "short": parts[1],
            "author": parts[2],
            "date": parts[3],
            "subject": parts[4],
        }));
    }
    Ok(commits)
}

pub async fn git_diff(settings: &Settings, project_id: &str) -> Result<Value, AIError> {
    let root = paths::project_dir(settings, project_id)?;
    if !root.join(".git").exists() {
        return Ok(json!({ "available": false, "stat": "", "patch": "" }));
    }
    let (_, stat_out, _) = git_run(&root, &svec(&["diff", "--stat"]), 20.0).await;
    let (_, patch_out, _) = git_run(&root, &svec(&["diff", "--no-color"]), 20.0).await;
    Ok(json!({
        "available": true,
        "stat": truncate_chars(stat_out.trim(), 8000),
        "patch": truncate_chars(&patch_out, 80_000),
    }))
}

// --------------------------------------------------------------------------- métadonnées
fn meta_path(settings: &Settings, project_id: &str) -> Result<PathBuf, AIError> {
    Ok(paths::project_dir(settings, project_id)?.join("project.json"))
}

pub fn load_meta(settings: &Settings, project_id: &str) -> Result<Value, AIError> {
    let root = paths::project_dir(settings, project_id)?;
    match paths::read_json(&root.join("project.json")) {
        Some(meta) if meta.is_object() => Ok(meta),
        _ => Err(AIError::new("Métadonnées du projet illisibles.", 500)),
    }
}

pub fn save_meta(settings: &Settings, project_id: &str, meta: &Value) -> Result<Value, AIError> {
    let mut updated = meta.clone();
    if let Some(obj) = updated.as_object_mut() {
        obj.insert("updated_at".into(), json!(paths::utcnow_iso()));
    }
    let path = meta_path(settings, project_id)?;
    paths::write_json(&path, &updated)?;
    Ok(updated)
}

fn unique_project_id(settings: &Settings, name: &str) -> String {
    let base = paths::slugify(name, "projet", 32);
    let root = paths::projects_root(settings);
    let mut candidate = base.clone();
    let mut index = 2;
    while root.join(&candidate).exists() {
        let prefix: String = base.chars().take(28).collect();
        candidate = format!("{prefix}-{index}");
        index += 1;
    }
    candidate
}

fn validate_project_name(name: &str) -> Result<String, AIError> {
    let clean = name.trim();
    if clean.is_empty() {
        return Err(AIError::new("Le nom du projet est requis.", 400));
    }
    if clean.chars().count() > NAME_MAX {
        return Err(AIError::new(
            format!("Le nom du projet ne doit pas dépasser {NAME_MAX} caractères."),
            400,
        ));
    }
    if clean.chars().any(|ch| "/\\\0<>:\"|?*".contains(ch)) {
        return Err(AIError::new("Le nom du projet contient des caractères interdits.", 400));
    }
    Ok(clean.to_string())
}

fn project_stats(root: &Path) -> Value {
    let data_dir = root.join("data");
    let models_dir = root.join("models");
    let runs_dir = root.join("results").join("runs");
    let datasets = if data_dir.is_dir() {
        fs::read_dir(&data_dir)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.file_name().to_string_lossy().ends_with(".dataset.json"))
                    .count()
            })
            .unwrap_or(0)
    } else {
        0
    };
    let models = if models_dir.is_dir() {
        fs::read_dir(&models_dir)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| {
                        let name = e.file_name().to_string_lossy().to_string();
                        name.ends_with(".json") && !name.starts_with('.')
                    })
                    .count()
            })
            .unwrap_or(0)
    } else {
        0
    };
    let runs = if runs_dir.is_dir() {
        fs::read_dir(&runs_dir)
            .map(|rd| rd.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".json")).count())
            .unwrap_or(0)
    } else {
        0
    };
    let mut src_files = 0usize;
    fn count_py(dir: &Path, root: &Path, top: bool, count: &mut usize) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                if paths::is_internal_top(&name) {
                    continue;
                }
                count_py(&entry.path(), root, false, count);
            } else if ft.is_file() && name.ends_with(".py") {
                let rel = entry.path();
                let rel = rel.strip_prefix(root).unwrap_or(&rel);
                if !rel.components().any(|c| paths::is_internal_top(&c.as_os_str().to_string_lossy())) {
                    *count += 1;
                }
            }
        }
        let _ = top;
    }
    count_py(root, root, true, &mut src_files);
    let size_bytes = paths::dir_size_bytes(root, &paths::INTERNAL_TOP_DIRS, 20000);
    json!({
        "datasets_count": datasets,
        "models_count": models,
        "runs_count": runs,
        "python_files": src_files,
        "size_bytes": size_bytes,
    })
}

fn summarize(meta: &Value, root: &Path) -> Value {
    let stats = project_stats(root);
    let get = |key: &str| meta.get(key).cloned().unwrap_or(Value::Null);
    json!({
        "id": get("id"),
        "name": get("name"),
        "slug": meta.get("slug").cloned().unwrap_or_else(|| get("id")),
        "description": meta.get("description").cloned().unwrap_or_else(|| json!("")),
        "created_at": get("created_at"),
        "updated_at": get("updated_at"),
        "created_by": get("created_by"),
        "archived": meta.get("archived").and_then(|v| v.as_bool()).unwrap_or(false),
        "default": meta.get("default").and_then(|v| v.as_bool()).unwrap_or(false),
        "template": meta.get("template").cloned().unwrap_or_else(|| json!("blank")),
        "git": root.join(".git").exists(),
        "datasets_count": stats.get("datasets_count").cloned().unwrap_or(json!(0)),
        "models_count": stats.get("models_count").cloned().unwrap_or(json!(0)),
        "runs_count": stats.get("runs_count").cloned().unwrap_or(json!(0)),
        "python_files": stats.get("python_files").cloned().unwrap_or(json!(0)),
        "size_bytes": stats.get("size_bytes").cloned().unwrap_or(json!(0)),
    })
}

pub fn list_projects(settings: &Settings, include_archived: bool) -> Vec<Value> {
    let mut items: Vec<Value> = Vec::new();
    let root = paths::projects_root(settings);
    let Ok(entries) = fs::read_dir(&root) else {
        return items;
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && !p.file_name().map(|n| n.to_string_lossy().starts_with('.')).unwrap_or(false))
        .collect();
    dirs.sort();
    for entry in dirs {
        let Some(meta) = paths::read_json(&entry.join("project.json")) else { continue };
        if !meta.is_object() {
            continue;
        }
        if meta.get("archived").and_then(|v| v.as_bool()).unwrap_or(false) && !include_archived {
            continue;
        }
        items.push(summarize(&meta, &entry));
    }
    items.sort_by_key(|m| {
        let is_default = m.get("default").and_then(|v| v.as_bool()).unwrap_or(false);
        let archived = m.get("archived").and_then(|v| v.as_bool()).unwrap_or(false);
        let updated = m.get("updated_at").and_then(|v| v.as_str()).unwrap_or("").to_string();
        (if is_default { 0 } else { 1 }, if archived { 1 } else { 0 }, Reverse(updated))
    });
    items
}

pub fn get_project(settings: &Settings, project_id: &str) -> Result<Value, AIError> {
    let meta = load_meta(settings, project_id)?;
    let root = paths::project_dir(settings, project_id)?;
    Ok(summarize(&meta, &root))
}

fn copy_template(template: &str, target: &Path) -> Result<(), AIError> {
    if template == "nova" {
        for (rel, bytes) in NOVA_FILES {
            let dest = target.join(rel);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&dest, bytes)?;
        }
    } else {
        fs::write(
            target.join("main.py"),
            "\"\"\"Projet NOVA AI Studio.\"\"\"\n\n\ndef main() -> None:\n    print(\"Bonjour depuis NOVA AI Studio !\")\n\n\nif __name__ == \"__main__\":\n    main()\n",
        )?;
        fs::write(target.join("requirements.txt"), "numpy>=1.26\n")?;
        fs::write(
            target.join("README.md"),
            "# Projet NOVA AI Studio\n\nDécrivez ici l'objectif de votre expérience.\n",
        )?;
        fs::write(target.join(".gitignore"), ".venv/\n__pycache__/\n*.pyc\n.history/\nlogs/\n")?;
    }
    Ok(())
}

fn touch_gitkeep(root: &Path) {
    for sub in ["data", "models", "results", "logs", "docs"] {
        let dir = root.join(sub);
        let _ = fs::create_dir_all(&dir);
        let empty = fs::read_dir(&dir).map(|mut rd| rd.next().is_none()).unwrap_or(true);
        if empty {
            let _ = fs::write(dir.join(".gitkeep"), "");
        }
    }
}

fn seed_template_datasets(settings: &Settings, project_id: &str, root: &Path) {
    let samples = [
        ("xor.csv", "XOR", "4 exemples : deux entrées numériques x1, x2 et la cible y (0 ou 1)."),
        ("points.csv", "Régression points", "Points (x, y) pour l'apprentissage de la régression."),
        ("phrases.csv", "Phrases", "Petites phrases étiquetées (texte, catégorie) pour le traitement du langage."),
    ];
    let data_dir = root.join("data");
    for (filename, name, description) in samples {
        let path = data_dir.join(filename);
        if !path.is_file() {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else { continue };
        let _ = crate::ai::datasets::import_dataset(
            settings,
            project_id,
            filename,
            &bytes,
            Some(name),
            description,
            Some("système"),
        );
    }
}

fn create_project_sync(
    settings: &Settings,
    name: &str,
    description: &str,
    template: &str,
    created_by: Option<&str>,
    default: bool,
    project_id: Option<&str>,
) -> Result<Value, AIError> {
    let clean_name = validate_project_name(name)?;
    let desc = truncate_chars(description.trim(), 300);
    if template != "nova" && template != "blank" {
        return Err(AIError::new("Modèle de projet inconnu (nova ou blank).", 400));
    }
    let pid = match project_id {
        Some(pid) => pid.to_string(),
        None => unique_project_id(settings, &clean_name),
    };
    let root = paths::projects_root(settings).join(&pid);
    fs::create_dir(&root)?;
    project_paths(&root);
    copy_template(template, &root)?;
    touch_gitkeep(&root);
    if template == "nova" {
        seed_template_datasets(settings, &pid, &root);
    }
    let now = paths::utcnow_iso();
    let meta = json!({
        "id": pid,
        "name": clean_name,
        "slug": pid,
        "description": desc,
        "created_at": now,
        "updated_at": now,
        "created_by": created_by,
        "archived": false,
        "default": default,
        "template": template,
        "format": "nova-ai-project",
        "version": 1,
    });
    paths::write_json(&root.join("project.json"), &meta)?;
    append_event(
        settings,
        &pid,
        "project.created",
        &format!("Projet « {clean_name} » créé"),
        Some(if template == "nova" { "Modèle NOVA" } else { "Projet vierge" }),
        created_by,
        None,
    );
    Ok(summarize(&meta, &root))
}

pub async fn create_project(
    settings: &Settings,
    name: &str,
    description: &str,
    template: &str,
    created_by: Option<&str>,
) -> Result<Value, AIError> {
    let summary = create_project_sync(settings, name, description, template, created_by, false, None)?;
    let id = summary.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let pname = summary.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let root = paths::project_dir(settings, &id)?;
    git_init(&root, &format!("Initialisation du projet {pname}")).await;
    get_project(settings, &id)
}

/// Crée le projet « NOVA » au premier démarrage si aucun projet n'existe.
pub async fn ensure_default_project(settings: &Settings) -> Result<Option<Value>, AIError> {
    if !settings.ai_enabled || !settings.ai_seed_default_project {
        return Ok(None);
    }
    let root = paths::projects_root(settings);
    let existing = fs::read_dir(&root)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .any(|p| p.is_dir() && p.join("project.json").is_file())
        })
        .unwrap_or(false);
    if existing {
        return Ok(None);
    }
    let summary = create_project(
        settings,
        "NOVA",
        "Projet personnel d'intelligence artificielle : neurone artificiel, apprentissage, réseau de neurones.",
        "nova",
        Some("système"),
    )
    .await?;
    let id = summary.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut meta = load_meta(settings, &id)?;
    if let Some(obj) = meta.as_object_mut() {
        obj.insert("default".into(), json!(true));
    }
    save_meta(settings, &id, &meta)?;
    Ok(Some(get_project(settings, &id)?))
}

pub async fn update_project(
    settings: &Settings,
    project_id: &str,
    name: Option<&str>,
    description: Option<&str>,
) -> Result<Value, AIError> {
    let mut meta = load_meta(settings, project_id)?;
    if let Some(obj) = meta.as_object_mut() {
        if let Some(new_name) = name {
            obj.insert("name".into(), json!(validate_project_name(new_name)?));
        }
        if let Some(new_desc) = description {
            obj.insert("description".into(), json!(truncate_chars(new_desc.trim(), 300)));
        }
    }
    save_meta(settings, project_id, &meta)?;
    append_event(settings, project_id, "project.updated", "Informations du projet modifiées", None, None, None);
    get_project(settings, project_id)
}

pub async fn duplicate_project(settings: &Settings, project_id: &str, created_by: Option<&str>) -> Result<Value, AIError> {
    let meta = load_meta(settings, project_id)?;
    let original_name = meta.get("name").and_then(|v| v.as_str()).unwrap_or(project_id);
    let base_name = truncate_chars(&format!("Copie de {original_name}"), NAME_MAX);
    let new_id = unique_project_id(settings, &base_name);
    let src = paths::project_dir(settings, project_id)?;
    let dst = paths::projects_root(settings).join(&new_id);
    paths::copy_project_tree(&src, &dst).map_err(|e| AIError::new(format!("Copie du projet impossible : {e}"), 500))?;
    let now = paths::utcnow_iso();
    let mut new_meta = Map::new();
    if let Some(obj) = meta.as_object() {
        for (key, value) in obj {
            if !["id", "slug", "name", "default", "created_at", "updated_at", "created_by", "archived"].contains(&key.as_str()) {
                new_meta.insert(key.clone(), value.clone());
            }
        }
    }
    new_meta.insert("id".into(), json!(new_id));
    new_meta.insert("slug".into(), json!(new_id));
    new_meta.insert("name".into(), json!(base_name));
    new_meta.insert("description".into(), meta.get("description").cloned().unwrap_or_else(|| json!("")));
    new_meta.insert("created_at".into(), json!(now));
    new_meta.insert("updated_at".into(), json!(now));
    new_meta.insert("created_by".into(), json!(created_by));
    new_meta.insert("archived".into(), json!(false));
    new_meta.insert("default".into(), json!(false));
    let new_meta = Value::Object(new_meta);
    paths::write_json(&dst.join("project.json"), &new_meta)?;
    touch_gitkeep(&dst);
    append_event(
        settings,
        &new_id,
        "project.duplicated",
        &format!("Projet dupliqué depuis « {original_name} »"),
        None,
        created_by,
        None,
    );
    git_init(&dst, &format!("Copie du projet {original_name}")).await;
    get_project(settings, &new_id)
}

fn ensure_not_busy(project_id: &str, action: &str) -> Result<(), AIError> {
    if crate::ai::runner::runner().has_running(project_id) {
        return Err(AIError::new(
            format!("Impossible de {action} le projet : un script est en cours d'exécution. Arrêtez-le d'abord."),
            409,
        ));
    }
    let training_busy = crate::ai::training::manager()
        .active_runs_summary()
        .iter()
        .any(|r| r.get("project_id").and_then(|v| v.as_str()) == Some(project_id));
    if training_busy {
        return Err(AIError::new(
            format!("Impossible de {action} le projet : un entraînement est en cours. Arrêtez-le d'abord."),
            409,
        ));
    }
    Ok(())
}

pub async fn set_archived(settings: &Settings, project_id: &str, archived: bool, username: Option<&str>) -> Result<Value, AIError> {
    let mut meta = load_meta(settings, project_id)?;
    if archived {
        ensure_not_busy(project_id, "archiver")?;
    }
    if let Some(obj) = meta.as_object_mut() {
        obj.insert("archived".into(), json!(archived));
    }
    save_meta(settings, project_id, &meta)?;
    append_event(
        settings,
        project_id,
        if archived { "project.archived" } else { "project.unarchived" },
        if archived { "Projet archivé" } else { "Projet restauré" },
        None,
        username,
        None,
    );
    get_project(settings, project_id)
}

pub async fn delete_project(settings: &Settings, project_id: &str, username: Option<&str>) -> Result<(), AIError> {
    let meta = load_meta(settings, project_id)?;
    if meta.get("default").and_then(|v| v.as_bool()).unwrap_or(false) {
        return Err(AIError::new(
            "Le projet par défaut NOVA ne peut pas être supprimé. Vous pouvez le dupliquer ou l'archiver.",
            400,
        ));
    }
    ensure_not_busy(project_id, "supprimer")?;
    let root = paths::project_dir(settings, project_id)?;
    fs::remove_dir_all(&root).map_err(|e| AIError::new(format!("Suppression du projet impossible : {e}"), 500))?;
    let _ = username;
    Ok(())
}

// --------------------------------------------------------------------------- export / import
fn export_walk(
    zf: &mut zip::ZipWriter<Cursor<Vec<u8>>>,
    root: &Path,
    current: &Path,
    meta: &Value,
    total: &mut u64,
    max_total: u64,
) -> Result<(), AIError> {
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let rel_dir = current.strip_prefix(root).unwrap_or(Path::new(""));
    let is_root = rel_dir.as_os_str().is_empty();
    let entries = fs::read_dir(current).map_err(|e| AIError::new(format!("Lecture du projet impossible : {e}"), 500))?;
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if ft.is_dir() {
            if is_root {
                if EXPORT_EXCLUDE_TOP.contains(&name.as_str()) {
                    continue;
                }
            } else if paths::is_internal_any(&name) {
                continue;
            }
            dirs.push(entry.path());
        } else if ft.is_file() {
            files.push((name, entry.path()));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let in_pycache = rel_dir
        .components()
        .any(|c| c.as_os_str().to_string_lossy() == "__pycache__");
    for (name, path) in files {
        if in_pycache {
            continue;
        }
        let payload: Vec<u8> = if is_root && name == "project.json" {
            serde_json::to_vec_pretty(meta).map_err(|e| AIError::new(format!("Erreur d'archive : {e}"), 500))?
        } else {
            match fs::read(&path) {
                Ok(bytes) => bytes,
                Err(_) => continue,
            }
        };
        *total += payload.len() as u64;
        if *total > max_total {
            return Err(AIError::new("Projet trop volumineux pour l'export (300 Mio maximum).", 413));
        }
        let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        zf.start_file(rel, options)
            .map_err(|e| AIError::new(format!("Erreur d'archive : {e}"), 500))?;
        zf.write_all(&payload).map_err(|e| AIError::new(format!("Erreur d'archive : {e}"), 500))?;
    }
    dirs.sort();
    for dir in dirs {
        export_walk(zf, root, &dir, meta, total, max_total)?;
    }
    Ok(())
}

pub async fn export_project(settings: &Settings, project_id: &str) -> Result<(Vec<u8>, String), AIError> {
    ensure_not_busy(project_id, "exporter")?;
    let root = paths::project_dir(settings, project_id)?;
    let meta = load_meta(settings, project_id)?;
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut total: u64 = 0;
    let max_total: u64 = 300 * 1024 * 1024;
    export_walk(&mut writer, &root, &root, &meta, &mut total, max_total)?;
    let cursor = writer
        .finish()
        .map_err(|e| AIError::new(format!("Erreur d'archive : {e}"), 500))?;
    let filename = format!(
        "{}-{}.novaproject.zip",
        paths::slugify(meta.get("name").and_then(|v| v.as_str()).unwrap_or(project_id), "projet", 48),
        paths::compact_ts()
    );
    Ok((cursor.into_inner(), filename))
}

pub async fn import_project(settings: &Settings, data: &[u8], filename: &str, created_by: Option<&str>) -> Result<Value, AIError> {
    let max_total = (settings.ai_project_import_max_mb as u64) * 1024 * 1024;
    if data.is_empty() {
        return Err(AIError::new("Fichier vide.", 400));
    }
    if data.len() as u64 > max_total {
        return Err(AIError::new(
            format!("Archive trop volumineuse ({} Mio maximum).", settings.ai_project_import_max_mb),
            413,
        ));
    }
    let bad_zip = || AIError::new("Archive invalide : fichier ZIP attendu (.novaproject.zip).", 400);
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(|_| bad_zip())?;
    let count = archive.len();
    if count > 5000 {
        return Err(AIError::new("Archive refusée : trop de fichiers (5000 maximum).", 400));
    }
    let mut total: u64 = 0;
    let mut names: Vec<String> = Vec::new();
    for index in 0..count {
        let file = archive.by_index(index).map_err(|_| bad_zip())?;
        let name = file.name().to_string();
        if name.starts_with('/') || name.contains('\\') || name.contains('\0') {
            return Err(AIError::new("Archive refusée : chemin invalide.", 400));
        }
        if name.split('/').any(|part| part == "..") {
            return Err(AIError::new("Archive refusée : chemin remontant détecté.", 400));
        }
        if let Some(mode) = file.unix_mode() {
            if mode & 0o170000 == 0o120000 {
                return Err(AIError::new("Archive refusée : lien symbolique détecté.", 400));
            }
        }
        total += file.size();
        if total > max_total {
            return Err(AIError::new(
                format!("Archive trop volumineuse (limite {} Mio décompressés).", max_total / (1024 * 1024)),
                413,
            ));
        }
        if !file.is_dir() {
            names.push(name);
        }
    }
    let prefix: String = if names.iter().any(|n| n == "project.json") {
        String::new()
    } else {
        let tops: BTreeSet<String> = names
            .iter()
            .filter(|n| n.ends_with("/project.json") && n.matches('/').count() == 1)
            .filter_map(|n| n.split('/').next().map(|s| s.to_string()))
            .collect();
        if tops.len() != 1 {
            return Err(AIError::new("Archive invalide : fichier project.json introuvable.", 400));
        }
        format!("{}/", tops.iter().next().unwrap_or(&String::new()))
    };
    let meta_raw: Value = {
        let bad_meta = || AIError::new("Archive invalide : métadonnées du projet illisibles.", 400);
        let mut file = archive.by_name(&format!("{prefix}project.json")).map_err(|_| bad_meta())?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf).map_err(|_| bad_meta())?;
        serde_json::from_slice::<Value>(&buf).map_err(|_| bad_meta())?
    };
    let Some(meta_obj) = meta_raw.as_object() else {
        return Err(AIError::new("Archive invalide : ce n'est pas un projet NOVA AI Studio.", 400));
    };
    match meta_obj.get("format") {
        None | Some(Value::Null) => {}
        Some(Value::String(s)) if s == "nova-ai-project" => {}
        _ => return Err(AIError::new("Archive invalide : ce n'est pas un projet NOVA AI Studio.", 400)),
    }
    let original_name: String = {
        let from_meta = meta_obj.get("name").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).unwrap_or_default();
        let name = if !from_meta.is_empty() {
            from_meta
        } else {
            let stem = Path::new(filename).file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
            if stem.is_empty() {
                "Projet importé".to_string()
            } else {
                stem
            }
        };
        truncate_chars(&name, NAME_MAX)
    };
    let new_id = unique_project_id(settings, &original_name);

    let temp_dir = tempfile::tempdir().map_err(|e| AIError::new(format!("Erreur temporaire : {e}"), 500))?;
    let extracted_root = temp_dir.path().join("content");
    fs::create_dir_all(&extracted_root)?;
    let extracted_canon = fs::canonicalize(&extracted_root).unwrap_or_else(|_| extracted_root.clone());
    for index in 0..count {
        let mut file = archive.by_index(index).map_err(|_| bad_zip())?;
        if file.is_dir() {
            continue;
        }
        let full_name = file.name().to_string();
        let rel = if !prefix.is_empty() && full_name.starts_with(&prefix) {
            full_name[prefix.len()..].to_string()
        } else {
            full_name
        };
        if rel.is_empty() || rel == "project.json" {
            continue;
        }
        let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
        if parts.is_empty()
            || parts
                .iter()
                .any(|p| *p == ".." || *p == ".venv" || *p == ".git" || *p == ".history" || paths::is_internal_any(p))
        {
            continue;
        }
        let mut dest = extracted_root.clone();
        for part in &parts {
            dest.push(part);
        }
        let parent = dest.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| extracted_root.clone());
        fs::create_dir_all(&parent)?;
        let resolved = paths::resolve_lenient(&dest);
        if !resolved.starts_with(&extracted_canon) {
            continue;
        }
        let mut out = fs::File::create(&dest)?;
        std::io::copy(&mut file, &mut out)?;
    }
    let target = paths::projects_root(settings).join(&new_id);
    fs::rename(&extracted_root, &target).map_err(|e| AIError::new(format!("Import du projet impossible : {e}"), 500))?;
    drop(temp_dir);

    project_paths(&target);
    let now = paths::utcnow_iso();
    let template = match meta_obj.get("template").and_then(|v| v.as_str()) {
        Some("nova") => "nova",
        _ => "blank",
    };
    let description = truncate_chars(meta_obj.get("description").and_then(|v| v.as_str()).unwrap_or(""), 300);
    let imported_from = truncate_chars(&Path::new(filename).file_name().and_then(|s| s.to_str()).unwrap_or(filename).to_string(), 120);
    let new_meta = json!({
        "id": new_id,
        "name": original_name,
        "slug": new_id,
        "description": description,
        "created_at": now,
        "updated_at": now,
        "created_by": created_by,
        "archived": false,
        "default": false,
        "template": template,
        "format": "nova-ai-project",
        "version": 1,
        "imported_from": imported_from,
    });
    paths::write_json(&target.join("project.json"), &new_meta)?;
    touch_gitkeep(&target);
    append_event(
        settings,
        &new_id,
        "project.imported",
        &format!("Projet importé depuis « {imported_from} »"),
        None,
        created_by,
        None,
    );
    git_init(&target, &format!("Import du projet {original_name}")).await;
    get_project(settings, &new_id)
}

#[allow(dead_code)]
fn _keep_find() -> Option<PathBuf> {
    find_in_path("python3")
}
