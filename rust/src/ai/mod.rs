//! NOVA AI Studio : projets, fichiers, datasets, réseaux de neurones, entraînement, modèles, assistant.
pub mod assistant;
pub mod datasets;
pub mod diff_utils;
pub mod engine;
pub mod errors;
pub mod files;
pub mod hardware;
pub mod llm;
pub mod models;
pub mod nn;
pub mod paths;
pub mod projects;
pub mod resources;
pub mod runner;
pub mod store;
pub mod templates;
pub mod training;

use crate::state::SharedState;

/// Crée le projet NOVA par défaut au démarrage si AI Studio est activé.
pub async fn ensure_default_project(state: &SharedState) -> Result<(), String> {
    if !state.settings.ai_enabled {
        return Ok(());
    }
    projects::ensure_default_project(&state.settings).await.map(|_| ()).map_err(|e| e.message)
}
