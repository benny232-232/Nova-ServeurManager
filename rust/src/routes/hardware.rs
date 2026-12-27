//! Route des composants du PC (page Matériel).
use crate::auth::Auth;
use crate::error::ApiResult;
use crate::services::hardware;
use crate::state::SharedState;
use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::Value;

pub fn router() -> Router<SharedState> {
    Router::new().route("/api/hardware", get(hardware_info))
}

async fn hardware_info(State(_state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("system.view")?;
    Ok(Json(hardware::collect()))
}
