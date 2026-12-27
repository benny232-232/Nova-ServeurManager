//! État partagé : configuration, base SQLite, bus d'événements WebSocket.
use crate::config::Settings;
use crate::db::{init_db, Db};
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::broadcast;

/// Bus de diffusion d'événements vers les clients WebSocket (`/api/ws/events`).
#[derive(Clone)]
pub struct Hub {
    tx: broadcast::Sender<Value>,
}

impl Default for Hub {
    fn default() -> Self {
        Self::new()
    }
}

impl Hub {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(1024);
        Self { tx }
    }
    pub fn broadcast(&self, event: Value) {
        let _ = self.tx.send(event);
    }
    pub fn subscribe(&self) -> broadcast::Receiver<Value> {
        self.tx.subscribe()
    }
    #[allow(dead_code)]
    pub fn client_count(&self) -> usize {
        self.tx.receiver_count()
    }
}

pub struct AppState {
    pub settings: Arc<Settings>,
    pub db: Db,
    pub hub: Hub,
}

pub type SharedState = Arc<AppState>;

impl AppState {
    pub fn new(settings: Settings) -> Arc<Self> {
        let db = Db::new(settings.db_path());
        Arc::new(Self { settings: Arc::new(settings), db, hub: Hub::new() })
    }

    /// Ouvre la base, crée les tables et les dossiers de données.
    pub fn init(&self) -> Result<(), Box<dyn std::error::Error>> {
        let s = &self.settings;
        for dir in [
            s.data_dir.clone(),
            s.backups_dir(),
            s.backups_dir().join("auto"),
            s.backups_dir().join("staging"),
        ] {
            std::fs::create_dir_all(dir)?;
        }
        init_db(&self.db)?;
        Ok(())
    }
}
