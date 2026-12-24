//! Masquage des secrets dans les journaux et sorties affichées.
use regex::Regex;
use std::sync::LazyLock;

pub const REDACTED: &str = "[MASQUÉ]";

static SENSITIVE_KV: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)\b(password|passwd|pwd|token|secret|client[_-]?secret|api[_-]?key|access[_-]?key|private[_-]?key|rcon\.password|rcon_password|auth[_-]?token|playit[_-]?(?:secret|key|token))\b(\s*[=:]\s*)("[^"]*"|'[^']*'|\[[A-ZÀ-Ý ]+\]|[^\s,;\[\]]+)"#,
    )
    .unwrap()
});
static AUTH_HEADER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]{8,}").unwrap());
static DISCORD_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(mfa\.[A-Za-z0-9_-]{20,}|[A-Za-z0-9_-]{23,30}\.[A-Za-z0-9_-]{6,10}\.[A-Za-z0-9_-]{27,45})").unwrap()
});
static JWT_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\b").unwrap());
static HEX_KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[a-fA-F0-9]{40,}\b").unwrap());
static SK_KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bsk-[A-Za-z0-9_-]{16,}\b").unwrap());

/// Remplace les secrets connus ou reconnaissables par un marqueur.
pub fn redact_secrets(text: &str, extra_secrets: &[String]) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut result = SENSITIVE_KV
        .replace_all(text, |caps: &regex::Captures<'_>| format!("{}{}{}", &caps[1], &caps[2], REDACTED))
        .to_string();
    result = AUTH_HEADER
        .replace_all(&result, |caps: &regex::Captures<'_>| format!("{} {}", &caps[1], REDACTED))
        .to_string();
    result = DISCORD_TOKEN.replace_all(&result, "[JETON MASQUÉ]").to_string();
    result = JWT_TOKEN.replace_all(&result, "[JETON MASQUÉ]").to_string();
    result = HEX_KEY.replace_all(&result, "[CLÉ MASQUÉE]").to_string();
    result = SK_KEY.replace_all(&result, "[CLÉ MASQUÉE]").to_string();
    for secret in extra_secrets {
        if secret.chars().count() >= 6 {
            result = result.replace(secret.as_str(), REDACTED);
        }
    }
    result
}
