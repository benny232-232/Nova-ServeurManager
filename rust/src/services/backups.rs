//! Sauvegardes et restaurations (archives tar.gz vérifiées par empreinte SHA-256).
use crate::config::Settings;
use crate::db::now_db;
use crate::services::command::{self as cr, error_summary};
use crate::services::systemd;
use crate::state::SharedState;
use axum::http::StatusCode;
use chrono::Utc;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime};
use uuid::Uuid;

pub const BACKUP_KINDS: [(&str, &str); 6] = [
    ("minecraft_world", "Monde Minecraft"),
    ("minecraft_config", "Configuration Minecraft"),
    ("minecraft_mods", "Mods Minecraft"),
    ("discord_bot", "Bot Discord (sans secrets)"),
    ("nova_config", "Configuration NOVA"),
    ("custom", "Fichiers sélectionnés"),
];

const DISCORD_EXCLUDE_NAMES: &[&str] = &[
    ".env",
    ".git",
    "node_modules",
    "logs",
    ".cache",
    ".npm",
    ".DS_Store",
    "tokens.json",
    "token.json",
    "credentials.json",
    "secrets.json",
    "auth.json",
];
const DISCORD_EXCLUDE_PREFIXES: &[&str] = &[".env.", "secret", "token", "credential"];

const DENIED_EXACT: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".kube",
    ".azure",
    ".password-store",
    ".docker",
    ".config",
    ".env",
    ".netrc",
    ".npmrc",
    ".pypirc",
    ".git-credentials",
    ".htpasswd",
    ".pgpass",
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "authorized_keys",
    "known_hosts",
    "shadow",
    "shadow-",
    "gshadow",
    "gshadow-",
    "sudoers",
    "master.key",
    "credentials.json",
    "token.json",
    "tokens.json",
    "secrets.json",
    ".bash_history",
    ".zsh_history",
    ".python_history",
    ".mysql_history",
    ".psql_history",
];
const DENIED_SUFFIXES: &[&str] = &[".pem", ".key", ".p12", ".pfx", ".jks", ".keystore", ".kdbx", ".ppk"];
const DENIED_PREFIXES: &[&str] = &[".env.", "credentials.", "secret.", "secrets."];

#[derive(Debug, Clone)]
pub struct BackupError {
    pub message: String,
    pub status_code: u16,
}

impl BackupError {
    pub fn new(message: impl Into<String>, status_code: u16) -> Self {
        Self { message: message.into(), status_code }
    }
}

impl std::fmt::Display for BackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for BackupError {}

impl From<BackupError> for crate::error::ApiError {
    fn from(err: BackupError) -> Self {
        crate::error::ApiError::new(
            StatusCode::from_u16(err.status_code).unwrap_or(StatusCode::BAD_REQUEST),
            err.message,
        )
    }
}

impl From<io::Error> for BackupError {
    fn from(err: io::Error) -> Self {
        BackupError::new(format!("Sauvegarde impossible : {err}"), 500)
    }
}

fn extract_err(err: io::Error) -> BackupError {
    BackupError::new(format!("Extraction impossible : {err}"), 500)
}

fn restore_err(err: io::Error) -> BackupError {
    BackupError::new(format!("Restauration impossible : {err}"), 500)
}

fn db_err(err: rusqlite::Error) -> BackupError {
    BackupError::new(format!("Erreur base de données : {err}"), 500)
}

pub fn kind_label(kind: &str) -> Option<&'static str> {
    BACKUP_KINDS.iter().find(|(k, _)| *k == kind).map(|(_, label)| *label)
}

pub fn is_denied_name(name: &str) -> bool {
    let lowered = name.to_lowercase();
    if DENIED_EXACT.contains(&lowered.as_str()) {
        return true;
    }
    if DENIED_PREFIXES.iter().any(|prefix| lowered.starts_with(*prefix)) {
        return true;
    }
    if DENIED_SUFFIXES.iter().any(|suffix| lowered.ends_with(suffix)) {
        return true;
    }
    false
}

fn short_uuid(len: usize) -> String {
    Uuid::new_v4().simple().to_string().chars().take(len).collect()
}

fn safe_name(name: &str) -> String {
    static SAFE_NAME_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^A-Za-z0-9À-ÿ _.-]+").unwrap());
    let replaced = SAFE_NAME_RE.replace_all(name, "");
    let cleaned = replaced.trim().trim_matches('.');
    let result: String = cleaned.chars().take(80).collect();
    if result.is_empty() {
        "sauvegarde".to_string()
    } else {
        result
    }
}

fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/* ------------------------------------------------------------------ Répertoires */

fn backup_dir(settings: &Settings) -> Result<PathBuf, BackupError> {
    let dir = settings.backups_dir();
    fs::create_dir_all(&dir).map_err(|e| BackupError::new(format!("Sauvegarde impossible : {e}"), 500))?;
    Ok(dir)
}

fn auto_dir(settings: &Settings) -> Result<PathBuf, BackupError> {
    let dir = backup_dir(settings)?.join("auto");
    fs::create_dir_all(&dir).map_err(|e| BackupError::new(format!("Sauvegarde impossible : {e}"), 500))?;
    Ok(dir)
}

fn staging_dir(settings: &Settings) -> Result<PathBuf, BackupError> {
    let dir = backup_dir(settings)?.join("staging");
    fs::create_dir_all(&dir).map_err(|e| BackupError::new(format!("Sauvegarde impossible : {e}"), 500))?;
    Ok(dir)
}

/* ------------------------------------------------------------------ Enregistrements en base */

#[derive(Debug, Clone)]
pub struct BackupRecord {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub filename: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub created_at: String,
    pub created_by: Option<String>,
    pub notes: String,
    pub meta: Option<String>,
}

fn meta_value(raw: &Option<String>) -> Value {
    raw.as_deref()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .unwrap_or_else(|| json!({}))
}

impl BackupRecord {
    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            name: row.get(1)?,
            kind: row.get(2)?,
            filename: row.get(3)?,
            size_bytes: row.get(4)?,
            sha256: row.get(5)?,
            created_at: row.get(6)?,
            created_by: row.get(7)?,
            notes: row.get(8)?,
            meta: row.get(9)?,
        })
    }

    pub fn serialize(&self) -> Value {
        let meta = meta_value(&self.meta);
        let created_at = crate::db::iso_from_db(Some(self.created_at.clone())).unwrap_or_else(|| self.created_at.clone());
        let kind_label_value = kind_label(&self.kind).map(|s| s.to_string()).unwrap_or_else(|| self.kind.clone());
        json!({
            "id": &self.id,
            "name": &self.name,
            "kind": &self.kind,
            "kind_label": kind_label_value,
            "filename": &self.filename,
            "size_bytes": self.size_bytes,
            "sha256": &self.sha256,
            "created_at": created_at,
            "created_by": &self.created_by,
            "notes": &self.notes,
            "meta": meta,
        })
    }
}

const RECORD_COLUMNS: &str = "id, name, kind, filename, size_bytes, sha256, created_at, created_by, notes, meta";

pub fn list_backups(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let sql = format!("SELECT {} FROM backups ORDER BY created_at DESC", RECORD_COLUMNS);
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], BackupRecord::from_row)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?.serialize());
    }
    Ok(out)
}

pub fn get_backup(conn: &Connection, backup_id: &str) -> Result<BackupRecord, BackupError> {
    let sql = format!("SELECT {} FROM backups WHERE id = ?1", RECORD_COLUMNS);
    let record = conn
        .query_row(&sql, params![backup_id], BackupRecord::from_row)
        .optional()
        .map_err(db_err)?;
    record.ok_or_else(|| BackupError::new("Sauvegarde introuvable.", 404))
}

pub fn backup_file_path(settings: &Settings, record: &BackupRecord) -> Result<PathBuf, BackupError> {
    let path = backup_dir(settings)?.join(&record.filename);
    if !path.is_file() {
        return Err(BackupError::new("Le fichier de sauvegarde est absent du disque.", 404));
    }
    Ok(path)
}

/* ------------------------------------------------------------------ Archives tar.gz */

type GzTar = tar::Builder<GzEncoder<File>>;

fn new_tar(path: &Path) -> io::Result<GzTar> {
    let file = File::create(path)?;
    let encoder = GzEncoder::new(file, Compression::default());
    Ok(tar::Builder::new(encoder))
}

fn finish_tar(tar: GzTar) -> io::Result<()> {
    let encoder = tar.into_inner()?;
    encoder.finish()?;
    Ok(())
}

fn join_arc(prefix: &str, rel: &Path, name: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !prefix.is_empty() && prefix != "." {
        parts.push(prefix.trim_matches('/').to_string());
    }
    for comp in rel.components() {
        if let Component::Normal(part) = comp {
            parts.push(part.to_string_lossy().to_string());
        }
    }
    parts.push(name.to_string());
    parts.join("/")
}

/// Copie récursive d'un élément (fichier, dossier ou lien) dans une archive ; erreurs ignorées.
fn tar_add_recursive(tar: &mut GzTar, src: &Path, arcname: &Path) {
    let Ok(meta) = fs::symlink_metadata(src) else { return };
    if meta.file_type().is_symlink() {
        let _ = tar.append_path_with_name(src, arcname);
        return;
    }
    if meta.is_dir() {
        if tar.append_dir(arcname, src).is_err() {
            return;
        }
        let Ok(entries) = fs::read_dir(src) else { return };
        let mut names: Vec<OsString> = entries.flatten().map(|e| e.file_name()).collect();
        names.sort();
        for name in names {
            let child = src.join(&name);
            let child_arc = arcname.join(&name);
            tar_add_recursive(tar, &child, &child_arc);
        }
    } else if meta.is_file() {
        let _ = tar.append_path_with_name(src, arcname);
    }
}

fn discord_excluded(name: &str) -> bool {
    let lower = name.to_lowercase();
    DISCORD_EXCLUDE_NAMES.contains(&name)
        || DISCORD_EXCLUDE_PREFIXES.iter().any(|prefix| lower.starts_with(*prefix))
        || is_denied_name(name)
}

fn add_tree_filtered(tar: &mut GzTar, base: &Path, arcprefix: &str, exclude_secrets: bool) -> usize {
    let mut count = 0usize;
    if !base.exists() {
        return 0;
    }
    let mut stack: Vec<(PathBuf, PathBuf)> = vec![(base.to_path_buf(), PathBuf::new())];
    while let Some((current, rel_dir)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&current) else { continue };
        let mut dirs: Vec<(String, PathBuf)> = Vec::new();
        let mut files: Vec<(String, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else { continue };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                dirs.push((name, path));
            } else if meta.is_file() {
                files.push((name, path));
            }
        }
        dirs.sort_by(|a, b| a.0.cmp(&b.0));
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let kept_dirs: Vec<(String, PathBuf)> = dirs
            .into_iter()
            .filter(|(name, _)| !exclude_secrets || !discord_excluded(name))
            .collect();
        for (name, _) in &kept_dirs {
            let arc = join_arc(arcprefix, &rel_dir, name);
            let src = current.join(name);
            let _ = tar.append_dir(&arc, &src);
        }
        for (name, path) in &files {
            if exclude_secrets && discord_excluded(name) {
                continue;
            }
            let arc = join_arc(arcprefix, &rel_dir, name);
            if tar.append_path_with_name(path, &arc).is_ok() {
                count += 1;
            }
        }
        for (name, path) in kept_dirs {
            stack.push((path, rel_dir.join(&name)));
        }
    }
    count
}

fn archive_minecraft_world(tar: &mut GzTar, settings: &Settings) -> Result<usize, BackupError> {
    let world = settings.minecraft_dir.join("world");
    if !world.is_dir() {
        return Err(BackupError::new("Le dossier 'world' de Minecraft est introuvable.", 404));
    }
    let mut count = 0usize;
    let mut stack: Vec<(PathBuf, String)> = vec![(world.clone(), "world".to_string())];
    while let Some((current, arc_dir)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&current) else { continue };
        let mut items: Vec<(String, PathBuf)> = entries
            .flatten()
            .map(|e| (e.file_name().to_string_lossy().to_string(), e.path()))
            .collect();
        items.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, path) in items {
            let Ok(meta) = fs::symlink_metadata(&path) else { continue };
            if meta.file_type().is_symlink() {
                continue;
            }
            let arc = format!("{arc_dir}/{name}");
            if meta.is_dir() {
                let _ = tar.append_dir(&arc, &path);
                stack.push((path, arc));
            } else if meta.is_file() && tar.append_path_with_name(&path, &arc).is_ok() {
                count += 1;
            }
        }
    }
    Ok(count)
}

fn archive_minecraft_config(tar: &mut GzTar, settings: &Settings) -> Result<usize, BackupError> {
    let base = &settings.minecraft_dir;
    let mut count = 0usize;
    for item in ["server.properties", "eula.txt", "user_jvm_args.txt", "defaultconfigs", "config"] {
        let src = base.join(item);
        if !src.exists() {
            continue;
        }
        if src.is_dir() {
            add_tree_filtered(tar, &src, item, false);
            count += 1;
        } else {
            tar.append_path_with_name(&src, item)?;
            count += 1;
        }
    }
    if count == 0 {
        return Err(BackupError::new("Aucun fichier de configuration Minecraft trouvé.", 404));
    }
    Ok(count)
}

fn archive_minecraft_mods(tar: &mut GzTar, settings: &Settings) -> Result<usize, BackupError> {
    let mods = settings.minecraft_dir.join("mods");
    if !mods.is_dir() {
        return Err(BackupError::new("Le dossier 'mods' de Minecraft est introuvable.", 404));
    }
    add_tree_filtered(tar, &mods, "mods", false);
    Ok(1)
}

fn archive_nova_config(tar: &mut GzTar, settings: &Settings) -> Result<usize, BackupError> {
    let mut count = 0usize;
    if settings.config_dir.is_dir() {
        if let Ok(entries) = fs::read_dir(&settings.config_dir) {
            let mut items: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            items.sort();
            for item in items {
                let Ok(meta) = fs::symlink_metadata(&item) else { continue };
                if meta.is_file() && !meta.file_type().is_symlink() {
                    let name = item.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    tar.append_path_with_name(&item, format!("config/{name}"))?;
                    count += 1;
                }
            }
        }
    }
    let mut db_file = settings.db_path();
    if !db_file.exists() {
        let fallback = settings.data_dir.join("nova.db");
        if fallback.exists() {
            db_file = fallback;
        }
    }
    if db_file.exists() {
        let staging = staging_dir(settings)?;
        let tmp_name = staging.join(format!("nova-db-{}.sqlite", short_uuid(10)));
        let tmp_text = tmp_name.to_string_lossy().to_string();
        let result: Result<(), BackupError> = (|| {
            let src = Connection::open(&db_file)
                .map_err(|e| BackupError::new(format!("Sauvegarde impossible : {e}"), 500))?;
            let _ = src.busy_timeout(Duration::from_secs(30));
            src.execute("VACUUM INTO ?1", params![tmp_text])
                .map_err(|e| BackupError::new(format!("Sauvegarde impossible : {e}"), 500))?;
            tar.append_path_with_name(&tmp_name, "nova.db")?;
            Ok(())
        })();
        let _ = fs::remove_file(&tmp_name);
        result?;
        count += 1;
    }
    if count == 0 {
        return Err(BackupError::new("Aucune configuration NOVA trouvée.", 404));
    }
    Ok(count)
}

async fn archive_discord_bot(settings: &Settings, archive_path: &Path) -> Result<usize, BackupError> {
    let helper = Path::new(&settings.helper_dir).join("nova-backup-discord");
    if settings.use_sudo && helper.exists() {
        let args = cr::helper_command(settings, "nova-backup-discord", &[]);
        let res = cr::run_command(&args, 600.0, None, None).await;
        if !res.ok() {
            return Err(BackupError::new(
                format!("Échec de la sauvegarde du bot Discord : {}", error_summary(&res)),
                500,
            ));
        }
        let mut produced: Option<PathBuf> = None;
        for line in res.stdout.trim().lines().rev() {
            let candidate = line.trim();
            if !candidate.is_empty() && Path::new(candidate).is_file() {
                produced = Some(PathBuf::from(candidate));
                break;
            }
        }
        let Some(produced) = produced else {
            return Err(BackupError::new("Le helper de sauvegarde Discord n'a produit aucune archive.", 500));
        };
        move_path(&produced, archive_path)
            .map_err(|e| BackupError::new(format!("Impossible de récupérer l'archive Discord : {e}"), 500))?;
        return Ok(1);
    }
    if !settings.discord_dir.is_dir() {
        return Err(BackupError::new("Le dossier du bot Discord est introuvable.", 404));
    }
    let mut tar = new_tar(archive_path)?;
    let count = add_tree_filtered(&mut tar, &settings.discord_dir, "", true);
    finish_tar(tar)?;
    if count == 0 {
        return Err(BackupError::new("Le dossier du bot Discord ne contient aucun fichier sauvegardable.", 404));
    }
    Ok(count)
}

/* ------------------------------------------------------------------ Résolution des chemins (sauvegarde personnalisée) */

fn real_path(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }
    let mut suffix: Vec<OsString> = Vec::new();
    let mut cur = path.to_path_buf();
    loop {
        let Some(name) = cur.file_name() else { break };
        suffix.push(name.to_os_string());
        let Some(parent) = cur.parent() else { break };
        if parent == cur {
            break;
        }
        cur = parent.to_path_buf();
    }
    let mut base = fs::canonicalize(&cur).unwrap_or(cur);
    for part in suffix.iter().rev() {
        if part.to_str() == Some("..") {
            base.pop();
        } else if part.to_str() != Some(".") {
            base.push(part);
        }
    }
    base
}

fn allowed_roots(settings: &Settings) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for root in settings.file_roots() {
        if let Ok(real) = fs::canonicalize(&root) {
            if !roots.contains(&real) {
                roots.push(real);
            }
        }
    }
    roots
}

fn check_components(real: &Path, root: &Path) -> Result<(), BackupError> {
    let rel = real
        .strip_prefix(root)
        .map_err(|_| BackupError::new("Accès refusé : chemin hors des dossiers autorisés.", 403))?;
    for part in rel.components() {
        match part {
            Component::Normal(name) => {
                if is_denied_name(&name.to_string_lossy()) {
                    return Err(BackupError::new("Accès refusé : fichier ou dossier sensible.", 403));
                }
            }
            Component::ParentDir => {
                return Err(BackupError::new("Accès refusé : traversée de répertoire interdite.", 403));
            }
            _ => {}
        }
    }
    Ok(())
}

fn resolve_allowed_path(roots: &[PathBuf], raw: &str, allow_root: bool) -> Result<(PathBuf, PathBuf), BackupError> {
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err(BackupError::new("Chemin invalide.", 400));
    }
    if !raw.starts_with('/') {
        return Err(BackupError::new("Le chemin doit être absolu.", 400));
    }
    let real = real_path(Path::new(raw));
    let root = roots
        .iter()
        .find(|root| real == **root || real.starts_with(root))
        .cloned()
        .ok_or_else(|| BackupError::new("Accès refusé : chemin hors des dossiers autorisés.", 403))?;
    if !allow_root && real == root {
        return Err(BackupError::new("Opération interdite sur la racine elle-même.", 403));
    }
    check_components(&real, &root)?;
    if fs::symlink_metadata(raw).is_err() {
        return Err(BackupError::new("Fichier ou dossier introuvable.", 404));
    }
    Ok((real, root))
}

/* ------------------------------------------------------------------ Déplacements / copies */

fn copy_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        let target = fs::read_link(src)?;
        if fs::symlink_metadata(dst).is_ok() {
            let _ = fs::remove_file(dst);
        }
        std::os::unix::fs::symlink(target, dst)
    } else if meta.is_dir() {
        fs::create_dir_all(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_recursive(&entry.path(), &dst.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(src, dst)?;
        Ok(())
    }
}

fn remove_any(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() && !meta.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Déplace un fichier/dossier (renommage, ou copie + suppression si changement de volume).
fn move_path(src: &Path, dst: &Path) -> io::Result<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(err) => {
            if err.raw_os_error() == Some(libc::EXDEV) {
                copy_recursive(src, dst)?;
                remove_any(src)
            } else {
                Err(err)
            }
        }
    }
}

/* ------------------------------------------------------------------ Snapshots automatiques */

fn list_tar_gz(dir: &Path) -> Vec<(PathBuf, SystemTime)> {
    let mut items: Vec<(PathBuf, SystemTime)> = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let is_tar_gz = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.ends_with(".tar.gz"))
                .unwrap_or(false);
            if !is_tar_gz {
                continue;
            }
            if let Ok(meta) = fs::metadata(&path) {
                items.push((path, meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
            }
        }
    }
    items.sort_by(|a, b| b.1.cmp(&a.1));
    items
}

/// Copie de sécurité rapide avant une modification ou suppression importante.
pub fn snapshot_paths_sync(settings: &Settings, paths: &[String], label: &str) -> Option<String> {
    let auto = auto_dir(settings).ok()?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let archive = auto.join(format!("{stamp}-{}-{}.tar.gz", safe_name(label), short_uuid(6)));
    let mut used: HashSet<String> = HashSet::new();
    let build: io::Result<()> = (|| {
        let mut tar = new_tar(&archive)?;
        for (index, raw) in paths.iter().enumerate() {
            let src = PathBuf::from(raw);
            if fs::symlink_metadata(&src).is_err() {
                continue;
            }
            let base = src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| format!("element-{index}"));
            let mut arcname = base.clone();
            let mut n = 1;
            while used.contains(&arcname) {
                n += 1;
                arcname = format!("{base}-{n}");
            }
            used.insert(arcname.clone());
            tar_add_recursive(&mut tar, &src, Path::new(&arcname));
        }
        finish_tar(tar)
    })();
    if build.is_err() {
        let _ = fs::remove_file(&archive);
        return None;
    }
    let _ = fs::set_permissions(&archive, fs::Permissions::from_mode(0o600));
    let items = list_tar_gz(&auto);
    for (old, _) in items.iter().skip(40) {
        let _ = fs::remove_file(old);
    }
    Some(archive.to_string_lossy().to_string())
}

#[allow(dead_code)]
pub fn list_snapshots(settings: &Settings, limit: usize) -> Vec<Value> {
    let Ok(auto) = auto_dir(settings) else { return Vec::new() };
    list_tar_gz(&auto)
        .into_iter()
        .take(limit)
        .map(|(path, mtime)| {
            let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let created = chrono::DateTime::<Utc>::from(mtime);
            json!({
                "name": path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                "size_bytes": size,
                "created_at": crate::db::iso(created),
            })
        })
        .collect()
}

#[allow(dead_code)]
pub fn snapshot_callback(settings: &Settings, label: &str) -> impl Fn(&str) + Clone {
    let settings = settings.clone();
    let label = label.to_string();
    move |path: &str| {
        let _ = snapshot_paths_sync(&settings, &[path.to_string()], &label);
    }
}

/* ------------------------------------------------------------------ Création */

async fn build_archive(
    settings: &Settings,
    kind: &str,
    archive_path: &Path,
    paths: Option<&[String]>,
    meta: &mut Value,
) -> Result<(), BackupError> {
    match kind {
        "custom" => {
            let Some(path_list) = paths else {
                return Err(BackupError::new("Aucun fichier sélectionné pour la sauvegarde personnalisée.", 400));
            };
            if path_list.is_empty() {
                return Err(BackupError::new("Aucun fichier sélectionné pour la sauvegarde personnalisée.", 400));
            }
            let roots = allowed_roots(settings);
            let mut roots_used: Vec<Value> = Vec::new();
            let mut entries: Vec<(PathBuf, String)> = Vec::new();
            for raw in path_list.iter().take(200) {
                let (real, root) = resolve_allowed_path(&roots, raw, false)?;
                if !real.exists() {
                    return Err(BackupError::new(format!("Élément introuvable : {raw}"), 404));
                }
                let prefix = format!("root-{}", roots_used.len());
                roots_used.push(json!({
                    "arcname": prefix,
                    "path": root.to_string_lossy(),
                }));
                let rel = real
                    .strip_prefix(&root)
                    .map_err(|_| BackupError::new("Accès refusé : chemin hors des dossiers autorisés.", 403))?;
                let arc = format!("{prefix}/{}", rel.to_string_lossy().replace('\\', "/"));
                entries.push((real, arc));
            }
            let mut tar = new_tar(archive_path)?;
            for (src, arc) in &entries {
                if src.is_dir() {
                    add_tree_filtered(&mut tar, src, arc, false);
                } else if let Ok(file_meta) = fs::symlink_metadata(src) {
                    if !file_meta.file_type().is_symlink() {
                        tar.append_path_with_name(src, arc)?;
                    }
                }
            }
            finish_tar(tar)?;
            meta["roots"] = Value::Array(roots_used);
            meta["paths"] = Value::Array(entries.iter().map(|(p, _)| json!(p.to_string_lossy())).collect());
            meta["file_count"] = json!(entries.len());
        }
        "discord_bot" => {
            archive_discord_bot(settings, archive_path).await?;
            meta["excludes"] = json!("Fichiers de secrets (.env, jetons) exclus");
        }
        "nova_config" => {
            let mut tar = new_tar(archive_path)?;
            archive_nova_config(&mut tar, settings)?;
            finish_tar(tar)?;
        }
        _ => {
            let mut quiesce = false;
            let mut rcon_used = false;
            if kind == "minecraft_world" {
                let unit_name = settings.minecraft_unit.clone();
                let units = systemd::get_many(settings, &[unit_name.clone()]).await;
                let active = units
                    .get(&unit_name)
                    .and_then(|u| u.get("active"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if active {
                    let off_ok = crate::minecraft::execute_console(settings, "save-off").await.is_ok();
                    if off_ok {
                        let flush_ok = crate::minecraft::execute_console(settings, "save-all flush").await.is_ok();
                        if flush_ok {
                            tokio::time::sleep(Duration::from_millis(500)).await;
                            quiesce = true;
                            rcon_used = true;
                        }
                    }
                }
            }
            let tar_result: Result<(), BackupError> = (|| {
                let mut tar = new_tar(archive_path)?;
                match kind {
                    "minecraft_world" => {
                        archive_minecraft_world(&mut tar, settings)?;
                    }
                    "minecraft_config" => {
                        archive_minecraft_config(&mut tar, settings)?;
                    }
                    "minecraft_mods" => {
                        archive_minecraft_mods(&mut tar, settings)?;
                    }
                    _ => {}
                }
                finish_tar(tar)?;
                Ok(())
            })();
            if rcon_used {
                let _ = crate::minecraft::execute_console(settings, "save-on").await;
            }
            tar_result?;
            meta["quiesced"] = json!(quiesce);
            meta["consistent"] = json!(if kind == "minecraft_world" { quiesce } else { true });
        }
    }
    Ok(())
}

pub async fn create_backup(
    state: &SharedState,
    kind: &str,
    name: Option<&str>,
    created_by: Option<&str>,
    notes: &str,
    paths: Option<&[String]>,
) -> Result<Value, BackupError> {
    if kind_label(kind).is_none() {
        return Err(BackupError::new("Type de sauvegarde inconnu.", 400));
    }
    let settings = &state.settings;
    let backups = backup_dir(settings)?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let label: &str = match kind_label(kind) {
        Some(value) => value,
        None => kind,
    };
    let raw_name = match name {
        Some(value) if !value.is_empty() => value.to_string(),
        _ => format!("{label} {stamp}"),
    };
    let display = safe_name(&raw_name);
    let filename = format!("{kind}-{stamp}-{}.tar.gz", short_uuid(8));
    let archive_path = backups.join(&filename);
    let mut meta = json!({ "kind": kind });

    if let Err(err) = build_archive(settings, kind, &archive_path, paths, &mut meta).await {
        let _ = fs::remove_file(&archive_path);
        return Err(err);
    }
    if !archive_path.exists() {
        let _ = fs::remove_file(&archive_path);
        return Err(BackupError::new("L'archive n'a pas été créée.", 500));
    }
    let _ = fs::set_permissions(&archive_path, fs::Permissions::from_mode(0o600));
    let size = fs::metadata(&archive_path).map(|m| m.len() as i64).unwrap_or(0);
    let sha = sha256_file(&archive_path)?;

    let conn = state.db.connect().map_err(db_err)?;
    let id = Uuid::new_v4().to_string();
    let notes_trimmed: String = notes.chars().take(2000).collect();
    let meta_text = serde_json::to_string(&meta).unwrap_or_else(|_| "{}".to_string());
    conn.execute(
        "INSERT INTO backups (id, name, kind, filename, size_bytes, sha256, created_at, created_by, notes, meta)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![id, display, kind, filename, size, sha, now_db(), created_by, notes_trimmed, meta_text],
    )
    .map_err(db_err)?;
    let record = get_backup(&conn, &id)?;
    Ok(record.serialize())
}

/* ------------------------------------------------------------------ Extraction sécurisée */

fn normalize_join(base: &Path, name: &str) -> PathBuf {
    let mut out = base.to_path_buf();
    for comp in Path::new(name).components() {
        match comp {
            Component::Normal(part) => out.push(part),
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) => {
                out = PathBuf::from("/");
            }
        }
    }
    out
}

/// Extrait une archive en refusant chemins absolus, traversées, liens symboliques et types spéciaux.
pub fn safe_extract(archive: &Path, destination: &Path) -> Result<(), BackupError> {
    fs::create_dir_all(destination).map_err(extract_err)?;
    let dest_real = fs::canonicalize(destination).map_err(extract_err)?;
    let file = File::open(archive).map_err(extract_err)?;
    let decoder = GzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);
    let entries = tar
        .entries()
        .map_err(|e| BackupError::new(format!("Archive corrompue ou illisible : {e}"), 400))?;
    for entry in entries {
        let mut entry = match entry {
            Ok(entry) => entry,
            Err(err) => return Err(BackupError::new(format!("Archive corrompue ou illisible : {err}"), 400)),
        };
        let name = match entry.path() {
            Ok(path) => path.to_string_lossy().replace('\\', "/"),
            Err(_) => return Err(BackupError::new("Archive refusée : chemin dangereux détecté.", 400)),
        };
        if name.starts_with('/')
            || name.starts_with("../")
            || name.contains("/../")
            || name == ".."
            || name == "."
            || name.is_empty()
        {
            return Err(BackupError::new("Archive refusée : chemin dangereux détecté.", 400));
        }
        let entry_type = entry.header().entry_type();
        if entry_type.is_symlink() || entry_type.is_hard_link() {
            return Err(BackupError::new("Archive refusée : liens symboliques non pris en charge.", 400));
        }
        let target = normalize_join(&dest_real, &name);
        if target != dest_real && !target.starts_with(&dest_real) {
            return Err(BackupError::new("Archive refusée : tentative de traversée de répertoire.", 400));
        }
        if entry_type.is_dir() {
            fs::create_dir_all(&target).map_err(extract_err)?;
        } else if entry_type.is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(extract_err)?;
            }
            let mut out = File::create(&target).map_err(extract_err)?;
            io::copy(&mut entry, &mut out).map_err(extract_err)?;
            if let Ok(mode) = entry.header().mode() {
                let _ = fs::set_permissions(&target, fs::Permissions::from_mode(mode & 0o777));
            }
        } else {
            return Err(BackupError::new("Archive refusée : type d'élément non pris en charge.", 400));
        }
    }
    Ok(())
}

/* ------------------------------------------------------------------ Remplacement / restauration */

fn replace_entry(extracted: &Path, target: &Path, old_store: &Path) -> Result<(), BackupError> {
    let mut backup_old: Option<PathBuf> = None;
    if fs::symlink_metadata(target).is_ok() {
        fs::create_dir_all(old_store).map_err(restore_err)?;
        let name = target
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "element".to_string());
        let dest = old_store.join(format!("{name}-{}", short_uuid(6)));
        move_path(target, &dest).map_err(restore_err)?;
        backup_old = Some(dest);
    }
    if let Err(err) = move_path(extracted, target) {
        if let Some(old) = backup_old {
            if fs::symlink_metadata(target).is_err() {
                let _ = move_path(&old, target);
            }
        }
        return Err(restore_err(err));
    }
    Ok(())
}

fn restore_config_dir(settings: &Settings, extracted_config: &Path) -> Result<(), BackupError> {
    fs::create_dir_all(&settings.config_dir).map_err(restore_err)?;
    let old_store = auto_dir(settings)?.join(format!("rollback-config-{}", short_uuid(6)));
    let result: Result<(), BackupError> = (|| {
        let entries = fs::read_dir(extracted_config).map_err(restore_err)?;
        let mut items: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        items.sort();
        for item in items {
            let Ok(meta) = fs::symlink_metadata(&item) else { continue };
            if meta.is_file() {
                let name = item.file_name().map(|n| n.to_os_string()).unwrap_or_default();
                replace_entry(&item, &settings.config_dir.join(name), &old_store)?;
            }
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&old_store);
    result
}

async fn wait_unit_state(settings: &Settings, unit: &str, want_active: bool, timeout: f64) -> bool {
    let deadline = Instant::now() + Duration::from_secs_f64(timeout.max(0.0));
    loop {
        let infos = systemd::get_many(settings, &[unit.to_string()]).await;
        let active = infos
            .get(unit)
            .and_then(|u| u.get("active"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if active == want_active {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn create_safety(
    state: &SharedState,
    kind: &str,
    record_name: &str,
    created_by: Option<&str>,
    paths: Option<&[String]>,
) -> Option<String> {
    let name = format!("Avant restauration - {record_name}");
    let notes = "Sauvegarde automatique avant restauration";
    let result = create_backup(state, kind, Some(&name), created_by, notes, paths).await;
    match result {
        Ok(value) => value.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()),
        Err(_) => None,
    }
}

pub async fn restore_backup(
    state: &SharedState,
    backup_id: &str,
    created_by: Option<&str>,
) -> Result<Value, BackupError> {
    let settings = &state.settings;
    let (record, archive) = {
        let conn = state.db.connect().map_err(db_err)?;
        let record = get_backup(&conn, backup_id)?;
        let archive = backup_file_path(settings, &record)?;
        (record, archive)
    };
    let actual_sha = sha256_file(&archive)?;
    if actual_sha != record.sha256 {
        return Err(BackupError::new(
            "Empreinte SHA-256 invalide : l'archive a été modifiée ou corrompue.",
            400,
        ));
    }
    let kind = record.kind.clone();
    let meta = meta_value(&record.meta);

    // 1) Sauvegarde de sécurité avant restauration (si les cibles existent).
    let safety_id: Option<String> = match kind.as_str() {
        "custom" => {
            let existing: Vec<String> = meta
                .get("paths")
                .and_then(|v| v.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str())
                        .filter(|path| Path::new(path).exists())
                        .map(|path| path.to_string())
                        .collect()
                })
                .unwrap_or_default();
            if existing.is_empty() {
                None
            } else {
                create_safety(state, "custom", &record.name, created_by, Some(existing.as_slice())).await
            }
        }
        "minecraft_world" => {
            if settings.minecraft_dir.join("world").exists() {
                create_safety(state, "minecraft_world", &record.name, created_by, None).await
            } else {
                None
            }
        }
        "minecraft_mods" => {
            if settings.minecraft_dir.join("mods").exists() {
                create_safety(state, "minecraft_mods", &record.name, created_by, None).await
            } else {
                None
            }
        }
        "minecraft_config" | "discord_bot" | "nova_config" => {
            create_safety(state, &kind, &record.name, created_by, None).await
        }
        _ => None,
    };

    // 2) Extraction sécurisée dans un dossier temporaire.
    let staging = staging_dir(settings)?;
    let tmp_dir = staging.join(format!("nova-restore-{}", short_uuid(10)));
    fs::create_dir_all(&tmp_dir).map_err(restore_err)?;
    let mut service_restarted = false;
    let mut unit_was_active = false;

    let outcome: Result<(), BackupError> = async {
        safe_extract(&archive, &tmp_dir)?;
        match kind.as_str() {
            "custom" => {
                let mut root_map: HashMap<String, PathBuf> = HashMap::new();
                if let Some(roots) = meta.get("roots").and_then(|v| v.as_array()) {
                    for root_entry in roots {
                        let arcname = root_entry.get("arcname").and_then(|v| v.as_str());
                        let path = root_entry.get("path").and_then(|v| v.as_str());
                        if let (Some(arcname), Some(path)) = (arcname, path) {
                            root_map.insert(arcname.to_string(), PathBuf::from(path));
                        }
                    }
                }
                let entries = fs::read_dir(&tmp_dir).map_err(restore_err)?;
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    let Some(dest_root) = root_map.get(&name) else { continue };
                    if !dest_root.is_dir() {
                        return Err(BackupError::new(
                            format!("Dossier de destination introuvable : {}", dest_root.display()),
                            404,
                        ));
                    }
                    let subs = fs::read_dir(entry.path()).map_err(restore_err)?;
                    for sub in subs.flatten() {
                        let sub_name = sub.file_name().to_string_lossy().to_string();
                        if is_denied_name(&sub_name) {
                            continue;
                        }
                        let old_store = auto_dir(settings)?.join(format!("rollback-{}", short_uuid(6)));
                        replace_entry(&sub.path(), &dest_root.join(&sub_name), &old_store)?;
                        let _ = fs::remove_dir_all(&old_store);
                    }
                }
            }
            "minecraft_world" | "minecraft_config" | "minecraft_mods" => {
                let target_base = &settings.minecraft_dir;
                if !target_base.is_dir() {
                    return Err(BackupError::new("Le dossier Minecraft est introuvable sur ce serveur.", 404));
                }
                let unit = settings.minecraft_unit.clone();
                let infos = systemd::get_many(settings, &[unit.clone()]).await;
                unit_was_active = infos
                    .get(&unit)
                    .and_then(|u| u.get("active"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if kind == "minecraft_world" && unit_was_active {
                    let res = systemd::unit_action(settings, &unit, "stop").await.map_err(|e| {
                        BackupError::new(format!("Impossible d'arrêter Minecraft avant restauration : {e}"), 500)
                    })?;
                    if !res.ok() {
                        return Err(BackupError::new(
                            format!("Impossible d'arrêter Minecraft avant restauration : {}", error_summary(&res)),
                            500,
                        ));
                    }
                    if !wait_unit_state(settings, &unit, false, 45.0).await {
                        return Err(BackupError::new("Le serveur Minecraft ne s'est pas arrêté à temps.", 500));
                    }
                }
                let old_store = auto_dir(settings)?.join(format!("rollback-{}", short_uuid(6)));
                let entries = fs::read_dir(&tmp_dir).map_err(restore_err)?;
                let mut items: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
                items.sort();
                for item in items {
                    let name = item.file_name().map(|n| n.to_os_string()).unwrap_or_default();
                    replace_entry(&item, &target_base.join(name), &old_store)?;
                }
                let _ = fs::remove_dir_all(&old_store);
            }
            "nova_config" => {
                let extracted_config = tmp_dir.join("config");
                if extracted_config.is_dir() {
                    restore_config_dir(settings, &extracted_config)?;
                }
            }
            "discord_bot" => {
                let helper = Path::new(&settings.helper_dir).join("nova-restore-discord");
                if settings.use_sudo && helper.exists() {
                    let archive_text = archive.to_string_lossy().to_string();
                    let args = cr::helper_command(settings, "nova-restore-discord", &[archive_text.as_str()]);
                    let res = cr::run_command(&args, 600.0, None, None).await;
                    if !res.ok() {
                        return Err(BackupError::new(
                            format!("Échec de la restauration Discord : {}", error_summary(&res)),
                            500,
                        ));
                    }
                } else {
                    if !settings.discord_dir.is_dir() {
                        return Err(BackupError::new("Le dossier du bot Discord est introuvable.", 404));
                    }
                    let old_store = auto_dir(settings)?.join(format!("rollback-{}", short_uuid(6)));
                    let entries = fs::read_dir(&tmp_dir).map_err(restore_err)?;
                    let mut items: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
                    items.sort();
                    for item in items {
                        let name = item.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        if DISCORD_EXCLUDE_NAMES.contains(&name.as_str()) || is_denied_name(&name) {
                            continue;
                        }
                        replace_entry(&item, &settings.discord_dir.join(&name), &old_store)?;
                    }
                    let _ = fs::remove_dir_all(&old_store);
                }
            }
            _ => {}
        }
        Ok(())
    }
    .await;

    // Redémarrer Minecraft s'il était actif avant la restauration (même en cas d'échec).
    if kind == "minecraft_world" && unit_was_active {
        match systemd::unit_action(settings, &settings.minecraft_unit, "start").await {
            Ok(res) => service_restarted = res.ok(),
            Err(_) => service_restarted = false,
        }
    }
    let _ = fs::remove_dir_all(&tmp_dir);
    outcome?;

    let mut message = "Restauration terminée.".to_string();
    if kind == "nova_config" {
        message.push_str(
            " La configuration a été restaurée. La base de données n'est pas remplacée pendant l'exécution ; elle reste dans l'archive.",
        );
    }
    if kind == "minecraft_world" && unit_was_active {
        if service_restarted {
            message.push_str(" Le serveur Minecraft a été redémarré.");
        } else {
            message.push_str(" Attention : le redémarrage de Minecraft a échoué.");
        }
    }
    Ok(json!({
        "restored": true,
        "backup_id": backup_id,
        "safety_backup_id": safety_id,
        "service_restarted": service_restarted,
        "message": message,
    }))
}

pub fn delete_backup(state: &SharedState, backup_id: &str) -> Result<(), BackupError> {
    let conn = state.db.connect().map_err(db_err)?;
    let record = get_backup(&conn, backup_id)?;
    let path = backup_dir(&state.settings)?.join(&record.filename);
    if path.is_file() {
        fs::remove_file(&path)
            .map_err(|e| BackupError::new(format!("Impossible de supprimer le fichier : {e}"), 500))?;
    }
    conn.execute("DELETE FROM backups WHERE id = ?1", params![backup_id]).map_err(db_err)?;
    Ok(())
}
