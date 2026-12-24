//! NOVA Server Manager - backend Rust (Axum). Point d'entrée : serveur ou CLI comptes.
mod auth;
#[cfg(unix)]
mod broker;
mod cli;
mod commands;
mod config;
mod db;
mod error;
mod middleware;
mod monitoring;
mod routes;
mod services;
mod state;
mod ai;
mod discord;
mod files;
mod minecraft;
mod playit;
mod terminal;

use crate::auth::{hash_password, validate_password_strength};
use crate::config::Settings;
use crate::db::now_db;
use crate::state::{AppState, SharedState};
use rusqlite::params;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tracing_subscriber::EnvFilter;

fn init_logging(level: &str) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(level.to_string()));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).with_target(false).try_init();
}

/// Crée le compte administrateur initial si NOVA_ADMIN_PASSWORD est défini et la base vide.
fn bootstrap_admin(state: &SharedState) -> Result<(), Box<dyn std::error::Error>> {
    let Some(password) = &state.settings.admin_password else {
        return Ok(());
    };
    let conn = state.db.connect()?;
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
    if count > 0 {
        return Ok(());
    }
    let username = state.settings.admin_username.trim();
    let username = if username.is_empty() { "admin" } else { username };
    let issues = validate_password_strength(password, Some(username));
    if !issues.is_empty() {
        tracing::warn!("Création du compte administrateur ignorée : {}", issues.join(" "));
        return Ok(());
    }
    let hash = hash_password(password);
    let now = now_db();
    conn.execute(
        "INSERT INTO users (username, password_hash, role, is_active, created_at, updated_at, last_login_at)
         VALUES (?1, ?2, 'admin', 1, ?3, ?3, NULL)",
        params![username, hash, now],
    )?;
    tracing::info!("Compte administrateur initial '{}' créé depuis l'environnement.", username);
    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    let _ = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map(|mut sig| async move {
            sig.recv().await;
        });
}

async fn run_server() -> Result<(), Box<dyn std::error::Error>> {
    let settings = Settings::from_env();
    init_logging(&settings.log_level);
    let host = settings.host.clone();
    let port = settings.port;
    let state = AppState::new(settings.clone());
    state.init()?;
    bootstrap_admin(&state)?;

    if settings.metrics_enabled {
        monitoring::start(&state);
    }
    if settings.notifications_enabled {
        services::notifications::start_monitor(state.clone());
    }
    terminal::start_cleanup();
    ai::training::manager().mark_interrupted(&settings);
    if settings.ai_enabled && settings.ai_seed_default_project {
        if let Err(err) = ai::ensure_default_project(&state).await {
            tracing::warn!("NOVA AI Studio : création du projet NOVA par défaut impossible ({err}).");
        }
    }

    let app = routes::build_router(state.clone());
    let addr_text = format!("{host}:{port}");
    let result: Result<(), Box<dyn std::error::Error>> = if settings.tls_enabled() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let cert = settings.ssl_certfile.clone().unwrap_or_default();
        let key = settings.ssl_keyfile.clone().unwrap_or_default();
        let config = axum_server::tls_rustls::RustlsConfig::from_pem_file(&cert, &key).await?;
        let addr: SocketAddr = tokio::net::lookup_host(&addr_text).await?.next().ok_or("adresse invalide")?;
        tracing::info!("TLS activé ({cert}) - écoute sur https://{addr}");
        let handle = axum_server::Handle::new();
        let shutdown_handle = handle.clone();
        tokio::spawn(async move {
            shutdown_signal().await;
            shutdown_handle.graceful_shutdown(Some(Duration::from_secs(10)));
        });
        axum_server::bind_rustls(addr, config)
            .handle(handle)
            .serve(app.into_make_service_with_connect_info::<SocketAddr>())
            .await
            .map_err(Into::into)
    } else {
        tracing::warn!("TLS non configuré : utilisez HTTPS pour tout accès distant (Tailscale ou certificat).");
        match tokio::net::TcpListener::bind(&addr_text).await {
            Ok(listener) => {
                tracing::info!("NOVA Server Manager {} écoute sur http://{addr_text}", error::APP_VERSION);
                axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
                    .with_graceful_shutdown(shutdown_signal())
                    .await
                    .map_err(Into::into)
            }
            Err(err) => Err(err.into()),
        }
    };
    ai::training::manager().shutdown();
    ai::runner::runner().shutdown();
    terminal::manager().close_all().await;
    result
}

fn main() {
    let _ = dotenvy::dotenv();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(cli::run(&args));
    }
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("runtime tokio");
    if let Err(err) = runtime.block_on(run_server()) {
        eprintln!("Erreur fatale : {err}");
        std::process::exit(1);
    }
}

#[allow(dead_code)]
fn _keep_types(_state: &Arc<AppState>) {}
