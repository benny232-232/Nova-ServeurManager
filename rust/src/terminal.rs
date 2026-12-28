//! Terminal Linux interactif : vraies sessions PTY (bash, etc.) reliées par WebSocket.
//! Portage de `backend/app/terminal/manager.py`.
//!
//! Chaque session conserve son répertoire courant, ses variables d'environnement et son
//! historique tant qu'elle est vivante. Le shell tourne sous l'utilisateur du service NOVA
//! (jamais root) avec un environnement nettoyé (aucun secret NOVA).
use crate::config::Settings;
use crate::error::ApiError;
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use chrono::{DateTime, Utc};
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::CStr;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
pub struct TerminalError(pub String);

impl std::fmt::Display for TerminalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for TerminalError {}

impl From<TerminalError> for ApiError {
    fn from(err: TerminalError) -> Self {
        ApiError::bad_request(err.0)
    }
}

fn safe_int(value: i64, _default: i64, minimum: i64, maximum: i64) -> i64 {
    value.clamp(minimum, maximum)
}

enum ClientMsg {
    Bytes(Vec<u8>),
    Exit(Option<i32>),
    #[allow(dead_code)]
    Error(String),
}

struct ClientHandle {
    id: u64,
    tx: mpsc::UnboundedSender<ClientMsg>,
}

async fn send_value(socket: &mut WebSocket, value: Value) -> Result<(), axum::Error> {
    let text = serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string());
    socket.send(Message::Text(text.into())).await
}

pub struct TerminalSession {
    pub id: String,
    pub user_id: i64,
    #[allow(dead_code)]
    pub username: String,
    pub shell: String,
    pub cwd: String,
    pub created_at: DateTime<Utc>,
    cols: AtomicU16,
    rows: AtomicU16,
    alive: AtomicBool,
    exit_code: Mutex<Option<i32>>,
    last_activity: Mutex<Instant>,
    buffer: Mutex<Vec<u8>>,
    clients: Mutex<Vec<ClientHandle>>,
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    killer: Mutex<Option<Box<dyn ChildKiller + Send + Sync>>>,
    pid: Option<u32>,
    next_client_id: AtomicU64,
}

impl TerminalSession {
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    pub fn meta(&self) -> Value {
        let attached = self.clients.lock().map(|g| g.len()).unwrap_or(0);
        let exit_code = self.exit_code.lock().map(|g| *g).unwrap_or(None);
        json!({
            "id": self.id,
            "shell": self.shell,
            "cwd": self.cwd,
            "cols": self.cols.load(Ordering::SeqCst),
            "rows": self.rows.load(Ordering::SeqCst),
            "created_at": crate::db::iso(self.created_at),
            "alive": self.is_alive(),
            "exit_code": exit_code,
            "attached_clients": attached,
            "busy": attached > 0,
        })
    }

    fn touch(&self) {
        if let Ok(mut guard) = self.last_activity.lock() {
            *guard = Instant::now();
        }
    }

    fn idle_for(&self) -> Duration {
        self.last_activity.lock().map(|g| g.elapsed()).unwrap_or_default()
    }

    #[allow(dead_code)]
    fn client_count(&self) -> usize {
        self.clients.lock().map(|g| g.len()).unwrap_or(0)
    }

    fn append_buffer(&self, data: &[u8], limit: usize) {
        if let Ok(mut buffer) = self.buffer.lock() {
            buffer.extend_from_slice(data);
            if buffer.len() > limit {
                let excess = buffer.len() - limit;
                buffer.drain(..excess);
            }
        }
    }

    fn broadcast_bytes(&self, data: &[u8]) {
        let Ok(mut clients) = self.clients.lock() else {
            return;
        };
        if clients.is_empty() {
            return;
        }
        clients.retain(|client| client.tx.send(ClientMsg::Bytes(data.to_vec())).is_ok());
    }

    fn broadcast_exit(&self, code: Option<i32>) {
        let Ok(mut clients) = self.clients.lock() else {
            return;
        };
        for client in clients.iter() {
            let _ = client.tx.send(ClientMsg::Exit(code));
        }
        clients.clear();
    }

    pub fn write_input(&self, data: &str) -> Result<(), TerminalError> {
        if !self.is_alive() {
            return Err(TerminalError("Session terminée.".into()));
        }
        let mut guard = self
            .writer
            .lock()
            .map_err(|_| TerminalError("Écriture impossible dans le terminal.".into()))?;
        let Some(writer) = guard.as_mut() else {
            return Err(TerminalError("Session terminée.".into()));
        };
        writer
            .write_all(data.as_bytes())
            .map_err(|e| TerminalError(format!("Écriture impossible dans le terminal : {e}")))?;
        let _ = writer.flush();
        drop(guard);
        self.touch();
        Ok(())
    }

    pub fn resize(&self, cols: i64, rows: i64) {
        let cur_cols = self.cols.load(Ordering::SeqCst) as i64;
        let cur_rows = self.rows.load(Ordering::SeqCst) as i64;
        let cols = safe_int(cols, cur_cols, 20, 500);
        let rows = safe_int(rows, cur_rows, 5, 300);
        self.cols.store(cols as u16, Ordering::SeqCst);
        self.rows.store(rows as u16, Ordering::SeqCst);
        if !self.is_alive() {
            return;
        }
        if let Ok(guard) = self.master.lock() {
            if let Some(master) = guard.as_ref() {
                let _ = master.resize(PtySize {
                    rows: rows as u16,
                    cols: cols as u16,
                    pixel_width: 0,
                    pixel_height: 0,
                });
            }
        }
        if let Some(pid) = self.pid {
            unsafe {
                libc::kill(-(pid as i32), libc::SIGWINCH);
            }
        }
    }
}

fn current_user() -> (String, String) {
    unsafe {
        let mut buf = vec![0 as libc::c_char; 16384];
        let mut pwd: libc::passwd = std::mem::zeroed();
        let mut result: *mut libc::passwd = std::ptr::null_mut();
        let rc = libc::getpwuid_r(libc::getuid(), &mut pwd, buf.as_mut_ptr(), buf.len(), &mut result);
        if rc == 0 && !result.is_null() {
            let home = if pwd.pw_dir.is_null() {
                String::new()
            } else {
                CStr::from_ptr(pwd.pw_dir).to_string_lossy().to_string()
            };
            let name = if pwd.pw_name.is_null() {
                String::new()
            } else {
                CStr::from_ptr(pwd.pw_name).to_string_lossy().to_string()
            };
            if !home.is_empty() && !name.is_empty() {
                return (home, name);
            }
        }
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let user = std::env::var("USER").unwrap_or_default();
    (
        if home.is_empty() { "/tmp".to_string() } else { home },
        if user.is_empty() { "nova".to_string() } else { user },
    )
}

/// Langue du système (Fedora : /etc/locale.conf), pour un terminal identique
/// à celui du bureau. LC_ALL n'est pas défini : il neutraliserait LANG.
fn system_locale() -> String {
    if let Ok(text) = std::fs::read_to_string("/etc/locale.conf") {
        for line in text.lines() {
            let line = line.trim();
            if let Some(value) = line.strip_prefix("LANG=") {
                let value = value.trim().trim_matches('"').trim_matches('\'');
                if !value.is_empty() {
                    return value.to_string();
                }
            }
        }
    }
    "C.UTF-8".into()
}

/// Shells qui acceptent -l (shell de connexion : /etc/profile, ~/.bash_profile, ~/.bashrc).
fn is_login_shell(shell: &str) -> bool {
    matches!(
        Path::new(shell).file_name().and_then(|n| n.to_str()).unwrap_or(""),
        "bash" | "sh" | "zsh" | "fish" | "ksh" | "dash" | "mksh" | "tcsh"
    )
}

fn clean_env(shell: &str) -> Vec<(String, String)> {
    let (home, user) = current_user();
    let name = Path::new(shell)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    let mut env = vec![
        ("HOME".to_string(), home.clone()),
        ("USER".to_string(), user.clone()),
        ("LOGNAME".to_string(), user),
        ("SHELL".to_string(), shell.to_string()),
        ("TERM".to_string(), "xterm-256color".to_string()),
        ("COLORTERM".to_string(), "truecolor".to_string()),
        ("LANG".to_string(), system_locale()),
        (
            "PATH".to_string(),
            "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".to_string(),
        ),
    ];
    let home_trim = home.trim_end_matches('/');
    match name.as_str() {
        "zsh" => {
            env.push(("HISTFILE".into(), format!("{home_trim}/.zsh_history")));
            env.push(("HISTSIZE".into(), "10000".into()));
            env.push(("SAVEHIST".into(), "10000".into()));
        }
        "bash" | "sh" | "ksh" | "dash" | "mksh" => {
            env.push(("HISTFILE".into(), format!("{home_trim}/.bash_history")));
            env.push(("HISTSIZE".into(), "10000".into()));
        }
        _ => {}
    }
    env
}

/// Vrai si le répertoire existe ET est traversable par le service (access X_OK).
/// Un simple `is_dir()` ne suffit pas : `stat()` ne demande que le droit de traverser
/// le parent, alors que `chdir()` exige le droit X sur le dossier lui-même. Avec
/// `/home/nova-admin` en 0700, le shell échouait au démarrage (« Permission denied »).
fn is_searchable_dir(path: &str) -> bool {
    use std::ffi::CString;
    if path.is_empty() || !Path::new(path).is_dir() {
        return false;
    }
    let Ok(cpath) = CString::new(path.as_bytes()) else {
        return false;
    };
    unsafe { libc::access(cpath.as_ptr(), libc::X_OK) == 0 }
}

fn resolve_cwd(settings: &Settings) -> String {
    let (home, _) = current_user();
    for candidate in [settings.terminal_cwd.clone(), home, "/".to_string()] {
        if is_searchable_dir(&candidate) {
            return candidate;
        }
    }
    "/".into()
}

/// Nom lisible du shell dans l'interface : compte Fedora, compte nova, ou nom du binaire.
fn shell_label(path: &str, settings: &Settings) -> String {
    let name = Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string());
    match name.as_str() {
        "nova-terminal-shell" => {
            let runas = settings.terminal_runas_user.trim();
            if runas.is_empty() { name } else { runas.to_string() }
        }
        "nova-terminal-shell-nova" => "nova".to_string(),
        _ => name,
    }
}

fn is_executable(path: &Path) -> bool {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    unsafe { libc::access(cpath.as_ptr(), libc::X_OK) == 0 }
}

/// Tue le processus (groupe de processus) de la session.
fn kill_proc(session: &TerminalSession, force: bool) {
    if !session.is_alive() {
        return;
    }
    let sig = if force { libc::SIGKILL } else { libc::SIGTERM };
    if let Some(pid) = session.pid {
        let rc = unsafe { libc::kill(-(pid as i32), sig) };
        if rc != 0 {
            unsafe {
                libc::kill(pid as i32, sig);
            }
        }
    }
    if force {
        if let Ok(mut guard) = session.killer.lock() {
            if let Some(killer) = guard.as_mut() {
                let _ = killer.kill();
            }
        }
    }
}

/// Finalise une session terminée : retire de la carte, libère le PTY et prévient les clients.
fn finalize(mgr: &Arc<TerminalManager>, session_id: &str, exit_code: Option<i32>) {
    let session = match mgr.sessions.lock() {
        Ok(mut map) => map.remove(session_id),
        Err(_) => None,
    };
    let Some(session) = session else {
        return;
    };
    if !session.alive.swap(false, Ordering::SeqCst) {
        return;
    }
    {
        let mut code = match session.exit_code.lock() {
            Ok(guard) => guard,
            Err(_) => return,
        };
        if code.is_none() {
            *code = exit_code;
        }
    }
    if let Ok(mut guard) = session.writer.lock() {
        let _ = guard.take();
    }
    if let Ok(mut guard) = session.killer.lock() {
        let _ = guard.take();
    }
    let master = match session.master.lock() {
        Ok(mut guard) => guard.take(),
        Err(_) => None,
    };
    drop(master);
    let final_code = session.exit_code.lock().map(|g| *g).unwrap_or(exit_code);
    session.broadcast_exit(final_code);
}

pub struct TerminalManager {
    sessions: Mutex<HashMap<String, Arc<TerminalSession>>>,
    cleanup_started: AtomicBool,
    settings: Mutex<Option<Settings>>,
}

static MANAGER: LazyLock<Arc<TerminalManager>> = LazyLock::new(|| Arc::new(TerminalManager::new()));

/// Gestionnaire global des sessions terminal.
pub fn manager() -> &'static Arc<TerminalManager> {
    &MANAGER
}

/// Lance la boucle de nettoyage périodique (sessions inactives sans client).
pub fn start_cleanup() {
    manager().start_cleanup();
}

impl Default for TerminalManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TerminalManager {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            cleanup_started: AtomicBool::new(false),
            settings: Mutex::new(None),
        }
    }

    // ------------------------------------------------------------------ shells
    pub fn available_shells(&self, settings: &Settings) -> Vec<Value> {
        let mut shells: Vec<Value> = Vec::new();
        for path in settings.terminal_shells() {
            let p = Path::new(&path);
            if p.is_file() && is_executable(p) {
                let name = shell_label(&path, settings);
                shells.push(json!({ "path": path, "name": name }));
            }
        }
        shells
    }

    fn pick_shell(&self, settings: &Settings, requested: Option<&str>) -> Result<String, TerminalError> {
        let available: Vec<String> = self
            .available_shells(settings)
            .iter()
            .filter_map(|s| s["path"].as_str().map(|p| p.to_string()))
            .collect();
        if available.is_empty() {
            return Err(TerminalError("Aucun shell disponible sur ce serveur.".into()));
        }
        if let Some(req) = requested {
            if !req.is_empty() {
                if available.iter().any(|s| s == req) {
                    return Ok(req.to_string());
                }
                return Err(TerminalError("Shell non autorisé ou introuvable.".into()));
            }
        }
        if available.iter().any(|s| s == &settings.terminal_default_shell) {
            return Ok(settings.terminal_default_shell.clone());
        }
        if available.iter().any(|s| s == "/bin/bash") {
            return Ok("/bin/bash".into());
        }
        let mut sorted = available;
        sorted.sort();
        Ok(sorted.remove(0))
    }

    // ------------------------------------------------------------------ création
    pub fn create_session(
        &self,
        settings: &Settings,
        user_id: i64,
        username: &str,
        shell: Option<&str>,
        cols: i64,
        rows: i64,
    ) -> Result<Arc<TerminalSession>, TerminalError> {
        if let Ok(mut guard) = self.settings.lock() {
            *guard = Some(settings.clone());
        }
        if !settings.terminal_enabled {
            return Err(TerminalError("Le terminal est désactivé dans la configuration.".into()));
        }
        let own = self
            .sessions
            .lock()
            .map(|map| map.values().filter(|s| s.user_id == user_id && s.is_alive()).count())
            .unwrap_or(0);
        if own >= settings.terminal_max_sessions_per_user {
            return Err(TerminalError(format!(
                "Nombre maximal de sessions simultanées atteint ({}).",
                settings.terminal_max_sessions_per_user
            )));
        }
        let shell_path = self.pick_shell(settings, shell)?;
        let cols = safe_int(cols, 120, 20, 500);
        let rows = safe_int(rows, 30, 5, 300);
        let env = clean_env(&shell_path);
        let cwd = resolve_cwd(settings);

        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: rows as u16,
                cols: cols as u16,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| TerminalError(format!("Impossible de démarrer le shell : {e}")))?;

        let mut cmd = CommandBuilder::new(&shell_path);
        // Comme un terminal ouvert sur la machine : shell de connexion interactif.
        // Le lanceur installé par install.sh (--terminal-runas) fixe lui-même -il.
        let shell_name = Path::new(&shell_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        if shell_name != "nova-terminal-shell" && shell_name != "nova-terminal-shell-nova" {
            cmd.arg(if is_login_shell(&shell_path) { "-l" } else { "-i" });
        }
        cmd.cwd(cwd.as_str());
        cmd.env_clear();
        for (key, value) in &env {
            cmd.env(key, value);
        }
        let mut child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| {
                TerminalError(format!(
                    "Impossible de démarrer le shell {shell_path} dans {cwd} : {e}"
                ))
            })?;
        let pid = child.process_id();
        let killer = child.clone_killer();
        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| TerminalError(format!("Impossible de démarrer le shell : {e}")))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| TerminalError(format!("Impossible de démarrer le shell : {e}")))?;
        drop(pair.slave);

        let session = Arc::new(TerminalSession {
            id: uuid::Uuid::new_v4().simple().to_string(),
            user_id,
            username: username.to_string(),
            shell: shell_path,
            cwd,
            created_at: Utc::now(),
            cols: AtomicU16::new(cols as u16),
            rows: AtomicU16::new(rows as u16),
            alive: AtomicBool::new(true),
            exit_code: Mutex::new(None),
            last_activity: Mutex::new(Instant::now()),
            buffer: Mutex::new(Vec::new()),
            clients: Mutex::new(Vec::new()),
            writer: Mutex::new(Some(writer)),
            master: Mutex::new(Some(pair.master)),
            killer: Mutex::new(Some(killer)),
            pid,
            next_client_id: AtomicU64::new(1),
        });

        if let Ok(mut map) = self.sessions.lock() {
            map.insert(session.id.clone(), session.clone());
        }

        // Thread de lecture du PTY (bloquant) -> tampon + diffusion aux clients.
        let weak_reader = Arc::downgrade(&session);
        let mgr_reader = manager().clone();
        let id_reader = session.id.clone();
        let limit = settings.terminal_scrollback_kb.max(1) * 1024;
        let _ = std::thread::Builder::new().name("nova-pty-read".into()).spawn(move || {
            let mut reader = reader;
            let mut buf = [0u8; 65536];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let Some(sess) = weak_reader.upgrade() else {
                            break;
                        };
                        sess.append_buffer(&buf[..n], limit);
                        sess.broadcast_bytes(&buf[..n]);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            drop(reader);
            // Filet de sécurité : si le processus n'a pas déjà été finalisé par le waiter.
            if let Some(sess) = weak_reader.upgrade() {
                std::thread::sleep(Duration::from_millis(400));
                if sess.is_alive() {
                    let code = sess.exit_code.lock().map(|g| *g).unwrap_or(None);
                    finalize(&mgr_reader, &id_reader, code);
                }
            }
        });

        // Thread d'attente du processus enfant -> code de sortie + finalisation.
        let weak_waiter = Arc::downgrade(&session);
        let mgr_waiter = manager().clone();
        let id_waiter = session.id.clone();
        let _ = std::thread::Builder::new().name("nova-pty-wait".into()).spawn(move || {
            let code = match child.wait() {
                Ok(status) => Some(status.exit_code() as i32),
                Err(_) => None,
            };
            if let Some(sess) = weak_waiter.upgrade() {
                if let Ok(mut guard) = sess.exit_code.lock() {
                    if guard.is_none() {
                        *guard = code;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(50));
            finalize(&mgr_waiter, &id_waiter, code);
        });

        Ok(session)
    }

    pub fn get_session(&self, session_id: &str) -> Option<Arc<TerminalSession>> {
        self.sessions.lock().ok().and_then(|map| map.get(session_id).cloned())
    }

    pub fn list_sessions(&self, user_id: Option<i64>) -> Vec<Value> {
        let sessions: Vec<Arc<TerminalSession>> = self
            .sessions
            .lock()
            .map(|map| {
                map.values()
                    .filter(|s| user_id.is_none() || user_id == Some(s.user_id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        sessions.iter().map(|s| s.meta()).collect()
    }

    pub async fn close_session(self: &Arc<Self>, session_id: &str, user_id: Option<i64>) -> bool {
        let Some(session) = self.get_session(session_id) else {
            return false;
        };
        if let Some(uid) = user_id {
            if session.user_id != uid {
                return false;
            }
        }
        kill_proc(&session, false);
        let mut waited = 0u64;
        while session.is_alive() && waited < 1500 {
            tokio::time::sleep(Duration::from_millis(25)).await;
            waited += 25;
        }
        if session.is_alive() {
            kill_proc(&session, true);
            let mut waited_force = 0u64;
            while session.is_alive() && waited_force < 500 {
                tokio::time::sleep(Duration::from_millis(25)).await;
                waited_force += 25;
            }
        }
        if session.is_alive() {
            let code = session.exit_code.lock().map(|g| *g).unwrap_or(None);
            finalize(self, session_id, code);
        }
        true
    }

    // ------------------------------------------------------------------ nettoyage
    pub fn start_cleanup(self: &Arc<Self>) {
        if self.cleanup_started.swap(true, Ordering::SeqCst) {
            return;
        }
        if tokio::runtime::Handle::try_current().is_err() {
            self.cleanup_started.store(false, Ordering::SeqCst);
            return;
        }
        let mgr = Arc::clone(self);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                let timeout_secs = mgr
                    .settings
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| s.terminal_idle_timeout_minutes * 60))
                    .unwrap_or(7200);
                let sessions: Vec<Arc<TerminalSession>> = mgr
                    .sessions
                    .lock()
                    .map(|map| map.values().cloned().collect())
                    .unwrap_or_default();
                for session in sessions {
                    if !session.is_alive() {
                        let code = session.exit_code.lock().map(|g| *g).unwrap_or(None);
                        finalize(&mgr, &session.id, code);
                        continue;
                    }
                    if session.client_count() == 0 && session.idle_for().as_secs() as i64 > timeout_secs {
                        let id = session.id.clone();
                        mgr.close_session(&id, None).await;
                    }
                }
            }
        });
    }

    pub async fn close_all(self: &Arc<Self>) {
        let ids: Vec<String> = self
            .sessions
            .lock()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        for id in ids {
            self.close_session(&id, None).await;
        }
    }
}

/// Attache un client WebSocket à une session (après authentification et vérifications).
pub async fn attach(session: Arc<TerminalSession>, mut socket: WebSocket) {
    if !session.is_alive() {
        let _ = socket
            .send(Message::Close(Some(CloseFrame { code: 4404, reason: "".into() })))
            .await;
        return;
    }
    let client_id = session.next_client_id.fetch_add(1, Ordering::SeqCst);
    let (tx, mut rx) = mpsc::unbounded_channel::<ClientMsg>();
    match session.clients.lock() {
        Ok(mut clients) => clients.push(ClientHandle { id: client_id, tx: tx.clone() }),
        Err(_) => return,
    }
    session.touch();
    {
        let buffered = session.buffer.lock().map(|b| b.clone()).unwrap_or_default();
        if !buffered.is_empty() {
            let _ = tx.send(ClientMsg::Bytes(buffered));
        }
    }

    loop {
        tokio::select! {
            outgoing = rx.recv() => {
                match outgoing {
                    Some(ClientMsg::Bytes(data)) => {
                        if socket.send(Message::Binary(data.into())).await.is_err() {
                            break;
                        }
                    }
                    Some(ClientMsg::Exit(code)) => {
                        let _ = send_value(&mut socket, json!({"type": "exit", "code": code})).await;
                        break;
                    }
                    Some(ClientMsg::Error(message)) => {
                        if send_value(&mut socket, json!({"type": "error", "message": message})).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        session.touch();
                        let Ok(payload) = serde_json::from_str::<Value>(text.as_str()) else {
                            continue;
                        };
                        let Some(obj) = payload.as_object() else {
                            continue;
                        };
                        match obj.get("type").and_then(|v| v.as_str()) {
                            Some("input") => {
                                if let Some(data) = obj.get("data").and_then(|v| v.as_str()) {
                                    if let Err(exc) = session.write_input(data) {
                                        let _ = send_value(&mut socket, json!({"type": "error", "message": exc.0})).await;
                                        break;
                                    }
                                }
                            }
                            Some("resize") => {
                                let cols = obj.get("cols").and_then(|v| v.as_i64()).unwrap_or(session.cols.load(Ordering::SeqCst) as i64);
                                let rows = obj.get("rows").and_then(|v| v.as_i64()).unwrap_or(session.rows.load(Ordering::SeqCst) as i64);
                                session.resize(cols, rows);
                            }
                            Some("ping") => {
                                if send_value(&mut socket, json!({"type": "pong"})).await.is_err() {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    Some(Ok(Message::Binary(data))) => {
                        if let Ok(text) = std::str::from_utf8(&data) {
                            session.touch();
                            if session.write_input(text).is_err() {
                                break;
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }

    if let Ok(mut clients) = session.clients.lock() {
        clients.retain(|client| client.id != client_id);
    }
}
