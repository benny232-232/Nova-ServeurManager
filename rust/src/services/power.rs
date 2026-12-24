//! Actions d'alimentation contrôlées via le helper root nova-power.
use crate::config::Settings;
use crate::error::ApiError;
use crate::services::command::{self as cr, error_summary};
use axum::http::StatusCode;
use serde_json::{json, Value};

pub const ALLOWED_DELAYS: [i64; 7] = [0, 1, 5, 10, 15, 30, 60];

#[derive(Debug, Clone)]
pub struct PowerError {
    pub message: String,
    pub status_code: u16,
}

impl PowerError {
    pub fn new(message: impl Into<String>, status_code: u16) -> Self {
        Self { message: message.into(), status_code }
    }
}

impl std::fmt::Display for PowerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for PowerError {}

impl From<PowerError> for ApiError {
    fn from(err: PowerError) -> Self {
        ApiError::new(
            StatusCode::from_u16(err.status_code).unwrap_or(StatusCode::BAD_REQUEST),
            err.message,
        )
    }
}

/// Texte de confirmation attendu pour une action (`None` si l'action est inconnue).
pub fn confirm_text(action: &str) -> Option<&'static str> {
    match action {
        "poweroff" => Some("ETEINDRE"),
        "reboot" => Some("REDEMARRER"),
        "cancel" => Some("ANNULER"),
        _ => None,
    }
}

pub fn action_label(action: &str) -> Option<&'static str> {
    match action {
        "poweroff" => Some("extinction"),
        "reboot" => Some("redémarrage"),
        "cancel" => Some("annulation"),
        _ => None,
    }
}

pub async fn execute_power_action(settings: &Settings, action: &str, delay_minutes: i64) -> Result<Value, PowerError> {
    if confirm_text(action).is_none() {
        return Err(PowerError::new("Action d'alimentation inconnue.", 400));
    }
    if action == "cancel" {
        let args = cr::helper_command(settings, "nova-power", &["cancel"]);
        let res = cr::run_command(&args, 20.0, None, None).await;
        if !res.ok() {
            return Err(PowerError::new(
                format!("Impossible d'annuler l'opération planifiée : {}", error_summary(&res)),
                502,
            ));
        }
        return Ok(json!({
            "ok": true,
            "action": "cancel",
            "message": "Opération planifiée annulée.",
        }));
    }
    if !ALLOWED_DELAYS.contains(&delay_minutes) {
        return Err(PowerError::new("Délai non autorisé (0, 1, 5, 10, 15, 30 ou 60 minutes).", 400));
    }
    let delay_text = delay_minutes.to_string();
    let args = cr::helper_command(settings, "nova-power", &[action, delay_text.as_str()]);
    let res = cr::run_command(&args, 20.0, None, None).await;
    if !res.ok() {
        return Err(PowerError::new(format!("Échec de l'opération : {}", error_summary(&res)), 502));
    }
    let label: &str = match action_label(action) {
        Some(value) => value,
        None => action,
    };
    let message = if delay_minutes == 0 {
        format!("Le {label} du serveur est lancé immédiatement.")
    } else {
        format!("Le {label} du serveur est planifié dans {delay_minutes} minute(s).")
    };
    Ok(json!({
        "ok": true,
        "action": action,
        "delay_minutes": delay_minutes,
        "message": message,
    }))
}
