//! Routes REST et WebSocket de NOVA AI Studio (préfixe `/api/ai`).
pub mod assistant;
pub mod datasets;
pub mod files;
pub mod local;
pub mod models;
pub mod projects;
pub mod terminal;
pub mod training;

use crate::state::SharedState;
use axum::Router;

pub fn router() -> Router<SharedState> {
    Router::new()
        .merge(projects::router())
        .merge(files::router())
        .merge(datasets::router())
        .merge(training::router())
        .merge(terminal::router())
        .merge(models::router())
        .merge(assistant::router())
        .merge(local::router())
}
