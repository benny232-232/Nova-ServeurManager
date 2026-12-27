//! Historique des conversations NOVA AI locale (SQLite, par utilisateur).
//!
//! Les tables sont créées à la première utilisation : le schéma de `db.rs`
//! n'est pas modifié. Toutes les requêtes sont préparées et paramétrées.
#![allow(dead_code)]

use crate::db::{now_db, Db};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};

pub const MAX_TITLE: usize = 120;
pub const MAX_CONTENT: usize = 200_000;
pub const MAX_MESSAGES_PER_CONVERSATION: i64 = 2000;
const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS ai_conversations (
    id TEXT NOT NULL PRIMARY KEY,
    user_id INTEGER NOT NULL,
    username VARCHAR(64) NOT NULL,
    title VARCHAR(120) NOT NULL,
    model VARCHAR(120) NOT NULL,
    system_prompt TEXT NOT NULL DEFAULT '',
    temperature REAL NOT NULL DEFAULT 0.7,
    num_ctx INTEGER NOT NULL DEFAULT 4096,
    created_at DATETIME NOT NULL,
    updated_at DATETIME NOT NULL,
    FOREIGN KEY(user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS ix_ai_conversations_user ON ai_conversations (user_id, updated_at);

CREATE TABLE IF NOT EXISTS ai_messages (
    id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    conversation_id TEXT NOT NULL,
    role VARCHAR(16) NOT NULL,
    content TEXT NOT NULL,
    model VARCHAR(120),
    created_at DATETIME NOT NULL,
    FOREIGN KEY(conversation_id) REFERENCES ai_conversations (id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS ix_ai_messages_conversation ON ai_messages (conversation_id, id);

CREATE TABLE IF NOT EXISTS ai_assistants (
    id TEXT NOT NULL PRIMARY KEY,
    user_id INTEGER NOT NULL,
    name VARCHAR(80) NOT NULL,
    base_model VARCHAR(120) NOT NULL,
    system_prompt TEXT NOT NULL DEFAULT '',
    temperature REAL NOT NULL DEFAULT 0.7,
    top_p REAL NOT NULL DEFAULT 0.9,
    num_ctx INTEGER NOT NULL DEFAULT 4096,
    ollama_name VARCHAR(160),
    version INTEGER NOT NULL DEFAULT 1,
    last_error TEXT,
    created_at DATETIME NOT NULL,
    updated_at DATETIME NOT NULL,
    FOREIGN KEY(user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS ix_ai_assistants_user ON ai_assistants (user_id, updated_at);

CREATE TABLE IF NOT EXISTS ai_assistant_versions (
    id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    assistant_id TEXT NOT NULL,
    version INTEGER NOT NULL,
    base_model VARCHAR(120) NOT NULL,
    system_prompt TEXT NOT NULL,
    temperature REAL NOT NULL,
    top_p REAL NOT NULL,
    num_ctx INTEGER NOT NULL,
    created_at DATETIME NOT NULL,
    FOREIGN KEY(assistant_id) REFERENCES ai_assistants (id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX IF NOT EXISTS ux_ai_assistant_versions ON ai_assistant_versions (assistant_id, version);

CREATE TABLE IF NOT EXISTS ai_knowledge (
    id TEXT NOT NULL PRIMARY KEY,
    user_id INTEGER NOT NULL,
    name VARCHAR(200) NOT NULL,
    path TEXT NOT NULL,
    size_bytes INTEGER NOT NULL DEFAULT 0,
    chunks INTEGER NOT NULL DEFAULT 0,
    added_at DATETIME NOT NULL,
    skipped_reason TEXT
);
CREATE INDEX IF NOT EXISTS ix_ai_knowledge_user ON ai_knowledge (user_id, added_at);

CREATE TABLE IF NOT EXISTS ai_knowledge_chunks (
    id INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    document_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    text TEXT NOT NULL,
    vector BLOB,
    FOREIGN KEY(document_id) REFERENCES ai_knowledge (id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS ix_ai_knowledge_chunks_doc ON ai_knowledge_chunks (document_id, position);
"#;

#[derive(Debug, Clone, Serialize)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub model: String,
    pub system_prompt: String,
    pub temperature: f32,
    pub num_ctx: u32,
    pub created_at: String,
    pub updated_at: String,
    pub message_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct StoredMessage {
    pub id: i64,
    pub role: String,
    pub content: String,
    pub model: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct NewConversation<'a> {
    pub user_id: i64,
    pub username: &'a str,
    pub title: &'a str,
    pub model: &'a str,
    pub system_prompt: &'a str,
    pub temperature: f32,
    pub num_ctx: u32,
}

pub fn ensure_schema(db: &Db) -> rusqlite::Result<()> {
    let conn = db.connect()?;
    ensure_schema_conn(&conn)
}

pub fn ensure_schema_conn(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(SCHEMA)
}

fn clean_title(title: &str) -> String {
    let trimmed = title.trim();
    let base = if trimmed.is_empty() { "Nouvelle conversation" } else { trimmed };
    base.chars().take(MAX_TITLE).collect()
}

/// Crée une conversation et renvoie son identifiant.
pub fn create_conversation(db: &Db, new: &NewConversation<'_>) -> rusqlite::Result<String> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_db();
    conn.execute(
        "INSERT INTO ai_conversations (id, user_id, username, title, model, system_prompt, temperature, num_ctx, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![
            id,
            new.user_id,
            new.username,
            clean_title(new.title),
            new.model.trim(),
            new.system_prompt,
            new.temperature as f64,
            new.num_ctx as i64,
            now
        ],
    )?;
    Ok(id)
}

/// Liste les conversations d'un utilisateur, la plus récente d'abord.
pub fn list_conversations(db: &Db, user_id: i64, limit: i64) -> rusqlite::Result<Vec<Conversation>> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    let mut stmt = conn.prepare(
        "SELECT c.id, c.title, c.model, c.system_prompt, c.temperature, c.num_ctx, c.created_at, c.updated_at,
                (SELECT COUNT(*) FROM ai_messages m WHERE m.conversation_id = c.id)
         FROM ai_conversations c
         WHERE c.user_id = ?1
         ORDER BY c.updated_at DESC
         LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![user_id, limit.clamp(1, 500)], |row| {
        Ok(Conversation {
            id: row.get(0)?,
            title: row.get(1)?,
            model: row.get(2)?,
            system_prompt: row.get(3)?,
            temperature: row.get::<_, f64>(4)? as f32,
            num_ctx: row.get::<_, i64>(5)? as u32,
            created_at: row.get(6)?,
            updated_at: row.get(7)?,
            message_count: row.get(8)?,
        })
    })?;
    rows.collect()
}

/// Vrai si la conversation appartient bien à l'utilisateur.
pub fn owns_conversation(db: &Db, user_id: i64, conversation_id: &str) -> rusqlite::Result<bool> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    let found: Option<i64> = conn
        .query_row(
            "SELECT user_id FROM ai_conversations WHERE id = ?1",
            params![conversation_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found == Some(user_id))
}

/// Ajoute un message ; refuse au-delà de la limite par conversation.
pub fn append_message(
    db: &Db,
    user_id: i64,
    conversation_id: &str,
    role: &str,
    content: &str,
    model: Option<&str>,
) -> rusqlite::Result<Option<i64>> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    if !owns_conversation(db, user_id, conversation_id)? {
        return Ok(None);
    }
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM ai_messages WHERE conversation_id = ?1",
        params![conversation_id],
        |row| row.get(0),
    )?;
    if count >= MAX_MESSAGES_PER_CONVERSATION {
        return Ok(None);
    }
    let content: String = content.chars().take(MAX_CONTENT).collect();
    let now = now_db();
    conn.execute(
        "INSERT INTO ai_messages (conversation_id, role, content, model, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![conversation_id, role, content, model, now],
    )?;
    conn.execute(
        "UPDATE ai_conversations SET updated_at = ?2 WHERE id = ?1",
        params![conversation_id, now],
    )?;
    Ok(Some(conn.last_insert_rowid()))
}

/// Messages d'une conversation appartenant à l'utilisateur.
pub fn list_messages(
    db: &Db,
    user_id: i64,
    conversation_id: &str,
    limit: i64,
) -> rusqlite::Result<Option<Vec<StoredMessage>>> {
    ensure_schema(db)?;
    if !owns_conversation(db, user_id, conversation_id)? {
        return Ok(None);
    }
    let conn = db.connect()?;
    let mut stmt = conn.prepare(
        "SELECT id, role, content, model, created_at FROM ai_messages
         WHERE conversation_id = ?1 ORDER BY id ASC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![conversation_id, limit.clamp(1, 2000)], |row| {
        Ok(StoredMessage {
            id: row.get(0)?,
            role: row.get(1)?,
            content: row.get(2)?,
            model: row.get(3)?,
            created_at: row.get(4)?,
        })
    })?;
    Ok(Some(rows.collect::<rusqlite::Result<Vec<_>>>()?))
}

/// Supprime une conversation (et ses messages) de l'utilisateur.
pub fn delete_conversation(db: &Db, user_id: i64, conversation_id: &str) -> rusqlite::Result<bool> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    conn.execute("DELETE FROM ai_messages WHERE conversation_id = ?1", params![conversation_id])?;
    let removed = conn.execute(
        "DELETE FROM ai_conversations WHERE id = ?1 AND user_id = ?2",
        params![conversation_id, user_id],
    )?;
    Ok(removed > 0)
}

/// Efface tout l'historique d'un utilisateur.
pub fn purge_user(db: &Db, user_id: i64) -> rusqlite::Result<usize> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    conn.execute(
        "DELETE FROM ai_messages WHERE conversation_id IN (SELECT id FROM ai_conversations WHERE user_id = ?1)",
        params![user_id],
    )?;
    conn.execute("DELETE FROM ai_conversations WHERE user_id = ?1", params![user_id])
}

/// Efface tout l'historique de tous les utilisateurs (administrateur).
pub fn purge_all(db: &Db) -> rusqlite::Result<usize> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    conn.execute("DELETE FROM ai_messages", [])?;
    conn.execute("DELETE FROM ai_conversations", [])
}

/// Résumé lisible pour une réponse d'API.
pub fn conversation_json(conversation: &Conversation) -> Value {
    json!({
        "id": conversation.id,
        "title": conversation.title,
        "model": conversation.model,
        "system_prompt": conversation.system_prompt,
        "temperature": conversation.temperature,
        "num_ctx": conversation.num_ctx,
        "created_at": conversation.created_at,
        "updated_at": conversation.updated_at,
        "message_count": conversation.message_count,
    })
}

/// Motifs de noms refusés pour la base de connaissances (mêmes règles que
/// `backend/app/ai/secrets_exclusion.py`).
pub const DENIED_SUFFIXES: &[&str] = &[
    ".env",
    ".pem",
    ".key",
    ".p12",
    ".pfx",
    ".p8",
    ".jks",
    ".sqlite",
    ".sqlite3",
    ".db",
    ".kdbx",
    ".htpasswd",
];

pub const DENIED_BASENAMES: &[&str] = &[
    ".env",
    ".netrc",
    ".pgpass",
    "auth.json",
    "credentials.json",
    "secrets.json",
    "tokens.json",
    "token.json",
    "id_rsa",
    "id_ed25519",
    "shadow",
    ".htaccess",
];

pub const DENIED_DIRS: &[&str] = &[
    ".git",
    ".svn",
    ".hg",
    "node_modules",
    "__pycache__",
    ".venv",
    "venv",
    ".history",
    ".cache",
];

pub const DENIED_NAME_TOKENS: &[&str] = &[
    "secret",
    "credential",
    "token",
    "password",
    "passwd",
    "apikey",
    "api-key",
];

/// Marqueurs de contenu refusés : une clé privée n'entre jamais dans l'index.
pub const DENIED_CONTENT_MARKERS: &[&str] = &[
    "-----begin private key-----",
    "-----begin rsa private key-----",
    "-----begin dsa private key-----",
    "-----begin ec private key-----",
    "-----begin openssh private key-----",
    "-----begin pgp private key block-----",
    "-----begin encrypted private key-----",
    "aws_secret_access_key",
];

/// Raison de refuser un nom de fichier, ou `None` s'il est accepté.
pub fn name_exclusion_reason(path: &str) -> Option<String> {
    let normalized = path.replace('\\', "/");
    let lower = normalized.to_lowercase();
    let parts: Vec<&str> = lower.split('/').filter(|p| !p.is_empty()).collect();
    for directory in parts.iter().take(parts.len().saturating_sub(1)) {
        if DENIED_DIRS.contains(directory) {
            return Some(format!("dossier exclu « {directory} »"));
        }
    }
    let name = parts.last().copied().unwrap_or("");
    if DENIED_BASENAMES.contains(&name) {
        return Some("nom de fichier réservé aux secrets".to_string());
    }
    if name.starts_with(".env") {
        return Some("fichier d'environnement".to_string());
    }
    for suffix in DENIED_SUFFIXES {
        if name.ends_with(suffix) {
            return Some(format!("suffixe exclu « {suffix} »"));
        }
    }
    for token in DENIED_NAME_TOKENS {
        if name.contains(token) {
            return Some(format!("nom contenant « {token} »"));
        }
    }
    None
}

/// Raison de refuser un contenu déjà lu, ou `None` s'il est accepté.
pub fn content_exclusion_reason(text: &str) -> Option<String> {
    let lower = text.chars().take(256 * 1024).collect::<String>().to_lowercase();
    for marker in DENIED_CONTENT_MARKERS {
        if lower.contains(marker) {
            return Some("clé privée ou secret détecté dans le contenu".to_string());
        }
    }
    if crate::ai::engine::contains_secret(&lower) {
        return Some("identifiant ou jeton détecté dans le contenu".to_string());
    }
    None
}

// ---------------------------------------------------------------- Assistants

#[derive(Debug, Clone, Serialize)]
pub struct Assistant {
    pub id: String,
    pub name: String,
    pub base_model: String,
    pub system_prompt: String,
    pub temperature: f32,
    pub top_p: f32,
    pub num_ctx: u32,
    pub ollama_name: Option<String>,
    pub version: i64,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub knowledge_documents: i64,
}

#[derive(Debug, Clone)]
pub struct NewAssistant<'a> {
    pub user_id: i64,
    pub name: &'a str,
    pub base_model: &'a str,
    pub system_prompt: &'a str,
    pub temperature: f32,
    pub top_p: f32,
    pub num_ctx: u32,
}

#[derive(Debug, Clone, Default)]
pub struct AssistantPatch {
    pub name: Option<String>,
    pub system_prompt: Option<String>,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub num_ctx: Option<u32>,
}

fn clean_assistant_name(name: &str) -> String {
    let trimmed = name.trim();
    let base = if trimmed.is_empty() { "Assistant" } else { trimmed };
    base.chars().take(80).collect()
}

fn row_to_assistant(row: &rusqlite::Row<'_>) -> rusqlite::Result<Assistant> {
    Ok(Assistant {
        id: row.get(0)?,
        name: row.get(1)?,
        base_model: row.get(2)?,
        system_prompt: row.get(3)?,
        temperature: row.get::<_, f64>(4)? as f32,
        top_p: row.get::<_, f64>(5)? as f32,
        num_ctx: row.get::<_, i64>(6)? as u32,
        ollama_name: row.get(7)?,
        version: row.get(8)?,
        last_error: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
        knowledge_documents: row.get(12)?,
    })
}

const ASSISTANT_SELECT: &str = "SELECT a.id, a.name, a.base_model, a.system_prompt, a.temperature, a.top_p,
        a.num_ctx, a.ollama_name, a.version, a.last_error, a.created_at, a.updated_at,
        (SELECT COUNT(*) FROM ai_knowledge k WHERE k.user_id = a.user_id)
 FROM ai_assistants a";

/// Crée un assistant personnalisé et enregistre sa version 1.
pub fn create_assistant(db: &Db, new: &NewAssistant<'_>) -> rusqlite::Result<Assistant> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_db();
    conn.execute(
        "INSERT INTO ai_assistants (id, user_id, name, base_model, system_prompt, temperature, top_p, num_ctx, version, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9, ?9)",
        params![
            id,
            new.user_id,
            clean_assistant_name(new.name),
            new.base_model.trim(),
            new.system_prompt,
            new.temperature as f64,
            new.top_p as f64,
            new.num_ctx as i64,
            now
        ],
    )?;
    conn.execute(
        "INSERT INTO ai_assistant_versions (assistant_id, version, base_model, system_prompt, temperature, top_p, num_ctx, created_at)
         VALUES (?1, 1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            new.base_model.trim(),
            new.system_prompt,
            new.temperature as f64,
            new.top_p as f64,
            new.num_ctx as i64,
            now
        ],
    )?;
    get_assistant(db, new.user_id, &id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)
}

/// Liste les assistants d'un utilisateur.
pub fn list_assistants(db: &Db, user_id: i64) -> rusqlite::Result<Vec<Assistant>> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    let sql = format!("{ASSISTANT_SELECT} WHERE a.user_id = ?1 ORDER BY a.updated_at DESC LIMIT 200");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![user_id], |row| row_to_assistant(row))?;
    rows.collect()
}

/// Lit un assistant appartenant à l'utilisateur.
pub fn get_assistant(db: &Db, user_id: i64, assistant_id: &str) -> rusqlite::Result<Option<Assistant>> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    let sql = format!("{ASSISTANT_SELECT} WHERE a.id = ?1 AND a.user_id = ?2");
    let mut stmt = conn.prepare(&sql)?;
    stmt.query_row(params![assistant_id, user_id], |row| row_to_assistant(row))
        .optional()
}

/// Met à jour un assistant (seuls les champs fournis changent).
pub fn update_assistant(
    db: &Db,
    user_id: i64,
    assistant_id: &str,
    patch: &AssistantPatch,
) -> rusqlite::Result<Option<Assistant>> {
    ensure_schema(db)?;
    let Some(current) = get_assistant(db, user_id, assistant_id)? else {
        return Ok(None);
    };
    let name = patch
        .name
        .as_deref()
        .map(clean_assistant_name)
        .unwrap_or_else(|| current.name.clone());
    let system = patch
        .system_prompt
        .as_deref()
        .unwrap_or(current.system_prompt.as_str())
        .to_string();
    let temperature = patch.temperature.unwrap_or(current.temperature);
    let top_p = patch.top_p.unwrap_or(current.top_p);
    let num_ctx = patch.num_ctx.unwrap_or(current.num_ctx);
    let now = now_db();
    let conn = db.connect()?;
    conn.execute(
        "UPDATE ai_assistants SET name = ?3, system_prompt = ?4, temperature = ?5, top_p = ?6, num_ctx = ?7, updated_at = ?8
         WHERE id = ?1 AND user_id = ?2",
        params![
            assistant_id,
            user_id,
            name,
            system,
            temperature as f64,
            top_p as f64,
            num_ctx as i64,
            now
        ],
    )?;
    get_assistant(db, user_id, assistant_id)
}

/// Supprime un assistant et son historique de versions.
pub fn delete_assistant(db: &Db, user_id: i64, assistant_id: &str) -> rusqlite::Result<bool> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    conn.execute(
        "DELETE FROM ai_assistant_versions WHERE assistant_id = ?1",
        params![assistant_id],
    )?;
    let removed = conn.execute(
        "DELETE FROM ai_assistants WHERE id = ?1 AND user_id = ?2",
        params![assistant_id, user_id],
    )?;
    Ok(removed > 0)
}

/// Duplique un assistant (même contenu, version 1, nouveau nom).
pub fn duplicate_assistant(db: &Db, user_id: i64, assistant_id: &str) -> rusqlite::Result<Option<Assistant>> {
    let Some(source) = get_assistant(db, user_id, assistant_id)? else {
        return Ok(None);
    };
    let name = format!("{} (copie)", source.name);
    let created = create_assistant(
        db,
        &NewAssistant {
            user_id,
            name: &name,
            base_model: &source.base_model,
            system_prompt: &source.system_prompt,
            temperature: source.temperature,
            top_p: source.top_p,
            num_ctx: source.num_ctx,
        },
    )?;
    Ok(Some(created))
}

/// Crée une nouvelle version : instantané des réglages courants, numéro + 1.
pub fn bump_assistant_version(db: &Db, user_id: i64, assistant_id: &str) -> rusqlite::Result<Option<Assistant>> {
    let Some(current) = get_assistant(db, user_id, assistant_id)? else {
        return Ok(None);
    };
    let next = current.version + 1;
    let now = now_db();
    let conn = db.connect()?;
    conn.execute(
        "INSERT OR REPLACE INTO ai_assistant_versions (assistant_id, version, base_model, system_prompt, temperature, top_p, num_ctx, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            assistant_id,
            next,
            current.base_model,
            current.system_prompt,
            current.temperature as f64,
            current.top_p as f64,
            current.num_ctx as i64,
            now
        ],
    )?;
    conn.execute(
        "UPDATE ai_assistants SET version = ?3, updated_at = ?4 WHERE id = ?1 AND user_id = ?2",
        params![assistant_id, user_id, next, now],
    )?;
    get_assistant(db, user_id, assistant_id)
}

/// Enregistre l'état de création du modèle Ollama (nom réel ou erreur).
pub fn set_assistant_model(
    db: &Db,
    user_id: i64,
    assistant_id: &str,
    ollama_name: Option<&str>,
    error: Option<&str>,
) -> rusqlite::Result<()> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    conn.execute(
        "UPDATE ai_assistants SET ollama_name = COALESCE(?3, ollama_name), last_error = ?4, updated_at = ?5
         WHERE id = ?1 AND user_id = ?2",
        params![assistant_id, user_id, ollama_name, error, now_db()],
    )?;
    Ok(())
}

/// Résumé lisible pour une réponse d'API (contrat de l'interface web).
pub fn assistant_json(assistant: &Assistant) -> Value {
    json!({
        "id": assistant.id,
        "name": assistant.name,
        "base_model": assistant.base_model,
        "system_prompt": assistant.system_prompt,
        "temperature": assistant.temperature,
        "top_p": assistant.top_p,
        "context": assistant.num_ctx,
        "knowledge_documents": assistant.knowledge_documents,
        "version": assistant.version,
        "ollama_name": assistant.ollama_name,
        "created_at": assistant.created_at,
        "updated_at": assistant.updated_at,
        "last_error": assistant.last_error,
    })
}

// ---------------------------------------------------------------- Connaissances

#[derive(Debug, Clone, Serialize)]
pub struct KnowledgeDoc {
    pub id: String,
    pub name: String,
    pub path: String,
    pub size_bytes: i64,
    pub chunks: i64,
    pub added_at: String,
    pub skipped_reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub document: String,
    pub path: String,
    pub chunk: i64,
    pub score: f32,
    pub text: String,
}

fn row_to_doc(row: &rusqlite::Row<'_>) -> rusqlite::Result<KnowledgeDoc> {
    Ok(KnowledgeDoc {
        id: row.get(0)?,
        name: row.get(1)?,
        path: row.get(2)?,
        size_bytes: row.get(3)?,
        chunks: row.get(4)?,
        added_at: row.get(5)?,
        skipped_reason: row.get(6)?,
    })
}

/// Ajoute un document à l'index et renvoie son identifiant.
pub fn add_knowledge_document(
    db: &Db,
    user_id: i64,
    name: &str,
    path: &str,
    size_bytes: i64,
    chunks: i64,
    skipped_reason: Option<&str>,
) -> rusqlite::Result<String> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    let id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO ai_knowledge (id, user_id, name, path, size_bytes, chunks, added_at, skipped_reason)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            id,
            user_id,
            name.chars().take(200).collect::<String>(),
            path,
            size_bytes,
            chunks,
            now_db(),
            skipped_reason
        ],
    )?;
    Ok(id)
}

/// Enregistre les morceaux et leurs vecteurs.
pub fn add_knowledge_chunks(db: &Db, document_id: &str, chunks: &[(String, Vec<f32>)]) -> rusqlite::Result<()> {
    ensure_schema(db)?;
    let mut conn = db.connect()?;
    let tx = conn.transaction()?;
    for (position, (text, vector)) in chunks.iter().enumerate() {
        let blob = encode_vector(vector);
        tx.execute(
            "INSERT INTO ai_knowledge_chunks (document_id, position, text, vector) VALUES (?1, ?2, ?3, ?4)",
            params![document_id, position as i64, text, blob],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Liste tous les documents indexés.
pub fn list_knowledge(db: &Db) -> rusqlite::Result<Vec<KnowledgeDoc>> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    let mut stmt = conn.prepare(
        "SELECT id, name, path, size_bytes, chunks, added_at, skipped_reason FROM ai_knowledge ORDER BY added_at DESC LIMIT 500",
    )?;
    let rows = stmt.query_map([], |row| row_to_doc(row))?;
    rows.collect()
}

/// Lit un document de l'index.
pub fn get_knowledge(db: &Db, document_id: &str) -> rusqlite::Result<Option<KnowledgeDoc>> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    let mut stmt = conn.prepare(
        "SELECT id, name, path, size_bytes, chunks, added_at, skipped_reason FROM ai_knowledge WHERE id = ?1",
    )?;
    stmt.query_row(params![document_id], |row| row_to_doc(row)).optional()
}

/// Supprime un document et ses morceaux.
pub fn delete_knowledge(db: &Db, document_id: &str) -> rusqlite::Result<bool> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    conn.execute(
        "DELETE FROM ai_knowledge_chunks WHERE document_id = ?1",
        params![document_id],
    )?;
    let removed = conn.execute("DELETE FROM ai_knowledge WHERE id = ?1", params![document_id])?;
    Ok(removed > 0)
}

/// Efface tout l'index (administrateur).
pub fn purge_knowledge(db: &Db) -> rusqlite::Result<usize> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    conn.execute("DELETE FROM ai_knowledge_chunks", [])?;
    conn.execute("DELETE FROM ai_knowledge", [])
}

fn encode_vector(vector: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vector.len() * 4);
    for value in vector {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

fn decode_vector(blob: &[u8]) -> Vec<f32> {
    blob.chunks_exact(4)
        .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        .collect()
}

/// Similarité cosinus entre deux vecteurs (0 si l'un est vide).
pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0f32;
    let mut na = 0.0f32;
    let mut nb = 0.0f32;
    for (x, y) in a.iter().zip(b.iter()) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na <= f32::EPSILON || nb <= f32::EPSILON {
        return 0.0;
    }
    dot / (na.sqrt() * nb.sqrt())
}

/// Recherche les morceaux les plus proches du vecteur de requête.
pub fn search_knowledge(
    db: &Db,
    query: &[f32],
    limit: i64,
    min_score: f32,
) -> rusqlite::Result<Vec<SearchHit>> {
    ensure_schema(db)?;
    let conn = db.connect()?;
    let mut stmt = conn.prepare(
        "SELECT k.name, k.path, c.position, c.vector, c.text
         FROM ai_knowledge_chunks c JOIN ai_knowledge k ON k.id = c.document_id",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, Vec<u8>>(3)?,
            row.get::<_, String>(4)?,
        ))
    })?;
    let mut hits: Vec<SearchHit> = Vec::new();
    for row in rows {
        let (name, path, chunk, blob, text) = row?;
        let vector = decode_vector(&blob);
        let score = cosine(query, &vector);
        if score >= min_score {
            hits.push(SearchHit { document: name, path, chunk, score, text });
        }
    }
    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    hits.truncate(limit.clamp(1, 20) as usize);
    Ok(hits)
}

/// Résumé lisible d'un document.
pub fn knowledge_json(doc: &KnowledgeDoc) -> Value {
    json!({
        "id": doc.id,
        "name": doc.name,
        "path": doc.path,
        "size_bytes": doc.size_bytes,
        "chunks": doc.chunks,
        "added_at": doc.added_at,
        "skipped_reason": doc.skipped_reason,
    })
}

/// Liste des motifs exclus, affichée par l'interface.
pub fn excluded_patterns() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in DENIED_SUFFIXES {
        out.push(format!("*{value}"));
    }
    for value in DENIED_BASENAMES {
        out.push((*value).to_string());
    }
    for value in DENIED_DIRS {
        out.push(format!("{value}/"));
    }
    for value in DENIED_NAME_TOKENS {
        out.push(format!("*{value}*"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> (Db, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!("nova-ai-test-{}.sqlite", uuid::Uuid::new_v4()));
        let db = Db::new(path.clone());
        // Les clés étrangères sont actives : la table `users` doit exister,
        // comme dans le schéma de production (db.rs).
        db.connect()
            .expect("db")
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS users (id INTEGER PRIMARY KEY);\nINSERT OR IGNORE INTO users (id) VALUES (1), (2), (3), (7);",
            )
            .expect("table users");
        (db, path)
    }

    fn create(db: &Db, user_id: i64, title: &str) -> String {
        create_conversation(
            db,
            &NewConversation {
                user_id,
                username: "tester",
                title,
                model: "qwen2.5:3b",
                system_prompt: "Réponds court.",
                temperature: 0.5,
                num_ctx: 2048,
            },
        )
        .expect("conversation")
    }

    #[test]
    fn cree_et_liste_par_utilisateur() {
        let (db, path) = temp_db();
        let first = create(&db, 1, "Première");
        let _second = create(&db, 2, "Autre compte");
        let list = list_conversations(&db, 1, 50).expect("liste");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, first);
        assert_eq!(list[0].title, "Première");
        assert!(owns_conversation(&db, 1, &first).expect("owns"));
        assert!(!owns_conversation(&db, 2, &first).expect("owns"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn titre_vide_remplace() {
        let (db, path) = temp_db();
        let id = create(&db, 1, "   ");
        let list = list_conversations(&db, 1, 10).expect("liste");
        assert_eq!(list[0].id, id);
        assert_eq!(list[0].title, "Nouvelle conversation");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn messages_et_compteur() {
        let (db, path) = temp_db();
        let id = create(&db, 7, "Test");
        append_message(&db, 7, &id, "user", "Bonjour", None).expect("user");
        append_message(&db, 7, &id, "assistant", "Salut", Some("qwen2.5:3b")).expect("assistant");
        let messages = list_messages(&db, 7, &id, 100).expect("liste").expect("appartient");
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, "user");
        assert_eq!(messages[1].model.as_deref(), Some("qwen2.5:3b"));
        let list = list_conversations(&db, 7, 10).expect("liste");
        assert_eq!(list[0].message_count, 2);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn refuse_un_message_sur_la_conversation_d_un_autre() {
        let (db, path) = temp_db();
        let id = create(&db, 1, "Privée");
        let inserted = append_message(&db, 2, &id, "user", "intrusion", None).expect("appel");
        assert!(inserted.is_none());
        assert!(list_messages(&db, 2, &id, 10).expect("appel").is_none());
        assert!(delete_conversation(&db, 2, &id).expect("appel") == false);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn suppression_et_purge() {
        let (db, path) = temp_db();
        let a = create(&db, 1, "A");
        let b = create(&db, 2, "B");
        append_message(&db, 1, &a, "user", "x", None).expect("message");
        assert!(delete_conversation(&db, 1, &a).expect("supprime"));
        let remaining = list_conversations(&db, 1, 10).expect("liste");
        assert!(remaining.is_empty());
        append_message(&db, 2, &b, "user", "y", None).expect("message");
        let removed = purge_user(&db, 2).expect("purge");
        assert_eq!(removed, 1);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn purge_totale() {
        let (db, path) = temp_db();
        let a = create(&db, 1, "A");
        let b = create(&db, 2, "B");
        append_message(&db, 1, &a, "user", "x", None).expect("message");
        append_message(&db, 2, &b, "user", "y", None).expect("message");
        purge_all(&db).expect("purge");
        assert!(list_conversations(&db, 1, 10).expect("liste").is_empty());
        assert!(list_conversations(&db, 2, 10).expect("liste").is_empty());
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests_local_extra {
    use super::*;

    fn temp_db() -> (Db, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!("nova-ai-extra-{}.sqlite", uuid::Uuid::new_v4()));
        let db = Db::new(path.clone());
        // Les clés étrangères sont actives : la table `users` doit exister,
        // comme dans le schéma de production (db.rs).
        db.connect()
            .expect("db")
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS users (id INTEGER PRIMARY KEY);\nINSERT OR IGNORE INTO users (id) VALUES (1), (2), (3), (7);",
            )
            .expect("table users");
        (db, path)
    }

    fn assistant(db: &Db, user_id: i64, name: &str) -> Assistant {
        create_assistant(
            db,
            &NewAssistant {
                user_id,
                name,
                base_model: "qwen2.5:3b",
                system_prompt: "Réponds court.",
                temperature: 0.5,
                top_p: 0.9,
                num_ctx: 4096,
            },
        )
        .expect("assistant")
    }

    #[test]
    fn assistant_cree_versionne_et_duplique() {
        let (db, path) = temp_db();
        let created = assistant(&db, 1, "Assistant maison");
        assert_eq!(created.version, 1);
        assert!(get_assistant(&db, 2, &created.id).expect("lecture").is_none());
        let bumped = bump_assistant_version(&db, 1, &created.id).expect("version").expect("present");
        assert_eq!(bumped.version, 2);
        let copy = duplicate_assistant(&db, 1, &created.id).expect("copie").expect("present");
        assert_ne!(copy.id, created.id);
        assert_eq!(list_assistants(&db, 1).expect("liste").len(), 2);
        assert!(delete_assistant(&db, 1, &copy.id).expect("suppression"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn assistant_modifie_seulement_les_champs_fournis() {
        let (db, path) = temp_db();
        let created = assistant(&db, 3, "Base");
        let patched = update_assistant(
            &db,
            3,
            &created.id,
            &AssistantPatch { name: Some("Nouveau nom".into()), ..Default::default() },
        )
        .expect("maj")
        .expect("present");
        assert_eq!(patched.name, "Nouveau nom");
        assert_eq!(patched.system_prompt, "Réponds court.");
        assert!(update_assistant(&db, 3, &created.id, &AssistantPatch {
            temperature: Some(3.5),
            ..Default::default()
        })
        .is_ok());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn exclusions_par_nom() {
        assert!(name_exclusion_reason("/home/x/.env").is_some());
        assert!(name_exclusion_reason("/home/x/.env.local").is_some());
        assert!(name_exclusion_reason("/home/x/cle.pem").is_some());
        assert!(name_exclusion_reason("/home/x/tokens.json").is_some());
        assert!(name_exclusion_reason("/home/x/node_modules/a.txt").is_some());
        assert!(name_exclusion_reason("/home/x/mon_secret.md").is_some());
        assert!(name_exclusion_reason("/home/x/notes.md").is_none());
    }

    #[test]
    fn exclusions_par_contenu() {
        assert!(content_exclusion_reason("-----BEGIN RSA PRIVATE KEY-----\nabc").is_some());
        assert!(content_exclusion_reason("api_key=0123456789abcdef").is_some());
        assert!(content_exclusion_reason("Un texte inoffensif sur le serveur.").is_none());
    }

    #[test]
    fn similarite_et_recherche() {
        let (db, path) = temp_db();
        let id = add_knowledge_document(&db, 1, "notes.md", "/srv/notes.md", 12, 2, None).expect("doc");
        add_knowledge_chunks(
            &db,
            &id,
            &[
                ("Le serveur Fedora tourne sur le port 8443.".to_string(), vec![1.0, 0.0, 0.0]),
                ("Minecraft est arrêté le lundi.".to_string(), vec![0.0, 1.0, 0.0]),
            ],
        )
        .expect("morceaux");
        let hits = search_knowledge(&db, &[0.9, 0.1, 0.0], 3, 0.3).expect("recherche");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].document, "notes.md");
        assert_eq!(hits[0].chunk, 0);
        assert!(cosine(&[1.0, 0.0], &[0.0, 1.0]).abs() < 0.001);
        assert_eq!(list_knowledge(&db).expect("liste").len(), 1);
        assert!(delete_knowledge(&db, &id).expect("suppression"));
        assert!(search_knowledge(&db, &[1.0, 0.0, 0.0], 3, 0.0).expect("recherche").is_empty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn purge_index_et_motifs() {
        let (db, path) = temp_db();
        add_knowledge_document(&db, 1, "a.md", "/srv/a.md", 1, 0, None).expect("doc");
        add_knowledge_document(&db, 1, "b.md", "/srv/b.md", 1, 0, None).expect("doc");
        assert_eq!(purge_knowledge(&db).expect("purge"), 2);
        assert!(list_knowledge(&db).expect("liste").is_empty());
        assert!(excluded_patterns().iter().any(|p| p == "*.pem"));
        let _ = std::fs::remove_file(path);
    }
}
