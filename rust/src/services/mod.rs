pub mod backups;
pub mod command;
pub mod hardware;
pub mod logs;
pub mod maintenance;
pub mod network;
pub mod notifications;
pub mod power;
pub mod secrets_filter;
pub mod systemd;
pub mod tasks;
pub mod updates;

use crate::config::Settings;

/// Mot de passe RCON : variable d'environnement NOVA_RCON_PASSWORD, sinon server.properties.
pub fn rcon_password(settings: &Settings) -> Option<String> {
    if let Some(password) = &settings.rcon_password {
        if !password.is_empty() {
            return Some(password.clone());
        }
    }
    let text = std::fs::read_to_string(settings.minecraft_dir.join("server.properties")).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if key.trim() == "rcon.password" {
                let value = value.trim();
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}
