//! Interface `LlmEngine` et premier adaptateur : Ollama (API HTTP locale).
//!
//! Le moteur de langage n'écoute que sur la boucle locale. Toutes les requêtes
//! passent par [`crate::ai::llm::OllamaClient`], qui refuse un hôte autre que
//! `127.0.0.1` / `::1`, ignore les proxys et ne suit aucune redirection.
//!
//! Un second adaptateur (`llama.cpp server`) est prévu par le cahier des charges.
//! Il se branchera ici en implémentant le même trait ; il n'est pas écrit pour
//! l'instant volontairement.
#![allow(dead_code)]

use crate::ai::errors::AIError;
use crate::ai::llm::{OllamaClient, DEFAULT_BASE_URL};
use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

/// Taille maximale d'une ligne NDJSON renvoyée par le moteur.
pub const MAX_LINE_BYTES: usize = 512 * 1024;
/// Nombre maximal de modèles renvoyés par le catalogue local.
pub const MAX_MODELS: usize = 500;
/// Longueur maximale d'un nom de modèle accepté.
pub const MAX_MODEL_NAME: usize = 120;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
/// Flux d'événements JSON renvoyé par le moteur (jetons, progression, erreurs).
pub type EngineStream = Pin<Box<dyn Stream<Item = Result<Value, AIError>> + Send>>;

// ---------------------------------------------------------------- Types publics

#[derive(Debug, Clone, Serialize)]
pub struct EngineHealth {
    /// Vrai seulement si le moteur répond réellement sur la boucle locale.
    pub available: bool,
    pub engine: String,
    pub base_url: String,
    pub version: Option<String>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalModel {
    pub name: String,
    pub size_bytes: u64,
    pub modified_at: Option<String>,
    pub family: Option<String>,
    pub parameter_size: Option<String>,
    pub quantization: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub system: Option<String>,
    pub temperature: f32,
    pub num_ctx: u32,
    pub keep_alive: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullProgress {
    pub status: String,
    pub digest: Option<String>,
    pub total: Option<u64>,
    pub completed: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct ModelfileSpec {
    pub base_model: String,
    pub name: String,
    pub version: String,
    pub system: String,
    pub temperature: f32,
    pub num_ctx: u32,
    pub stop: Vec<String>,
}

// ---------------------------------------------------------------- Trait moteur

/// Opérations communes à tous les moteurs de langage locaux.
pub trait LlmEngine: Send + Sync {
    /// Identifiant court du moteur (`ollama`, `llamacpp`…).
    fn name(&self) -> &'static str;
    /// État réel du moteur, vérifié à chaque appel.
    fn health(&self) -> BoxFuture<'_, Result<EngineHealth, AIError>>;
    fn list_models(&self) -> BoxFuture<'_, Result<Vec<LocalModel>, AIError>>;
    fn show_model(&self, name: &str) -> BoxFuture<'_, Result<Value, AIError>>;
    fn pull_model(&self, name: &str) -> BoxFuture<'_, Result<EngineStream, AIError>>;
    fn delete_model(&self, name: &str) -> BoxFuture<'_, Result<(), AIError>>;
    fn chat(&self, request: ChatRequest) -> BoxFuture<'_, Result<EngineStream, AIError>>;
    fn embeddings(&self, model: &str, inputs: Vec<String>) -> BoxFuture<'_, Result<Vec<Vec<f32>>, AIError>>;
    fn create_model(&self, modelfile: &str, name: &str) -> BoxFuture<'_, Result<Value, AIError>>;
}

// ---------------------------------------------------------------- Ollama

/// Adaptateur Ollama. Aucune donnée ne quitte le serveur.
pub struct OllamaEngine {
    client: OllamaClient,
}

impl OllamaEngine {
    pub fn new(base_url: &str) -> Result<Self, AIError> {
        Ok(Self { client: OllamaClient::new(base_url)? })
    }

    /// Moteur par défaut : `http://127.0.0.1:11434`.
    pub fn local() -> Result<Self, AIError> {
        Self::new(DEFAULT_BASE_URL)
    }

    pub fn base_url(&self) -> &str {
        self.client.base_url()
    }
}

/// Vérifie un nom de modèle : ni chemin, ni option, ni caractère de contrôle.
pub fn validate_model_name(raw: &str) -> Result<String, AIError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(AIError::bad_request("Nom de modèle vide."));
    }
    if name.chars().count() > MAX_MODEL_NAME {
        return Err(AIError::bad_request("Nom de modèle trop long."));
    }
    let ok = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':' | '/'));
    if !ok || name.starts_with('-') || name.contains("..") || name.starts_with('/') {
        return Err(AIError::bad_request(
            "Nom de modèle invalide : lettres, chiffres, « . _ - : / » uniquement.",
        ));
    }
    Ok(name.to_string())
}

/// Découpe un flux d'octets en lignes NDJSON, avec une limite de taille.
pub fn ndjson_lines<S>(inner: S) -> EngineStream
where
    S: Stream<Item = Result<Bytes, AIError>> + Send + 'static,
{
    let state = (Box::pin(inner), Vec::<u8>::new(), false);
    Box::pin(futures_util::stream::unfold(state, |(mut inner, mut buffer, mut done)| async move {
        loop {
            if done {
                return None;
            }
            // Une ou plusieurs lignes déjà complètes ?
            if let Some(pos) = buffer.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = buffer.drain(..=pos).collect();
                let text = String::from_utf8_lossy(&line).trim().to_string();
                if text.is_empty() {
                    continue;
                }
                return Some((parse_line(&text), (inner, buffer, false)));
            }
            if buffer.len() > MAX_LINE_BYTES {
                return Some((
                    Err(AIError::new("Réponse du moteur trop volumineuse.", 502)),
                    (inner, Vec::new(), true),
                ));
            }
            match inner.next().await {
                Some(Ok(chunk)) => buffer.extend_from_slice(&chunk),
                Some(Err(err)) => return Some((Err(err), (inner, Vec::new(), true))),
                None => {
                    let text = String::from_utf8_lossy(&buffer).trim().to_string();
                    buffer.clear();
                    done = true;
                    if text.is_empty() {
                        return None;
                    }
                    return Some((parse_line(&text), (inner, buffer, true)));
                }
            }
        }
    }))
}

fn parse_line(text: &str) -> Result<Value, AIError> {
    serde_json::from_str::<Value>(text)
        .map_err(|err| AIError::new(format!("Réponse du moteur illisible : {err}"), 502))
}

/// Extrait une progression lisible d'un événement `pull` d'Ollama.
pub fn parse_pull_progress(value: &Value) -> PullProgress {
    PullProgress {
        status: value
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("en cours")
            .to_string(),
        digest: value.get("digest").and_then(|v| v.as_str()).map(|s| s.to_string()),
        total: value.get("total").and_then(|v| v.as_u64()),
        completed: value.get("completed").and_then(|v| v.as_u64()),
    }
}

/// Construit un catalogue à partir de la réponse `GET /api/tags`.
pub fn parse_models(value: &Value) -> Vec<LocalModel> {
    let mut models: Vec<LocalModel> = value
        .get("models")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let name = item.get("name").and_then(|v| v.as_str())?.trim().to_string();
                    if name.is_empty() {
                        return None;
                    }
                    let details = item.get("details").cloned().unwrap_or(Value::Null);
                    Some(LocalModel {
                        name,
                        size_bytes: item.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
                        modified_at: item
                            .get("modified_at")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string()),
                        family: details.get("family").and_then(|v| v.as_str()).map(|s| s.to_string()),
                        parameter_size: details
                            .get("parameter_size")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string()),
                        quantization: details
                            .get("quantization_level")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string()),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    models.sort_by(|a, b| a.name.cmp(&b.name));
    models.truncate(MAX_MODELS);
    models
}

/// Motifs de secrets refusés dans une instruction ou une base de connaissances.
const SECRET_MARKERS: &[&str] = &[
    "begin private key",
    "begin rsa private key",
    "begin openssh private key",
    "password=",
    "password:",
    "passwd=",
    "motdepasse=",
    "api_key=",
    "apikey=",
    "secret=",
    "token=",
    "authorization: bearer",
    "sk-",
    "ghp_",
    "discord_token",
];

/// Vrai si le texte contient un motif de secret connu.
pub fn contains_secret(text: &str) -> bool {
    let lower = text.to_lowercase();
    SECRET_MARKERS.iter().any(|marker| lower.contains(marker))
}

/// Construit le Modelfile Ollama d'un assistant personnalisé.
///
/// Refuse toute instruction qui contient un motif de secret : un Modelfile
/// exporté ne doit jamais transporter de clé ni de mot de passe.
pub fn build_modelfile(spec: &ModelfileSpec) -> Result<String, AIError> {
    if spec.system.trim().is_empty() {
        return Err(AIError::bad_request("Instructions système vides."));
    }
    if contains_secret(&spec.system) {
        return Err(AIError::bad_request(
            "Les instructions contiennent un secret (clé, jeton ou mot de passe). Retirez-le avant de créer l'assistant.",
        ));
    }
    if !(0.0..=2.0).contains(&spec.temperature) {
        return Err(AIError::bad_request("Température hors de la plage 0–2."));
    }
    if !(512..=131_072).contains(&spec.num_ctx) {
        return Err(AIError::bad_request("Contexte hors de la plage 512–131072."));
    }
    let base = validate_model_name(&spec.base_model)?;
    let mut out = String::new();
    out.push_str(&format!("FROM {base}\n"));
    out.push_str("# NOVA Server Manager — assistant personnalisé\n");
    out.push_str(&format!("# nom: {}\n", spec.name.trim()));
    out.push_str(&format!("# version: {}\n", spec.version.trim()));
    out.push_str(&format!("PARAMETER temperature {:.2}\n", spec.temperature));
    out.push_str(&format!("PARAMETER num_ctx {}\n", spec.num_ctx));
    for stop in &spec.stop {
        let clean = stop.replace(['\n', '\r'], " ");
        if !clean.trim().is_empty() {
            out.push_str(&format!("PARAMETER stop \"{}\"\n", clean.trim()));
        }
    }
    out.push_str("SYSTEM \"\"\"\n");
    out.push_str(spec.system.trim());
    out.push_str("\n\"\"\"\n");
    Ok(out)
}

/// Réponse `chat` en mode `stream: false` (repli pratique et tests).
pub fn chat_payload(request: &ChatRequest, stream: bool) -> Value {
    let mut messages: Vec<Value> = Vec::new();
    if let Some(system) = request.system.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        messages.push(json!({ "role": "system", "content": system }));
    }
    for message in &request.messages {
        messages.push(json!({ "role": message.role, "content": message.content }));
    }
    json!({
        "model": request.model,
        "messages": messages,
        "stream": stream,
        "keep_alive": request.keep_alive,
        "options": {
            "temperature": request.temperature,
            "num_ctx": request.num_ctx,
        }
    })
}

/// Extrait le texte d'un événement `chat` d'Ollama.
pub fn chat_delta(value: &Value) -> Option<String> {
    value
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
}

/// Code d'erreur stable renvoyé quand le moteur est absent ou arrêté.
pub const ENGINE_UNAVAILABLE: &str = "engine_unavailable";

/// Convertit une erreur du moteur en objet JSON stable pour l'interface.
pub fn error_payload(err: &AIError) -> Value {
    let code = if err.message.contains("injoignable") {
        ENGINE_UNAVAILABLE
    } else if err.status == 404 {
        "model_not_found"
    } else {
        "engine_error"
    };
    json!({ "code": code, "message": err.message, "status": err.status })
}

// ---------------------------------------------------------------- Implémentation Ollama

impl LlmEngine for OllamaEngine {
    fn name(&self) -> &'static str {
        "ollama"
    }

    fn health(&self) -> BoxFuture<'_, Result<EngineHealth, AIError>> {
        Box::pin(async move {
            let base_url = self.client.base_url().to_string();
            match self.client.get_json("api/version").await {
                Ok(value) => Ok(EngineHealth {
                    available: true,
                    engine: "ollama".to_string(),
                    base_url,
                    version: value.get("version").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    detail: None,
                }),
                Err(err) => Ok(EngineHealth {
                    available: false,
                    engine: "ollama".to_string(),
                    base_url,
                    version: None,
                    detail: Some(err.message),
                }),
            }
        })
    }

    fn list_models(&self) -> BoxFuture<'_, Result<Vec<LocalModel>, AIError>> {
        Box::pin(async move {
            let value = self.client.get_json("api/tags").await?;
            Ok(parse_models(&value))
        })
    }

    fn show_model(&self, name: &str) -> BoxFuture<'_, Result<Value, AIError>> {
        let name = name.to_string();
        Box::pin(async move {
            let model = validate_model_name(&name)?;
            self.client.post_json("api/show", &json!({ "model": model })).await
        })
    }

    fn pull_model(&self, name: &str) -> BoxFuture<'_, Result<EngineStream, AIError>> {
        let name = name.to_string();
        Box::pin(async move {
            let model = validate_model_name(&name)?;
            let stream = self
                .client
                .post_ndjson("api/pull", &json!({ "model": model, "stream": true }))
                .await?;
            Ok(ndjson_lines(stream))
        })
    }

    fn delete_model(&self, name: &str) -> BoxFuture<'_, Result<(), AIError>> {
        let name = name.to_string();
        Box::pin(async move {
            let model = validate_model_name(&name)?;
            self.client.delete_json("api/delete", &json!({ "model": model })).await?;
            Ok(())
        })
    }

    fn chat(&self, request: ChatRequest) -> BoxFuture<'_, Result<EngineStream, AIError>> {
        Box::pin(async move {
            let model = validate_model_name(&request.model)?;
            let mut request = request;
            request.model = model;
            let body = chat_payload(&request, true);
            let stream = self.client.post_ndjson("api/chat", &body).await?;
            Ok(ndjson_lines(stream))
        })
    }

    fn embeddings(&self, model: &str, inputs: Vec<String>) -> BoxFuture<'_, Result<Vec<Vec<f32>>, AIError>> {
        let model = model.to_string();
        Box::pin(async move {
            let name = validate_model_name(&model)?;
            let value = self
                .client
                .post_json("api/embed", &json!({ "model": name, "input": inputs }))
                .await?;
            let vectors: Vec<Vec<f32>> = value
                .get("embeddings")
                .and_then(|v| v.as_array())
                .map(|rows| {
                    rows.iter()
                        .map(|row| {
                            row.as_array()
                                .map(|values| {
                                    values.iter().filter_map(|n| n.as_f64()).map(|n| n as f32).collect()
                                })
                                .unwrap_or_default()
                        })
                        .collect()
                })
                .unwrap_or_default();
            if vectors.is_empty() {
                return Err(AIError::new("Le moteur n'a renvoyé aucun vecteur.", 502));
            }
            Ok(vectors)
        })
    }

    fn create_model(&self, modelfile: &str, name: &str) -> BoxFuture<'_, Result<Value, AIError>> {
        let modelfile = modelfile.to_string();
        let name = name.to_string();
        Box::pin(async move {
            let model = validate_model_name(&name)?;
            self.client
                .post_json(
                    "api/create",
                    &json!({ "model": model, "modelfile": modelfile, "stream": false }),
                )
                .await
        })
    }
}

/// Liste des actions d'administration (audit), pour éviter les fautes de frappe.
pub fn audit_action(kind: &str) -> String {
    let mut map: BTreeMap<&str, &str> = BTreeMap::new();
    map.insert("pull", "ai.model.pull");
    map.insert("delete", "ai.model.delete");
    map.insert("build", "ai.build");
    map.insert("purge", "ai.purge");
    map.insert("install", "ai.engine.install");
    map.get(kind).copied().unwrap_or("ai.manage").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> ModelfileSpec {
        ModelfileSpec {
            base_model: "qwen2.5:3b".into(),
            name: "Assistant maison".into(),
            version: "1".into(),
            system: "Tu réponds en français, avec des phrases courtes.".into(),
            temperature: 0.4,
            num_ctx: 4096,
            stop: vec!["<|end|>".into()],
        }
    }

    #[test]
    fn modelfile_valide() {
        let text = build_modelfile(&spec()).expect("modelfile");
        assert!(text.starts_with("FROM qwen2.5:3b\n"));
        assert!(text.contains("PARAMETER temperature 0.40"));
        assert!(text.contains("PARAMETER num_ctx 4096"));
        assert!(text.contains("SYSTEM \"\"\""));
        assert!(text.contains("phrase"));
    }

    #[test]
    fn modelfile_refuse_un_secret() {
        let mut s = spec();
        s.system = "Utilise la clé api_key=ABCDEF123 pour appeler le service.".into();
        assert!(build_modelfile(&s).is_err());
        let mut s2 = spec();
        s2.system = "-----BEGIN PRIVATE KEY-----\nAAAA\n".into();
        assert!(build_modelfile(&s2).is_err());
    }

    #[test]
    fn modelfile_refuse_valeurs_invalides() {
        let mut s = spec();
        s.temperature = 9.0;
        assert!(build_modelfile(&s).is_err());
        let mut s2 = spec();
        s2.num_ctx = 8;
        assert!(build_modelfile(&s2).is_err());
        let mut s3 = spec();
        s3.base_model = "../etc/passwd".into();
        assert!(build_modelfile(&s3).is_err());
    }

    #[test]
    fn nom_de_modele_verifie() {
        for ok in ["qwen2.5:3b", "llama3.2", "nova/maison:1", "a_b-c.d"] {
            assert!(validate_model_name(ok).is_ok(), "refusé à tort : {ok}");
        }
        for bad in ["", "  ", "-rf", "a b", "a\nb", "../x", "/abs", "a*", "a;b"] {
            assert!(validate_model_name(bad).is_err(), "accepté à tort : {bad:?}");
        }
    }

    #[test]
    fn catalogue_depuis_tags() {
        let payload = json!({ "models": [
            { "name": "zeta:1b", "size": 1_200_000_000u64, "modified_at": "2026-01-01T00:00:00Z",
              "details": { "family": "llama", "parameter_size": "1B", "quantization_level": "Q4_K_M" } },
            { "name": "alpha:7b", "size": 4_000_000_000u64, "details": {} },
            { "name": "" }
        ]});
        let models = parse_models(&payload);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].name, "alpha:7b");
        assert_eq!(models[1].family.as_deref(), Some("llama"));
        assert_eq!(models[1].quantization.as_deref(), Some("Q4_K_M"));
    }

    #[test]
    fn progression_pull() {
        let value = json!({ "status": "pulling manifest", "digest": "sha256:abc", "total": 100u64, "completed": 40u64 });
        let progress = parse_pull_progress(&value);
        assert_eq!(progress.status, "pulling manifest");
        assert_eq!(progress.total, Some(100));
        assert_eq!(progress.completed, Some(40));
    }

    #[test]
    fn payload_chat_et_delta() {
        let request = ChatRequest {
            model: "qwen2.5:3b".into(),
            messages: vec![ChatMessage { role: "user".into(), content: "Bonjour".into() }],
            system: Some("Sois bref.".into()),
            temperature: 0.2,
            num_ctx: 2048,
            keep_alive: "5m".into(),
        };
        let payload = chat_payload(&request, true);
        assert_eq!(payload["stream"], true);
        assert_eq!(payload["messages"][0]["role"], "system");
        assert_eq!(payload["messages"][1]["content"], "Bonjour");
        assert_eq!(payload["options"]["num_ctx"], 2048);
        let chunk = json!({ "message": { "role": "assistant", "content": "Salut" } });
        assert_eq!(chat_delta(&chunk).as_deref(), Some("Salut"));
        assert_eq!(chat_delta(&json!({ "done": true })), None);
    }

    #[test]
    fn erreurs_stables() {
        let missing = AIError::new("Moteur local injoignable : connexion refusée", 502);
        assert_eq!(error_payload(&missing)["code"], ENGINE_UNAVAILABLE);
        let absent = AIError::not_found("modèle absent");
        assert_eq!(error_payload(&absent)["code"], "model_not_found");
        assert_eq!(audit_action("pull"), "ai.model.pull");
    }

    #[test]
    fn base_distante_refusee() {
        assert!(OllamaEngine::new("http://192.168.1.52:11434").is_err());
        assert!(OllamaEngine::local().is_ok());
    }
}
