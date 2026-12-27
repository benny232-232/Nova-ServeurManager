//! NOVA AI locale : état du moteur, matériel, modèles, conversations, chat,
//! assistants personnalisés et purge. Préfixe `/api/ai`.
//!
//! Toutes les données restent sur le serveur : le moteur n'écoute que sur la
//! boucle locale et aucun appel ne sort de la machine.
use crate::ai::engine::{
    audit_action, build_modelfile, chat_delta, error_payload, validate_model_name, ChatMessage,
    ChatRequest, LlmEngine, ModelfileSpec, OllamaEngine, ENGINE_UNAVAILABLE,
};
use crate::ai::hardware;
use crate::ai::store;
use crate::auth::{authenticate_ws, write_audit, Auth};
use crate::broker::BrokerError;
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::state::SharedState;
use axum::body::Body;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use walkdir::WalkDir;

/// Taille maximale d'une demande de chat (octets utiles, hors enveloppe HTTP).
pub const MAX_CHAT_BYTES: usize = 32 * 1024;
/// Nombre maximal de messages par demande.
pub const MAX_CHAT_MESSAGES: usize = 80;
/// Contexte maximal accepté (jetons).
pub const MAX_NUM_CTX: u32 = 131_072;
/// Une seule génération IA à la fois par utilisateur.
static BUSY_USERS: OnceLock<Mutex<HashSet<i64>>> = OnceLock::new();

fn busy() -> &'static Mutex<HashSet<i64>> {
    BUSY_USERS.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Libère la place de l'utilisateur, même si le flux est abandonné (Stop).
struct BusyGuard {
    user_id: i64,
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = busy().lock() {
            set.remove(&self.user_id);
        }
    }
}

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/api/ai/local/status", get(local_status))
        .route("/api/ai/local/engine/install", post(engine_install))
        .route("/api/ai/local/engine/start", post(engine_start))
        .route("/api/ai/hardware", get(ai_hardware))
        .route("/api/ai/models", get(list_models))
        .route("/api/ai/models/pull", get(pull_model_ws))
        // Même flux, chemin attendu par l'interface (`AI_MODEL_PULL_WS`).
        .route("/api/ws/ai/models/pull", get(pull_model_ws))
        .route(
            "/api/ai/models/{*name}",
            get(model_details).delete(delete_model),
        )
        .route("/api/ai/chat", post(chat))
        .route("/api/ai/conversations", get(list_conversations).post(create_conversation))
        .route(
            "/api/ai/conversations/{conversation_id}",
            get(get_conversation).delete(delete_conversation),
        )
        .route("/api/ai/build", post(build_assistant))
        .route("/api/ai/embeddings", post(embeddings))
        .route("/api/ai/purge", post(purge))
        // Assistants personnalisés (« Mes IA »).
        .route("/api/ai/assistants", get(list_assistants).post(create_assistant_route))
        .route(
            "/api/ai/assistants/{assistant_id}",
            axum::routing::patch(update_assistant_route).delete(delete_assistant_route),
        )
        .route("/api/ai/assistants/{assistant_id}/duplicate", post(duplicate_assistant_route))
        .route("/api/ai/assistants/{assistant_id}/version", post(version_assistant_route))
        .route("/api/ai/assistants/{assistant_id}/modelfile", get(assistant_modelfile_route))
        .route("/api/ai/assistants/{assistant_id}/test", post(test_assistant))
        // Base de connaissances.
        .route("/api/ai/knowledge", get(list_knowledge).post(upload_knowledge))
        .route("/api/ai/knowledge/folder", post(import_knowledge_folder))
        .route("/api/ai/knowledge/{document_id}", axum::routing::delete(delete_knowledge))
        .route("/api/ai/privacy/clear", post(clear_privacy))
}

fn engine() -> ApiResult<OllamaEngine> {
    OllamaEngine::local().map_err(|err| ApiError::internal(err.message))
}

fn unavailable(detail: &str) -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({ "code": ENGINE_UNAVAILABLE, "message": detail }),
    )
}

async fn require_engine() -> ApiResult<OllamaEngine> {
    let engine = engine()?;
    let health = engine.health().await.map_err(ApiError::from)?;
    if !health.available {
        return Err(unavailable(
            "Le moteur local Ollama ne répond pas sur 127.0.0.1:11434. Installez-le ou démarrez-le.",
        ));
    }
    Ok(engine)
}

// ------------------------------------------------------------------ État / matériel

/// Vrai si le binaire Ollama est présent sur disque (information réelle).
fn engine_installed() -> bool {
    ["/usr/local/bin/ollama", "/usr/bin/ollama"]
        .iter()
        .any(|path| std::path::Path::new(path).exists())
}

async fn local_status(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("ai.chat")?;
    let engine = engine()?;
    let health = engine.health().await.map_err(ApiError::from)?;
    let models_count = if health.available {
        engine.list_models().await.ok().map(|models| models.len())
    } else {
        None
    };
    let hw = hardware::collect(&state.settings.data_dir, hardware::DEFAULT_MINECRAFT_RESERVE_MIB);
    let budget = hardware::engine_budget_mib(&hw);
    Ok(Json(json!({
        "installed": engine_installed() || health.available,
        "running": health.available,
        "base_url": health.base_url,
        "version": health.version,
        "error": health.detail,
        "models_count": models_count,
        "engine": health,
        "hardware": hw,
        "budget_mib": budget,
        "limits": {
            "max_context": MAX_NUM_CTX,
            "max_concurrency": 1,
            "max_prompt_bytes": MAX_CHAT_BYTES,
            "keep_alive": "5m",
            "threads": Value::Null,
            "max_messages": MAX_CHAT_MESSAGES,
        },
        "permissions": {
            "chat": auth.has_perm("ai.chat"),
            "build": auth.has_perm("ai.build"),
            "manage": auth.has_perm("ai.manage"),
        }
    })))
}

async fn ai_hardware(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("ai.chat")?;
    let hw = hardware::collect(&state.settings.data_dir, hardware::DEFAULT_MINECRAFT_RESERVE_MIB);
    let budget = hardware::engine_budget_mib(&hw);
    let gpu = hw.gpus.first().map(|gpu| {
        let vendor = gpu.vendor.to_lowercase();
        json!({
            "kind": if vendor.contains("nvidia") { "nvidia" } else if vendor.contains("amd") { "amd" } else { "none" },
            "name": gpu.name.clone(),
            "memory_total_bytes": gpu.memory_mib.map(|mib| mib * 1_048_576),
            "memory_free_bytes": Value::Null,
        })
    });
    Ok(Json(json!({
        "ram_total_bytes": hw.ram_total_mib * 1_048_576,
        "ram_available_bytes": hw.ram_available_mib * 1_048_576,
        "ram_for_ai_bytes": budget * 1_048_576,
        "cores_logical": hw.cpu_cores,
        "cores_physical": Value::Null,
        "avx2": hw.avx2,
        "gpu": gpu.unwrap_or_else(|| json!({ "kind": "none", "name": Value::Null, "memory_total_bytes": Value::Null, "memory_free_bytes": Value::Null })),
        "disk_free_bytes": hw.disk_free_mib * 1_048_576,
        "minecraft": { "running": Value::Null, "services": [], "ram_bytes": hw.minecraft_reserve_mib * 1_048_576 },
        "warnings": if budget < 4096 { vec!["Mémoire libre faible pour le moteur une fois Minecraft servi."] } else { Vec::<&str>::new() },
        "suggestion": { "max_model_bytes": budget * 1_048_576, "reason": "Budget calculé : RAM libre moins la réserve Minecraft et le système." },
        "hardware": hw,
        "budget_mib": budget,
        "system_reserve_mib": hardware::SYSTEM_RESERVE_MIB,
    })))
}

// ------------------------------------------------------------------ Actions système (broker)

/// Exécute une action d'installation ou de démarrage du moteur via le broker root.
///
/// Le backend n'appelle jamais `sudo` : seule la liste blanche du broker décide.
async fn engine_action(state: &SharedState, auth: &Auth, kind: &str) -> ApiResult<Json<Value>> {
    auth.require("ai.manage")?;
    let action = format!("ai.engine.{kind}");
    let result = crate::broker::call_async(action.clone(), json!({})).await;
    let ok = result.is_ok();
    let mut conn = state.db.connect()?;
    let detail = match &result {
        Ok(_) => json!({ "action": action, "ok": true }),
        Err(err) => json!({ "action": action, "ok": false, "detail": err.to_string() }),
    };
    write_audit(
        &mut conn,
        &audit_action("install"),
        Some(&auth.user),
        None,
        Some(action.as_str()),
        Some(&detail),
        None,
        ok,
    );
    match result {
        Ok(data) => Ok(Json(json!({
            "ok": true,
            "detail": "Action exécutée par le broker root.",
            "data": data
        }))),
        Err(BrokerError::Refused { code, message }) => {
            let explanation = if code == "unknown_action" {
                format!(
                    "Le broker root n'autorise pas « {action} ». Ajoutez cette action à /etc/nova/broker.toml, puis redémarrez nova-broker."
                )
            } else {
                format!("Action refusée par le broker root ({code}) : {message}")
            };
            Err(ApiError::forbidden(explanation))
        }
        Err(BrokerError::Unavailable(detail)) => Err(ApiError::service_unavailable(format!(
            "Broker root indisponible : {detail}. L'action n'a pas été exécutée."
        ))),
        Err(BrokerError::Protocol(detail)) => Err(ApiError::bad_gateway(format!(
            "Réponse du broker invalide : {detail}"
        ))),
    }
}

async fn engine_install(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    engine_action(&state, &auth, "install").await
}

async fn engine_start(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    engine_action(&state, &auth, "start").await
}

// ------------------------------------------------------------------ Modèles

async fn list_models(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("ai.chat")?;
    let engine = engine()?;
    let health = engine.health().await.map_err(ApiError::from)?;
    if !health.available {
        return Ok(Json(json!({
            "engine": health,
            "models": [],
            "disk_used_bytes": 0,
            "disk_free_bytes": Value::Null,
            "recommendations": [],
            "engine_unavailable": true,
        })));
    }
    let models = engine.list_models().await.map_err(ApiError::from)?;
    let used: u64 = models.iter().map(|m| m.size_bytes).sum();
    let hw = hardware::collect(&state.settings.data_dir, hardware::DEFAULT_MINECRAFT_RESERVE_MIB);
    let recommendations = hardware::recommend_models(&models, &hw);
    Ok(Json(json!({
        "engine": health,
        "models": models,
        "disk_used_bytes": used,
        "disk_free_bytes": hw.disk_free_mib * 1_048_576,
        "recommendations": recommendations,
        "budget_mib": hardware::engine_budget_mib(&hw),
        "engine_unavailable": false,
    })))
}

#[derive(Deserialize)]
struct PullQuery {
    name: Option<String>,
}

async fn send_json(socket: &mut WebSocket, value: &Value) -> Result<(), axum::Error> {
    let text = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    socket.send(Message::Text(text.into())).await
}

async fn close_code(socket: &mut WebSocket, code: u16) {
    let _ = socket.send(Message::Close(Some(CloseFrame { code, reason: "".into() }))).await;
}

async fn pull_model_ws(
    ws: WebSocketUpgrade,
    State(state): State<SharedState>,
    Query(query): Query<PullQuery>,
    headers: HeaderMap,
) -> Response {
    ws.on_upgrade(move |socket| pull_loop(socket, state, query.name, headers))
}

async fn pull_loop(
    mut socket: WebSocket,
    state: SharedState,
    name: Option<String>,
    headers: HeaderMap,
) {
    let auth = match authenticate_ws(&state, &headers, "ai.manage") {
        Ok(auth) => auth,
        Err(code) => {
            close_code(&mut socket, code).await;
            return;
        }
    };
    let name = match name.as_deref().map(validate_model_name) {
        Some(Ok(value)) => value,
        _ => {
            let _ = send_json(
                &mut socket,
                &json!({ "type": "error", "code": "bad_model", "message": "Nom de modèle invalide." }),
            )
            .await;
            close_code(&mut socket, 4400).await;
            return;
        }
    };
    let engine = match OllamaEngine::local() {
        Ok(engine) => engine,
        Err(err) => {
            let _ = send_json(&mut socket, &json!({ "type": "error", "code": "engine_unavailable", "message": err.message })).await;
            close_code(&mut socket, 4503).await;
            return;
        }
    };
    if send_json(
        &mut socket,
        &json!({ "type": "hello", "username": auth.user.username, "model": name }),
    )
    .await
    .is_err()
    {
        return;
    }
    let mut stream = match engine.pull_model(&name).await {
        Ok(stream) => stream,
        Err(err) => {
            let _ = send_json(&mut socket, &json!({ "type": "error", "error": error_payload(&err) })).await;
            close_code(&mut socket, 4502).await;
            return;
        }
    };
    let mut failure = None;
    loop {
        tokio::select! {
            item = stream.next() => {
                match item {
                    Some(Ok(value)) => {
                        let progress = crate::ai::engine::parse_pull_progress(&value);
                        if send_json(&mut socket, &json!({ "type": "progress", "data": progress })).await.is_err() {
                            // Client parti : on abandonne le flux (annulation).
                            return;
                        }
                        if progress.status == "success" {
                            break;
                        }
                    }
                    Some(Err(err)) => {
                        failure = Some(err);
                        break;
                    }
                    None => break,
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) if text.as_str() == "stop" => {
                        let _ = send_json(&mut socket, &json!({ "type": "cancelled" })).await;
                        return;
                    }
                    Some(Ok(Message::Close(_))) | None => return,
                    Some(Err(_)) => return,
                    _ => {}
                }
            }
        }
    }
    let mut conn = state.db.connect().ok();
    match &failure {
        Some(err) => {
            let _ = send_json(&mut socket, &json!({ "type": "error", "error": error_payload(err) })).await;
        }
        None => {
            let _ = send_json(
                &mut socket,
                &json!({ "type": "done", "model": name, "message": "Modèle téléchargé." }),
            )
            .await;
        }
    }
    if let Some(conn) = conn.as_mut() {
        write_audit(
            conn,
            &audit_action("pull"),
            Some(&auth.user),
            None,
            Some(name.as_str()),
            Some(&json!({ "ok": failure.is_none() })),
            None,
            failure.is_none(),
        );
    }
    let _ = failure;
    close_code(&mut socket, 1000).await;
}

/// Détails d'un modèle installé, avec son Modelfile quand le moteur le fournit.
async fn model_details(auth: Auth, Path(name): Path<String>) -> ApiResult<Json<Value>> {
    auth.require("ai.chat")?;
    let name = validate_model_name(&name).map_err(ApiError::from)?;
    let engine = require_engine().await?;
    let info = engine.show_model(&name).await.map_err(ApiError::from)?;
    let modelfile = info
        .get("modelfile")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let details = info.get("details").cloned().unwrap_or(Value::Null);
    Ok(Json(json!({
        "model": {
            "name": name,
            "size_bytes": info.get("size").and_then(|v| v.as_u64()),
            "modified_at": info.get("modified_at").and_then(|v| v.as_str()),
            "family": details.get("family").and_then(|v| v.as_str()),
            "parameter_size": details.get("parameter_size").and_then(|v| v.as_str()),
            "quantization": details.get("quantization_level").and_then(|v| v.as_str()),
            "digest": info.get("digest").and_then(|v| v.as_str()),
        },
        "modelfile": modelfile,
    })))
}

async fn delete_model(
    State(state): State<SharedState>,
    auth: Auth,
    Path(name): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.manage")?;
    let name = validate_model_name(&name).map_err(ApiError::from)?;
    let engine = engine()?;
    let result = engine.delete_model(&name).await;
    let mut conn = state.db.connect()?;
    let ok = result.is_ok();
    write_audit(
        &mut conn,
        &audit_action("delete"),
        Some(&auth.user),
        None,
        Some(name.as_str()),
        Some(&json!({ "ok": ok })),
        None,
        ok,
    );
    result.map_err(ApiError::from)?;
    Ok(Json(json!({ "ok": true, "model": name })))
}

// ------------------------------------------------------------------ Chat

/// Demande de chat : accepte la forme « messages » (API) et la forme
/// « message » (interface web), avec ou sans assistant personnalisé.
#[derive(Deserialize, Default)]
struct ChatPayload {
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    messages: Vec<ChatMessage>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    system: Option<String>,
    #[serde(default)]
    system_prompt: Option<String>,
    #[serde(default)]
    temperature: Option<f32>,
    #[serde(default)]
    num_ctx: Option<u32>,
    #[serde(default)]
    context: Option<u32>,
    #[serde(default)]
    conversation_id: Option<String>,
    #[serde(default)]
    keep_alive: Option<String>,
    #[serde(default)]
    assistant_id: Option<String>,
    #[serde(default)]
    use_knowledge: bool,
}

fn validate_chat(
    payload: &ChatPayload,
    assistant: Option<&store::Assistant>,
) -> ApiResult<ChatRequest> {
    let raw_model = payload
        .model
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .or_else(|| assistant.map(|a| a.base_model.as_str()))
        .ok_or_else(|| ApiError::unprocessable("Modèle manquant."))?;
    let model = validate_model_name(raw_model).map_err(ApiError::from)?;
    let mut raw_messages = payload.messages.clone();
    if raw_messages.is_empty() {
        if let Some(text) = payload.message.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            raw_messages.push(ChatMessage { role: "user".to_string(), content: text.to_string() });
        }
    }
    if raw_messages.is_empty() {
        return Err(ApiError::unprocessable("Aucun message à envoyer."));
    }
    if raw_messages.len() > MAX_CHAT_MESSAGES {
        return Err(ApiError::unprocessable("Trop de messages dans la demande."));
    }
    let mut total = 0usize;
    let mut messages = Vec::with_capacity(raw_messages.len());
    for message in &raw_messages {
        let role = message.role.trim();
        if !matches!(role, "user" | "assistant" | "system") {
            return Err(ApiError::unprocessable("Rôle de message invalide."));
        }
        total += message.content.len();
        messages.push(ChatMessage { role: role.to_string(), content: message.content.clone() });
    }
    if total > MAX_CHAT_BYTES {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("Demande trop longue : {} octets, limite {MAX_CHAT_BYTES}.", total),
        ));
    }
    let temperature = payload
        .temperature
        .unwrap_or_else(|| assistant.map(|a| a.temperature).unwrap_or(0.7));
    if !(0.0..=2.0).contains(&temperature) {
        return Err(ApiError::unprocessable("Température hors de la plage 0–2."));
    }
    let num_ctx = payload
        .num_ctx
        .or(payload.context)
        .unwrap_or_else(|| assistant.map(|a| a.num_ctx).unwrap_or(4096));
    if !(512..=MAX_NUM_CTX).contains(&num_ctx) {
        return Err(ApiError::unprocessable("Contexte hors de la plage 512–131072."));
    }
    let keep_alive = payload
        .keep_alive
        .as_deref()
        .map(str::trim)
        .filter(|v| matches!(*v, "0" | "5m" | "10m" | "30m" | "1h"))
        .unwrap_or("5m")
        .to_string();
    let system = payload
        .system
        .as_deref()
        .or(payload.system_prompt.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| {
            assistant
                .map(|a| a.system_prompt.trim().to_string())
                .filter(|s| !s.is_empty())
        });
    if let Some(system) = &system {
        if crate::ai::engine::contains_secret(system) {
            return Err(ApiError::unprocessable(
                "Les instructions contiennent un secret (clé, jeton ou mot de passe).",
            ));
        }
    }
    Ok(ChatRequest { model, messages, system, temperature, num_ctx, keep_alive })
}

fn last_user_text(request: &ChatRequest) -> String {
    request
        .messages
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| m.content.chars().take(60).collect::<String>())
        .unwrap_or_else(|| "Nouvelle conversation".to_string())
}

async fn chat(
    State(state): State<SharedState>,
    auth: Auth,
    ApiJson(payload): ApiJson<ChatPayload>,
) -> ApiResult<Response> {
    auth.require("ai.chat")?;
    let assistant = match payload.assistant_id.as_deref().map(str::trim) {
        Some(id) if !id.is_empty() => Some(
            store::get_assistant(&state.db, auth.user.id, id)?
                .ok_or_else(|| ApiError::not_found("Assistant introuvable."))?,
        ),
        _ => None,
    };
    let mut request = validate_chat(&payload, assistant.as_ref())?;
    {
        let mut set = busy().lock().map_err(|_| ApiError::internal("Verrou interne indisponible."))?;
        if !set.insert(auth.user.id) {
            return Err(ApiError::too_many(
                "Une génération est déjà en cours pour ce compte. Arrêtez-la d'abord.",
            ));
        }
    }
    let guard = BusyGuard { user_id: auth.user.id };

    let engine = match require_engine().await {
        Ok(engine) => engine,
        Err(err) => {
            drop(guard);
            return Err(err);
        }
    };
    let conversation_id = match payload.conversation_id.as_deref() {
        Some(id) => {
            if !store::owns_conversation(&state.db, auth.user.id, id)? {
                return Err(ApiError::not_found("Conversation introuvable."));
            }
            id.to_string()
        }
        None => store::create_conversation(
            &state.db,
            &store::NewConversation {
                user_id: auth.user.id,
                username: &auth.user.username,
                title: &last_user_text(&request),
                model: &request.model,
                system_prompt: request.system.as_deref().unwrap_or(""),
                temperature: request.temperature,
                num_ctx: request.num_ctx,
            },
        )?,
    };
    if let Some(last) = request.messages.iter().rev().find(|m| m.role == "user") {
        let _ = store::append_message(&state.db, auth.user.id, &conversation_id, "user", &last.content, None);
    }

    // Base de connaissances : on n'injecte que des morceaux réellement trouvés.
    let mut sources: Vec<Value> = Vec::new();
    if payload.use_knowledge {
        if let Some(question) = request
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .map(|m| m.content.clone())
        {
            let embed_model = std::env::var("NOVA_OLLAMA_EMBED_MODEL")
                .unwrap_or_else(|_| "nomic-embed-text".to_string());
            if let Ok(vectors) = engine.embeddings(&embed_model, vec![question]).await {
                if let Some(query) = vectors.first() {
                    if let Ok(hits) = store::search_knowledge(&state.db, query, 5, 0.35) {
                        if !hits.is_empty() {
                            let mut context = String::new();
                            for (index, hit) in hits.iter().enumerate() {
                                sources.push(json!({
                                    "document": hit.document,
                                    "chunk": hit.chunk,
                                    "score": hit.score,
                                }));
                                context.push_str(&format!(
                                    "[{}] {} (morceau {}) : {}\n\n",
                                    index + 1,
                                    hit.path,
                                    hit.chunk,
                                    hit.text
                                ));
                            }
                            let base = request.system.clone().unwrap_or_default();
                            request.system = Some(format!(
                                "{base}\n\nRéponds en citant les documents ci-dessous quand ils sont utiles :\n\n{context}"
                            ));
                        }
                    }
                }
            }
        }
    }

    let stream = engine.chat(request.clone()).await.map_err(ApiError::from)?;

    let db = state.db.clone();
    let user_id = auth.user.id;
    let model = request.model.clone();
    let conv = conversation_id.clone();
    // Tampon partagé : le texte complet est enregistré quand le flux se termine.
    let collected: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let buffer = Arc::clone(&collected);
    let mut guard = Some(guard);
    // Le premier flux capture ses variables : il garde sa propre copie de l'identifiant.
    let conv_for_events = conv.clone();
    let opening = futures_util::stream::iter(vec![
        json!({ "type": "start", "conversation_id": conv.clone(), "model": model.clone() }),
        json!({ "type": "sources", "sources": sources }),
    ])
    .map(|value| Ok::<Value, crate::ai::errors::AIError>(value));
    let body_stream = opening
        .chain(stream.take_while(|item| futures_util::future::ready(!matches!(item, Err(_)))))
        .flat_map(move |item| {
            let mut events: Vec<Value> = Vec::new();
            match item {
                Ok(value) => {
                    if let Some(delta) = chat_delta(&value) {
                        if let Ok(mut text) = buffer.lock() {
                            text.push_str(&delta);
                        }
                        events.push(json!({ "type": "delta", "text": delta, "content": delta }));
                    }
                    if value.get("done").and_then(|v| v.as_bool()).unwrap_or(false) {
                        events.push(json!({
                            "type": "done",
                            "conversation_id": conv_for_events.clone(),
                            "message": Value::Null,
                        }));
                    }
                }
                Err(err) => events.push(json!({ "type": "error", "message": err.message })),
            }
            futures_util::stream::iter(events)
        })
        .chain(futures_util::stream::once(async move {
            let text = collected.lock().map(|t| t.clone()).unwrap_or_default();
            if !text.is_empty() {
                let _ = store::append_message(&db, user_id, &conv, "assistant", &text, Some(&model));
            }
            drop(guard.take());
            json!({ "type": "end", "conversation_id": conv })
        }))
        .map(|value: Value| {
            Ok::<_, std::convert::Infallible>(format!("{value}\n"))
        });

    let response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/x-ndjson; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-accel-buffering", "no")
        .body(Body::from_stream(body_stream))
        .map_err(|err| ApiError::internal(err.to_string()))?;
    Ok(response)
}

// ------------------------------------------------------------------ Conversations

async fn list_conversations(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("ai.chat")?;
    let items = store::list_conversations(&state.db, auth.user.id, 100)?;
    let values: Vec<Value> = items.iter().map(store::conversation_json).collect();
    Ok(Json(json!({ "conversations": values })))
}

#[derive(Deserialize)]
struct NewConversationPayload {
    #[serde(default)]
    title: String,
    model: String,
    #[serde(default)]
    system_prompt: String,
    #[serde(default)]
    temperature: Option<f32>,
    #[serde(default)]
    num_ctx: Option<u32>,
}

async fn create_conversation(
    State(state): State<SharedState>,
    auth: Auth,
    ApiJson(payload): ApiJson<NewConversationPayload>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.chat")?;
    let model = validate_model_name(&payload.model).map_err(ApiError::from)?;
    if crate::ai::engine::contains_secret(&payload.system_prompt) {
        return Err(ApiError::unprocessable(
            "Les instructions contiennent un secret (clé, jeton ou mot de passe).",
        ));
    }
    let temperature = payload.temperature.unwrap_or(0.7);
    if !(0.0..=2.0).contains(&temperature) {
        return Err(ApiError::unprocessable("Température hors de la plage 0–2."));
    }
    let num_ctx = payload.num_ctx.unwrap_or(4096);
    if !(512..=MAX_NUM_CTX).contains(&num_ctx) {
        return Err(ApiError::unprocessable("Contexte hors de la plage 512–131072."));
    }
    let id = store::create_conversation(
        &state.db,
        &store::NewConversation {
            user_id: auth.user.id,
            username: &auth.user.username,
            title: &payload.title,
            model: &model,
            system_prompt: &payload.system_prompt,
            temperature,
            num_ctx,
        },
    )?;
    Ok(Json(json!({ "id": id })))
}

async fn get_conversation(
    State(state): State<SharedState>,
    auth: Auth,
    Path(conversation_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.chat")?;
    let messages = store::list_messages(&state.db, auth.user.id, &conversation_id, 1000)?
        .ok_or_else(|| ApiError::not_found("Conversation introuvable."))?;
    Ok(Json(json!({ "id": conversation_id, "messages": messages })))
}

async fn delete_conversation(
    State(state): State<SharedState>,
    auth: Auth,
    Path(conversation_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.chat")?;
    let removed = store::delete_conversation(&state.db, auth.user.id, &conversation_id)?;
    if !removed {
        return Err(ApiError::not_found("Conversation introuvable."));
    }
    Ok(Json(json!({ "ok": true })))
}

// ------------------------------------------------------------------ Créateur d'IA

#[derive(Deserialize)]
struct BuildPayload {
    base_model: String,
    name: String,
    #[serde(default)]
    version: Option<String>,
    system: String,
    #[serde(default)]
    temperature: Option<f32>,
    #[serde(default)]
    num_ctx: Option<u32>,
    #[serde(default)]
    stop: Vec<String>,
    /// Vrai pour seulement renvoyer le Modelfile, sans créer le modèle.
    #[serde(default)]
    export_only: bool,
}

async fn build_assistant(
    State(state): State<SharedState>,
    auth: Auth,
    ApiJson(payload): ApiJson<BuildPayload>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.build")?;
    let name = payload.name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(ApiError::unprocessable("Nom d'assistant invalide."));
    }
    let version = payload.version.as_deref().map(str::trim).filter(|v| !v.is_empty()).unwrap_or("1");
    let spec = ModelfileSpec {
        base_model: payload.base_model.clone(),
        name: name.to_string(),
        version: version.to_string(),
        system: payload.system.clone(),
        temperature: payload.temperature.unwrap_or(0.7),
        num_ctx: payload.num_ctx.unwrap_or(4096),
        stop: payload.stop.iter().take(8).cloned().collect(),
    };
    let modelfile = build_modelfile(&spec).map_err(ApiError::from)?;
    let model_name = validate_model_name(&format!(
        "nova-{}:{}",
        name.to_lowercase().replace([' ', '/'], "-"),
        version
    ))
    .map_err(ApiError::from)?;
    if payload.export_only {
        return Ok(Json(json!({ "modelfile": modelfile, "model": model_name, "created": false })));
    }
    let engine = require_engine().await?;
    let result = engine.create_model(&modelfile, &model_name).await;
    let ok = result.is_ok();
    let mut conn = state.db.connect()?;
    write_audit(
        &mut conn,
        &audit_action("build"),
        Some(&auth.user),
        None,
        Some(model_name.as_str()),
        Some(&json!({ "base": spec.base_model, "version": version, "ok": ok })),
        None,
        ok,
    );
    let value = result.map_err(ApiError::from)?;
    Ok(Json(json!({ "modelfile": modelfile, "model": model_name, "created": true, "engine": value })))
}

// ------------------------------------------------------------------ Embeddings et purge

#[derive(Deserialize)]
struct EmbeddingsPayload {
    model: String,
    inputs: Vec<String>,
}

async fn embeddings(auth: Auth, ApiJson(payload): ApiJson<EmbeddingsPayload>) -> ApiResult<Json<Value>> {
    auth.require("ai.build")?;
    let model = validate_model_name(&payload.model).map_err(ApiError::from)?;
    if payload.inputs.is_empty() || payload.inputs.len() > 64 {
        return Err(ApiError::unprocessable("Entre 1 et 64 textes par demande."));
    }
    let total: usize = payload.inputs.iter().map(|s| s.len()).sum();
    if total > MAX_CHAT_BYTES {
        return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "Textes trop longs."));
    }
    let engine = require_engine().await?;
    let vectors = engine.embeddings(&model, payload.inputs).await.map_err(ApiError::from)?;
    Ok(Json(json!({ "model": model, "vectors": vectors })))
}

#[derive(Deserialize)]
struct PurgePayload {
    /// `me` (défaut) ou `all` (administrateur).
    #[serde(default)]
    scope: Option<String>,
}

async fn purge(
    State(state): State<SharedState>,
    auth: Auth,
    ApiJson(payload): ApiJson<PurgePayload>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.chat")?;
    let scope = payload.scope.as_deref().unwrap_or("me");
    let removed = match scope {
        "me" => store::purge_user(&state.db, auth.user.id)?,
        "all" => {
            auth.require("ai.manage")?;
            store::purge_all(&state.db)?
        }
        other => return Err(ApiError::unprocessable(format!("Portée inconnue : {other}."))),
    };
    let mut conn = state.db.connect()?;
    write_audit(
        &mut conn,
        &audit_action("purge"),
        Some(&auth.user),
        None,
        Some(scope),
        Some(&json!({ "conversations": removed })),
        None,
        true,
    );
    Ok(Json(json!({ "ok": true, "scope": scope, "removed": removed })))
}

// ------------------------------------------------------------------ Assistants personnalisés (« Mes IA »)

const MAX_SYSTEM_CHARS: usize = 16_000;
const MAX_MESSAGE_CHARS: usize = 8_000;

fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() { "assistant".to_string() } else { trimmed.chars().take(48).collect() }
}

fn assistant_model_name(assistant: &store::Assistant) -> String {
    format!("nova-{}:{}", slugify(&assistant.name), assistant.version)
}

fn assistant_modelfile(assistant: &store::Assistant) -> ApiResult<(String, String)> {
    let spec = ModelfileSpec {
        base_model: assistant.base_model.clone(),
        name: assistant.name.clone(),
        version: assistant.version.to_string(),
        system: assistant.system_prompt.clone(),
        temperature: assistant.temperature,
        num_ctx: assistant.num_ctx,
        stop: Vec::new(),
    };
    let text = build_modelfile(&spec).map_err(ApiError::from)?;
    Ok((assistant_model_name(assistant), text))
}

fn validate_assistant_fields(
    system_prompt: &str,
    temperature: f32,
    top_p: f32,
    num_ctx: u32,
) -> ApiResult<()> {
    if system_prompt.chars().count() > MAX_SYSTEM_CHARS {
        return Err(ApiError::unprocessable("Instructions système trop longues (16000 caractères maximum)."));
    }
    if crate::ai::engine::contains_secret(system_prompt) {
        return Err(ApiError::unprocessable(
            "Les instructions contiennent un secret (clé, jeton ou mot de passe). Retirez-le.",
        ));
    }
    if !(0.0..=2.0).contains(&temperature) {
        return Err(ApiError::unprocessable("Température hors de la plage 0–2."));
    }
    if !(0.0..=1.0).contains(&top_p) {
        return Err(ApiError::unprocessable("top_p hors de la plage 0–1."));
    }
    if !(512..=MAX_NUM_CTX).contains(&num_ctx) {
        return Err(ApiError::unprocessable("Contexte hors de la plage 512–131072."));
    }
    Ok(())
}

async fn list_assistants(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("ai.build")?;
    let items = store::list_assistants(&state.db, auth.user.id)?;
    let values: Vec<Value> = items.iter().map(store::assistant_json).collect();
    Ok(Json(json!({ "assistants": values })))
}

#[derive(Deserialize)]
struct NewAssistantPayload {
    name: String,
    base_model: String,
    #[serde(default)]
    system_prompt: String,
    #[serde(default)]
    temperature: Option<f32>,
    #[serde(default)]
    top_p: Option<f32>,
    #[serde(default)]
    context: Option<u32>,
    #[allow(dead_code)]
    #[serde(default)]
    knowledge_ids: Vec<String>,
}

async fn create_assistant_route(
    State(state): State<SharedState>,
    auth: Auth,
    ApiJson(payload): ApiJson<NewAssistantPayload>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.build")?;
    let name = payload.name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(ApiError::unprocessable("Nom d'assistant invalide (1 à 80 caractères)."));
    }
    let base_model = validate_model_name(&payload.base_model).map_err(ApiError::from)?;
    let temperature = payload.temperature.unwrap_or(0.7);
    let top_p = payload.top_p.unwrap_or(0.9);
    let num_ctx = payload.context.unwrap_or(4096);
    validate_assistant_fields(&payload.system_prompt, temperature, top_p, num_ctx)?;
    let engine = require_engine().await?;
    let installed = engine.list_models().await.map_err(ApiError::from)?;
    if !installed.iter().any(|m| m.name == base_model) {
        return Err(ApiError::unprocessable(format!(
            "Le modèle de base « {base_model} » n'est pas installé sur le serveur."
        )));
    }
    let created = store::create_assistant(
        &state.db,
        &store::NewAssistant {
            user_id: auth.user.id,
            name,
            base_model: &base_model,
            system_prompt: &payload.system_prompt,
            temperature,
            top_p,
            num_ctx,
        },
    )?;
    let (model_name, modelfile) = assistant_modelfile(&created)?;
    let result = engine.create_model(&modelfile, &model_name).await;
    let mut ok = result.is_ok();
    let mut error_text: Option<String> = None;
    match &result {
        Ok(_) => store::set_assistant_model(&state.db, auth.user.id, &created.id, Some(&model_name), None)?,
        Err(err) => {
            error_text = Some(err.message.clone());
            store::set_assistant_model(&state.db, auth.user.id, &created.id, None, Some(&err.message))?;
            ok = false;
        }
    }
    let mut conn = state.db.connect()?;
    write_audit(
        &mut conn,
        &audit_action("build"),
        Some(&auth.user),
        None,
        Some(model_name.as_str()),
        Some(&json!({ "assistant_id": created.id, "base": base_model, "ok": ok, "error": error_text })),
        None,
        ok,
    );
    let updated = store::get_assistant(&state.db, auth.user.id, &created.id)?
        .unwrap_or(created);
    Ok(Json(store::assistant_json(&updated)))
}

#[derive(Deserialize)]
struct PatchAssistantPayload {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    system_prompt: Option<String>,
    #[serde(default)]
    temperature: Option<f32>,
    #[serde(default)]
    top_p: Option<f32>,
    #[serde(default)]
    context: Option<u32>,
    #[allow(dead_code)]
    #[serde(default)]
    knowledge_ids: Option<Vec<String>>,
}

async fn update_assistant_route(
    State(state): State<SharedState>,
    auth: Auth,
    Path(assistant_id): Path<String>,
    ApiJson(payload): ApiJson<PatchAssistantPayload>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.build")?;
    let current = store::get_assistant(&state.db, auth.user.id, &assistant_id)?
        .ok_or_else(|| ApiError::not_found("Assistant introuvable."))?;
    let system = payload
        .system_prompt
        .clone()
        .unwrap_or_else(|| current.system_prompt.clone());
    let temperature = payload.temperature.unwrap_or(current.temperature);
    let top_p = payload.top_p.unwrap_or(current.top_p);
    let num_ctx = payload.context.unwrap_or(current.num_ctx);
    validate_assistant_fields(&system, temperature, top_p, num_ctx)?;
    let patch = store::AssistantPatch {
        name: payload.name.clone(),
        system_prompt: payload.system_prompt.clone(),
        temperature: payload.temperature,
        top_p: payload.top_p,
        num_ctx: payload.context,
    };
    let updated = store::update_assistant(&state.db, auth.user.id, &assistant_id, &patch)?
        .ok_or_else(|| ApiError::not_found("Assistant introuvable."))?;
    Ok(Json(store::assistant_json(&updated)))
}

async fn delete_assistant_route(
    State(state): State<SharedState>,
    auth: Auth,
    Path(assistant_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.build")?;
    let removed = store::delete_assistant(&state.db, auth.user.id, &assistant_id)?;
    if !removed {
        return Err(ApiError::not_found("Assistant introuvable."));
    }
    let mut conn = state.db.connect()?;
    write_audit(
        &mut conn,
        &audit_action("build"),
        Some(&auth.user),
        None,
        Some(assistant_id.as_str()),
        Some(&json!({ "action": "delete" })),
        None,
        true,
    );
    Ok(Json(json!({ "ok": true })))
}

async fn duplicate_assistant_route(
    State(state): State<SharedState>,
    auth: Auth,
    Path(assistant_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.build")?;
    let copy = store::duplicate_assistant(&state.db, auth.user.id, &assistant_id)?
        .ok_or_else(|| ApiError::not_found("Assistant introuvable."))?;
    Ok(Json(store::assistant_json(&copy)))
}

async fn version_assistant_route(
    State(state): State<SharedState>,
    auth: Auth,
    Path(assistant_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.build")?;
    let updated = store::bump_assistant_version(&state.db, auth.user.id, &assistant_id)?
        .ok_or_else(|| ApiError::not_found("Assistant introuvable."))?;
    Ok(Json(store::assistant_json(&updated)))
}

async fn assistant_modelfile_route(
    State(state): State<SharedState>,
    auth: Auth,
    Path(assistant_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.build")?;
    let assistant = store::get_assistant(&state.db, auth.user.id, &assistant_id)?
        .ok_or_else(|| ApiError::not_found("Assistant introuvable."))?;
    let (name, modelfile) = assistant_modelfile(&assistant)?;
    Ok(Json(json!({ "name": name, "modelfile": modelfile })))
}

#[derive(Deserialize)]
struct TestAssistantPayload {
    message: String,
}

async fn test_assistant(
    State(state): State<SharedState>,
    auth: Auth,
    Path(assistant_id): Path<String>,
    ApiJson(payload): ApiJson<TestAssistantPayload>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.build")?;
    let message = payload.message.trim();
    if message.is_empty() {
        return Err(ApiError::unprocessable("Message de test vide."));
    }
    if message.chars().count() > MAX_MESSAGE_CHARS {
        return Err(ApiError::unprocessable("Message de test trop long (8000 caractères maximum)."));
    }
    if crate::ai::engine::contains_secret(message) {
        return Err(ApiError::unprocessable("Le message contient un secret (clé, jeton ou mot de passe)."));
    }
    let assistant = store::get_assistant(&state.db, auth.user.id, &assistant_id)?
        .ok_or_else(|| ApiError::not_found("Assistant introuvable."))?;
    let engine = require_engine().await?;
    let model = validate_model_name(&assistant.base_model).map_err(ApiError::from)?;
    if !assistant.system_prompt.trim().is_empty() && crate::ai::engine::contains_secret(&assistant.system_prompt) {
        return Err(ApiError::unprocessable("Les instructions de l'assistant contiennent un secret."));
    }
    let request = ChatRequest {
        model: model.clone(),
        messages: vec![ChatMessage { role: "user".to_string(), content: message.to_string() }],
        system: Some(assistant.system_prompt.clone()).filter(|s| !s.trim().is_empty()),
        temperature: assistant.temperature,
        num_ctx: assistant.num_ctx,
        keep_alive: "5m".to_string(),
    };
    let started = Instant::now();
    let mut stream = engine.chat(request).await.map_err(ApiError::from)?;
    let mut answer = String::new();
    while let Some(item) = stream.next().await {
        let value = item.map_err(ApiError::from)?;
        if let Some(delta) = chat_delta(&value) {
            answer.push_str(&delta);
            if answer.chars().count() > 32_000 {
                break;
            }
        }
    }
    let elapsed = started.elapsed().as_millis() as u64;
    Ok(Json(json!({
        "answer": answer,
        "sources": [],
        "model": model,
        "duration_ms": elapsed,
    })))
}

// ------------------------------------------------------------------ Base de connaissances

const MAX_DOC_BYTES: usize = 512 * 1024;
const MAX_FOLDER_FILES: usize = 50;
const CHUNK_CHARS: usize = 1200;
const CHUNK_OVERLAP: usize = 150;

/// Découpe un texte en morceaux, en respectant les paragraphes quand c'est possible.
fn split_chunks(text: &str) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut chunks: Vec<String> = Vec::new();
    let mut current = String::new();
    for paragraph in trimmed.split("\n\n") {
        let paragraph = paragraph.trim();
        if paragraph.is_empty() {
            continue;
        }
        if !current.is_empty() && current.chars().count() + paragraph.chars().count() + 2 > CHUNK_CHARS {
            chunks.push(std::mem::take(&mut current));
        }
        if paragraph.chars().count() > CHUNK_CHARS {
            if !current.is_empty() {
                chunks.push(std::mem::take(&mut current));
            }
            let chars: Vec<char> = paragraph.chars().collect();
            let step = CHUNK_CHARS.saturating_sub(CHUNK_OVERLAP).max(1);
            let mut start = 0usize;
            while start < chars.len() {
                let end = (start + CHUNK_CHARS).min(chars.len());
                chunks.push(chars[start..end].iter().collect());
                if end == chars.len() {
                    break;
                }
                start += step;
            }
            continue;
        }
        if !current.is_empty() {
            current.push_str("\n\n");
        }
        current.push_str(paragraph);
    }
    if !current.trim().is_empty() {
        chunks.push(current);
    }
    chunks
}

fn embed_model() -> String {
    std::env::var("NOVA_OLLAMA_EMBED_MODEL").unwrap_or_else(|_| "nomic-embed-text".to_string())
}

/// Vectorise et enregistre un texte. Renvoie le nombre de morceaux indexés.
async fn index_document(
    state: &SharedState,
    engine: &OllamaEngine,
    user_id: i64,
    name: &str,
    path: &str,
    text: &str,
) -> ApiResult<Option<store::KnowledgeDoc>> {
    if let Some(reason) = store::name_exclusion_reason(path) {
        return Err(ApiError::unprocessable(format!("Fichier exclu : {reason}.")));
    }
    if let Some(reason) = store::content_exclusion_reason(text) {
        return Err(ApiError::unprocessable(format!("Fichier exclu : {reason}.")));
    }
    let chunks = split_chunks(text);
    if chunks.is_empty() {
        return Err(ApiError::unprocessable("Fichier vide : rien à indexer."));
    }
    let model = embed_model();
    let mut vectors: Vec<Vec<f32>> = Vec::with_capacity(chunks.len());
    for batch in chunks.chunks(32) {
        let part = engine
            .embeddings(&model, batch.to_vec())
            .await
            .map_err(|err| {
                ApiError::bad_gateway(format!(
                    "Embeddings indisponibles (modèle « {model} ») : {}",
                    err.message
                ))
            })?;
        vectors.extend(part);
    }
    if vectors.len() != chunks.len() {
        return Err(ApiError::bad_gateway("Le moteur a renvoyé un nombre de vecteurs inattendu."));
    }
    let paired: Vec<(String, Vec<f32>)> = chunks.into_iter().zip(vectors).collect();
    let id = store::add_knowledge_document(
        &state.db,
        user_id,
        name,
        path,
        text.len() as i64,
        paired.len() as i64,
        None,
    )?;
    store::add_knowledge_chunks(&state.db, &id, &paired)?;
    Ok(store::get_knowledge(&state.db, &id)?)
}

async fn list_knowledge(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("ai.chat")?;
    let docs = store::list_knowledge(&state.db)?;
    let values: Vec<Value> = docs.iter().map(store::knowledge_json).collect();
    Ok(Json(json!({
        "documents": values,
        "excluded_patterns": store::excluded_patterns(),
    })))
}

/// Import d'un fichier envoyé par l'interface (champ `file`).
async fn upload_knowledge(
    State(state): State<SharedState>,
    auth: Auth,
    mut multipart: Multipart,
) -> ApiResult<Json<Value>> {
    auth.require("ai.manage")?;
    let mut filename: Option<String> = None;
    let mut folder: Option<String> = None;
    let mut contents: Option<Vec<u8>> = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|err| ApiError::bad_request(format!("Formulaire illisible : {err}")))?
    {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "file" => {
                filename = field.file_name().map(|s| s.to_string());
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|err| ApiError::bad_request(format!("Fichier illisible : {err}")))?;
                if bytes.len() > MAX_DOC_BYTES {
                    return Err(ApiError::new(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        format!("Fichier trop gros : {} octets, limite {MAX_DOC_BYTES}.", bytes.len()),
                    ));
                }
                contents = Some(bytes.to_vec());
            }
            "folder" => {
                folder = Some(
                    field
                        .text()
                        .await
                        .map_err(|err| ApiError::bad_request(format!("Champ illisible : {err}"))) ?,
                );
            }
            _ => {}
        }
    }
    let bytes = contents.ok_or_else(|| ApiError::bad_request("Aucun fichier reçu (champ « file »)."))?;
    let name = filename
        .filter(|n| !n.trim().is_empty())
        .ok_or_else(|| ApiError::bad_request("Nom de fichier manquant."))?;
    let safe_name = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("document")
        .to_string();
    if let Some(reason) = store::name_exclusion_reason(&safe_name) {
        return Err(ApiError::unprocessable(format!("Fichier exclu : {reason}.")));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| ApiError::unprocessable("Seuls les fichiers texte (UTF-8) sont acceptés."))?;
    let logical_path = match folder.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        Some(dir) => format!("{}/{safe_name}", dir.trim_matches('/')),
        None => safe_name.clone(),
    };
    let engine = require_engine().await?;
    let doc = index_document(&state, &engine, auth.user.id, &safe_name, &logical_path, &text)
        .await?
        .ok_or_else(|| ApiError::internal("Indexation impossible."))?;
    let mut conn = state.db.connect()?;
    write_audit(
        &mut conn,
        "ai.knowledge.add",
        Some(&auth.user),
        None,
        Some(logical_path.as_str()),
        Some(&json!({ "chunks": doc.chunks, "size": doc.size_bytes })),
        None,
        true,
    );
    Ok(Json(store::knowledge_json(&doc)))
}

#[derive(Deserialize)]
struct FolderPayload {
    path: String,
}

/// Vrai si le chemin résolu est sous l'une des racines autorisées.
fn path_allowed(path: &std::path::Path, roots: &[std::path::PathBuf]) -> bool {
    roots.iter().any(|root| {
        let resolved = std::fs::canonicalize(root).unwrap_or_else(|_| root.clone());
        path == resolved || path.starts_with(&resolved)
    })
}

async fn import_knowledge_folder(
    State(state): State<SharedState>,
    auth: Auth,
    ApiJson(payload): ApiJson<FolderPayload>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.manage")?;
    let raw = payload.path.trim();
    if raw.is_empty() {
        return Err(ApiError::bad_request("Chemin de dossier vide."));
    }
    let roots = state.settings.file_roots();
    let candidate = std::fs::canonicalize(raw)
        .map_err(|_| ApiError::not_found(format!("Dossier introuvable : {raw}")))?;
    if !path_allowed(&candidate, &roots) {
        return Err(ApiError::forbidden(
            "Ce dossier est hors des racines autorisées par NOVA.",
        ));
    }
    if !candidate.is_dir() {
        return Err(ApiError::unprocessable("Le chemin n'est pas un dossier."));
    }
    let engine = require_engine().await?;
    let mut documents: Vec<Value> = Vec::new();
    let mut skipped: Vec<Value> = Vec::new();
    let mut seen = 0usize;
    for entry in WalkDir::new(&candidate).max_depth(6).into_iter().filter_map(Result::ok) {
        if seen >= MAX_FOLDER_FILES {
            break;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path().to_path_buf();
        let display = path.display().to_string();
        if let Some(reason) = store::name_exclusion_reason(&display) {
            skipped.push(json!({ "path": display, "reason": reason }));
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            skipped.push(json!({ "path": display, "reason": "fichier illisible" }));
            continue;
        };
        if metadata.len() as usize > MAX_DOC_BYTES {
            skipped.push(json!({ "path": display, "reason": "fichier trop gros" }));
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            skipped.push(json!({ "path": display, "reason": "lecture impossible" }));
            continue;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            skipped.push(json!({ "path": display, "reason": "fichier binaire ou non UTF-8" }));
            continue;
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "document".to_string());
        seen += 1;
        match index_document(&state, &engine, auth.user.id, &name, &display, &text).await {
            Ok(Some(doc)) => documents.push(store::knowledge_json(&doc)),
            Ok(None) => skipped.push(json!({ "path": display, "reason": "contenu vide" })),
            Err(err) => skipped.push(json!({ "path": display, "reason": err.to_string() })),
        }
    }
    let mut conn = state.db.connect()?;
    write_audit(
        &mut conn,
        "ai.knowledge.folder",
        Some(&auth.user),
        None,
        Some(&candidate.display().to_string()),
        Some(&json!({ "documents": documents.len(), "skipped": skipped.len() })),
        None,
        true,
    );
    Ok(Json(json!({ "documents": documents, "skipped": skipped })))
}

async fn delete_knowledge(
    State(state): State<SharedState>,
    auth: Auth,
    Path(document_id): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require("ai.manage")?;
    let removed = store::delete_knowledge(&state.db, &document_id)?;
    if !removed {
        return Err(ApiError::not_found("Document introuvable."));
    }
    let mut conn = state.db.connect()?;
    write_audit(
        &mut conn,
        "ai.knowledge.delete",
        Some(&auth.user),
        None,
        Some(document_id.as_str()),
        None,
        None,
        true,
    );
    Ok(Json(json!({ "ok": true })))
}

// ------------------------------------------------------------------ Confidentialité

async fn clear_privacy(State(state): State<SharedState>, auth: Auth) -> ApiResult<Json<Value>> {
    auth.require("ai.chat")?;
    let conversations = store::purge_user(&state.db, auth.user.id)?;
    let documents = if auth.has_perm("ai.manage") {
        store::purge_knowledge(&state.db)?
    } else {
        0
    };
    let mut conn = state.db.connect()?;
    write_audit(
        &mut conn,
        &audit_action("purge"),
        Some(&auth.user),
        None,
        Some("privacy"),
        Some(&json!({ "conversations": conversations, "documents": documents })),
        None,
        true,
    );
    Ok(Json(json!({
        "ok": true,
        "conversations": conversations,
        "documents": documents,
    })))
}

/// Petit utilitaire conservé pour les tests d'intégration futurs.
#[allow(dead_code)]
pub fn router_paths() -> Vec<(&'static str, &'static str)> {
    vec![
        ("GET", "/api/ai/local/status"),
        ("GET", "/api/ai/hardware"),
        ("GET", "/api/ai/models"),
        ("GET", "/api/ai/models/pull"),
        ("DELETE", "/api/ai/models/{*name}"),
        ("POST", "/api/ai/chat"),
        ("GET", "/api/ai/conversations"),
        ("GET", "/api/ai/conversations/{conversation_id}"),
        ("POST", "/api/ai/build"),
        ("POST", "/api/ai/embeddings"),
        ("POST", "/api/ai/purge"),
        ("POST", "/api/ai/local/engine/install"),
        ("POST", "/api/ai/local/engine/start"),
        ("GET", "/api/ai/models/{*name}"),
        ("GET", "/api/ws/ai/models/pull"),
        ("GET", "/api/ai/assistants"),
        ("POST", "/api/ai/assistants"),
        ("PATCH", "/api/ai/assistants/{assistant_id}"),
        ("POST", "/api/ai/assistants/{assistant_id}/duplicate"),
        ("POST", "/api/ai/assistants/{assistant_id}/version"),
        ("GET", "/api/ai/assistants/{assistant_id}/modelfile"),
        ("POST", "/api/ai/assistants/{assistant_id}/test"),
        ("GET", "/api/ai/knowledge"),
        ("POST", "/api/ai/knowledge"),
        ("POST", "/api/ai/knowledge/folder"),
        ("DELETE", "/api/ai/knowledge/{document_id}"),
        ("POST", "/api/ai/privacy/clear"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(model: &str, content: &str) -> ChatPayload {
        ChatPayload {
            model: Some(model.into()),
            messages: vec![ChatMessage { role: "user".into(), content: content.into() }],
            ..Default::default()
        }
    }

    #[test]
    fn refuse_un_modele_distribue() {
        assert!(validate_chat(&payload("nova/maison:1", "salut"), None).is_ok());
        assert!(validate_chat(&payload("../secret", "salut"), None).is_err());
        assert!(validate_chat(&payload("", "salut"), None).is_err());
    }

    #[test]
    fn refuse_une_demande_vide_ou_trop_grosse() {
        let mut empty = payload("llama3.2", "x");
        empty.messages.clear();
        assert!(validate_chat(&empty, None).is_err());
        let big = payload("llama3.2", &"a".repeat(MAX_CHAT_BYTES + 10));
        assert!(validate_chat(&big, None).is_err());
    }

    #[test]
    fn refuse_role_inconnu_et_contexte_hors_plage() {
        let mut bad_role = payload("llama3.2", "salut");
        bad_role.messages[0].role = "tool".into();
        assert!(validate_chat(&bad_role, None).is_err());
        let mut ctx = payload("llama3.2", "salut");
        ctx.num_ctx = Some(64);
        assert!(validate_chat(&ctx, None).is_err());
        let mut temp = payload("llama3.2", "salut");
        temp.temperature = Some(3.0);
        assert!(validate_chat(&temp, None).is_err());
    }

    #[test]
    fn refuse_un_secret_dans_les_instructions() {
        let mut with_secret = payload("llama3.2", "salut");
        with_secret.system = Some("api_key=abcdef".into());
        assert!(validate_chat(&with_secret, None).is_err());
        let mut ok = payload("llama3.2", "salut");
        ok.system = Some("Sois bref.".into());
        assert!(validate_chat(&ok, None).is_ok());
    }

    #[test]
    fn garde_un_keep_alive_connu() {
        let mut request = payload("llama3.2", "salut");
        request.keep_alive = Some("1h".into());
        assert_eq!(validate_chat(&request, None).expect("valide").keep_alive, "1h");
        request.keep_alive = Some("9999h".into());
        assert_eq!(validate_chat(&request, None).expect("valide").keep_alive, "5m");
    }

    #[test]
    fn titre_depuis_le_dernier_message_utilisateur() {
        let request = ChatRequest {
            model: "llama3.2".into(),
            messages: vec![ChatMessage { role: "user".into(), content: "Résume le journal".into() }],
            system: None,
            temperature: 0.7,
            num_ctx: 2048,
            keep_alive: "5m".into(),
        };
        assert_eq!(last_user_text(&request), "Résume le journal");
    }

    #[test]
    fn place_unique_par_utilisateur() {
        let first = BusyGuard { user_id: 4242 };
        busy().lock().expect("verrou").insert(4242);
        assert!(busy().lock().expect("verrou").contains(&4242));
        drop(first);
        assert!(!busy().lock().expect("verrou").contains(&4242));
    }

    #[test]
    fn routes_attendues() {
        let paths = router_paths();
        assert!(paths.iter().any(|(m, p)| *m == "POST" && *p == "/api/ai/chat"));
        assert!(paths.iter().any(|(m, _)| *m == "DELETE"));
        assert!(paths.iter().any(|(m, p)| *m == "GET" && *p == "/api/ws/ai/models/pull"));
        assert!(paths.iter().any(|(m, p)| *m == "POST" && *p == "/api/ai/privacy/clear"));
        assert!(paths.iter().any(|(m, p)| *m == "POST" && *p == "/api/ai/knowledge/folder"));
    }

    #[test]
    fn accepte_la_forme_message_unique() {
        let single = ChatPayload {
            message: Some("Bonjour".into()),
            model: Some("qwen2.5:3b".into()),
            ..Default::default()
        };
        let request = validate_chat(&single, None).expect("valide");
        assert_eq!(request.messages.len(), 1);
        assert_eq!(request.messages[0].content, "Bonjour");
        let empty = ChatPayload { model: Some("qwen2.5:3b".into()), ..Default::default() };
        assert!(validate_chat(&empty, None).is_err());
    }

    #[test]
    fn herite_des_reglages_de_l_assistant() {
        let assistant = store::Assistant {
            id: "a1".into(),
            name: "Maison".into(),
            base_model: "qwen2.5:3b".into(),
            system_prompt: "Sois bref.".into(),
            temperature: 0.2,
            top_p: 0.9,
            num_ctx: 2048,
            ollama_name: None,
            version: 1,
            last_error: None,
            created_at: String::new(),
            updated_at: String::new(),
            knowledge_documents: 0,
        };
        let request = ChatPayload {
            message: Some("Salut".into()),
            context: Some(1024),
            ..Default::default()
        };
        let built = validate_chat(&request, Some(&assistant)).expect("valide");
        assert_eq!(built.model, "qwen2.5:3b");
        assert_eq!(built.num_ctx, 1024);
        assert!((built.temperature - 0.2).abs() < 0.001);
        assert_eq!(built.system.as_deref(), Some("Sois bref."));
    }

    #[test]
    fn decoupe_le_texte_en_morceaux() {
        let text = "Premier paragraphe.

Deuxième paragraphe.";
        let chunks = split_chunks(text);
        assert_eq!(chunks.len(), 1);
        let long = "a".repeat(CHUNK_CHARS + 400);
        let chunks = split_chunks(&long);
        assert!(chunks.len() >= 2);
        assert!(chunks.iter().all(|c| c.chars().count() <= CHUNK_CHARS));
        assert!(split_chunks("   ").is_empty());
    }

    #[test]
    fn nom_de_modele_d_assistant() {
        assert_eq!(slugify("Assistant Maison!"), "assistant-maison");
        assert_eq!(slugify("???"), "assistant");
        let assistant = store::Assistant {
            id: "a1".into(),
            name: "Mon IA".into(),
            base_model: "qwen2.5:3b".into(),
            system_prompt: "Sois bref.".into(),
            temperature: 0.7,
            top_p: 0.9,
            num_ctx: 4096,
            ollama_name: None,
            version: 3,
            last_error: None,
            created_at: String::new(),
            updated_at: String::new(),
            knowledge_documents: 0,
        };
        assert_eq!(assistant_model_name(&assistant), "nova-mon-ia:3");
        let (_, modelfile) = assistant_modelfile(&assistant).expect("modelfile");
        assert!(modelfile.contains("FROM qwen2.5:3b"));
        let mut secret = assistant.clone();
        secret.system_prompt = "api_key=0123456789abcdef".into();
        assert!(assistant_modelfile(&secret).is_err());
    }

    #[test]
    fn valide_les_champs_d_assistant() {
        assert!(validate_assistant_fields("Sois bref.", 0.5, 0.9, 4096).is_ok());
        assert!(validate_assistant_fields("token=abcdef", 0.5, 0.9, 4096).is_err());
        assert!(validate_assistant_fields("ok", 3.0, 0.9, 4096).is_err());
        assert!(validate_assistant_fields("ok", 0.5, 2.0, 4096).is_err());
        assert!(validate_assistant_fields("ok", 0.5, 0.9, 10).is_err());
    }
}
