//! Configuration centrale de NOVA Server Manager (mêmes variables NOVA_* que la version Python).
use std::env;
use std::path::PathBuf;

fn var(name: &str) -> Option<String> {
    env::var(name).ok().filter(|v| !v.is_empty())
}

fn env_str(name: &str, default: &str) -> String {
    var(name).unwrap_or_else(|| default.to_string())
}

fn env_bool(name: &str, default: bool) -> bool {
    match var(name) {
        Some(v) => matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        None => default,
    }
}

fn env_i64(name: &str, default: i64) -> i64 {
    var(name).and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(default)
}

fn env_usize(name: &str, default: usize) -> usize {
    var(name).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(default)
}

fn env_f64(name: &str, default: f64) -> f64 {
    var(name).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(default)
}

#[derive(Debug, Clone)]
pub struct Settings {
    // --- Application ---
    pub app_name: String,
    pub environment: String,
    pub host: String,
    pub port: u16,
    pub ssl_certfile: Option<String>,
    pub ssl_keyfile: Option<String>,
    pub cors_origins_raw: String,
    pub log_level: String,
    // --- Chemins ---
    pub data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub frontend_dist: Option<PathBuf>,
    // --- Sécurité ---
    #[allow(dead_code)]
    pub secret_key: String,
    pub cookie_secure: bool,
    pub session_ttl_hours: i64,
    pub session_idle_minutes: i64,
    pub login_max_attempts: i64,
    pub login_window_seconds: i64,
    pub login_lockout_seconds: i64,
    pub max_body_mb: usize,
    pub admin_username: String,
    pub admin_password: Option<String>,
    // --- Base de données ---
    pub database_url: Option<String>,
    // --- Terminal ---
    pub terminal_enabled: bool,
    pub terminal_cwd: String,
    pub terminal_shells_raw: String,
    pub terminal_default_shell: String,
    /// Compte Linux sous lequel le lanceur nova-terminal-shell ouvre le shell (vide = nova).
    pub terminal_runas_user: String,
    pub terminal_max_sessions_per_user: usize,
    pub terminal_idle_timeout_minutes: i64,
    pub terminal_scrollback_kb: usize,
    // --- Unités systemd ---
    pub managed_units_raw: String,
    pub minecraft_unit: String,
    pub discord_unit: String,
    pub playit_unit: String,
    pub self_unit: String,
    // --- Applications gérées ---
    pub minecraft_dir: PathBuf,
    pub minecraft_label: String,
    pub minecraft_version: String,
    pub minecraft_neoforge_version: String,
    pub minecraft_java_version: String,
    pub discord_dir: PathBuf,
    // --- RCON Minecraft ---
    pub rcon_host: String,
    pub rcon_port: u16,
    pub rcon_password: Option<String>,
    pub rcon_timeout_seconds: f64,
    // --- Fichiers ---
    pub file_roots_raw: String,
    pub file_text_max_mb: f64,
    pub file_upload_max_mb: f64,
    pub file_search_max_results: usize,
    // --- Sauvegardes ---
    pub backup_keep_last: usize,
    // --- Monitoring ---
    pub metrics_enabled: bool,
    pub metrics_interval_seconds: f64,
    pub metrics_persist_seconds: f64,
    pub metrics_retention_hours: i64,
    pub notifications_enabled: bool,
    pub monitor_interval_seconds: f64,
    pub threshold_ram_percent: f64,
    pub threshold_disk_percent: f64,
    pub alert_cooldown_seconds: i64,
    // --- NOVA AI Studio ---
    pub ai_enabled: bool,
    pub ai_dir: Option<PathBuf>,
    pub ai_seed_default_project: bool,
    pub ai_max_concurrent_jobs: usize,
    pub ai_max_memory_mb: u64,
    pub ai_job_cpu_seconds: u64,
    pub ai_job_timeout_seconds: u64,
    pub ai_max_threads: usize,
    pub ai_nice: i32,
    pub ai_max_file_kb: usize,
    pub ai_max_upload_mb: usize,
    pub ai_max_dataset_rows: usize,
    pub ai_max_epochs: usize,
    pub ai_project_import_max_mb: usize,
    pub ai_training_history_limit: usize,
    // --- Aide IA (service nova-help-ai, hors de NOVA) ---
    pub help_ai_url: String,
    pub help_ai_key: String,
    pub help_ai_timeout_seconds: f64,
    // --- Statut public (page /statut, sans connexion) ---
    pub public_status: bool,
    // --- Module Musique (moteur autonome nova-music.service) ---
    pub music_enabled: bool,
    pub music_root: PathBuf,
    pub music_engine_url: String,
    pub music_engine_token: String,
    pub music_upload_max_mb: f64,
    // --- Commandes privilégiées ---
    pub use_sudo: bool,
    pub helper_dir: String,
    pub systemctl_bin: String,
    pub journalctl_bin: String,
    pub dnf_bin: String,
    pub firewall_cmd_bin: String,
    pub ss_bin: String,
    pub tailscale_bin: String,
    pub node_bin: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            app_name: "NOVA Server Manager".into(),
            environment: "production".into(),
            host: "0.0.0.0".into(),
            port: 8443,
            ssl_certfile: None,
            ssl_keyfile: None,
            cors_origins_raw: "http://localhost:5173,http://127.0.0.1:5173".into(),
            log_level: "info".into(),
            data_dir: PathBuf::from("/var/lib/nova"),
            config_dir: PathBuf::from("/etc/nova"),
            frontend_dist: None,
            secret_key: String::new(),
            cookie_secure: true,
            session_ttl_hours: 12,
            session_idle_minutes: 60,
            login_max_attempts: 5,
            login_window_seconds: 300,
            login_lockout_seconds: 300,
            max_body_mb: 256,
            admin_username: "admin".into(),
            admin_password: None,
            database_url: None,
            terminal_enabled: true,
            terminal_cwd: "/home/nova-admin".into(),
            terminal_shells_raw: "/bin/bash,/bin/sh,/usr/bin/zsh,/usr/bin/fish".into(),
            terminal_default_shell: "/bin/bash".into(),
            terminal_runas_user: String::new(),
            terminal_max_sessions_per_user: 8,
            terminal_idle_timeout_minutes: 120,
            terminal_scrollback_kb: 256,
            managed_units_raw: "celestech.service,discord-bot.service,playit.service".into(),
            minecraft_unit: "celestech.service".into(),
            discord_unit: "discord-bot.service".into(),
            playit_unit: "playit.service".into(),
            self_unit: "nova.service".into(),
            minecraft_dir: PathBuf::from("/home/nova-admin/minecraft/celestech"),
            minecraft_label: "Celestech".into(),
            minecraft_version: "1.21.1".into(),
            minecraft_neoforge_version: "21.1.267".into(),
            minecraft_java_version: "Temurin 21".into(),
            discord_dir: PathBuf::from("/home/nova-admin/bots/discord"),
            rcon_host: "127.0.0.1".into(),
            rcon_port: 25575,
            rcon_password: None,
            rcon_timeout_seconds: 5.0,
            file_roots_raw: "/home/nova-admin/minecraft/celestech:/home/nova-admin/bots/discord:/srv:/opt".into(),
            file_text_max_mb: 2.0,
            file_upload_max_mb: 128.0,
            file_search_max_results: 200,
            backup_keep_last: 0,
            metrics_enabled: true,
            metrics_interval_seconds: 2.0,
            metrics_persist_seconds: 10.0,
            metrics_retention_hours: 168,
            notifications_enabled: true,
            monitor_interval_seconds: 15.0,
            threshold_ram_percent: 90.0,
            threshold_disk_percent: 90.0,
            alert_cooldown_seconds: 1800,
            ai_enabled: true,
            ai_dir: None,
            ai_seed_default_project: false,
            ai_max_concurrent_jobs: 2,
            ai_max_memory_mb: 3072,
            ai_job_cpu_seconds: 1800,
            ai_job_timeout_seconds: 3600,
            ai_max_threads: 2,
            ai_nice: 10,
            ai_max_file_kb: 512,
            ai_max_upload_mb: 20,
            ai_max_dataset_rows: 50000,
            ai_max_epochs: 5000,
            ai_project_import_max_mb: 200,
            ai_training_history_limit: 30,
            help_ai_url: String::new(),
            help_ai_key: String::new(),
            help_ai_timeout_seconds: 30.0,
            public_status: false,
            music_enabled: true,
            music_root: PathBuf::from("/home/nova-admin/Musique"),
            music_engine_url: "http://127.0.0.1:8787".into(),
            music_engine_token: String::new(),
            music_upload_max_mb: 256.0,
            use_sudo: true,
            helper_dir: "/usr/local/sbin".into(),
            systemctl_bin: "/usr/bin/systemctl".into(),
            journalctl_bin: "journalctl".into(),
            dnf_bin: "/usr/bin/dnf".into(),
            firewall_cmd_bin: "/usr/bin/firewall-cmd".into(),
            ss_bin: "/usr/bin/ss".into(),
            tailscale_bin: "/usr/bin/tailscale".into(),
            node_bin: "node".into(),
        }
    }
}

impl Settings {
    pub fn from_env() -> Self {
        let d = Self::default();
        Self {
            app_name: env_str("NOVA_APP_NAME", &d.app_name),
            environment: env_str("NOVA_ENVIRONMENT", &d.environment),
            host: env_str("NOVA_HOST", &d.host),
            port: env_i64("NOVA_PORT", d.port as i64).clamp(1, 65535) as u16,
            ssl_certfile: var("NOVA_SSL_CERTFILE"),
            ssl_keyfile: var("NOVA_SSL_KEYFILE"),
            cors_origins_raw: env_str("NOVA_CORS_ORIGINS_RAW", &d.cors_origins_raw),
            log_level: env_str("NOVA_LOG_LEVEL", &d.log_level),
            data_dir: PathBuf::from(env_str("NOVA_DATA_DIR", &d.data_dir.to_string_lossy())),
            config_dir: PathBuf::from(env_str("NOVA_CONFIG_DIR", &d.config_dir.to_string_lossy())),
            frontend_dist: var("NOVA_FRONTEND_DIST").map(PathBuf::from),
            secret_key: env_str("NOVA_SECRET_KEY", ""),
            cookie_secure: env_bool("NOVA_COOKIE_SECURE", d.cookie_secure),
            session_ttl_hours: env_i64("NOVA_SESSION_TTL_HOURS", d.session_ttl_hours),
            session_idle_minutes: env_i64("NOVA_SESSION_IDLE_MINUTES", d.session_idle_minutes),
            login_max_attempts: env_i64("NOVA_LOGIN_MAX_ATTEMPTS", d.login_max_attempts),
            login_window_seconds: env_i64("NOVA_LOGIN_WINDOW_SECONDS", d.login_window_seconds),
            login_lockout_seconds: env_i64("NOVA_LOGIN_LOCKOUT_SECONDS", d.login_lockout_seconds),
            max_body_mb: env_usize("NOVA_MAX_BODY_MB", d.max_body_mb),
            admin_username: env_str("NOVA_ADMIN_USERNAME", &d.admin_username),
            admin_password: var("NOVA_ADMIN_PASSWORD"),
            database_url: var("NOVA_DATABASE_URL"),
            terminal_enabled: env_bool("NOVA_TERMINAL_ENABLED", d.terminal_enabled),
            terminal_cwd: env_str("NOVA_TERMINAL_CWD", &d.terminal_cwd),
            terminal_shells_raw: env_str("NOVA_TERMINAL_SHELLS_RAW", &d.terminal_shells_raw),
            terminal_default_shell: env_str("NOVA_TERMINAL_DEFAULT_SHELL", &d.terminal_default_shell),
            terminal_runas_user: env_str("NOVA_TERMINAL_RUNAS_USER", &d.terminal_runas_user),
            terminal_max_sessions_per_user: env_usize(
                "NOVA_TERMINAL_MAX_SESSIONS_PER_USER",
                d.terminal_max_sessions_per_user,
            ),
            terminal_idle_timeout_minutes: env_i64("NOVA_TERMINAL_IDLE_TIMEOUT_MINUTES", d.terminal_idle_timeout_minutes),
            terminal_scrollback_kb: env_usize("NOVA_TERMINAL_SCROLLBACK_KB", d.terminal_scrollback_kb),
            managed_units_raw: env_str("NOVA_MANAGED_UNITS_RAW", &d.managed_units_raw),
            minecraft_unit: env_str("NOVA_MINECRAFT_UNIT", &d.minecraft_unit),
            discord_unit: env_str("NOVA_DISCORD_UNIT", &d.discord_unit),
            playit_unit: env_str("NOVA_PLAYIT_UNIT", &d.playit_unit),
            self_unit: env_str("NOVA_SELF_UNIT", &d.self_unit),
            minecraft_dir: PathBuf::from(env_str("NOVA_MINECRAFT_DIR", &d.minecraft_dir.to_string_lossy())),
            minecraft_label: env_str("NOVA_MINECRAFT_LABEL", &d.minecraft_label),
            minecraft_version: env_str("NOVA_MINECRAFT_VERSION", &d.minecraft_version),
            minecraft_neoforge_version: env_str("NOVA_MINECRAFT_NEOFORGE_VERSION", &d.minecraft_neoforge_version),
            minecraft_java_version: env_str("NOVA_MINECRAFT_JAVA_VERSION", &d.minecraft_java_version),
            discord_dir: PathBuf::from(env_str("NOVA_DISCORD_DIR", &d.discord_dir.to_string_lossy())),
            rcon_host: env_str("NOVA_RCON_HOST", &d.rcon_host),
            rcon_port: env_i64("NOVA_RCON_PORT", d.rcon_port as i64).clamp(1, 65535) as u16,
            rcon_password: var("NOVA_RCON_PASSWORD"),
            rcon_timeout_seconds: env_f64("NOVA_RCON_TIMEOUT_SECONDS", d.rcon_timeout_seconds),
            file_roots_raw: env_str("NOVA_FILE_ROOTS_RAW", &d.file_roots_raw),
            file_text_max_mb: env_f64("NOVA_FILE_TEXT_MAX_MB", d.file_text_max_mb),
            file_upload_max_mb: env_f64("NOVA_FILE_UPLOAD_MAX_MB", d.file_upload_max_mb),
            file_search_max_results: env_usize("NOVA_FILE_SEARCH_MAX_RESULTS", d.file_search_max_results),
            backup_keep_last: env_usize("NOVA_BACKUP_KEEP_LAST", d.backup_keep_last),
            metrics_enabled: env_bool("NOVA_METRICS_ENABLED", d.metrics_enabled),
            metrics_interval_seconds: env_f64("NOVA_METRICS_INTERVAL_SECONDS", d.metrics_interval_seconds),
            metrics_persist_seconds: env_f64("NOVA_METRICS_PERSIST_SECONDS", d.metrics_persist_seconds),
            metrics_retention_hours: env_i64("NOVA_METRICS_RETENTION_HOURS", d.metrics_retention_hours),
            notifications_enabled: env_bool("NOVA_NOTIFICATIONS_ENABLED", d.notifications_enabled),
            monitor_interval_seconds: env_f64("NOVA_MONITOR_INTERVAL_SECONDS", d.monitor_interval_seconds),
            threshold_ram_percent: env_f64("NOVA_THRESHOLD_RAM_PERCENT", d.threshold_ram_percent),
            threshold_disk_percent: env_f64("NOVA_THRESHOLD_DISK_PERCENT", d.threshold_disk_percent),
            alert_cooldown_seconds: env_i64("NOVA_ALERT_COOLDOWN_SECONDS", d.alert_cooldown_seconds),
            ai_enabled: env_bool("NOVA_AI_ENABLED", d.ai_enabled),
            ai_dir: var("NOVA_AI_DIR").map(PathBuf::from),
            ai_seed_default_project: env_bool("NOVA_AI_SEED_DEFAULT_PROJECT", d.ai_seed_default_project),
            ai_max_concurrent_jobs: env_usize("NOVA_AI_MAX_CONCURRENT_JOBS", d.ai_max_concurrent_jobs),
            ai_max_memory_mb: env_i64("NOVA_AI_MAX_MEMORY_MB", d.ai_max_memory_mb as i64).max(0) as u64,
            ai_job_cpu_seconds: env_i64("NOVA_AI_JOB_CPU_SECONDS", d.ai_job_cpu_seconds as i64).max(0) as u64,
            ai_job_timeout_seconds: env_i64("NOVA_AI_JOB_TIMEOUT_SECONDS", d.ai_job_timeout_seconds as i64).max(0)
                as u64,
            ai_max_threads: env_usize("NOVA_AI_MAX_THREADS", d.ai_max_threads),
            ai_nice: env_i64("NOVA_AI_NICE", d.ai_nice as i64) as i32,
            ai_max_file_kb: env_usize("NOVA_AI_MAX_FILE_KB", d.ai_max_file_kb),
            ai_max_upload_mb: env_usize("NOVA_AI_MAX_UPLOAD_MB", d.ai_max_upload_mb),
            ai_max_dataset_rows: env_usize("NOVA_AI_MAX_DATASET_ROWS", d.ai_max_dataset_rows),
            ai_max_epochs: env_usize("NOVA_AI_MAX_EPOCHS", d.ai_max_epochs),
            ai_project_import_max_mb: env_usize("NOVA_AI_PROJECT_IMPORT_MAX_MB", d.ai_project_import_max_mb),
            ai_training_history_limit: env_usize("NOVA_AI_TRAINING_HISTORY_LIMIT", d.ai_training_history_limit),
            help_ai_url: env_str("NOVA_HELP_AI_URL", ""),
            help_ai_key: env_str("NOVA_HELP_AI_KEY", ""),
            help_ai_timeout_seconds: env_f64("NOVA_HELP_AI_TIMEOUT_SECONDS", d.help_ai_timeout_seconds),
            public_status: env_bool("NOVA_PUBLIC_STATUS", d.public_status),
            music_enabled: env_bool("NOVA_MUSIC_ENABLED", d.music_enabled),
            music_root: PathBuf::from(env_str("NOVA_MUSIC_ROOT", &d.music_root.to_string_lossy())),
            music_engine_url: env_str("NOVA_MUSIC_ENGINE_URL", &d.music_engine_url),
            music_engine_token: env_str("NOVA_MUSIC_ENGINE_TOKEN", ""),
            music_upload_max_mb: env_f64("NOVA_MUSIC_UPLOAD_MAX_MB", d.music_upload_max_mb),
            use_sudo: env_bool("NOVA_USE_SUDO", d.use_sudo),
            helper_dir: env_str("NOVA_HELPER_DIR", &d.helper_dir),
            systemctl_bin: env_str("NOVA_SYSTEMCTL_BIN", &d.systemctl_bin),
            journalctl_bin: env_str("NOVA_JOURNALCTL_BIN", &d.journalctl_bin),
            dnf_bin: env_str("NOVA_DNF_BIN", &d.dnf_bin),
            firewall_cmd_bin: env_str("NOVA_FIREWALL_CMD_BIN", &d.firewall_cmd_bin),
            ss_bin: env_str("NOVA_SS_BIN", &d.ss_bin),
            tailscale_bin: env_str("NOVA_TAILSCALE_BIN", &d.tailscale_bin),
            node_bin: env_str("NOVA_NODE_BIN", &d.node_bin),
        }
    }

    pub fn cors_origins(&self) -> Vec<String> {
        self.cors_origins_raw
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }

    pub fn managed_units(&self) -> Vec<String> {
        self.managed_units_raw
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }

    pub fn terminal_shells(&self) -> Vec<String> {
        self.terminal_shells_raw
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }

    pub fn file_roots(&self) -> Vec<PathBuf> {
        self.file_roots_raw
            .split(':')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect()
    }

    #[allow(dead_code)]
    pub fn db_url(&self) -> String {
        match &self.database_url {
            Some(url) => url.clone(),
            None => format!("sqlite:///{}/nova.db", self.data_dir.to_string_lossy()),
        }
    }

    /// Chemin du fichier SQLite (la version Rust utilise SQLite).
    pub fn db_path(&self) -> PathBuf {
        if let Some(url) = &self.database_url {
            if let Some(rest) = url.strip_prefix("sqlite:///") {
                return PathBuf::from(format!("/{}", rest.trim_start_matches('/')));
            }
            if let Some(rest) = url.strip_prefix("sqlite://") {
                return PathBuf::from(rest);
            }
        }
        self.data_dir.join("nova.db")
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.data_dir.join("backups")
    }

    #[allow(dead_code)]
    pub fn users_dir(&self) -> PathBuf {
        self.data_dir.join("users")
    }

    #[allow(dead_code)]
    pub fn data_roots_dir(&self) -> PathBuf {
        self.data_dir.join("root")
    }

    pub fn resolved_ai_dir(&self) -> PathBuf {
        self.ai_dir.clone().unwrap_or_else(|| self.data_dir.join("ai"))
    }

    pub fn cookie_secure_effective(&self) -> bool {
        self.cookie_secure && self.ssl_certfile.is_some() && self.ssl_keyfile.is_some()
    }

    pub fn tls_enabled(&self) -> bool {
        match (&self.ssl_certfile, &self.ssl_keyfile) {
            (Some(c), Some(k)) => std::path::Path::new(c).is_file() && std::path::Path::new(k).is_file(),
            _ => false,
        }
    }

    /// Dossier contenant l'interface compilée (index.html).
    pub fn resolve_frontend_dist(&self) -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(dir) = &self.frontend_dist {
            candidates.push(dir.clone());
        }
        if let Ok(cwd) = env::current_dir() {
            candidates.push(cwd.join("frontend/dist"));
            candidates.push(cwd.join("../frontend/dist"));
            candidates.push(cwd.join("../../frontend/dist"));
        }
        if let Ok(exe) = env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("frontend/dist"));
                candidates.push(dir.join("../frontend/dist"));
                candidates.push(dir.join("../../frontend/dist"));
            }
        }
        candidates.push(PathBuf::from("/opt/nova/frontend/dist"));
        candidates
            .into_iter()
            .find(|c| c.join("index.html").is_file())
            .and_then(|c| c.canonicalize().ok())
    }
}
