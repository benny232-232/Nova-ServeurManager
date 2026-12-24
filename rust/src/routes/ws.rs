//! Points d'entrée WebSocket : événements, terminal, journaux.
//! Portage de `backend/app/api/ws.py`.
use crate::auth::authenticate_ws;
use crate::state::SharedState;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/ws/events", get(ws_events))
        .route("/api/ws/music", get(ws_music))
        .route("/api/ws/terminal/{session_id}", get(ws_terminal))
        .route("/api/ws/logs/{unit}", get(ws_logs))
}

async fn send_json(socket: &mut WebSocket, value: &Value) -> Result<(), axum::Error> {
    let text = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    socket.send(Message::Text(text.into())).await
}

async fn close_code(socket: &mut WebSocket, code: u16) {
    let _ = socket
        .send(Message::Close(Some(CloseFrame { code, reason: "".into() })))
        .await;
}

async fn ws_events(ws: WebSocketUpgrade, State(state): State<SharedState>, headers: HeaderMap) -> Response {
    ws.on_upgrade(move |socket| events_loop(socket, state, headers))
}

async fn events_loop(mut socket: WebSocket, state: SharedState, headers: HeaderMap) {
    let auth = match authenticate_ws(&state, &headers, "metrics.view") {
        Ok(auth) => auth,
        Err(code) => {
            close_code(&mut socket, code).await;
            return;
        }
    };
    if send_json(&mut socket, &json!({"type": "hello", "username": auth.user.username})).await.is_err() {
        return;
    }
    let latest = crate::monitoring::latest_metrics().await;
    let has_metrics = latest.as_object().map(|m| !m.is_empty()).unwrap_or(false);
    if has_metrics {
        if send_json(&mut socket, &json!({"type": "metrics", "data": latest})).await.is_err() {
            return;
        }
    }

    let mut receiver = state.hub.subscribe();
    let sleep = tokio::time::sleep(Duration::from_secs(30));
    tokio::pin!(sleep);
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        sleep.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(30));
                        if text.as_str() == "ping" {
                            if send_json(&mut socket, &json!({"type": "pong"})).await.is_err() {
                                break;
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
            event = receiver.recv() => {
                match event {
                    Ok(value) => {
                        if send_json(&mut socket, &value).await.is_err() {
                            break;
                        }
                    }
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => break,
                }
            }
            _ = &mut sleep => {
                if send_json(&mut socket, &json!({"type": "heartbeat"})).await.is_err() {
                    break;
                }
                sleep.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(30));
            }
        }
    }
    let _ = socket.send(Message::Close(None)).await;
}

async fn ws_music(ws: WebSocketUpgrade, State(state): State<SharedState>, headers: HeaderMap) -> Response {
    ws.on_upgrade(move |socket| music_loop(socket, state, headers))
}

/// Diffuse l'état du lecteur musical en temps réel (état, position, file, volume).
async fn music_loop(mut socket: WebSocket, state: SharedState, headers: HeaderMap) {
    if let Err(code) = authenticate_ws(&state, &headers, "music.view") {
        close_code(&mut socket, code).await;
        return;
    }
    let mut last_signature: Option<String> = None;
    let mut last_error = false;
    let mut ticker = tokio::time::interval(Duration::from_millis(500));
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if text.as_str() == "ping" {
                            if send_json(&mut socket, &json!({"type": "pong"})).await.is_err() {
                                break;
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
            _ = ticker.tick() => {
                match crate::routes::music::fetch_status(&state).await {
                    Ok(status) => {
                        last_error = false;
                        let playing = status.get("state").and_then(|v| v.as_str()) == Some("playing");
                        // Le timestamp de mise à jour change à chaque appel : on compare
                        // le reste de l'état pour éviter d'envoyer des messages à l'identique.
                        let mut signature_value = status.clone();
                        if let Some(obj) = signature_value.as_object_mut() {
                            obj.remove("updated_at");
                        }
                        let signature = serde_json::to_string(&signature_value).unwrap_or_default();
                        if playing || last_signature.as_deref() != Some(signature.as_str()) {
                            last_signature = Some(signature);
                            if send_json(&mut socket, &json!({"type": "music.status", "data": status})).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(_) => {
                        if !last_error {
                            last_error = true;
                            last_signature = None;
                            if send_json(
                                &mut socket,
                                &json!({
                                    "type": "music.error",
                                    "detail": "Moteur musical indisponible. Vérifiez le service nova-music.service."
                                }),
                            )
                            .await
                            .is_err()
                            {
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    let _ = socket.send(Message::Close(None)).await;
}

async fn ws_terminal(
    ws: WebSocketUpgrade,
    State(state): State<SharedState>,
    Path(session_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    ws.on_upgrade(move |socket| terminal_loop(socket, state, session_id, headers))
}

async fn terminal_loop(mut socket: WebSocket, state: SharedState, session_id: String, headers: HeaderMap) {
    let auth = match authenticate_ws(&state, &headers, "terminal.use") {
        Ok(auth) => auth,
        Err(code) => {
            close_code(&mut socket, code).await;
            return;
        }
    };
    let Some(session) = crate::terminal::manager().get_session(&session_id) else {
        close_code(&mut socket, 4404).await;
        return;
    };
    if session.user_id != auth.user.id {
        close_code(&mut socket, 4403).await;
        return;
    }
    if !session.is_alive() {
        close_code(&mut socket, 4404).await;
        return;
    }
    crate::terminal::attach(session, socket).await;
}

async fn ws_logs(
    ws: WebSocketUpgrade,
    State(state): State<SharedState>,
    Path(unit): Path<String>,
    headers: HeaderMap,
) -> Response {
    ws.on_upgrade(move |socket| async move {
        match authenticate_ws(&state, &headers, "logs.view") {
            Ok(_auth) => {}
            Err(code) => {
                let mut socket = socket;
                close_code(&mut socket, code).await;
                return;
            }
        }
        crate::services::logs::stream_unit_logs(socket, &state, &unit, 100).await;
    })
}
