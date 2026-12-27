//! Tâches longues en arrière-plan (mises à jour DNF) avec progression en direct.
use crate::db::now_iso;
use crate::services::command::{base_env, helper_command};
use crate::services::notifications::create_notification;
use crate::services::secrets_filter::redact_secrets;
use crate::state::SharedState;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt;
use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex};
use tokio::io::{AsyncBufReadExt, BufReader};

/// Conflit de tâche (une opération DNF est déjà en cours) → HTTP 409 côté routes.
#[derive(Debug, Clone)]
pub struct TaskConflict(pub String);

impl fmt::Display for TaskConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for TaskConflict {}

#[derive(Debug, Clone)]
pub struct TaskState {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub status: String,
    pub lines: Vec<String>,
    pub returncode: Option<i32>,
    pub created_at: String,
    pub finished_at: Option<String>,
    pub created_by: Option<String>,
    pub error: Option<String>,
}

impl TaskState {
    pub fn meta(&self) -> Value {
        json!({
            "id": self.id,
            "kind": self.kind,
            "title": self.title,
            "status": self.status,
            "returncode": self.returncode,
            "created_at": self.created_at,
            "finished_at": self.finished_at,
            "created_by": self.created_by,
            "error": self.error,
            "line_count": self.lines.len(),
        })
    }

    pub fn detail(&self) -> Value {
        let mut data = self.meta();
        if let Some(obj) = data.as_object_mut() {
            obj.insert("lines".to_string(), json!(self.lines));
        }
        data
    }
}

#[derive(Default)]
struct Inner {
    tasks: HashMap<String, TaskState>,
}

pub struct TaskManager {
    inner: Mutex<Inner>,
}

impl Default for TaskManager {
    fn default() -> Self {
        Self::new()
    }
}

pub static TASKS: LazyLock<Arc<TaskManager>> = LazyLock::new(|| Arc::new(TaskManager::new()));

pub fn task_manager() -> &'static Arc<TaskManager> {
    &TASKS
}

impl TaskManager {
    pub fn new() -> Self {
        Self { inner: Mutex::new(Inner::default()) }
    }

    pub fn busy(&self) -> bool {
        let inner = self.inner.lock().unwrap();
        inner.tasks.values().any(|task| task.status == "running")
    }

    #[allow(dead_code)]
    pub fn running_task(&self) -> Option<Value> {
        let inner = self.inner.lock().unwrap();
        inner.tasks.values().find(|task| task.status == "running").map(|task| task.meta())
    }

    pub fn get(&self, task_id: &str) -> Option<TaskState> {
        self.inner.lock().unwrap().tasks.get(task_id).cloned()
    }

    #[allow(dead_code)]
    pub fn get_meta(&self, task_id: &str) -> Option<Value> {
        self.get(task_id).map(|task| task.meta())
    }

    pub fn get_detail(&self, task_id: &str) -> Option<Value> {
        self.get(task_id).map(|task| task.detail())
    }

    pub fn list(&self) -> Vec<Value> {
        let inner = self.inner.lock().unwrap();
        let mut tasks: Vec<&TaskState> = inner.tasks.values().collect();
        tasks.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
        tasks.into_iter().map(|task| task.meta()).collect()
    }

    fn trim(inner: &mut Inner) {
        if inner.tasks.len() > 40 {
            let mut finished: Vec<(String, String)> = inner
                .tasks
                .values()
                .filter(|task| task.status != "running")
                .map(|task| (task.created_at.clone(), task.id.clone()))
                .collect();
            finished.sort();
            let extra = inner.tasks.len() - 40;
            for (_, id) in finished.into_iter().take(extra) {
                inner.tasks.remove(&id);
            }
        }
    }

    fn broadcast_meta(&self, state: &SharedState, task_id: &str) {
        let meta = {
            let inner = self.inner.lock().unwrap();
            inner.tasks.get(task_id).map(|task| task.meta())
        };
        if let Some(meta) = meta {
            state.hub.broadcast(json!({ "type": "task", "data": meta }));
        }
    }

    /// Démarre une tâche DNF (`upgrade` ou `autoremove`) en arrière-plan et retourne son méta.
    /// `Err(TaskConflict)` si une opération DNF est déjà en cours.
    pub fn start_package_task(
        &self,
        state: &SharedState,
        action: &str,
        created_by: Option<&str>,
    ) -> Result<Value, TaskConflict> {
        if action != "upgrade" && action != "autoremove" {
            return Err(TaskConflict("Action DNF non autorisée.".to_string()));
        }
        let (task_id, meta) = {
            let mut inner = self.inner.lock().unwrap();
            if inner.tasks.values().any(|task| task.status == "running") {
                return Err(TaskConflict(
                    "Une opération DNF est déjà en cours. Attendez sa fin.".to_string(),
                ));
            }
            let title = if action == "upgrade" {
                "Mise à jour des paquets Fedora"
            } else {
                "Nettoyage des paquets (autoremove)"
            };
            let task = TaskState {
                id: uuid::Uuid::new_v4().simple().to_string(),
                kind: format!("dnf.{action}"),
                title: title.to_string(),
                status: "running".to_string(),
                lines: Vec::new(),
                returncode: None,
                created_at: now_iso(),
                finished_at: None,
                created_by: created_by.map(|name| name.to_string()),
                error: None,
            };
            let id = task.id.clone();
            let meta = task.meta();
            inner.tasks.insert(id.clone(), task);
            Self::trim(&mut inner);
            (id, meta)
        };
        let manager = task_manager().clone();
        let state_clone = state.clone();
        let action_owned = action.to_string();
        tokio::spawn(async move {
            run_task(manager, state_clone, task_id, "nova-dnf", vec![action_owned]).await;
        });
        Ok(meta)
    }

    /// Démarre la mise à jour de NOVA depuis le dépôt GitHub (helper root `nova-update`).
    /// `Err(TaskConflict)` si une opération est déjà en cours.
    pub fn start_app_update_task(
        &self,
        state: &SharedState,
        created_by: Option<&str>,
    ) -> Result<Value, TaskConflict> {
        let (task_id, meta) = {
            let mut inner = self.inner.lock().unwrap();
            if inner.tasks.values().any(|task| task.status == "running") {
                return Err(TaskConflict(
                    "Une opération est déjà en cours. Attendez sa fin.".to_string(),
                ));
            }
            let task = TaskState {
                id: uuid::Uuid::new_v4().simple().to_string(),
                kind: "app.update".to_string(),
                title: "Mise à jour de NOVA".to_string(),
                status: "running".to_string(),
                lines: Vec::new(),
                returncode: None,
                created_at: now_iso(),
                finished_at: None,
                created_by: created_by.map(|name| name.to_string()),
                error: None,
            };
            let id = task.id.clone();
            let meta = task.meta();
            inner.tasks.insert(id.clone(), task);
            Self::trim(&mut inner);
            (id, meta)
        };
        let manager = task_manager().clone();
        let state_clone = state.clone();
        tokio::spawn(async move {
            run_task(manager, state_clone, task_id, "nova-update", Vec::new()).await;
        });
        Ok(meta)
    }
}

async fn run_task(
    manager: Arc<TaskManager>,
    state: SharedState,
    task_id: String,
    helper: &str,
    helper_args: Vec<String>,
) {
    let str_args: Vec<&str> = helper_args.iter().map(|value| value.as_str()).collect();
    let args = helper_command(&state.settings, helper, &str_args);
    manager.broadcast_meta(&state, &task_id);

    let mut cmd = tokio::process::Command::new(&args[0]);
    cmd.args(&args[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_clear()
        .envs(base_env(None));
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            let not_found = err.kind() == std::io::ErrorKind::NotFound;
            let code = if not_found { 127 } else { 1 };
            let message = if not_found {
                format!("Commande introuvable : {err}")
            } else {
                err.to_string()
            };
            finish_task(&manager, &state, &task_id, code, Some(message)).await;
            return;
        }
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let tx_out = tx.clone();
    let out_handle = tokio::spawn(async move {
        if let Some(out) = stdout {
            let mut reader = BufReader::new(out);
            let mut buf: Vec<u8> = Vec::new();
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let line = String::from_utf8_lossy(&buf)
                            .trim_end_matches(|c| c == '\r' || c == '\n')
                            .to_string();
                        if tx_out.send(line).is_err() {
                            break;
                        }
                    }
                }
            }
        }
    });
    let tx_err = tx;
    let err_handle = tokio::spawn(async move {
        if let Some(err) = stderr {
            let mut reader = BufReader::new(err);
            let mut buf: Vec<u8> = Vec::new();
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let line = String::from_utf8_lossy(&buf)
                            .trim_end_matches(|c| c == '\r' || c == '\n')
                            .to_string();
                        if tx_err.send(line).is_err() {
                            break;
                        }
                    }
                }
            }
        }
    });

    while let Some(raw_line) = rx.recv().await {
        let line = redact_secrets(&raw_line, &[]);
        {
            let mut inner = manager.inner.lock().unwrap();
            if let Some(task) = inner.tasks.get_mut(&task_id) {
                task.lines.push(line);
                if task.lines.len() > 5000 {
                    task.lines.drain(..1000);
                }
            }
        }
        manager.broadcast_meta(&state, &task_id);
    }
    let _ = tokio::join!(out_handle, err_handle);

    let code = match child.wait().await {
        Ok(status) => status.code().unwrap_or(1),
        Err(_) => 1,
    };
    finish_task(&manager, &state, &task_id, code, None).await;
}

async fn finish_task(
    manager: &Arc<TaskManager>,
    state: &SharedState,
    task_id: &str,
    code: i32,
    forced_error: Option<String>,
) {
    let info = {
        let mut inner = manager.inner.lock().unwrap();
        if let Some(task) = inner.tasks.get_mut(task_id) {
            task.returncode = Some(code);
            match forced_error {
                Some(message) => {
                    task.status = "failed".to_string();
                    task.error = Some(message);
                }
                None => {
                    if code == 0 {
                        task.status = "success".to_string();
                    } else {
                        task.status = "failed".to_string();
                        task.error = Some(format!("La commande s'est terminée avec le code {code}."));
                    }
                }
            }
            task.finished_at = Some(now_iso());
            Some((
                task.kind.clone(),
                task.title.clone(),
                task.status.clone(),
                task.error.clone(),
            ))
        } else {
            None
        }
    };
    manager.broadcast_meta(state, task_id);
    if let Some((kind, title, status, error)) = info {
        let success = status == "success";
        let severity = if success { "success" } else { "critical" };
        let notif_title = if success {
            format!("{title} terminée")
        } else {
            format!("{title} en échec")
        };
        let is_app_update = kind == "app.update";
        let message = if success {
            if is_app_update {
                "La mise à jour de NOVA s'est terminée avec succès. NOVA va redémarrer.".to_string()
            } else {
                "L'opération DNF s'est terminée avec succès.".to_string()
            }
        } else {
            error.unwrap_or_else(|| "L'opération a échoué.".to_string())
        };
        create_notification(
            state,
            if is_app_update { "app_update.completed" } else { "update.completed" },
            severity,
            &notif_title,
            &message,
            Some(json!({ "task_id": task_id, "status": status })),
        )
        .await;
    }
}
