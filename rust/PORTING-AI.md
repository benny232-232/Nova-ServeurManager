# Portage Rust de NOVA AI Studio — contrat des agents (vague 2)

Lis d'abord `rust/PORTING.md` (règles générales, socle, conventions Axum) puis ce document.
L'oracle est `backend/app/ai/*.py`, `backend/app/api/ai.py` et `backend/tests/test_ai_studio.py`,
`backend/tests/test_ai_terminal.py`. Frontend : `frontend/src/services/ai.ts`, `frontend/src/services/types.ts`,
`frontend/src/pages/ai/*`.

## Règles spécifiques IA

- **Interdiction de lancer `cargo`/`rustc`** (l'orchestrateur compile). Relis ton code avec soin.
- Périmètre strict : chaque agent ne modifie QUE ses fichiers. Fichiers partagés DÉJÀ ÉCRITS (ne pas modifier) :
  `rust/src/ai/mod.rs`, `rust/src/ai/errors.rs`, `rust/src/routes/ai/mod.rs`, `rust/src/main.rs`,
  `rust/src/routes/mod.rs`, `Cargo.toml`. Les sous-modules `rust/src/ai/*.rs` et `rust/src/routes/ai/*.rs`
  existent en stub : remplace-les.
- Toutes les fonctions IA prennent `settings: &crate::config::Settings` en premier argument (pas de settings global).
- Erreurs : `crate::ai::errors::AIError { message, status }` (`AIError::new(msg, status)`, `bad_request`, `not_found`),
  converti automatiquement en `ApiError` (réponse `{"detail": "..."}`). Recopie les messages français du Python.
- `AIError` est déjà fourni (`From<AIError> for ApiError` et `From<std::io::Error> for AIError`).
- Données JSON : `serde_json::Value` / `json!` (les formes doivent être identiques au Python).
- Pas de nouvelles crates. Crates dispo : axum 0.8 (ws, multipart), tokio, rusqlite, serde_json, regex, chrono, uuid,
  rand 0.8 (`rand::rngs::StdRng`, `SeedableRng`, `rand::distributions::{Distribution, Standard, Normal}`… attention
  `rand_distr` n'est PAS disponible : génère un normal par Box-Muller avec `rng.gen::<f64>()`), sha1/sha2, hex, base64,
  zip 2 (`deflate`), flate2, tar, walkdir, tempfile, libc, tokio-util, futures-util, bytes, percent-encoding, urlencoding.
- Templates embarqués : `rust/templates/nova/**` (copie de `backend/app/ai/templates/nova`, sans `__pycache__`) ;
  `src/ai/templates.rs` doit exposer `pub const NOVA_FILES: &[(&str, &[u8])]` avec `include_bytes!("../../templates/nova/...")`.
- Routes : permissions `ai.view` (lecture) / `ai.use` (écriture) comme dans `api/ai.py` (`ViewAuth`/`UseAuth`).
  `_require_enabled()` : si `!settings.ai_enabled` -> `AIError::new("NOVA AI Studio est désactivé (NOVA_AI_ENABLED=false).", 403)`.
  Les audits ne sont pas faits dans `api/ai.py` : ne pas en ajouter.
- WebSocket : imite `rust/src/routes/ws.rs` (déjà compilé) : `WebSocketUpgrade`, `authenticate_ws(&state, &headers, perm)`,
  fermeture 4401/4403/4404, `CloseFrame { code, reason: "".into() }`.

## Contrats des modules (signatures à respecter — les autres agents s'appuient dessus)

```rust
// src/ai/paths.rs  (agent foundation)
pub fn ai_root(settings: &Settings) -> PathBuf;                     // crée <root>/projects
pub fn projects_root(settings: &Settings) -> PathBuf;
pub fn utcnow_iso() -> String;
pub fn compact_ts() -> String;                                      // "%Y%m%dT%H%M%S" UTC
pub fn slugify(value: &str, fallback: &str, max_len: usize) -> String;
pub fn validate_project_id(project_id: &str) -> Result<String, AIError>;
pub fn project_dir(settings: &Settings, project_id: &str) -> Result<PathBuf, AIError>;
pub fn validate_entry_name(name: &str) -> Result<String, AIError>;
pub fn is_secret_name(name: &str) -> bool;
pub fn check_not_secret(name: &str) -> Result<(), AIError>;
pub fn normalize_rel(rel: &str, allow_empty: bool) -> Result<String, AIError>;
pub fn resolve_in(root: &Path, rel: &str, allow_root: bool) -> Result<PathBuf, AIError>;
pub fn project_rel(settings: &Settings, project_id: &str, rel: &str, allow_empty: bool) -> Result<(PathBuf, String), AIError>;
pub fn check_writable_rel(normalized: &str) -> Result<(), AIError>;
pub fn rel_from_root(root: &Path, target: &Path) -> String;
pub fn human_size(num: f64) -> String;
pub fn atomic_write_bytes(path: &Path, data: &[u8]) -> std::io::Result<()>;
pub fn atomic_write_text(path: &Path, content: &str) -> std::io::Result<()>;
pub fn read_json(path: &Path) -> Option<Value>;
pub fn write_json(path: &Path, data: &Value) -> std::io::Result<()>;
pub fn dir_size_bytes(path: &Path, skip: &[&str], max_files: usize) -> u64;
pub fn copy_project_tree(src: &Path, dst: &Path) -> std::io::Result<()>;
pub fn file_sha1(text: &str) -> String;
pub fn is_internal_top(name: &str) -> bool;                         // .venv .git .history __pycache__ .pytest_cache .mypy_cache .ruff_cache
pub fn is_internal_any(name: &str) -> bool;                         // __pycache__ .pytest_cache .mypy_cache .ruff_cache

// src/ai/projects.rs  (agent foundation)
pub fn append_event(settings: &Settings, project_id: &str, event_type: &str, title: &str, detail: Option<&str>, username: Option<&str>, data: Option<Value>) -> Value;
pub fn read_events(settings: &Settings, project_id: &str, limit: usize) -> Result<Vec<Value>, AIError>;
pub fn git_available() -> bool;
pub async fn git_run(project_path: &Path, args: &[String], timeout: f64) -> (i32, String, String);
pub async fn git_init(project_path: &Path, message: &str) -> bool;
pub async fn git_status(settings: &Settings, project_id: &str) -> Result<Value, AIError>;
pub async fn git_commit(settings: &Settings, project_id: &str, message: &str, username: Option<&str>) -> Result<Value, AIError>;
pub async fn git_log(settings: &Settings, project_id: &str, limit: usize) -> Result<Vec<Value>, AIError>;
pub async fn git_diff(settings: &Settings, project_id: &str) -> Result<Value, AIError>;
pub fn load_meta(settings: &Settings, project_id: &str) -> Result<Value, AIError>;
pub fn save_meta(settings: &Settings, project_id: &str, meta: &Value) -> Result<Value, AIError>;
pub fn list_projects(settings: &Settings, include_archived: bool) -> Vec<Value>;
pub fn get_project(settings: &Settings, project_id: &str) -> Result<Value, AIError>;
pub async fn create_project(settings: &Settings, name: &str, description: &str, template: &str, created_by: Option<&str>) -> Result<Value, AIError>;
pub async fn ensure_default_project(settings: &Settings) -> Result<Option<Value>, AIError>;
pub async fn update_project(settings: &Settings, project_id: &str, name: Option<&str>, description: Option<&str>) -> Result<Value, AIError>;
pub async fn duplicate_project(settings: &Settings, project_id: &str, created_by: Option<&str>) -> Result<Value, AIError>;
pub async fn set_archived(settings: &Settings, project_id: &str, archived: bool, username: Option<&str>) -> Result<Value, AIError>;
pub async fn delete_project(settings: &Settings, project_id: &str, username: Option<&str>) -> Result<(), AIError>;
pub async fn export_project(settings: &Settings, project_id: &str) -> Result<(Vec<u8>, String), AIError>;
pub async fn import_project(settings: &Settings, data: &[u8], filename: &str, created_by: Option<&str>) -> Result<Value, AIError>;

// src/ai/datasets.rs  (agent datasets)
pub fn list_datasets(settings: &Settings, project_id: &str) -> Result<Vec<Value>, AIError>;
pub fn load_dataset(settings: &Settings, project_id: &str, dataset_id: &str) -> Result<Value, AIError>;
pub fn get_dataset(settings: &Settings, project_id: &str, dataset_id: &str) -> Result<Value, AIError>;
pub fn create_manual_dataset(settings: &Settings, project_id: &str, name: &str, columns: Value, rows: Value, description: &str, split: Option<Value>, author: Option<&str>) -> Result<Value, AIError>;
pub fn import_dataset(settings: &Settings, project_id: &str, filename: &str, data: &[u8], name: Option<&str>, description: &str, author: Option<&str>) -> Result<Value, AIError>;
pub fn update_dataset(settings: &Settings, project_id: &str, dataset_id: &str, update: &serde_json::Map<String, Value>, author: Option<&str>) -> Result<Value, AIError>;
pub fn delete_dataset(settings: &Settings, project_id: &str, dataset_id: &str, author: Option<&str>) -> Result<(), AIError>;
pub fn preview_dataset(settings: &Settings, project_id: &str, dataset_id: &str, split: &str, offset: usize, limit: usize) -> Result<Value, AIError>;
pub fn add_rows(settings: &Settings, project_id: &str, dataset_id: &str, payload: &serde_json::Map<String, Value>, author: Option<&str>) -> Result<Value, AIError>;
pub fn update_row(settings: &Settings, project_id: &str, dataset_id: &str, index: i64, payload: &serde_json::Map<String, Value>, author: Option<&str>) -> Result<Value, AIError>;
pub fn delete_row(settings: &Settings, project_id: &str, dataset_id: &str, index: i64) -> Result<Value, AIError>;
pub fn compute_split_indices(count: usize, split: &Value) -> std::collections::HashMap<String, Vec<usize>>; // clés "train", "val", "test"

// src/ai/files.rs  (agent files) — + src/ai/diff_utils.rs
pub fn unified_diff(old: &str, new: &str, fromfile: &str, tofile: &str, context: usize) -> String;
pub fn list_tree(settings: &Settings, project_id: &str) -> Result<Vec<Value>, AIError>;
pub fn read_file(settings: &Settings, project_id: &str, rel: &str) -> Result<Value, AIError>;
pub fn write_file(settings: &Settings, project_id: &str, rel: &str, content: &str, author: Option<&str>, message: Option<&str>) -> Result<Value, AIError>;
pub fn create_entry(settings: &Settings, project_id: &str, rel: &str, kind: &str, content: &str, author: Option<&str>) -> Result<Value, AIError>;
pub fn rename_entry(settings: &Settings, project_id: &str, rel: &str, new_name: &str, author: Option<&str>) -> Result<Value, AIError>;
pub fn duplicate_entry(settings: &Settings, project_id: &str, rel: &str, author: Option<&str>) -> Result<Value, AIError>;
pub fn delete_entry(settings: &Settings, project_id: &str, rel: &str, author: Option<&str>) -> Result<(), AIError>;
pub fn record_revision(settings: &Settings, project_id: &str, normalized: &str, content: &str, author: Option<&str>, message: &str) -> Option<Value>;
pub fn list_history(settings: &Settings, project_id: &str, path: Option<&str>, limit: usize) -> Result<Vec<Value>, AIError>;
pub fn get_revision(settings: &Settings, project_id: &str, revision_id: &str) -> Result<Value, AIError>;
pub fn restore_revision(settings: &Settings, project_id: &str, revision_id: &str, author: Option<&str>) -> Result<Value, AIError>;
pub fn diff_revisions(settings: &Settings, project_id: &str, from_id: &str, to: &str) -> Result<Value, AIError>;
pub async fn diagnostics(settings: &Settings, project_id: &str, path: &str, code: Option<&str>) -> Result<Value, AIError>;
pub async fn format_code(settings: &Settings, project_id: &str, path: &str, code: &str) -> Result<Value, AIError>;

// src/ai/nn.rs  (agent nn-training) — équivalent Rust de nn.py, API par échantillons
pub const HIDDEN_ACTIVATIONS: [&str; 3] = ["relu", "tanh", "sigmoid"];
pub const OUTPUT_ACTIVATIONS: [&str; 3] = ["linear", "sigmoid", "softmax"];
pub const OPTIMIZERS: [&str; 2] = ["adam", "sgd"];
pub const TASKS: [&str; 2] = ["classification", "regression"];
pub const MAX_PARAMS: i64 = 500_000;
#[derive(Clone, Debug)] pub struct Layer { pub w: Vec<Vec<f64>>, pub b: Vec<f64> } // w[fan_in][fan_out]
pub type Params = Vec<Layer>;
pub fn parameter_count(sizes: &[usize]) -> i64;
pub fn init_mlp(sizes: &[usize], activation: &str, seed: u64) -> Result<Params, AIError>;
pub fn copy_params(params: &Params) -> Params;
pub fn count_parameters(params: &Params) -> i64;
pub fn forward(params: &Params, x: &[Vec<f64>], hidden_activation: &str, output_activation: &str) -> (Vec<Vec<Vec<f64>>>, Vec<Vec<Vec<f64>>>); // [couche][échantillon][unité]
pub fn compute_loss(output: &[Vec<f64>], targets: &[Vec<f64>], task: &str, output_activation: &str) -> f64;
pub fn backward(params: &Params, activations: &[Vec<Vec<f64>>], pre_activations: &[Vec<Vec<f64>>], targets: &[Vec<f64>], task: &str, hidden_activation: &str, output_activation: &str) -> Params;
pub fn evaluate(params: &Params, x: &[Vec<f64>], targets: &[Vec<f64>], task: &str, hidden_activation: &str, output_activation: &str, y_index: Option<&[usize]>) -> Value; // {loss, accuracy, mse, mae, r2}
pub struct Optimizer { /* ... */ }
impl Optimizer { pub fn new(params: &Params, name: &str, lr: f64) -> Result<Self, AIError>; pub fn step(&mut self, params: &mut Params, grads: &Params); }
pub fn save_npz(path: &Path, params: &Params) -> Result<(), AIError>;   // .npz compatible NumPy (W{i}.npy, b{i}.npy, float64 LE)
pub fn load_npz(path: &Path) -> Result<Params, AIError>;
pub fn network_snapshot(params: &Params, sample_input: &[f64], hidden_activation: &str, output_activation: &str, feature_names: Option<&[String]>, labels: Option<&[String]>, max_neurons: usize, max_connections: usize) -> Value;

// src/ai/training.rs  (agent nn-training)
pub fn manager() -> &'static Arc<TrainingManager>;
impl TrainingManager {
    pub fn active_count(&self) -> usize;
    pub fn active_runs_summary(&self) -> Vec<Value>;   // [{id, project_id, status, epoch, total_epochs}] pour resources
    pub fn list_runs(&self, settings: &Settings, project_id: &str, limit: usize) -> Result<Vec<Value>, AIError>;
    pub async fn start_training(self: &Arc<Self>, state: &SharedState, project_id: &str, raw_config: Value, created_by: Option<&str>, user_id: Option<i64>) -> Result<Value, AIError>;
    pub fn get_run_meta(&self, settings: &Settings, project_id: &str, run_id: &str) -> Result<Value, AIError>;
    pub fn pause(&self, settings: &Settings, project_id: &str, run_id: &str) -> Result<Value, AIError>;
    pub fn resume(&self, settings: &Settings, project_id: &str, run_id: &str) -> Result<Value, AIError>;
    pub fn stop(&self, settings: &Settings, project_id: &str, run_id: &str) -> Result<Value, AIError>;
    pub async fn reset_training(self: &Arc<Self>, state: &SharedState, project_id: &str, raw_config: Option<Value>, created_by: Option<&str>, user_id: Option<i64>) -> Result<Value, AIError>;
    pub fn delete_run(&self, settings: &Settings, project_id: &str, run_id: &str, username: Option<&str>) -> Result<(), AIError>;
    pub fn network(&self, settings: &Settings, project_id: &str, run_id: &str) -> Result<Value, AIError>;
    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<Value>; // événements {"type":"ai.training","data":{...}}
    pub fn mark_interrupted(&self, settings: &Settings);
    pub fn shutdown(&self);
}
// Fichiers : <projet>/results/runs/<run_id>.json (meta(include_history=true)) et <run_id>.npz (poids).
pub fn runs_dir(settings: &Settings, project_id: &str) -> Result<PathBuf, AIError>;

// src/ai/runner.rs  (agent runner)
pub fn runner() -> &'static Arc<AiRunner>;
impl AiRunner {
    pub fn active_count(&self) -> usize;
    pub fn has_running(&self, project_id: &str) -> bool;
    pub fn active_jobs_summary(&self) -> Vec<Value>;   // job.summary(false) pour jobs running/pending
    pub fn get_job(&self, job_id: &str) -> Result<Arc<AiJob>, AIError>;
    pub fn list_jobs(&self, settings: &Settings, project_id: &str, limit: usize) -> Vec<Value>;
    pub fn venv_python(project_root: &Path) -> Option<PathBuf>;
    pub fn default_python(settings: &Settings, project_root: &Path, venv_available: bool) -> String; // python du venv si dispo, sinon NOVA_PYTHON ou "python3"
    pub async fn start_job(self: &Arc<Self>, state: &SharedState, project_id: &str, command: &str, username: Option<&str>, user_id: Option<i64>) -> Result<Arc<AiJob>, AIError>;
    pub async fn create_venv(self: &Arc<Self>, state: &SharedState, project_id: &str, username: Option<&str>, user_id: Option<i64>, packages: Option<Vec<String>>) -> Result<Arc<AiJob>, AIError>;
    pub async fn stop_job(&self, job_id: &str) -> Result<(), AIError>;
    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<Value>; // {"type":"ai.job","data":{job_id, project_id, event, ...}}
}
// AiJob : pub fn summary(&self, include_output: bool) -> Value (mêmes clés que AIJob.summary Python) ;
//          accès à job.id, job.project_id, job.status, job.output() (String), etc.

// src/ai/models.rs  (agent models)
pub fn list_models(settings: &Settings, project_id: &str) -> Result<Vec<Value>, AIError>;
pub fn get_model(settings: &Settings, project_id: &str, model_id: &str) -> Result<Value, AIError>;
pub fn save_model_from_run(settings: &Settings, project_id: &str, run_id: &str, name: Option<&str>, notes: &str, created_by: Option<&str>) -> Result<Value, AIError>;
pub fn duplicate_model(settings: &Settings, project_id: &str, model_id: &str, name: Option<&str>, created_by: Option<&str>) -> Result<Value, AIError>;
pub fn delete_model(settings: &Settings, project_id: &str, model_id: &str, created_by: Option<&str>) -> Result<(), AIError>;
pub fn export_model(settings: &Settings, project_id: &str, model_id: &str) -> Result<(Vec<u8>, String), AIError>;
pub fn import_model(settings: &Settings, project_id: &str, data: &[u8], filename: &str, created_by: Option<&str>) -> Result<Value, AIError>;
pub fn compare_models(settings: &Settings, project_id: &str, ids: &[String]) -> Result<Value, AIError>;
pub fn evaluate_model(settings: &Settings, project_id: &str, model_id: &str, dataset_id: &str, split: &str) -> Result<Value, AIError>;
pub fn model_network(settings: &Settings, project_id: &str, model_id: &str) -> Result<Value, AIError>;

// src/ai/assistant.rs  (agent assistant) — fonctions libres, le routeur les appelle
pub fn run_assistant(mode: &str, question: &str, code: &str, error: &str, filename: &str, function_name: Option<&str>) -> Value;
pub fn improve_code(code: &str, filename: &str) -> Value;
pub fn analyze_code(code: &str, filename: &str) -> Value;
pub fn explain_function(code: &str, name: Option<&str>) -> Value;
pub fn explain_error(error_text: &str, code: Option<&str>) -> Value;
pub fn explain_formula(question: &str) -> Value;
```

## Routes (`src/routes/ai/*.rs`) — préfixe `/api/ai`, toutes déjà fusionnées dans `src/routes/ai/mod.rs`

| Fichier | Routes (méthodes + chemins complets) | Agent |
|---|---|---|
| `projects.rs` | GET `/api/ai/status`, GET `/api/ai/resources`, GET `/api/ai/projects` (query `include_archived`, défaut true), POST `/api/ai/projects`, POST `/api/ai/projects/import` (multipart `file`), GET/PATCH/DELETE `/api/ai/projects/{project_id}`, POST `.../duplicate`, POST `.../archive`, GET `.../export` (téléchargement zip), GET `.../events` (query limit 1..1000 défaut 150), GET `.../history` (query limit 1..300 défaut 60 ; agrège revisions, events, runs (training), models, git status+log), GET `.../git/status`, POST `.../git/commit`, GET `.../git/log`, GET `.../git/diff` | foundation |
| `files.rs` | GET `.../files`, GET/PUT `.../files/content`, POST `.../files`, POST `.../files/rename`, POST `.../files/duplicate`, DELETE `.../files` (query path), POST `.../files/diagnostics`, POST `.../files/format`, GET `.../files/history` (query path?, limit 1..300 défaut 60), GET `.../files/revision/{revision_id}`, POST `.../files/revision/{revision_id}/restore` (+ `append_event(..., "file.restored", ...)`), GET `.../files/diff` (query `from` aliasé, `to` défaut "current") | files |
| `datasets.rs` | GET/POST `.../datasets`, POST `.../datasets/import` (multipart `file`, `name?`, `description?`), GET/PATCH/DELETE `.../datasets/{dataset_id}`, GET `.../datasets/{dataset_id}/rows` (query split all|train|val|test, offset, limit 1..1000), POST `.../datasets/{dataset_id}/rows`, PATCH/DELETE `.../datasets/{dataset_id}/rows/{index}` | datasets |
| `training.rs` | GET/POST `.../training`, GET/DELETE `.../training/{run_id}`, POST `.../training/{run_id}/pause|resume|stop|reset`, GET `.../training/{run_id}/network`, WS GET `/api/ws/ai/training/{project_id}` | nn-training |
| `terminal.rs` | GET `.../terminal` (query limit), POST `.../terminal/run`, POST `.../terminal/venv`, GET `.../terminal/jobs/{job_id}`, POST `.../terminal/jobs/{job_id}/stop`, WS GET `/api/ws/ai/terminal/{project_id}/{job_id}` | runner |
| `models.rs` | GET `.../models`, POST `.../models/from-run`, POST `.../models/import` (multipart `file`), POST `.../models/compare`, GET/DELETE `.../models/{model_id}`, POST `.../models/{model_id}/duplicate` (corps optionnel), GET `.../models/{model_id}/export` (téléchargement), GET `.../models/{model_id}/network`, POST `.../models/{model_id}/evaluate` | models |
| `assistant.rs` | POST `.../assistant` | assistant |

Note : `{project_id}` est toujours le premier segment après `/api/ai/projects/`. Les routes statiques (`/projects/import`) et paramétrées (`/projects/{project_id}`) cohabitent (matchit 0.8 gère la priorité du statique).
Téléchargements : `Content-Disposition: attachment; filename="..."` + `Cache-Control: no-store` (helper `_download`).

## Démarrage (main.rs, déjà écrit par l'orchestrateur)

`ai::ensure_default_project(&state)` est appelé au démarrage. L'orchestrateur ajoutera aussi
`training::manager().mark_interrupted(&state.settings)` et le nettoyage des tâches à l'arrêt.
