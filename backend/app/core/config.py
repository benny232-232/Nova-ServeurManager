"""Configuration centrale de NOVA Server Manager.

Toutes les valeurs peuvent être surchargées par des variables d'environnement
préfixées par NOVA_ (voir .env.example).
"""
from __future__ import annotations

import secrets
from functools import lru_cache
from pathlib import Path

from pydantic_settings import BaseSettings, SettingsConfigDict


class Settings(BaseSettings):
    model_config = SettingsConfigDict(env_prefix="NOVA_", env_file=".env", extra="ignore")

    # --- Application ---
    app_name: str = "NOVA Server Manager"
    environment: str = "production"
    host: str = "0.0.0.0"
    port: int = 8443
    ssl_certfile: str | None = None
    ssl_keyfile: str | None = None
    cors_origins_raw: str = "http://localhost:5173,http://127.0.0.1:5173"
    log_level: str = "info"

    # --- Chemins ---
    data_dir: Path = Path("/var/lib/nova")
    config_dir: Path = Path("/etc/nova")
    frontend_dist: Path | None = None
    source_dir: Path | None = None

    # --- Sécurité ---
    secret_key: str = ""
    cookie_secure: bool = True
    session_ttl_hours: int = 12
    session_idle_minutes: int = 60
    login_max_attempts: int = 5
    login_window_seconds: int = 300
    login_lockout_seconds: int = 300
    max_body_mb: int = 256
    admin_username: str = "admin"
    admin_password: str | None = None  # amorçage facultatif du premier compte admin

    # --- Base de données ---
    database_url: str | None = None

    # --- Terminal ---
    terminal_enabled: bool = True
    terminal_cwd: str = "/home/nova-admin"
    terminal_shells_raw: str = "/bin/bash,/bin/sh,/usr/bin/zsh,/usr/bin/fish"
    terminal_default_shell: str = "/bin/bash"
    # Compte Linux sous lequel le lanceur nova-terminal-shell ouvre le shell (vide = nova).
    terminal_runas_user: str = ""
    terminal_max_sessions_per_user: int = 8
    terminal_idle_timeout_minutes: int = 120
    terminal_scrollback_kb: int = 256

    # --- Unités systemd gérées ---
    managed_units_raw: str = "celestech.service,discord-bot.service,playit.service"
    minecraft_unit: str = "celestech.service"
    discord_unit: str = "discord-bot.service"
    playit_unit: str = "playit.service"
    self_unit: str = "nova.service"

    # --- Applications gérées ---
    minecraft_dir: Path = Path("/home/nova-admin/minecraft/celestech")
    minecraft_label: str = "Celestech"
    minecraft_version: str = "1.21.1"
    minecraft_neoforge_version: str = "21.1.267"
    minecraft_java_version: str = "Temurin 21"
    discord_dir: Path = Path("/home/nova-admin/bots/discord")

    # --- RCON Minecraft ---
    rcon_host: str = "127.0.0.1"
    rcon_port: int = 25575
    rcon_password: str | None = None
    rcon_timeout_seconds: float = 5.0

    # --- Gestionnaire de fichiers ---
    file_roots_raw: str = (
        "/home/nova-admin/minecraft/celestech:/home/nova-admin/bots/discord:/srv:/opt"
    )
    file_text_max_mb: int = 2
    file_upload_max_mb: int = 128
    file_search_max_results: int = 200

    # --- Sauvegardes ---
    backup_keep_last: int = 0  # 0 = pas de purge automatique

    # --- Monitoring ---
    metrics_enabled: bool = True
    metrics_interval_seconds: float = 2.0
    metrics_persist_seconds: float = 10.0
    metrics_retention_hours: int = 168
    notifications_enabled: bool = True
    monitor_interval_seconds: float = 15.0
    threshold_ram_percent: float = 90.0
    threshold_disk_percent: float = 90.0
    alert_cooldown_seconds: int = 1800

    # --- NOVA AI Studio ---
    ai_enabled: bool = True
    ai_dir: Path | None = None
    ai_seed_default_project: bool = False
    ai_max_concurrent_jobs: int = 2
    ai_max_memory_mb: int = 3072
    ai_job_cpu_seconds: int = 1800
    ai_job_timeout_seconds: int = 3600
    ai_max_threads: int = 2
    ai_nice: int = 10
    ai_max_file_kb: int = 512
    ai_max_upload_mb: int = 20
    ai_max_dataset_rows: int = 50000
    ai_max_epochs: int = 5000
    ai_project_import_max_mb: int = 200
    ai_training_history_limit: int = 30

    # --- Aide IA (service nova-help-ai, hors de NOVA) ---
    help_ai_url: str = ""  # vide = aide désactivée (503)
    help_ai_key: str = ""  # en-tête X-Api-Key du service
    help_ai_timeout_seconds: float = 30.0

    # --- Statut public (page /statut, sans connexion) ---
    public_status: bool = False  # désactivé par défaut : choix explicite

    # --- Musique ---
    music_enabled: bool = True
    music_root: Path = Path("/home/nova-admin/Musique")
    music_engine_url: str = "http://127.0.0.1:8787"
    music_engine_token: str = ""
    music_upload_max_mb: int = 256

    # --- Commandes privilégiées (helpers root installés par install.sh) ---
    use_sudo: bool = True
    helper_dir: str = "/usr/local/sbin"
    systemctl_bin: str = "/usr/bin/systemctl"
    journalctl_bin: str = "journalctl"
    dnf_bin: str = "/usr/bin/dnf"
    firewall_cmd_bin: str = "/usr/bin/firewall-cmd"
    ss_bin: str = "/usr/bin/ss"
    tailscale_bin: str = "/usr/bin/tailscale"
    node_bin: str = "node"

    # --- Propriétés dérivées ---
    @property
    def resolved_secret_key(self) -> str:
        if self.secret_key:
            return self.secret_key
        # En développement uniquement : clé éphémère (les sessions sautent au redémarrage).
        if not hasattr(self, "_ephemeral_key"):
            object.__setattr__(self, "_ephemeral_key", secrets.token_urlsafe(48))
        return getattr(self, "_ephemeral_key")

    @property
    def cookie_secure_effective(self) -> bool:
        return bool(self.cookie_secure and self.ssl_certfile and self.ssl_keyfile)

    @property
    def cors_origins(self) -> list[str]:
        return [o.strip() for o in self.cors_origins_raw.split(",") if o.strip()]

    @property
    def managed_units(self) -> list[str]:
        return [u.strip() for u in self.managed_units_raw.split(",") if u.strip()]

    @property
    def terminal_shells(self) -> list[str]:
        return [s.strip() for s in self.terminal_shells_raw.split(",") if s.strip()]

    @property
    def file_roots(self) -> list[Path]:
        return [Path(p.strip()) for p in self.file_roots_raw.split(":") if p.strip()]

    @property
    def db_url(self) -> str:
        if self.database_url:
            return self.database_url
        return f"sqlite:///{self.data_dir / 'nova.db'}"

    @property
    def backups_dir(self) -> Path:
        return self.data_dir / "backups"

    @property
    def users_dir(self) -> Path:
        return self.data_dir / "users"

    @property
    def data_roots_dir(self) -> Path:
        return self.data_dir / "root"

    @property
    def resolved_ai_dir(self) -> Path:
        return self.ai_dir if self.ai_dir else self.data_dir / "ai"


@lru_cache
def get_settings() -> Settings:
    return Settings()


def reload_settings() -> Settings:
    get_settings.cache_clear()
    return get_settings()
