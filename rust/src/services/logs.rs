//! Flux de journaux systemd en direct (WebSocket), avec masquage des secrets.
//! Portage de `backend/app/services/logs.py`.
//!
//! L'authentification WebSocket (origine, cookie de session, permission `logs.view`) est faite
//! par l'appelant (`routes/ws.rs`) avant d'appeler `stream_unit_logs`.
use crate::services::secrets_filter::redact_secrets;
use crate::state::SharedState;
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

async fn send_value(socket: &mut WebSocket, value: Value) -> bool {
    let text = serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string());
    socket.send(Message::Text(text.into())).await.is_ok()
}

async fn close_code(socket: &mut WebSocket, code: u16) {
    let _ = socket
        .send(Message::Close(Some(CloseFrame { code, reason: "".into() })))
        .await;
}

/// Diffuse `journalctl -u <unit> -f` vers le client WebSocket (déjà authentifié).
pub async fn stream_unit_logs(mut socket: WebSocket, state: &SharedState, unit: &str, lines: usize) {
    if !state.settings.managed_units().iter().any(|u| u == unit) {
        let _ = send_value(
            &mut socket,
            json!({"type": "error", "message": "Unité non autorisée pour les journaux."}),
        )
        .await;
        close_code(&mut socket, 4403).await;
        return;
    }
    let unit = match crate::services::systemd::validate_unit(unit) {
        Ok(unit) => unit,
        Err(_) => {
            close_code(&mut socket, 4400).await;
            return;
        }
    };
    let args = match crate::services::systemd::journal_args_for_stream(&state.settings, &unit, lines as i64) {
        Ok(args) => args,
        Err(_) => {
            close_code(&mut socket, 4400).await;
            return;
        }
    };

    let mut env: HashMap<String, String> = HashMap::new();
    env.insert(
        "PATH".to_string(),
        "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".to_string(),
    );
    env.insert("LC_ALL".to_string(), "C.UTF-8".to_string());
    env.insert("LANG".to_string(), "C.UTF-8".to_string());

    let mut command = tokio::process::Command::new(&args[0]);
    command
        .args(&args[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_clear()
        .envs(env);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
            let message = if err.kind() == std::io::ErrorKind::NotFound {
                "journalctl est introuvable sur ce serveur.".to_string()
            } else {
                format!("Impossible de lancer journalctl : {err}")
            };
            let _ = send_value(&mut socket, json!({"type": "error", "message": message})).await;
            let _ = socket.send(Message::Close(None)).await;
            return;
        }
    };

    let extra: Vec<String> = crate::services::rcon_password(&state.settings).into_iter().collect();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let mut disconnect = false;
    let mut stderr_text = String::new();
    let mut stderr_done = stderr.is_none();

    let stderr_fut = async move {
        let mut raw = Vec::new();
        if let Some(mut pipe) = stderr {
            let _ = pipe.read_to_end(&mut raw).await;
        }
        String::from_utf8_lossy(&raw).to_string()
    };
    tokio::pin!(stderr_fut);

    if let Some(stdout) = stdout {
        let mut reader = BufReader::new(stdout).lines();
        loop {
            tokio::select! {
                line = reader.next_line() => {
                    match line {
                        Ok(Some(text)) => {
                            let clean = redact_secrets(text.trim_end_matches('\n'), &extra);
                            if !send_value(&mut socket, json!({"type": "log", "line": clean})).await {
                                disconnect = true;
                                break;
                            }
                        }
                        _ => break,
                    }
                }
                msg = socket.recv() => {
                    match msg {
                        Some(Ok(Message::Text(text))) => {
                            if text.as_str() == "ping" {
                                let _ = send_value(&mut socket, json!({"type": "pong"})).await;
                            }
                        }
                        Some(Ok(Message::Close(_))) | None => {
                            disconnect = true;
                            break;
                        }
                        Some(Err(_)) => {
                            disconnect = true;
                            break;
                        }
                        _ => {}
                    }
                }
                result = &mut stderr_fut, if !stderr_done => {
                    stderr_text = result;
                    stderr_done = true;
                    break;
                }
            }
        }
    }

    // Arrêt ou attente du processus journalctl.
    let status = if disconnect {
        if let Some(pid) = child.id() {
            unsafe {
                libc::kill(pid as i32, libc::SIGTERM);
            }
        }
        match tokio::time::timeout(Duration::from_secs(3), child.wait()).await {
            Ok(Ok(status)) => Some(status),
            _ => {
                let _ = child.kill().await;
                child.wait().await.ok()
            }
        }
    } else {
        match tokio::time::timeout(Duration::from_secs(3), child.wait()).await {
            Ok(Ok(status)) => Some(status),
            _ => {
                let _ = child.kill().await;
                child.wait().await.ok()
            }
        }
    };

    if !stderr_done {
        if let Ok(result) = tokio::time::timeout(Duration::from_millis(800), &mut stderr_fut).await {
            stderr_text = result;
            stderr_done = true;
        }
    }

    let message = stderr_text.trim().to_string();
    if !message.is_empty() {
        // Un code de sortie absent signifie un processus tué par signal (équivalent -15) : silencieux.
        if let Some(code) = status.and_then(|s| s.code()) {
            if code != 0 {
                let short: String = message.chars().take(500).collect();
                let clean = redact_secrets(&short, &extra);
                let _ = send_value(&mut socket, json!({"type": "error", "message": clean})).await;
            }
        }
    }

    if !disconnect {
        let _ = send_value(&mut socket, json!({"type": "end"})).await;
        let _ = socket.send(Message::Close(None)).await;
    }
}
