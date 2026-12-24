# Portage Rust du backend NOVA — contrat commun aux agents

Le backend Python (`backend/app/**`) est l'oracle de comportement. On réécrit **le même backend** en Rust
(Axum) dans `rust/` : mêmes routes, mêmes formes JSON, mêmes messages d'erreur français, même base SQLite,
même frontend. Binaire : `nova-server`.

## Règles pour chaque agent

1. **Périmètre strict** : ne modifie QUE les fichiers listés dans ta mission. Ne touche pas `Cargo.toml`,
   `src/main.rs`, `src/routes/mod.rs`, `src/services/mod.rs`, `src/auth.rs`, `src/db.rs`, `src/config.rs`,
   `src/error.rs`, `src/state.rs`, `src/middleware.rs`, ni le code Python / le frontend.
2. **Ne lance JAMAIS `cargo`, `rustc`, ni de build** : la VM n'a que 2 cœurs / 3 Go ; l'orchestrateur compile
   lui-même après chaque vague. Relis ton code avec soin (types, imports, `?`, emprunts).
3. Pas de nouvelle dépendance : utilise uniquement les crates de `rust/Cargo.toml`
   (axum 0.8 `ws`/`multipart`, tokio, rusqlite 0.32, serde_json, regex, chrono, uuid, sysinfo 0.33, portable-pty 0.8,
   tar, flate2, walkdir, zip 2, tempfile, libc, tokio-util, tokio-stream, futures-util, bytes, base64, hex, sha2, rand,
   percent-encoding, urlencoding, mime_guess, rpassword, dotenvy, tracing, tower, tower-http).
4. Lis d'abord : `backend/app/api/<module>.py`, le(s) service(s) Python correspondant(s), `backend/tests/test_*.py`
   concernés, `frontend/src/services/api.ts` (formes attendues), puis le socle Rust ci-dessous.
5. Messages d'erreur : recopie les textes français du Python. Codes HTTP identiques.
6. Aucun secret dans les logs : utilise `redact_secrets`.
7. Termine ton rapport par : fichiers créés/modifiés, contrat public exposé (fonctions `pub`, signatures),
   écarts volontaires, points non vérifiés.

## Socle Rust existant (à lire avant d'écrire)

- `src/config.rs` : `Settings` (champs : `host`, `port`, `app_name`, `environment`, `data_dir`, `backups_dir`,
  `frontend_dist`, `cors_origins`, `cookie_secure`, `ssl_certfile`, `ssl_keyfile`, `use_sudo`, `helper_dir`,
  `systemctl_bin`, `journalctl_bin`, `dnf_bin`, `rpm_bin`, `managed_units`, `minecraft_unit`, `minecraft_label`,
  `minecraft_root`/`minecraft_dir` (voir le fichier), `discord_unit`, `playit_unit`, `terminal_shells`, `file_roots`,
  `metrics_enabled`, `metrics_interval_seconds`, `metrics_retention_hours`, `notifications_enabled`,
  `monitor_interval_seconds`, `login_*`, `session_*`, `max_body_mb`, `ai_enabled`, `ai_dir`, `ai_seed_default_project`,
  `ai_training_*`…). Méthodes : `cors_origins()`, `managed_units()`, `terminal_shells()`, `file_roots()`,
  `db_path()`, `backups_dir()`, `users_dir()`, `data_roots_dir()`, `resolved_ai_dir()`, `tls_enabled()`,
  `cookie_secure_effective()`, `resolve_frontend_dist()`.
- `src/error.rs` : `ApiError` (`bad_request`, `unauthorized`, `forbidden`, `not_found`, `conflict`, `too_many`,
  `internal`, `bad_gateway`, `service_unavailable`, `unprocessable`, `new(status, detail)`, `with_status(u16)`,
  `with_header(name, value)`), `ApiResult<T>`, `ApiJson<T>` (extracteur JSON qui renvoie 422 `{"detail": ...}`),
  `json_with_headers(status, body, &[(HeaderName, HeaderValue)])`, `APP_VERSION`.
- `src/db.rs` : `Db::connect() -> rusqlite::Result<Connection>` (connexion par requête, WAL, busy_timeout 30 s),
  `now_db()`, `now_iso()`, `iso(dt)`, `to_db(dt)`, `parse_db(&str)`, `iso_from_db(Option<String>)`,
  `iso_owned_from_db(&str)`, `db_cutoff(minutes)`, `db_seconds_ago(seconds)`, `json_to_db_text(Option<&Value>)`.
  Dates SQLite = texte `YYYY-MM-DD HH:MM:SS.ffffff` UTC naïf ; réponses = ISO `+00:00`.
  Tables : `users`, `user_sessions`, `audit_logs`, `user_preferences`, `notifications`, `metric_samples`, `backups`
  (voir `init_db` dans `src/db.rs` pour les colonnes exactes).
- `src/auth.rs` : `Auth { user: UserCtx, session_id, csrf_token }` (extracteur ; `auth.require("perm")?`,
  `auth.has_perm("perm")`, `auth.is_admin()`, `auth.user.id/username/role`), `ClientIp(Option<String>)` (extracteur),
  `write_audit(conn, action, Some(&auth.user), None, Some(target), Some(&json!(...)), ip.as_deref(), true)`.
  `authenticate_ws(state, &headers, "perm") -> Result<Auth, u16>` (code fermeture 4401/4403).
  `permissions_for(role)`, `has_permission(role, perm)`.
- `src/state.rs` : `SharedState = Arc<AppState>` ; `state.settings`, `state.db`, `state.hub`.
  `state.hub.broadcast(json!({"type": "...", "data": ...}))` (synchrone) ; `state.hub.subscribe()`.
- `src/services/command.rs` : `run_command(&[String], timeout: f64, input: Option<&str>, env: Option<&HashMap<String,String>>) -> CommandResult` (async),
  `run_command_sync(...)` (sync, pour tâches de fond), `helper_command(&settings, "nova-ctl", &["restart", "x.service"]) -> Vec<String>`
  (préfixe sudo -n + `{helper_dir}/nova-ctl`), `privileged_command(&settings, &[...])`, `sudo_prefix(&settings)`,
  `error_summary(&res) -> String`, `CommandResult { args, returncode, stdout, stderr, duration, timed_out }`, `.ok()`, `.output()`.
  Jamais de shell.
- `src/services/secrets_filter.rs` : `redact_secrets(text, &[String]) -> String`.
- `src/services/systemd.rs` : `validate_unit(&str) -> Result<String, SystemdError>`, `list_units(&settings).await -> Result<Vec<Value>, SystemdError>`,
  `get_unit(&settings, unit).await -> Result<Value, SystemdError>`, `get_many(&settings, &[String]).await -> HashMap<String, Value>`,
  `unit_action(&settings, unit, action).await -> Result<CommandResult, SystemdError>` (vérifie `managed_units`),
  `journal_logs(&settings, unit, lines, since, priority, follow, timeout).await -> Result<CommandResult, SystemdError>`,
  `journal_args_for_stream(&settings, unit, lines) -> Result<Vec<String>, SystemdError>`.
- `src/middleware.rs` : origine + CSRF + taille + en-têtes de sécurité déjà appliqués globalement.

## Conventions de handler Axum (axum 0.8 : chemins `{param}` !)

```rust
use crate::auth::{write_audit, Auth, ClientIp};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::state::SharedState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/xxx", get(list).post(create))
        .route("/api/xxx/{id}", get(get_one).delete(delete_one))
}

async fn list(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("logs.view")?;
    let conn = state.db.connect()?;
    Ok(Json(json!({ "items": [] })))
}

async fn create(
    State(state): State<SharedState>,
    auth: Auth,
    ClientIp(ip): ClientIp,
    ApiJson(payload): ApiJson<CreateRequest>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    // ...
    Ok((StatusCode::CREATED, Json(json!({ "ok": true }))))
}
```
- Extracteurs dans l'ordre : `State`, `Auth`, `Path`, `Query`, `ClientIp`, `HeaderMap`, puis le corps en DERNIER
  (`ApiJson<T>`, `Multipart`, `WebSocketUpgrade`). `Path<T>` pour un seul paramètre, `Path<(String, i64)>` pour plusieurs
  dans l'ordre de l'URL.
- Query : `Query<HashMap<String, String>>` puis parsing manuel (défauts + bornes comme le Python) ou struct `#[derive(Deserialize)]` avec `#[serde(default)]`.
- Entrées JSON : struct avec `#[serde(default)]` sur champs optionnels ; pour un corps libre, `ApiJson<Value>`.
- Réponses JSON : `Json(json!({...}))` ou `ApiResult<Response>` (`Json(...).into_response()`) pour ajouter des en-têtes.
  Multipart : `axum::extract::Multipart` (feature activée) ; téléchargements : `Response` avec `Content-Disposition`.
- Erreur métier : définis ton enum locale et convertis avec `impl From<XxxError> for ApiError` ou un helper `map_err`.
- WebSocket : `axum::extract::ws::{WebSocketUpgrade, WebSocket, Message}` ; vérifie l'origine/cookie/permission AVANT
  l'upgrade ou ferme avec `Message::Close(Some(CloseFrame { code: 4401, reason: ... }))` comme le Python.
- `rusqlite` : requêtes préparées paramétrées, `OptionalExtension::optional()`. Pour un INSERT, `conn.last_insert_rowid()`.

## Contrats inter-modules (NE PAS CHANGER CES SIGNATURES)

```rust
// src/monitoring/mod.rs (agent monitoring-notifications)
pub mod collector;
pub fn start(state: &SharedState);                 // lance la boucle de collecte (tokio::spawn) + rétention
pub async fn latest_metrics() -> Value;            // dernier instantané (collecte à la demande si absent)
// src/monitoring/collector.rs
pub fn get_system_info() -> Value;                 // bloc "info" comme get_system_info() Python
// + MonitoringService accessible via pub static MONITORING (pour /api/monitoring/* et ws events)

// src/services/notifications.rs (agent monitoring-notifications)
pub fn start_monitor(state: SharedState);          // boucle NotificationMonitor (tokio::spawn)
pub async fn create_notification(
    state: &SharedState, kind: &str, severity: &str, title: &str, message: &str, data: Option<Value>,
) -> Option<Value>;                                // payload sérialisé ; broadcast {"type":"notification","data":payload}

// src/services/tasks.rs (agent monitoring-notifications)
pub struct TaskConflict(pub String);               // conflit -> 409 dans les routes
pub fn task_manager() -> &'static Arc<TaskManager>;
impl TaskManager {
    pub fn busy(&self) -> bool;
    pub fn list(&self) -> Vec<Value>;              // meta() triés created_at desc
    pub fn get_meta(&self, task_id: &str) -> Option<Value>;
    pub fn get_detail(&self, task_id: &str) -> Option<Value>;  // meta + lines
    pub fn start_package_task(self: &Arc<Self>, state: &SharedState, action: &str, created_by: Option<&str>)
        -> Result<Value, TaskConflict>;            // Err = déjà en cours ; action validée par l'appelant ; lance tokio::spawn
}
```

`create_notification` et `task_manager()` sont des stubs dans le dépôt : l'agent monitoring-notifications les remplace
en gardant exactement ces signatures. Les autres agents les appellent telles quelles.

## Modules et propriétaires (vague 1)

| Agent | Fichiers possédés |
|---|---|
| system-services | `src/discord.rs`, `src/playit.rs`, `src/routes/system.rs`, `src/routes/services.rs`, `src/routes/apps.rs` |
| monitoring-notifications | `src/monitoring/collector.rs`, `src/monitoring/mod.rs`, `src/routes/monitoring.rs`, `src/services/notifications.rs`, `src/routes/notifications.rs`, `src/services/tasks.rs` |
| network-updates-power-backups | `src/services/network.rs`, `src/services/updates.rs`, `src/services/power.rs`, `src/services/backups.rs`, `src/routes/network.rs`, `src/routes/updates.rs`, `src/routes/power.rs`, `src/routes/backups.rs` |
| files-terminal-ws | `src/files.rs`, `src/terminal.rs`, `src/services/logs.rs`, `src/routes/files.rs`, `src/routes/terminal.rs`, `src/routes/ws.rs` |
| minecraft | `src/minecraft.rs` (+ `src/minecraft/**` si tu préfères), `src/routes/minecraft.rs` |
| (vague 2) IA | `src/ai/**`, `src/routes/ai/**` |

Les stubs actuels (`fn router() -> Router<SharedState> { Router::new() }`) sont à remplacer par les vraies routes.
Tous les routeurs sont déjà fusionnés dans `src/routes/mod.rs` et appelés par `src/main.rs` — ne les modifie pas.

## Contrats supplémentaires (vague 1)

```rust
// src/services/mod.rs (déjà fourni)
pub fn rcon_password(settings: &Settings) -> Option<String>;   // env puis server.properties

// src/services/backups.rs (agent network-updates-power-backups) — utilisé par files et minecraft AVANT modification
pub fn snapshot_paths_sync(settings: &Settings, paths: &[String], label: &str) -> Option<String>;
pub fn snapshot_callback(settings: &Settings, label: &str) -> impl Fn(&str) + Clone; // appelle snapshot_paths_sync
// Utilisation : crate::services::backups::snapshot_paths_sync(&state.settings, &[chemin.clone()], "file-edit");

// src/minecraft.rs (agent minecraft) — utilisé par backups et services.py
pub fn read_rcon_password(settings: &Settings) -> Option<String>;
pub async fn execute_console(settings: &Settings, command: &str) -> Result<String, MinecraftError>; // commande console RCON
pub struct MinecraftError { pub message: String, pub status: u16 } // Display + From<MinecraftError> for ApiError
```
