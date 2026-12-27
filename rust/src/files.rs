//! Gestionnaire de fichiers sécurisé : racines autorisées, refus des traversées et des secrets.
//! Portage de `backend/app/files/manager.py`.
use crate::config::Settings;
use crate::error::ApiError;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::ffi::CString;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

pub const DENIED_EXACT: &[&str] = &[
    ".ssh", ".gnupg", ".aws", ".kube", ".azure", ".password-store", ".docker", ".config", ".env", ".netrc",
    ".npmrc", ".pypirc", ".git-credentials", ".htpasswd", ".pgpass", "id_rsa", "id_dsa", "id_ecdsa",
    "id_ed25519", "authorized_keys", "known_hosts", "shadow", "shadow-", "gshadow", "gshadow-", "sudoers",
    "master.key", "credentials.json", "token.json", "tokens.json", "secrets.json", ".bash_history",
    ".zsh_history", ".python_history", ".mysql_history", ".psql_history",
];
pub const DENIED_SUFFIXES: &[&str] = &[".pem", ".key", ".p12", ".pfx", ".jks", ".keystore", ".kdbx", ".ppk"];
pub const DENIED_PREFIXES: &[&str] = &[".env.", "credentials.", "secret.", "secrets."];
pub const TEMP_PREFIX: &str = ".nova-tmp-";
pub const MAX_SEARCH_SECONDS: f64 = 4.0;

#[derive(Debug, Clone)]
pub struct FileError {
    pub message: String,
    pub status: u16,
}

impl FileError {
    pub fn new(message: impl Into<String>, status: u16) -> Self {
        Self { message: message.into(), status }
    }
}

impl std::fmt::Display for FileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for FileError {}

impl From<FileError> for ApiError {
    fn from(err: FileError) -> Self {
        ApiError::new(
            axum::http::StatusCode::from_u16(err.status).unwrap_or(axum::http::StatusCode::BAD_REQUEST),
            err.message,
        )
    }
}

pub fn is_denied_name(name: &str) -> bool {
    let lowered = name.to_lowercase();
    if DENIED_EXACT.contains(&lowered.as_str()) {
        return true;
    }
    if DENIED_PREFIXES.iter().any(|prefix| lowered.starts_with(prefix)) {
        return true;
    }
    if DENIED_SUFFIXES.iter().any(|suffix| lowered.ends_with(suffix)) {
        return true;
    }
    false
}

fn validate_new_name(name: &str) -> Result<String, FileError> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." {
        return Err(FileError::new("Nom de fichier invalide.", 400));
    }
    if name.contains('/') || name.contains('\\') || name.contains('\0') {
        return Err(FileError::new("Le nom ne doit pas contenir de séparateur de dossier.", 400));
    }
    if name.chars().count() > 255 {
        return Err(FileError::new("Nom trop long.", 400));
    }
    if is_denied_name(name) {
        return Err(FileError::new("Ce nom de fichier est protégé pour des raisons de sécurité.", 403));
    }
    Ok(name.to_string())
}

fn iso_from_ts(ts: f64) -> String {
    let secs = ts.floor() as i64;
    let nanos = ((ts - ts.floor()) * 1_000_000_000.0).clamp(0.0, 999_999_999.0) as u32;
    DateTime::<Utc>::from_timestamp(secs, nanos)
        .map(crate::db::iso)
        .unwrap_or_else(|| "1970-01-01T00:00:00.000000+00:00".to_string())
}

/// `os.path.realpath` tolérant aux chemins inexistants (résout les liens existants et `..`).
pub fn realpath(path: &Path) -> PathBuf {
    if let Ok(resolved) = std::fs::canonicalize(path) {
        return resolved;
    }
    let mut existing = path.to_path_buf();
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    loop {
        if std::fs::symlink_metadata(&existing).is_ok() {
            break;
        }
        let Some(name) = existing.file_name().map(|n| n.to_os_string()) else {
            return path.to_path_buf();
        };
        rest.push(name);
        if !existing.pop() {
            return path.to_path_buf();
        }
    }
    let mut base = std::fs::canonicalize(&existing).unwrap_or(existing);
    for part in rest.into_iter().rev() {
        if part == "." {
            continue;
        }
        if part == ".." {
            base.pop();
            continue;
        }
        base.push(&part);
        if let Ok(meta) = std::fs::symlink_metadata(&base) {
            if meta.file_type().is_symlink() {
                if let Ok(resolved) = std::fs::canonicalize(&base) {
                    base = resolved;
                }
            }
        }
    }
    base
}

fn path_lexists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

fn is_writable(path: &Path) -> bool {
    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    unsafe { libc::access(cpath.as_ptr(), libc::W_OK) == 0 }
}

#[allow(dead_code)]
fn is_executable(path: &Path) -> bool {
    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    unsafe { libc::access(cpath.as_ptr(), libc::X_OK) == 0 }
}

fn lookup_uid(uid: u32) -> Option<String> {
    let wanted = uid.to_string();
    let text = std::fs::read_to_string("/etc/passwd").ok()?;
    for line in text.lines() {
        let mut parts = line.split(':');
        let name = parts.next()?;
        let _password = parts.next()?;
        let id = parts.next()?;
        if id.trim() == wanted && !name.is_empty() {
            return Some(name.to_string());
        }
    }
    None
}

fn lookup_gid(gid: u32) -> Option<String> {
    let wanted = gid.to_string();
    let text = std::fs::read_to_string("/etc/group").ok()?;
    for line in text.lines() {
        let mut parts = line.split(':');
        let name = parts.next()?;
        let _password = parts.next()?;
        let id = parts.next()?;
        if id.trim() == wanted && !name.is_empty() {
            return Some(name.to_string());
        }
    }
    None
}

fn owner_group(uid: u32, gid: u32) -> (String, String) {
    (
        lookup_uid(uid).unwrap_or_else(|| uid.to_string()),
        lookup_gid(gid).unwrap_or_else(|| gid.to_string()),
    )
}

/// Équivalent de `stat.filemode(mode)` (ex. `-rw-r--r--`).
fn filemode(mode: u32) -> String {
    let ft = mode & libc::S_IFMT;
    let kind = match ft {
        libc::S_IFDIR => 'd',
        libc::S_IFLNK => 'l',
        libc::S_IFREG => '-',
        libc::S_IFIFO => 'p',
        libc::S_IFSOCK => 's',
        libc::S_IFCHR => 'c',
        libc::S_IFBLK => 'b',
        _ => '?',
    };
    let mut out = String::with_capacity(10);
    out.push(kind);
    let bits: [(u32, char); 9] = [
        (libc::S_IRUSR, 'r'),
        (libc::S_IWUSR, 'w'),
        (libc::S_IXUSR, 'x'),
        (libc::S_IRGRP, 'r'),
        (libc::S_IWGRP, 'w'),
        (libc::S_IXGRP, 'x'),
        (libc::S_IROTH, 'r'),
        (libc::S_IWOTH, 'w'),
        (libc::S_IXOTH, 'x'),
    ];
    for (index, (bit, ch)) in bits.iter().enumerate() {
        let mut c = if mode & *bit != 0 { *ch } else { '-' };
        if index == 2 && mode & libc::S_ISUID != 0 {
            c = if c == 'x' { 's' } else { 'S' };
        }
        if index == 5 && mode & libc::S_ISGID != 0 {
            c = if c == 'x' { 's' } else { 'S' };
        }
        if index == 8 && mode & libc::S_ISVTX != 0 {
            c = if c == 'x' { 't' } else { 'T' };
        }
        out.push(c);
    }
    out
}

/// Racines par défaut (chemins réels, dédoublonnés).
pub fn default_roots(settings: &Settings) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for root in settings.file_roots() {
        let real = realpath(&root);
        if !roots.contains(&real) {
            roots.push(real);
        }
    }
    roots
}

/// Plan de téléversement : fichier temporaire dans le dossier de destination + cible finale.
pub struct UploadPlan {
    temp: tempfile::NamedTempFile,
    target: PathBuf,
    pub limit: u64,
}

impl UploadPlan {
    pub fn path(&self) -> &Path {
        self.temp.path()
    }
}

pub struct FileManager {
    settings: Arc<Settings>,
    explicit_roots: Option<Vec<PathBuf>>,
}

impl FileManager {
    pub fn new(settings: Arc<Settings>) -> Self {
        Self { settings, explicit_roots: None }
    }

    #[allow(dead_code)]
    pub fn with_roots(settings: Arc<Settings>, roots: Vec<PathBuf>) -> Self {
        let real = roots.iter().map(|r| realpath(r)).collect();
        Self { settings, explicit_roots: Some(real) }
    }

    pub fn roots(&self) -> Vec<PathBuf> {
        if let Some(explicit) = &self.explicit_roots {
            return explicit.clone();
        }
        default_roots(&self.settings)
    }

    // ------------------------------------------------------------------ validation
    fn check_components(&self, path: &Path, root: &Path) -> Result<(), FileError> {
        let Ok(rel) = path.strip_prefix(root) else {
            return Err(FileError::new("Accès refusé : chemin hors des dossiers autorisés.", 403));
        };
        for part in rel.components() {
            match part {
                Component::ParentDir => {
                    return Err(FileError::new("Accès refusé : traversée de répertoire interdite.", 403));
                }
                Component::Normal(name) => {
                    let text = name.to_string_lossy();
                    if is_denied_name(&text) {
                        return Err(FileError::new("Accès refusé : fichier ou dossier sensible.", 403));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn match_root(&self, real_path: &str) -> Result<PathBuf, FileError> {
        for root in self.roots() {
            let root_str = root.to_string_lossy().to_string();
            let prefix = format!("{}/", root_str.trim_end_matches('/'));
            if real_path == root_str || real_path.starts_with(&prefix) {
                return Ok(root);
            }
        }
        Err(FileError::new("Accès refusé : chemin hors des dossiers autorisés.", 403))
    }

    /// Résout un chemin et vérifie qu'il reste dans une racine autorisée.
    pub fn resolve(&self, path: &str, must_exist: bool, allow_root: bool) -> Result<(PathBuf, PathBuf), FileError> {
        if path.trim().is_empty() || path.contains('\0') {
            return Err(FileError::new("Chemin invalide.", 400));
        }
        if !Path::new(path).is_absolute() {
            return Err(FileError::new("Le chemin doit être absolu.", 400));
        }
        let real = realpath(Path::new(path));
        let root = self.match_root(&real.to_string_lossy())?;
        if !allow_root && real == root {
            return Err(FileError::new("Opération interdite sur la racine elle-même.", 403));
        }
        self.check_components(&real, &root)?;
        if must_exist && !real.exists() && !path_lexists(Path::new(path)) {
            return Err(FileError::new("Fichier ou dossier introuvable.", 404));
        }
        if !must_exist {
            let parent = real.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("/"));
            let parent_root = self.match_root(&parent.to_string_lossy())?;
            self.check_components(&parent, &parent_root)?;
            if real != parent_root {
                self.check_components(&real, &parent_root)?;
            }
        }
        Ok((real, root))
    }

    /// Valide un chemin de destination qui n'existe pas encore.
    pub fn resolve_new(&self, path: &str) -> Result<PathBuf, FileError> {
        if path.contains('\0') || !Path::new(path).is_absolute() {
            return Err(FileError::new("Chemin invalide.", 400));
        }
        let raw = Path::new(path);
        let raw_name = raw.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let name = validate_new_name(&raw_name)?;
        let raw_parent = raw.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("/"));
        let parent_real = realpath(&raw_parent);
        let parent_root = self.match_root(&parent_real.to_string_lossy())?;
        self.check_components(&parent_real, &parent_root)?;
        let target = parent_real.join(&name);
        self.check_components(&target, &parent_root)?;
        Ok(target)
    }

    // ------------------------------------------------------------------ métadonnées
    fn entry(&self, path: &Path, virtual_path: Option<&str>) -> Result<Value, FileError> {
        let lst = std::fs::symlink_metadata(path)
            .map_err(|e| FileError::new(format!("Fichier ou dossier introuvable : {e}"), 404))?;
        let file_type = lst.file_type();
        let is_link = file_type.is_symlink();
        let is_dir = file_type.is_dir();
        let is_file = file_type.is_file();
        let resolved = realpath(path);
        let resolved_str = resolved.to_string_lossy().to_string();
        let mut link_target: Option<String> = None;
        let mut link_valid = true;
        if is_link {
            link_target = std::fs::read_link(path).ok().map(|p| p.to_string_lossy().to_string());
            match self.match_root(&resolved_str) {
                Ok(root) => {
                    if resolved.exists() && self.check_components(&resolved, &root).is_err() {
                        link_valid = false;
                    }
                }
                Err(_) => {
                    link_valid = false;
                }
            }
        }
        let st = if is_link && resolved.exists() {
            std::fs::metadata(&resolved).unwrap_or_else(|_| lst.clone())
        } else {
            lst.clone()
        };
        let (owner, group) = owner_group(lst.uid(), lst.gid());
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let path_str = match virtual_path {
            Some(v) => v.to_string(),
            None => path.to_string_lossy().to_string(),
        };
        let modified_ts = st.mtime() as f64 + st.mtime_nsec() as f64 / 1e9;
        let modified = iso_from_ts(modified_ts);
        let created_ts = lst.ctime() as f64 + lst.ctime_nsec() as f64 / 1e9;
        let kind = if is_dir {
            "dir"
        } else if is_link {
            "symlink"
        } else if is_file {
            "file"
        } else {
            "other"
        };
        Ok(json!({
            "name": name,
            "path": path_str,
            "real_path": resolved_str,
            "type": kind,
            "is_dir": is_dir || (is_link && resolved.is_dir()),
            "size": if is_dir { 0 } else { st.size() },
            "modified": modified,
            "modified_ts": modified_ts,
            "created": iso_from_ts(created_ts),
            "permissions": filemode(lst.mode()),
            "mode": format!("0o{:o}", lst.mode() & 0o7777),
            "owner": owner,
            "group": group,
            "is_hidden": name.starts_with('.'),
            "is_symlink": is_link,
            "link_target": link_target,
            "link_valid": link_valid,
        }))
    }

    pub fn stat_path(&self, path: &str) -> Result<Value, FileError> {
        let (real, root) = self.resolve(path, true, true)?;
        let mut entry = self.entry(&real, None)?;
        if let Some(obj) = entry.as_object_mut() {
            obj.insert("root".into(), json!(root.to_string_lossy().to_string()));
            obj.insert("readable".into(), json!(is_readable(&real)));
            obj.insert("writable".into(), json!(is_writable(&real)));
        }
        Ok(entry)
    }

    // ------------------------------------------------------------------ listing
    fn virtual_roots(&self) -> Vec<Value> {
        let mut entries: Vec<Value> = Vec::new();
        for root in self.roots() {
            if !root.exists() {
                continue;
            }
            let root_str = root.to_string_lossy().to_string();
            if let Ok(mut e) = self.entry(&root, Some(root_str.as_str())) {
                if let Some(obj) = e.as_object_mut() {
                    obj.insert("name".into(), json!(root_str));
                    obj.insert("virtual".into(), json!(true));
                }
                entries.push(e);
            }
        }
        entries.sort_by(|a, b| {
            let an = a["name"].as_str().unwrap_or("");
            let bn = b["name"].as_str().unwrap_or("");
            an.cmp(bn)
        });
        entries
    }

    pub fn list_dir(
        &self,
        path: Option<&str>,
        show_hidden: bool,
        sort: &str,
        order: &str,
        search: Option<&str>,
    ) -> Result<Value, FileError> {
        let roots: Vec<String> = self.roots().iter().map(|r| r.to_string_lossy().to_string()).collect();
        let path_str = path.unwrap_or("");
        if path_str.is_empty() || path_str == "/" {
            let entries = self.virtual_roots();
            let total = entries.len();
            return Ok(json!({
                "path": "/",
                "virtual": true,
                "parent": null,
                "roots": roots,
                "entries": entries,
                "total": total,
                "search": null,
            }));
        }
        let (real, root) = self.resolve(path_str, true, true)?;
        if !real.exists() {
            return Err(FileError::new("Dossier introuvable.", 404));
        }
        if !real.is_dir() {
            return Err(FileError::new("Ce chemin n'est pas un dossier.", 400));
        }
        let parent = if real != root {
            real.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| "/".to_string())
        } else {
            "/".to_string()
        };
        if let Some(query) = search {
            let trimmed = query.trim().to_string();
            let entries = self.search_entries(&real, &trimmed, show_hidden);
            let total = entries.len();
            return Ok(json!({
                "path": real.to_string_lossy().to_string(),
                "virtual": false,
                "parent": parent,
                "roots": roots,
                "entries": entries,
                "total": total,
                "search": trimmed,
            }));
        }
        let read_dir = std::fs::read_dir(&real).map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => FileError::new("Permission refusée pour lire ce dossier.", 403),
            _ => FileError::new(format!("Impossible de lire le dossier : {e}"), 400),
        })?;
        let mut entries: Vec<Value> = Vec::new();
        for item in read_dir.flatten() {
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
            if let Ok(entry) = self.entry(&item.path(), None) {
                entries.push(entry);
            }
        }
        let reverse = order.eq_ignore_ascii_case("desc");
        let sort_key = match sort {
            "modified" | "size" | "type" => sort,
            _ => "name",
        };
        entries.sort_by(|a, b| {
            let ord = compare_entries(a, b, sort_key);
            if reverse {
                ord.reverse()
            } else {
                ord
            }
        });
        let total = entries.len();
        Ok(json!({
            "path": real.to_string_lossy().to_string(),
            "virtual": false,
            "parent": parent,
            "roots": roots,
            "entries": entries,
            "total": total,
            "search": null,
        }))
    }

    fn search_entries(&self, base: &Path, query: &str, show_hidden: bool) -> Vec<Value> {
        let max_results = self.settings.file_search_max_results;
        let needle = query.to_lowercase();
        let mut results: Vec<Value> = Vec::new();
        let started = Instant::now();
        let mut iter = walkdir::WalkDir::new(base).follow_links(false).into_iter();
        while let Some(next) = iter.next() {
            if started.elapsed().as_secs_f64() > MAX_SEARCH_SECONDS || results.len() >= max_results {
                break;
            }
            let Ok(entry) = next else {
                continue;
            };
            if entry.depth() == 0 {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let denied = is_denied_name(&name);
            let hidden = name.starts_with('.');
            if entry.file_type().is_dir() && (denied || (!show_hidden && hidden) || name == "__pycache__") {
                iter.skip_current_dir();
                continue;
            }
            if !show_hidden && hidden {
                continue;
            }
            if denied {
                continue;
            }
            if name.to_lowercase().contains(&needle) {
                if let Ok(e) = self.entry(entry.path(), None) {
                    results.push(e);
                }
            }
        }
        results.sort_by(|a, b| {
            let ad = a["is_dir"].as_bool().unwrap_or(false);
            let bd = b["is_dir"].as_bool().unwrap_or(false);
            bd.cmp(&ad).then_with(|| {
                let ap = a["path"].as_str().unwrap_or("").to_lowercase();
                let bp = b["path"].as_str().unwrap_or("").to_lowercase();
                ap.cmp(&bp)
            })
        });
        results
    }

    // ------------------------------------------------------------------ lecture / écriture
    pub fn read_text(&self, path: &str) -> Result<Value, FileError> {
        let (real, _root) = self.resolve(path, true, true)?;
        if !real.exists() {
            return Err(FileError::new("Fichier introuvable.", 404));
        }
        if !real.is_file() {
            return Err(FileError::new("Ce chemin n'est pas un fichier.", 400));
        }
        let limit = (self.settings.file_text_max_mb * 1024.0 * 1024.0).max(0.0) as u64;
        let st = std::fs::metadata(&real).map_err(|_| FileError::new("Fichier introuvable.", 404))?;
        let size = st.size();
        if size > limit {
            let limit_mio = (limit / (1024 * 1024)).max(1);
            return Err(FileError::new(
                format!(
                    "Fichier trop volumineux pour l'éditeur ({} Kio, limite {} Mio). Téléchargez-le à la place.",
                    size / 1024,
                    limit_mio
                ),
                413,
            ));
        }
        let raw = std::fs::read(&real).map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => FileError::new("Permission refusée pour lire ce fichier.", 403),
            _ => FileError::new(format!("Lecture impossible : {e}"), 400),
        })?;
        if raw.iter().take(8192).any(|b| *b == 0) {
            return Err(FileError::new(
                "Ce fichier semble binaire et ne peut pas être édité comme du texte.",
                415,
            ));
        }
        let content = match String::from_utf8(raw) {
            Ok(text) => text,
            Err(err) => err.into_bytes().iter().map(|b| *b as char).collect(),
        };
        let modified_ts = st.mtime() as f64 + st.mtime_nsec() as f64 / 1e9;
        let name = real.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        Ok(json!({
            "path": real.to_string_lossy().to_string(),
            "name": name,
            "content": content,
            "size": size,
            "encoding": "utf-8",
            "modified": iso_from_ts(modified_ts),
            "permissions": filemode(st.mode()),
        }))
    }

    pub fn write_text(&self, path: &str, content: &str, backup: Option<&dyn Fn(&str)>) -> Result<Value, FileError> {
        let limit = (self.settings.file_text_max_mb * 1024.0 * 1024.0).max(0.0) as u64;
        if content.len() as u64 > limit {
            return Err(FileError::new("Contenu trop volumineux.", 413));
        }
        let raw_path = Path::new(path);
        let lexists = path_lexists(raw_path);
        let is_link = lexists
            && std::fs::symlink_metadata(raw_path)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);
        let real: PathBuf;
        if lexists && !is_link {
            let (r, _root) = self.resolve(path, true, true)?;
            if !r.exists() {
                real = self.resolve_new(path)?;
            } else if r.is_dir() {
                return Err(FileError::new("Impossible d'écrire : ce chemin est un dossier.", 400));
            } else {
                real = r;
            }
        } else {
            if is_link {
                return Err(FileError::new("Écriture à travers un lien symbolique interdite.", 403));
            }
            real = self.resolve_new(path)?;
        }
        let parent = real.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("/"));
        if !parent.is_dir() {
            return Err(FileError::new("Le dossier parent n'existe pas.", 404));
        }
        if !is_writable(&parent) {
            return Err(FileError::new("Permission refusée pour écrire dans ce dossier.", 403));
        }
        let existed = real.exists();
        if existed {
            if let Some(cb) = backup {
                cb(&real.to_string_lossy());
            }
        }
        let mode = if existed {
            std::fs::metadata(&real).map(|m| m.mode() & 0o7777).unwrap_or(0o640)
        } else {
            0o640
        };
        let mut tmp = tempfile::Builder::new()
            .prefix(TEMP_PREFIX)
            .tempfile_in(&parent)
            .map_err(|e| FileError::new(format!("Écriture impossible : {e}"), 400))?;
        tmp.write_all(content.as_bytes())
            .map_err(|e| FileError::new(format!("Écriture impossible : {e}"), 400))?;
        tmp.as_file()
            .sync_all()
            .map_err(|e| FileError::new(format!("Écriture impossible : {e}"), 400))?;
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(mode))
            .map_err(|e| FileError::new(format!("Écriture impossible : {e}"), 400))?;
        tmp.persist(&real)
            .map_err(|e| FileError::new(format!("Écriture impossible : {}", e.error), 400))?;
        let st = std::fs::metadata(&real).map_err(|e| FileError::new(format!("Fichier introuvable : {e}"), 404))?;
        let modified_ts = st.mtime() as f64 + st.mtime_nsec() as f64 / 1e9;
        let name = real.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        Ok(json!({
            "path": real.to_string_lossy().to_string(),
            "name": name,
            "size": st.size(),
            "modified": iso_from_ts(modified_ts),
        }))
    }

    pub fn create_dir(&self, path: &str) -> Result<Value, FileError> {
        let target = self.resolve_new(path)?;
        if target.exists() {
            return Err(FileError::new("Un fichier ou dossier porte déjà ce nom.", 409));
        }
        let parent = target.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("/"));
        if !parent.is_dir() {
            return Err(FileError::new("Le dossier parent n'existe pas.", 404));
        }
        match std::fs::create_dir(&target) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                return Err(FileError::new("Permission refusée pour créer ce dossier.", 403));
            }
            Err(e) => return Err(FileError::new(format!("Impossible de créer le dossier : {e}"), 400)),
        }
        self.entry(&target, None)
    }

    pub fn delete(&self, path: &str, backup: Option<&dyn Fn(&str)>) -> Result<(), FileError> {
        let (real, _root) = self.resolve(path, true, false)?;
        if !path_lexists(&real) {
            return Err(FileError::new("Fichier ou dossier introuvable.", 404));
        }
        if let Some(cb) = backup {
            cb(&real.to_string_lossy());
        }
        let meta = std::fs::symlink_metadata(&real)
            .map_err(|_| FileError::new("Fichier ou dossier introuvable.", 404))?;
        let result = if meta.file_type().is_dir() && !meta.file_type().is_symlink() {
            std::fs::remove_dir_all(&real)
        } else {
            std::fs::remove_file(&real)
        };
        match result {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                Err(FileError::new("Permission refusée pour supprimer cet élément.", 403))
            }
            Err(e) => Err(FileError::new(format!("Suppression impossible : {e}"), 400)),
        }
    }

    pub fn rename(&self, path: &str, new_name: &str) -> Result<Value, FileError> {
        let (real, root) = self.resolve(path, true, false)?;
        if !path_lexists(&real) {
            return Err(FileError::new("Fichier ou dossier introuvable.", 404));
        }
        let clean = validate_new_name(new_name)?;
        let parent = real.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("/"));
        let target = parent.join(&clean);
        self.check_components(&target, &root)?;
        self.resolve_new(&target.to_string_lossy())?;
        if target.exists() {
            return Err(FileError::new("Un fichier ou dossier porte déjà ce nom.", 409));
        }
        match std::fs::rename(&real, &target) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                return Err(FileError::new("Permission refusée pour renommer cet élément.", 403));
            }
            Err(e) => return Err(FileError::new(format!("Renommage impossible : {e}"), 400)),
        }
        self.entry(&target, None)
    }

    pub fn copy(&self, source: &str, destination: &str) -> Result<Value, FileError> {
        let (src, _src_root) = self.resolve(source, true, false)?;
        if !path_lexists(&src) {
            return Err(FileError::new("Source introuvable.", 404));
        }
        let dst = self.resolve_new(destination)?;
        if path_lexists(&dst) {
            return Err(FileError::new("La destination existe déjà.", 409));
        }
        let src_real = realpath(&src);
        let src_str = src_real.to_string_lossy().to_string();
        let dst_str = dst.to_string_lossy().to_string();
        if src_real == dst || dst_str.starts_with(&format!("{}/", src_str.trim_end_matches('/'))) {
            return Err(FileError::new("Impossible de copier un dossier dans lui-même.", 400));
        }
        match copy_recursive(&src, &dst) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                return Err(FileError::new("Permission refusée pour copier cet élément.", 403));
            }
            Err(e) => return Err(FileError::new(format!("Copie impossible : {e}"), 400)),
        }
        self.entry(&dst, None)
    }

    pub fn move_entry(&self, source: &str, destination: &str) -> Result<Value, FileError> {
        let (src, _src_root) = self.resolve(source, true, false)?;
        if !path_lexists(&src) {
            return Err(FileError::new("Source introuvable.", 404));
        }
        let dst = self.resolve_new(destination)?;
        if path_lexists(&dst) {
            return Err(FileError::new("La destination existe déjà.", 409));
        }
        let src_real = realpath(&src);
        let src_str = src_real.to_string_lossy().to_string();
        let dst_str = dst.to_string_lossy().to_string();
        if src_real == dst || dst_str.starts_with(&format!("{}/", src_str.trim_end_matches('/'))) {
            return Err(FileError::new("Impossible de déplacer un dossier dans lui-même.", 400));
        }
        let moved = match std::fs::rename(&src, &dst) {
            Ok(_) => Ok(()),
            Err(e) if e.raw_os_error() == Some(libc::EXDEV) => copy_recursive(&src, &dst).and_then(|_| {
                if src.is_dir() && !std::fs::symlink_metadata(&src).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
                    std::fs::remove_dir_all(&src)
                } else {
                    std::fs::remove_file(&src)
                }
            }),
            Err(e) => Err(e),
        };
        match moved {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                return Err(FileError::new("Permission refusée pour déplacer cet élément.", 403));
            }
            Err(e) => return Err(FileError::new(format!("Déplacement impossible : {e}"), 400)),
        }
        self.entry(&dst, None)
    }

    // ------------------------------------------------------------------ téléversement
    pub fn begin_upload(
        &self,
        directory: &str,
        filename: &str,
        backup: Option<&dyn Fn(&str)>,
    ) -> Result<UploadPlan, FileError> {
        let (real_dir, _root) = self.resolve(directory, true, true)?;
        if !real_dir.is_dir() {
            return Err(FileError::new("Le dossier de destination est invalide.", 400));
        }
        let normalized = filename.replace('\\', "/");
        let base_name = normalized.rsplit('/').next().unwrap_or("").to_string();
        let clean = validate_new_name(&base_name)?;
        if !is_writable(&real_dir) {
            return Err(FileError::new("Permission refusée pour écrire dans ce dossier.", 403));
        }
        let target = real_dir.join(&clean);
        if path_lexists(&target) {
            if let Some(cb) = backup {
                cb(&target.to_string_lossy());
            }
        }
        let limit = (self.settings.file_upload_max_mb * 1024.0 * 1024.0).max(0.0) as u64;
        let temp = tempfile::Builder::new()
            .prefix(TEMP_PREFIX)
            .tempfile_in(&real_dir)
            .map_err(|e| FileError::new(format!("Téléversement impossible : {e}"), 400))?;
        Ok(UploadPlan { temp, target, limit })
    }

    pub fn finish_upload(&self, plan: UploadPlan) -> Result<Value, FileError> {
        let UploadPlan { temp, target, limit: _ } = plan;
        temp.as_file()
            .sync_all()
            .map_err(|e| FileError::new(format!("Téléversement impossible : {e}"), 400))?;
        std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o640))
            .map_err(|e| FileError::new(format!("Téléversement impossible : {e}"), 400))?;
        temp.persist(&target)
            .map_err(|e| FileError::new(format!("Téléversement impossible : {}", e.error), 400))?;
        self.entry(&target, None)
    }

    #[allow(dead_code)]
    pub fn save_upload(
        &self,
        directory: &str,
        filename: &str,
        data: &[u8],
        backup: Option<&dyn Fn(&str)>,
    ) -> Result<Value, FileError> {
        let plan = self.begin_upload(directory, filename, backup)?;
        if data.len() as u64 > plan.limit {
            return Err(file_too_large(self.settings.file_upload_max_mb));
        }
        {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(plan.path())
                .map_err(|e| FileError::new(format!("Téléversement impossible : {e}"), 400))?;
            file.write_all(data)
                .map_err(|e| FileError::new(format!("Téléversement impossible : {e}"), 400))?;
        }
        self.finish_upload(plan)
    }

    pub fn download_path(&self, path: &str) -> Result<(PathBuf, String), FileError> {
        let (real, _root) = self.resolve(path, true, true)?;
        if !real.exists() {
            return Err(FileError::new("Fichier introuvable.", 404));
        }
        if real.is_dir() {
            return Err(FileError::new(
                "Impossible de télécharger un dossier. Sélectionnez un fichier.",
                400,
            ));
        }
        let name = real.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "fichier".to_string());
        Ok((real, name))
    }
}

pub fn file_too_large(max_mb: f64) -> FileError {
    let text = if max_mb.fract() == 0.0 {
        format!("{max_mb:.1}")
    } else {
        format!("{max_mb}")
    };
    FileError::new(format!("Fichier trop volumineux (limite {text} Mio)."), 413)
}

fn is_readable(path: &Path) -> bool {
    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    unsafe { libc::access(cpath.as_ptr(), libc::R_OK) == 0 }
}

fn compare_entries(a: &Value, b: &Value, sort: &str) -> Ordering {
    let a_dir = a["is_dir"].as_bool().unwrap_or(false);
    let b_dir = b["is_dir"].as_bool().unwrap_or(false);
    let dir_ord = b_dir.cmp(&a_dir);
    if dir_ord != Ordering::Equal {
        return dir_ord;
    }
    match sort {
        "modified" => {
            let av = a["modified_ts"].as_f64().unwrap_or(0.0);
            let bv = b["modified_ts"].as_f64().unwrap_or(0.0);
            av.partial_cmp(&bv).unwrap_or(Ordering::Equal)
        }
        "size" => {
            let av = a["size"].as_i64().unwrap_or(0);
            let bv = b["size"].as_i64().unwrap_or(0);
            av.cmp(&bv)
        }
        "type" => {
            let at = a["type"].as_str().unwrap_or("");
            let bt = b["type"].as_str().unwrap_or("");
            let an = a["name"].as_str().unwrap_or("").to_lowercase();
            let bn = b["name"].as_str().unwrap_or("").to_lowercase();
            at.cmp(bt).then_with(|| an.cmp(&bn))
        }
        _ => {
            let an = a["name"].as_str().unwrap_or("").to_lowercase();
            let bn = b["name"].as_str().unwrap_or("").to_lowercase();
            an.cmp(&bn)
        }
    }
}

fn copy_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(src)?;
    let ft = meta.file_type();
    if ft.is_symlink() {
        let target = std::fs::read_link(src)?;
        std::os::unix::fs::symlink(target, dst)?;
    } else if ft.is_dir() {
        std::fs::create_dir(dst)?;
        let _ = std::fs::set_permissions(dst, meta.permissions());
        for item in std::fs::read_dir(src)? {
            let item = item?;
            copy_recursive(&item.path(), &dst.join(item.file_name()))?;
        }
    } else {
        std::fs::copy(src, dst)?;
    }
    Ok(())
}
