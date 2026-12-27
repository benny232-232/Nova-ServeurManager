//! Terminal IA : exécution contrôlée de scripts Python et pip dans l'environnement du projet.
//!
//! Portage de `backend/app/ai/runner.py` :
//! - aucun shell : découpage strict façon shlex, allowlist d'exécutables (python, python3, pip, pip3) ;
//! - environnement nettoyé (aucun secret NOVA_*), répertoire de travail = racine du projet ;
//! - limites de ressources : mémoire (RLIMIT_AS), temps CPU (RLIMIT_CPU), priorité (nice), threads BLAS ;
//! - sorties diffusées en direct (WebSocket + hub) ;
//! - arrêt possible à tout moment (SIGTERM puis SIGKILL sur le groupe de processus).
use crate::ai::errors::AIError;
use crate::ai::paths::project_dir;
use crate::ai::projects::append_event;
use crate::config::Settings;
use crate::services::notifications::create_notification;
use crate::state::{Hub, SharedState};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::sync::broadcast;
use uuid::Uuid;

pub const OUTPUT_CAP: usize = 400_000;
pub const ACTIVE_STATUSES: [&str; 1] = ["running"];
pub const FINISHED_STATUSES: [&str; 4] = ["exited", "stopped", "error", "timeout"];

const ALLOWED_PYTHON: [&str; 2] = ["python", "python3"];
const ALLOWED_PIP: [&str; 2] = ["pip", "pip3"];
const PIP_SUBCOMMANDS: [&str; 6] = ["install", "uninstall", "list", "show", "freeze", "check"];
const FLAGS_WITH_VALUE: [&str; 5] = ["-W", "-X", "-m", "-c", "-Q"];
const SHELL_OPERATORS: [&str; 9] = ["&&", "||", ";", "|", "&", ">", ">>", "<", "2>&1"];
const FORBIDDEN_TOKENS: [&str; 10] = [";", "&&", "||", "|", "&", ">", ">>", "<", "<<", "$"];

static PACKAGE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._\-\[\]=<>,~!*+]{0,80}$").unwrap());
static PIP_OPTION_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^--?(no-cache-dir|disable-pip-version-check|quiet|no-input|upgrade|user)?$").unwrap());
static RUNNER: LazyLock<Arc<AiRunner>> = LazyLock::new(|| Arc::new(AiRunner::new()));

/* ------------------------------------------------------------------ utilitaires */

fn iso_now() -> String {
    crate::db::now_iso()
}

fn compact_ts() -> String {
    chrono::Utc::now().format("%Y%m%dT%H%M%S").to_string()
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn short_id() -> String {
    Uuid::new_v4().simple().to_string().chars().take(6).collect()
}

fn system_python() -> String {
    match std::env::var("NOVA_PYTHON") {
        Ok(value) if !value.trim().is_empty() => value,
        _ => "python3".to_string(),
    }
}

fn truncate_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Résout un exécutable sans `/` en chemin absolu (PATH fourni puis PATH du processus parent).
fn resolve_program(program: &str, env: &HashMap<String, String>) -> String {
    if program.contains('/') {
        return program.to_string();
    }
    let mut paths: Vec<String> = Vec::new();
    if let Some(p) = env.get("PATH") {
        paths.push(p.clone());
    }
    if let Ok(p) = std::env::var("PATH") {
        if !paths.contains(&p) {
            paths.push(p);
        }
    }
    for path_value in paths {
        for dir in path_value.split(':') {
            if dir.is_empty() {
                continue;
            }
            let candidate = Path::new(dir).join(program);
            if let Ok(meta) = std::fs::metadata(&candidate) {
                if meta.is_file() && (meta.permissions().mode() & 0o111 != 0) {
                    return candidate.to_string_lossy().to_string();
                }
            }
        }
    }
    program.to_string()
}

fn nobody_ids() -> (libc::uid_t, libc::gid_t) {
    unsafe {
        let name = b"nobody\0";
        let pw = libc::getpwnam(name.as_ptr() as *const libc::c_char);
        if !pw.is_null() {
            ((*pw).pw_uid, (*pw).pw_gid)
        } else {
            (65534, 65534)
        }
    }
}

/// Envoie un signal au groupe de processus du PID (repli : signal direct au PID).
fn kill_group(pid: u32, sig: i32) {
    if pid == 0 {
        return;
    }
    let pid_i = pid as i32;
    let pgid = unsafe { libc::getpgid(pid_i) };
    let target = if pgid > 0 { pgid } else { pid_i };
    let rc = unsafe { libc::kill(-target, sig) };
    if rc != 0 {
        unsafe {
            libc::kill(pid_i, sig);
        }
    }
}

fn exit_status_code(status: std::process::ExitStatus) -> i32 {
    status.code().unwrap_or_else(|| status.signal().map(|s| -s).unwrap_or(-1))
}

fn is_ws(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\r' || c == '\n'
}

fn is_punct(c: char) -> bool {
    matches!(c, ';' | '&' | '|' | '<' | '>' | '`' | '$')
}

/// Découpage façon `shlex.shlex(posix=True, punctuation_chars=";&|<>`$", whitespace_split=True)`.
/// Les guillemets protègent les opérateurs (`python -c "print(3 > 2; 1)"` reste intact).
fn shlex_split(text: &str) -> Result<Vec<String>, String> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut tokens: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < n {
        while i < n && is_ws(chars[i]) {
            i += 1;
        }
        if i >= n {
            break;
        }
        if is_punct(chars[i]) {
            let mut tok = String::new();
            while i < n && is_punct(chars[i]) {
                tok.push(chars[i]);
                i += 1;
            }
            tokens.push(tok);
            continue;
        }
        let mut token = String::new();
        while i < n {
            let c = chars[i];
            if is_ws(c) || is_punct(c) {
                break;
            }
            if c == '\'' {
                i += 1;
                let mut found = false;
                while i < n {
                    if chars[i] == '\'' {
                        i += 1;
                        found = true;
                        break;
                    }
                    token.push(chars[i]);
                    i += 1;
                }
                if !found {
                    return Err("No closing quotation".to_string());
                }
                continue;
            }
            if c == '"' {
                i += 1;
                let mut found = false;
                while i < n {
                    let ch = chars[i];
                    if ch == '"' {
                        i += 1;
                        found = true;
                        break;
                    }
                    if ch == '\\' && i + 1 < n {
                        let next = chars[i + 1];
                        if next == '"' || next == '\\' {
                            token.push(next);
                            i += 2;
                            continue;
                        }
                    }
                    token.push(ch);
                    i += 1;
                }
                if !found {
                    return Err("No closing quotation".to_string());
                }
                continue;
            }
            if c == '\\' {
                i += 1;
                if i >= n {
                    return Err("No escaped character".to_string());
                }
                token.push(chars[i]);
                i += 1;
                continue;
            }
            token.push(c);
            i += 1;
        }
        tokens.push(token);
    }
    Ok(tokens)
}

/// Commande analysée : argv final, exécutable Python utilisé et indicateur de venv.
#[derive(Debug, Clone)]
pub struct ParsedCommand {
    pub argv: Vec<String>,
    pub python_used: Option<String>,
    pub venv_used: bool,
}

/* ------------------------------------------------------------------ tâche */

struct JobState {
    status: String,
    pid: Option<u32>,
    exit_code: Option<i32>,
    error: Option<String>,
    created_at: String,
    started_at: Option<String>,
    finished_at: Option<String>,
    duration_seconds: f64,
    output: String,
    truncated: bool,
    venv_used: bool,
    python_used: Option<String>,
    stop_requested: bool,
    timed_out: bool,
    process_exited: bool,
}

/// Tâche du terminal IA (script Python ou création de venv).
pub struct AiJob {
    pub id: String,
    pub project_id: String,
    pub kind: String,
    pub command: String,
    pub username: Option<String>,
    #[allow(dead_code)]
    pub user_id: Option<i64>,
    #[allow(dead_code)]
    pub argv: Vec<String>,
    pub steps: Vec<Vec<String>>,
    state: Mutex<JobState>,
}

impl AiJob {
    #[allow(clippy::too_many_arguments)]
    fn new(
        id: String,
        project_id: &str,
        kind: &str,
        command: String,
        username: Option<&str>,
        user_id: Option<i64>,
        argv: Vec<String>,
        steps: Vec<Vec<String>>,
        venv_used: bool,
        python_used: Option<String>,
    ) -> Self {
        Self {
            id,
            project_id: project_id.to_string(),
            kind: kind.to_string(),
            command,
            username: username.map(|s| s.to_string()),
            user_id,
            argv,
            steps,
            state: Mutex::new(JobState {
                status: "pending".to_string(),
                pid: None,
                exit_code: None,
                error: None,
                created_at: iso_now(),
                started_at: None,
                finished_at: None,
                duration_seconds: 0.0,
                output: String::new(),
                truncated: false,
                venv_used,
                python_used,
                stop_requested: false,
                timed_out: false,
                process_exited: false,
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, JobState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn status(&self) -> String {
        self.lock().status.clone()
    }

    pub fn output(&self) -> String {
        self.lock().output.clone()
    }

    #[allow(dead_code)]
    pub fn error(&self) -> Option<String> {
        self.lock().error.clone()
    }

    pub fn is_finished(&self) -> bool {
        FINISHED_STATUSES.contains(&self.status().as_str())
    }

    fn is_active(&self) -> bool {
        let status = self.lock().status.clone();
        ACTIVE_STATUSES.contains(&status.as_str()) || status == "pending"
    }

    /// Résumé JSON identique à `AIJob.summary()` côté Python.
    pub fn summary(&self, include_output: bool) -> Value {
        let st = self.lock();
        let mut data = serde_json::Map::new();
        data.insert("id".into(), json!(self.id));
        data.insert("project_id".into(), json!(self.project_id));
        data.insert("kind".into(), json!(self.kind));
        data.insert("command".into(), json!(self.command));
        data.insert("status".into(), json!(st.status));
        data.insert("pid".into(), json!(st.pid));
        data.insert("exit_code".into(), json!(st.exit_code));
        data.insert("error".into(), json!(st.error));
        data.insert("created_at".into(), json!(st.created_at));
        data.insert("started_at".into(), json!(st.started_at));
        data.insert("finished_at".into(), json!(st.finished_at));
        data.insert("duration_seconds".into(), json!(round3(st.duration_seconds)));
        data.insert("output_length".into(), json!(st.output.chars().count()));
        data.insert("truncated".into(), json!(st.truncated));
        data.insert("venv_used".into(), json!(st.venv_used));
        data.insert("python_used".into(), json!(st.python_used));
        data.insert("username".into(), json!(self.username));
        if include_output {
            data.insert("output".into(), json!(st.output));
        }
        Value::Object(data)
    }
}

/* ------------------------------------------------------------------ runner */

pub struct AiRunner {
    jobs: Mutex<HashMap<String, Arc<AiJob>>>,
    procs: Mutex<HashMap<String, u32>>,
    events: broadcast::Sender<Value>,
    hub: Mutex<Option<Hub>>,
}

impl AiRunner {
    fn new() -> Self {
        let (events, _) = broadcast::channel(1024);
        Self {
            jobs: Mutex::new(HashMap::new()),
            procs: Mutex::new(HashMap::new()),
            events,
            hub: Mutex::new(None),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Value> {
        self.events.subscribe()
    }

    fn attach_hub(&self, hub: &Hub) {
        let mut guard = self.hub.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = Some(hub.clone());
        }
    }

    fn publish(&self, job: &AiJob, payload: Value) {
        let mut data = serde_json::Map::new();
        data.insert("job_id".into(), json!(job.id));
        data.insert("project_id".into(), json!(job.project_id));
        if let Some(obj) = payload.as_object() {
            for (key, value) in obj {
                data.insert(key.clone(), value.clone());
            }
        }
        let event = json!({ "type": "ai.job", "data": Value::Object(data) });
        let _ = self.events.send(event.clone());
        let hub = self.hub.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(hub) = hub {
            hub.broadcast(event);
        }
    }

    fn append_output(&self, job: &AiJob, text: &str, stream: &str) {
        if text.is_empty() {
            return;
        }
        {
            let mut st = job.lock();
            let current_len = st.output.chars().count();
            let text_len = text.chars().count();
            if current_len + text_len > OUTPUT_CAP {
                let keep = OUTPUT_CAP.saturating_sub(text_len);
                let chars: Vec<char> = st.output.chars().collect();
                let start = chars.len().saturating_sub(keep);
                st.output = chars[start..].iter().collect();
                st.truncated = true;
            }
            st.output.push_str(text);
        }
        self.publish(job, json!({ "event": "output", "stream": stream, "data": text }));
    }

    /* ---------------------------------------------------------- informations */

    pub fn active_count(&self) -> usize {
        let jobs: Vec<Arc<AiJob>> = self.jobs.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect();
        jobs.iter().filter(|job| job.is_active()).count()
    }

    pub fn has_running(&self, project_id: &str) -> bool {
        let jobs: Vec<Arc<AiJob>> = self.jobs.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect();
        jobs.iter().any(|job| job.project_id == project_id && job.is_active())
    }

    pub fn active_jobs_summary(&self) -> Vec<Value> {
        let jobs: Vec<Arc<AiJob>> = self.jobs.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect();
        jobs.iter().filter(|job| job.is_active()).map(|job| job.summary(false)).collect()
    }

    pub fn get_job(&self, job_id: &str) -> Result<Arc<AiJob>, AIError> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(job_id)
            .cloned()
            .ok_or_else(|| AIError::new("Tâche introuvable (elle a peut-être été oubliée après un redémarrage).", 404))
    }

    pub fn list_jobs(&self, _settings: &Settings, project_id: &str, limit: usize) -> Vec<Value> {
        let mut jobs: Vec<Arc<AiJob>> = self
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .filter(|job| job.project_id == project_id)
            .cloned()
            .collect();
        jobs.sort_by(|a, b| {
            let ca = a.lock().created_at.clone();
            let cb = b.lock().created_at.clone();
            cb.cmp(&ca)
        });
        let limit = limit.clamp(1, 100);
        jobs.into_iter().take(limit).map(|job| job.summary(false)).collect()
    }

    /* ---------------------------------------------------------- commandes */

    pub fn venv_python(project_root: &Path) -> Option<PathBuf> {
        let candidate = project_root.join(".venv").join("bin").join("python");
        let meta = std::fs::metadata(&candidate).ok()?;
        if meta.is_file() && (meta.permissions().mode() & 0o111 != 0) {
            Some(candidate)
        } else {
            None
        }
    }

    pub fn default_python(_settings: &Settings, project_root: &Path, venv_available: bool) -> String {
        if venv_available {
            if let Some(venv) = Self::venv_python(project_root) {
                return venv.to_string_lossy().to_string();
            }
        }
        system_python()
    }

    fn validate_script_args(project_root: &Path, args: &[String]) -> Result<(), AIError> {
        let root = std::fs::canonicalize(project_root).unwrap_or_else(|_| lexical_normalize(project_root));
        let mut skip_next = false;
        for token in args {
            if skip_next {
                skip_next = false;
                continue;
            }
            if FLAGS_WITH_VALUE.contains(&token.as_str()) {
                skip_next = true;
                continue;
            }
            if token.starts_with('-') {
                // Options combinées avec valeur inline (-Wignore, -Xutf8) : rien à vérifier.
                continue;
            }
            if token.is_empty() {
                continue;
            }
            let path_like = token.contains('/') || token.contains('\\') || token.ends_with(".py") || token.starts_with('.');
            if !path_like {
                continue;
            }
            if token.contains('\\') || token.contains('\0') {
                return Err(AIError::new("Argument de chemin invalide (utilisez des chemins relatifs au projet).", 400));
            }
            let candidate = Path::new(token);
            let raw = if candidate.is_absolute() {
                candidate.to_path_buf()
            } else {
                root.join(candidate)
            };
            let resolved = match std::fs::canonicalize(&raw) {
                Ok(path) => path,
                Err(_) => lexical_normalize(&raw),
            };
            if resolved != root && !resolved.starts_with(&root) {
                return Err(AIError::new(format!("Chemin hors du projet interdit : {token}"), 400));
            }
        }
        Ok(())
    }

    /// Analyse une commande du terminal IA (aucun shell, allowlist stricte).
    pub fn parse_command(&self, _settings: &Settings, project_root: &Path, command: &str) -> Result<ParsedCommand, AIError> {
        let text = command.trim();
        if text.is_empty() {
            return Err(AIError::new("Commande vide.", 400));
        }
        if text.chars().count() > 500 {
            return Err(AIError::new("Commande trop longue (500 caractères maximum).", 400));
        }
        if text.contains('\n') || text.contains('\r') || text.contains('\0') {
            return Err(AIError::new("Une seule commande par ligne (pas de retour à la ligne).", 400));
        }
        let tokens = shlex_split(text).map_err(|err| AIError::new(format!("Commande illisible : {err}"), 400))?;
        if tokens.is_empty() {
            return Err(AIError::new("Commande vide.", 400));
        }
        if tokens.iter().any(|tok| {
            let t = tok.as_str();
            FORBIDDEN_TOKENS.contains(&t) || t == "`" || SHELL_OPERATORS.contains(&t) || t.starts_with('$') || t.contains('`')
        }) {
            return Err(AIError::new(
                "Opérateurs shell (; | && > < ` $()) non autorisés dans le terminal IA. Lancez une commande Python à la fois.",
                400,
            ));
        }
        let head = tokens[0].as_str();
        let rest: Vec<String> = tokens[1..].to_vec();
        if ALLOWED_PYTHON.contains(&head) {
            let venv = Self::venv_python(project_root);
            let python = match &venv {
                Some(path) => path.to_string_lossy().to_string(),
                None => system_python(),
            };
            Self::validate_script_args(project_root, &rest)?;
            let mut argv = vec![python.clone()];
            argv.extend(rest);
            return Ok(ParsedCommand { argv, python_used: Some(python), venv_used: venv.is_some() });
        }
        if ALLOWED_PIP.contains(&head) {
            let Some(venv) = Self::venv_python(project_root) else {
                return Err(AIError::new(
                    "Aucun environnement Python de projet. Cliquez sur « Créer l'environnement » pour créer le venv isolé, puis relancez pip.",
                    409,
                ));
            };
            if rest.is_empty() || !PIP_SUBCOMMANDS.contains(&rest[0].as_str()) {
                return Err(AIError::new("Sous-commande pip non autorisée (install, uninstall, list, show, freeze, check).", 400));
            }
            if rest[0] == "install" {
                for arg in &rest[1..] {
                    if arg.starts_with('-') {
                        if !PIP_OPTION_RE.is_match(arg) && arg.as_str() != "-q" && arg.as_str() != "-U" {
                            return Err(AIError::new(format!("Option pip non autorisée : {arg}"), 400));
                        }
                    } else if !PACKAGE_RE.is_match(arg) {
                        return Err(AIError::new(format!("Nom de paquet pip invalide : {}", truncate_chars(arg, 40)), 400));
                    }
                }
            }
            let venv_str = venv.to_string_lossy().to_string();
            let mut argv = vec![venv_str.clone(), "-m".to_string(), "pip".to_string()];
            argv.extend(rest);
            return Ok(ParsedCommand { argv, python_used: Some(venv_str), venv_used: true });
        }
        Err(AIError::new(
            "Commande non autorisée. Le terminal IA accepte python, python3, pip et pip3 (ex. : python train.py, pip install numpy).",
            400,
        ))
    }

    fn build_env(settings: &Settings, project_root: &Path, venv_used: bool) -> HashMap<String, String> {
        let threads = settings.ai_max_threads.max(1).to_string();
        let mut env: HashMap<String, String> = HashMap::new();
        let base_path = if venv_used {
            format!("{}:/usr/local/bin:/usr/bin:/bin", project_root.join(".venv").join("bin").to_string_lossy())
        } else {
            "/usr/local/bin:/usr/bin:/bin".to_string()
        };
        let user = std::env::var("USER").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "nova".to_string());
        let logname = std::env::var("LOGNAME").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| user.clone());
        let is_root = unsafe { libc::geteuid() } == 0;
        env.insert("PATH".into(), base_path);
        if is_root {
            env.insert("HOME".into(), "/tmp".into());
            env.insert("USER".into(), "nobody".into());
            env.insert("LOGNAME".into(), "nobody".into());
        } else {
            env.insert("HOME".into(), project_root.to_string_lossy().to_string());
            env.insert("USER".into(), user);
            env.insert("LOGNAME".into(), logname);
        }
        env.insert("LANG".into(), "C.UTF-8".into());
        env.insert("LC_ALL".into(), "C.UTF-8".into());
        env.insert("PYTHONUNBUFFERED".into(), "1".into());
        env.insert("PYTHONDONTWRITEBYTECODE".into(), "1".into());
        env.insert("PYTHONIOENCODING".into(), "utf-8".into());
        env.insert("MPLBACKEND".into(), "Agg".into());
        env.insert("PIP_DISABLE_PIP_VERSION_CHECK".into(), "1".into());
        env.insert("PIP_NO_INPUT".into(), "1".into());
        env.insert("OMP_NUM_THREADS".into(), threads.clone());
        env.insert("OPENBLAS_NUM_THREADS".into(), threads.clone());
        env.insert("MKL_NUM_THREADS".into(), threads.clone());
        env.insert("NUMEXPR_NUM_THREADS".into(), threads);
        if venv_used {
            env.insert("VIRTUAL_ENV".into(), project_root.join(".venv").to_string_lossy().to_string());
        }
        env
    }

    fn capacity_check(&self, settings: &Settings) -> Result<(), AIError> {
        let total = self.active_count() + crate::ai::training::manager().active_count();
        if total >= settings.ai_max_concurrent_jobs {
            return Err(AIError::new(
                format!(
                    "Limite de tâches simultanées atteinte ({}). Attendez la fin d'un entraînement ou d'un script, ou arrêtez-le.",
                    settings.ai_max_concurrent_jobs
                ),
                429,
            ));
        }
        Ok(())
    }

    /* ---------------------------------------------------------- lancement */

    fn launch_job(self: &Arc<Self>, state: &SharedState, job: Arc<AiJob>) {
        self.attach_hub(&state.hub);
        self.jobs.lock().unwrap_or_else(|e| e.into_inner()).insert(job.id.clone(), job.clone());
        let this = self.clone();
        let st = state.clone();
        let target = job.clone();
        tokio::spawn(async move {
            // Laisse la route renvoyer le résumé "pending" avant de démarrer le processus (comme Python).
            tokio::time::sleep(Duration::from_millis(15)).await;
            this.execute_steps(st, target).await;
        });
    }

    pub async fn start_job(
        self: &Arc<Self>,
        state: &SharedState,
        project_id: &str,
        command: &str,
        username: Option<&str>,
        user_id: Option<i64>,
    ) -> Result<Arc<AiJob>, AIError> {
        let settings = state.settings.as_ref();
        let root = project_dir(settings, project_id)?;
        if !root.is_dir() {
            return Err(AIError::new("Projet introuvable.", 404));
        }
        self.capacity_check(settings)?;
        let parsed = self.parse_command(settings, &root, command)?;
        let job_id = format!("job-{}-{}", compact_ts(), short_id());
        let trimmed = truncate_chars(command.trim(), 500);
        let job = Arc::new(AiJob::new(
            job_id.clone(),
            project_id,
            "run",
            trimmed.clone(),
            username,
            user_id,
            parsed.argv.clone(),
            vec![parsed.argv.clone()],
            parsed.venv_used,
            parsed.python_used.clone(),
        ));
        self.launch_job(state, job.clone());
        append_event(
            settings,
            project_id,
            "terminal.started",
            &format!("Commande lancée : {}", truncate_chars(&trimmed, 140)),
            None,
            username,
            Some(json!({ "job_id": job_id })),
        );
        Ok(job)
    }

    pub async fn create_venv(
        self: &Arc<Self>,
        state: &SharedState,
        project_id: &str,
        username: Option<&str>,
        user_id: Option<i64>,
        packages: Option<Vec<String>>,
    ) -> Result<Arc<AiJob>, AIError> {
        let settings = state.settings.as_ref();
        let root = project_dir(settings, project_id)?;
        if !root.is_dir() {
            return Err(AIError::new("Projet introuvable.", 404));
        }
        if Self::venv_python(&root).is_some() {
            return Err(AIError::new("L'environnement Python du projet existe déjà.", 409));
        }
        self.capacity_check(settings)?;
        let install: Vec<String> = packages.unwrap_or_else(|| vec!["numpy>=1.26".to_string()]);
        let mut clean: Vec<String> = Vec::new();
        for pkg in install.iter().take(10) {
            if !PACKAGE_RE.is_match(pkg) {
                return Err(AIError::new(format!("Nom de paquet invalide : {}", truncate_chars(pkg, 40)), 400));
            }
            clean.push(pkg.clone());
        }
        let venv_dir = root.join(".venv");
        let venv_python = venv_dir.join("bin").join("python");
        let sys_py = system_python();
        let mut steps: Vec<Vec<String>> = vec![vec![
            sys_py.clone(),
            "-m".to_string(),
            "venv".to_string(),
            venv_dir.to_string_lossy().to_string(),
        ]];
        if !clean.is_empty() {
            let mut step: Vec<String> = vec![
                venv_python.to_string_lossy().to_string(),
                "-m".to_string(),
                "pip".to_string(),
                "install".to_string(),
                "--disable-pip-version-check".to_string(),
                "--no-input".to_string(),
            ];
            step.extend(clean.iter().cloned());
            steps.push(step);
        }
        let job_id = format!("venv-{}-{}", compact_ts(), short_id());
        let label = format!(
            "Créer l'environnement Python (.venv){}",
            if clean.is_empty() { String::new() } else { format!(" + pip install {}", clean.join(" ")) }
        );
        let job = Arc::new(AiJob::new(
            job_id.clone(),
            project_id,
            "venv",
            label,
            username,
            user_id,
            steps[0].clone(),
            steps,
            false,
            Some(sys_py),
        ));
        self.launch_job(state, job.clone());
        append_event(
            settings,
            project_id,
            "venv.creating",
            "Création de l'environnement Python du projet",
            None,
            username,
            Some(json!({ "job_id": job_id })),
        );
        Ok(job)
    }

    /* ---------------------------------------------------------- exécution */

    async fn execute_steps(self: Arc<Self>, state: SharedState, job: Arc<AiJob>) {
        let settings = state.settings.as_ref();
        let root = match project_dir(settings, &job.project_id) {
            Ok(root) => root,
            Err(err) => {
                {
                    let mut st = job.lock();
                    st.status = "error".to_string();
                    st.error = Some(err.message.clone());
                    st.exit_code = Some(127);
                    st.finished_at = Some(iso_now());
                    st.process_exited = true;
                }
                self.publish(&job, json!({ "event": "finished", "job": job.summary(true), "error": err.message }));
                return;
            }
        };
        let venv_used = job.lock().venv_used;
        let env = Self::build_env(settings, &root, venv_used);
        let started = Instant::now();
        {
            let mut st = job.lock();
            st.started_at = Some(iso_now());
            st.status = "running".to_string();
            st.process_exited = false;
        }
        self.publish(&job, json!({ "event": "started", "job": job.summary(false), "output": job.output() }));

        let timeout_secs = settings.ai_job_timeout_seconds.max(5);
        let mut final_status = "exited".to_string();
        let mut final_error: Option<String> = None;
        let mut exit_code: Option<i32> = Some(0);

        for (step_index, argv) in job.steps.iter().enumerate() {
            if job.lock().stop_requested {
                final_status = "stopped".to_string();
                break;
            }
            let program = resolve_program(&argv[0], &env);
            let mut cmd = tokio::process::Command::new(&program);
            cmd.args(&argv[1..])
                .current_dir(&root)
                .env_clear()
                .envs(&env)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true);
            let nice = settings.ai_nice.max(0);
            let cpu_seconds = settings.ai_job_cpu_seconds;
            let mem_mb = settings.ai_max_memory_mb;
            let drop_ids: Option<(libc::uid_t, libc::gid_t)> =
                if unsafe { libc::geteuid() } == 0 { Some(nobody_ids()) } else { None };
            unsafe {
                cmd.pre_exec(move || {
                    libc::setsid();
                    if nice > 0 {
                        let _ = libc::setpriority(libc::PRIO_PROCESS, 0, nice);
                    }
                    let cpu = cpu_seconds as i64 + 30;
                    if cpu > 0 {
                        let limit = libc::rlimit { rlim_cur: cpu as libc::rlim_t, rlim_max: (cpu + 5) as libc::rlim_t };
                        let _ = libc::setrlimit(libc::RLIMIT_CPU, &limit);
                    }
                    if mem_mb > 0 {
                        let limit = mem_mb.saturating_mul(1024 * 1024) as libc::rlim_t;
                        let rl = libc::rlimit { rlim_cur: limit, rlim_max: limit };
                        let _ = libc::setrlimit(libc::RLIMIT_AS, &rl);
                    }
                    if let Some((uid, gid)) = drop_ids {
                        let _ = libc::setgroups(0, std::ptr::null());
                        let _ = libc::setgid(gid);
                        let _ = libc::setuid(uid);
                    }
                    Ok(())
                });
            }
            let mut child = match cmd.spawn() {
                Ok(child) => child,
                Err(err) => {
                    final_status = "error".to_string();
                    let message = format!("Impossible de lancer la commande : {err}");
                    final_error = Some(message.clone());
                    exit_code = Some(127);
                    self.append_output(&job, &format!("{message}\n"), "stderr");
                    break;
                }
            };
            let pid = child.id().unwrap_or(0);
            {
                let mut st = job.lock();
                st.pid = if pid > 0 { Some(pid) } else { None };
                st.process_exited = false;
            }
            if pid > 0 {
                self.procs.lock().unwrap_or_else(|e| e.into_inner()).insert(job.id.clone(), pid);
            }
            let stdout = child.stdout.take();
            let stderr = child.stderr.take();
            let pump_out = {
                let this = self.clone();
                let target = job.clone();
                tokio::spawn(async move {
                    if let Some(mut out) = stdout {
                        let mut buf = [0u8; 4096];
                        loop {
                            match out.read(&mut buf).await {
                                Ok(0) | Err(_) => break,
                                Ok(n) => {
                                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                                    this.append_output(&target, &text, "stdout");
                                }
                            }
                        }
                    }
                })
            };
            let pump_err = {
                let this = self.clone();
                let target = job.clone();
                tokio::spawn(async move {
                    if let Some(mut err_pipe) = stderr {
                        let mut buf = [0u8; 4096];
                        loop {
                            match err_pipe.read(&mut buf).await {
                                Ok(0) | Err(_) => break,
                                Ok(n) => {
                                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                                    this.append_output(&target, &text, "stderr");
                                }
                            }
                        }
                    }
                })
            };

            let mut timed_out = false;
            let mut wait_error: Option<std::io::Error> = None;
            let code: i32;
            let wait_result = tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait()).await;
            match wait_result {
                Ok(Ok(status)) => {
                    job.lock().process_exited = true;
                    code = exit_status_code(status);
                }
                Ok(Err(err)) => {
                    job.lock().process_exited = true;
                    wait_error = Some(err);
                    code = -1;
                }
                Err(_) => {
                    timed_out = true;
                    job.lock().timed_out = true;
                    if pid > 0 {
                        kill_group(pid, libc::SIGKILL);
                    } else {
                        let _ = child.start_kill();
                    }
                    code = match child.wait().await {
                        Ok(status) => exit_status_code(status),
                        Err(_) => -1,
                    };
                    job.lock().process_exited = true;
                }
            }
            let _ = pump_out.await;
            let _ = pump_err.await;
            self.procs.lock().unwrap_or_else(|e| e.into_inner()).remove(&job.id);
            exit_code = Some(code);
            if let Some(err) = wait_error {
                final_status = "error".to_string();
                let message = format!("Erreur interne : {err}");
                self.append_output(&job, &format!("\n{message}\n"), "stderr");
                final_error = Some(message);
                break;
            }
            if timed_out {
                final_status = "timeout".to_string();
                let message = format!("Délai maximal dépassé ({} s) : processus arrêté.", settings.ai_job_timeout_seconds);
                self.append_output(&job, &format!("\n{message}\n"), "stderr");
                final_error = Some(message);
                break;
            }
            if job.lock().stop_requested {
                final_status = "stopped".to_string();
                break;
            }
            if code != 0 {
                final_status = "error".to_string();
                let message = if step_index < job.steps.len().saturating_sub(1) {
                    format!("Étape {}/{} en échec (code {code}).", step_index + 1, job.steps.len())
                } else {
                    format!("Le processus s'est terminé avec le code de sortie {code}.")
                };
                final_error = Some(message);
                break;
            }
            job.lock().pid = None;
        }

        self.procs.lock().unwrap_or_else(|e| e.into_inner()).remove(&job.id);
        if job.lock().timed_out && final_status != "timeout" {
            final_status = "timeout".to_string();
        }
        if job.lock().stop_requested && final_status == "exited" {
            final_status = "stopped".to_string();
        }
        let error_final: Option<String> = if final_status == "stopped" {
            Some("Commande arrêtée par l'utilisateur.".to_string())
        } else {
            final_error.clone()
        };
        let duration = round3(started.elapsed().as_secs_f64());
        {
            let mut st = job.lock();
            st.duration_seconds = duration;
            st.finished_at = Some(iso_now());
            st.exit_code = exit_code;
            st.status = final_status.clone();
            st.error = error_final.clone();
            st.process_exited = true;
        }
        self.publish(&job, json!({ "event": "finished", "job": job.summary(true), "error": error_final }));

        let project_id = job.project_id.clone();
        if job.kind == "venv" {
            if final_status == "exited" && Self::venv_python(&root).is_some() {
                let detail = truncate_chars(&job.command, 200);
                append_event(
                    settings,
                    &project_id,
                    "venv.created",
                    "Environnement Python du projet créé",
                    Some(&detail),
                    job.username.as_deref(),
                    Some(json!({ "job_id": job.id })),
                );
                let message = format!("Le venv du projet a été créé ({}).", truncate_chars(&job.command, 120));
                notify_job(&state, "success", "Environnement Python prêt", &message, &job).await;
            } else {
                let error_text = error_final.clone().unwrap_or_default();
                let detail = truncate_chars(&error_text, 300);
                append_event(
                    settings,
                    &project_id,
                    "venv.failed",
                    "Échec de la création de l'environnement Python",
                    Some(&detail),
                    job.username.as_deref(),
                    Some(json!({ "job_id": job.id })),
                );
                let message = if error_text.is_empty() { "La création du venv a échoué.".to_string() } else { error_text };
                notify_job(&state, "warning", "Environnement Python incomplet", &message, &job).await;
            }
        } else {
            let event_type = if final_status == "exited" { "terminal.finished" } else { "terminal.error" };
            let code_text = match exit_code {
                Some(code) => code.to_string(),
                None => "None".to_string(),
            };
            let title = format!("Commande terminée (code {code_text}) : {}", truncate_chars(&job.command, 120));
            let mut detail = format!("Durée {duration:.2} s");
            if let Some(err) = &error_final {
                detail.push_str(&format!(" — {err}"));
            }
            append_event(
                settings,
                &project_id,
                event_type,
                &title,
                Some(&detail),
                job.username.as_deref(),
                Some(json!({
                    "job_id": job.id,
                    "exit_code": exit_code,
                    "duration_seconds": duration,
                    "status": final_status,
                })),
            );
            if final_status != "exited" && final_status != "stopped" {
                let reason = error_final.clone().unwrap_or_else(|| "échec".to_string());
                let message = format!("{} — {reason}", truncate_chars(&job.command, 120));
                notify_job(&state, "warning", "Script Python en échec", &message, &job).await;
            }
        }
    }

    /* ---------------------------------------------------------- contrôle */

    pub async fn stop_job(&self, job_id: &str) -> Result<(), AIError> {
        let job = self.get_job(job_id)?;
        if job.is_finished() {
            return Ok(());
        }
        job.lock().stop_requested = true;
        let pid = self.procs.lock().unwrap_or_else(|e| e.into_inner()).get(job_id).copied();
        if let Some(pid) = pid {
            if pid > 0 {
                kill_group(pid, libc::SIGTERM);
                if !wait_process_exit(&job, Duration::from_millis(2500)).await {
                    kill_group(pid, libc::SIGKILL);
                    let _ = wait_process_exit(&job, Duration::from_millis(2000)).await;
                }
            }
        }
        self.publish(&job, json!({ "event": "stopping", "job": job.summary(false) }));
        Ok(())
    }

    #[allow(dead_code)]
    pub async fn stop_all(&self, project_id: Option<&str>) {
        let jobs: Vec<Arc<AiJob>> = self.jobs.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect();
        for job in jobs {
            if job.status() == "running" && (project_id.is_none() || project_id == Some(job.project_id.as_str())) {
                let _ = self.stop_job(&job.id).await;
            }
        }
    }

    pub fn shutdown(&self) {
        let pids: Vec<u32> = self.procs.lock().unwrap_or_else(|e| e.into_inner()).values().copied().collect();
        for pid in pids {
            kill_group(pid, libc::SIGKILL);
        }
    }
}

async fn wait_process_exit(job: &AiJob, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if job.lock().process_exited {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn notify_job(state: &SharedState, severity: &str, title: &str, message: &str, job: &AiJob) {
    let title = truncate_chars(title, 200);
    let message = truncate_chars(message, 500);
    let _ = create_notification(
        state,
        "ai.terminal",
        severity,
        &title,
        &message,
        Some(json!({ "project_id": job.project_id, "job_id": job.id })),
    )
    .await;
}

/// Instance globale du runner (miroir de `runner = AIProcessRunner()` côté Python).
pub fn runner() -> &'static Arc<AiRunner> {
    &RUNNER
}
