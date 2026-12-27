//! Client HTTP du moteur de langage local (Ollama).
//!
//! Le moteur n'écoute que sur la boucle locale. Ce module refuse donc toute URL
//! dont l'hôte n'est pas une adresse de boucle locale (`127.0.0.0/8` ou `::1`),
//! ignore les proxys de l'environnement et ne suit aucune redirection : une
//! réponse du moteur ne peut pas renvoyer le backend vers un autre hôte.
//!
//! Ce fichier ne livre que la base (validation d'URL + client NDJSON en
//! streaming). Les routes `/api/ai/*` de la phase 3 s'appuieront dessus.
#![allow(dead_code)]

use crate::ai::errors::AIError;
use bytes::Bytes;
use futures_util::stream::BoxStream;
use futures_util::{StreamExt};
use serde_json::Value;
use std::time::Duration;

/// Adresse par défaut du moteur local.
pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:11434";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_ERROR_DETAIL: usize = 300;

fn invalid(detail: impl Into<String>) -> AIError {
    AIError::new(detail, 400)
}

fn upstream(err: reqwest::Error) -> AIError {
    AIError::new(format!("Moteur local injoignable : {err}"), 502)
}

fn truncate(text: &str, max: usize) -> String {
    let clean = text.trim();
    if clean.chars().count() <= max {
        return clean.to_string();
    }
    let mut out: String = clean.chars().take(max).collect();
    out.push('…');
    out
}

/// Vérifie qu'une URL de base pointe vers la boucle locale.
///
/// Seules les adresses IP de boucle locale sont acceptées : pas de nom
/// (`localhost` compris), donc aucune résolution DNS ni changement d'hôte
/// possible. Ni identifiants, ni requête, ni fragment.
pub fn validate_local_base_url(raw: &str) -> Result<reqwest::Url, AIError> {
    let url = reqwest::Url::parse(raw.trim())
        .map_err(|err| invalid(format!("URL du moteur local invalide : {err}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(invalid("URL du moteur local invalide : seuls http et https sont acceptés."));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(invalid("URL du moteur local invalide : identifiants interdits."));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(invalid("URL du moteur local invalide : requête ou fragment interdit."));
    }
    let host = url
        .host_str()
        .ok_or_else(|| invalid("URL du moteur local invalide : hôte absent."))?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let ip: std::net::IpAddr = host
        .parse()
        .map_err(|_| invalid("Hôte refusé : le moteur local doit être 127.0.0.1 ou ::1."))?;
    // Boucle locale stricte : ni 127.0.0.5, ni une adresse IPv4 mappée en IPv6.
    let boucle_locale = matches!(
        ip,
        std::net::IpAddr::V4(v4) if v4 == std::net::Ipv4Addr::LOCALHOST
    ) || matches!(
        ip,
        std::net::IpAddr::V6(v6) if v6 == std::net::Ipv6Addr::LOCALHOST
    );
    if !boucle_locale {
        return Err(invalid("Hôte refusé : le moteur local doit être 127.0.0.1 ou ::1."));
    }
    Ok(url)
}

/// Client minimal du moteur local, limité à la boucle locale.
pub struct OllamaClient {
    base: reqwest::Url,
    http: reqwest::Client,
}

impl OllamaClient {
    /// Construit un client pour `base_url` (par défaut [`DEFAULT_BASE_URL`]).
    pub fn new(base_url: &str) -> Result<Self, AIError> {
        let base = validate_local_base_url(base_url)?;
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|err| AIError::new(format!("Client HTTP local indisponible : {err}"), 500))?;
        Ok(Self { base, http })
    }

    /// URL de base validée, sans barre finale.
    pub fn base_url(&self) -> &str {
        self.base.as_str().trim_end_matches('/')
    }

    /// Construit et revalide l'URL d'une route du moteur.
    fn endpoint(&self, path: &str) -> Result<reqwest::Url, AIError> {
        let full = format!("{}/{}", self.base_url(), path.trim_start_matches('/'));
        validate_local_base_url(&full)
    }

    /// `GET /api/tags` : indique si le moteur répond.
    pub async fn is_available(&self) -> bool {
        let Ok(url) = self.endpoint("api/tags") else {
            return false;
        };
        match self.http.get(url).timeout(REQUEST_TIMEOUT).send().await {
            Ok(response) => response.status().is_success(),
            Err(_) => false,
        }
    }

    /// Envoie une requête JSON et renvoie le flux brut (NDJSON pour Ollama).
    ///
    /// Aucun délai total : le flux peut être long (réponse en streaming).
    /// L'annulation se fait en abandonnant le flux, ce qui ferme la connexion.
    /// Le consommateur applique son propre délai d'inactivité. Le flux ne
    /// contient aucune référence à `self` : il peut vivre indépendamment.
    pub async fn post_ndjson(
        &self,
        path: &str,
        body: &Value,
    ) -> Result<BoxStream<'static, Result<Bytes, AIError>>, AIError> {
        let url = self.endpoint(path)?;
        let response = self.http.post(url).json(body).send().await.map_err(upstream)?;
        let response = check_status(response).await?;
        Ok(Box::pin(response.bytes_stream().map(|chunk| chunk.map_err(upstream))))
    }

    /// `GET` d'une route JSON du moteur.
    pub async fn get_json(&self, path: &str) -> Result<Value, AIError> {
        let url = self.endpoint(path)?;
        let response = self.http.get(url).timeout(REQUEST_TIMEOUT).send().await.map_err(upstream)?;
        let response = check_status(response).await?;
        response.json::<Value>().await.map_err(upstream)
    }

    /// `POST` JSON avec réponse JSON.
    pub async fn post_json(&self, path: &str, body: &Value) -> Result<Value, AIError> {
        let url = self.endpoint(path)?;
        let response =
            self.http.post(url).timeout(REQUEST_TIMEOUT).json(body).send().await.map_err(upstream)?;
        let response = check_status(response).await?;
        response.json::<Value>().await.map_err(upstream)
    }

    /// `DELETE` JSON avec réponse JSON.
    pub async fn delete_json(&self, path: &str, body: &Value) -> Result<Value, AIError> {
        let url = self.endpoint(path)?;
        let response =
            self.http.delete(url).timeout(REQUEST_TIMEOUT).json(body).send().await.map_err(upstream)?;
        let response = check_status(response).await?;
        if response.status() == reqwest::StatusCode::NO_CONTENT {
            return Ok(Value::Null);
        }
        match response.json::<Value>().await {
            Ok(value) => Ok(value),
            Err(_) => Ok(Value::Null),
        }
    }
}

/// Transforme un statut HTTP d'erreur en `AIError` lisible.
async fn check_status(response: reqwest::Response) -> Result<reqwest::Response, AIError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let detail = response.text().await.unwrap_or_default();
    let detail = truncate(&detail, MAX_ERROR_DETAIL);
    if status == reqwest::StatusCode::NOT_FOUND {
        let message = if detail.is_empty() {
            "Modèle introuvable sur le moteur local.".to_string()
        } else {
            format!("Modèle introuvable : {detail}")
        };
        return Err(AIError::new(message, 404));
    }
    Err(AIError::new(
        format!("Moteur local : HTTP {} {}", status.as_u16(), detail),
        502,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepte_la_boucle_locale() {
        for url in [
            "http://127.0.0.1:11434",
            "http://127.0.0.1:11434/",
            "https://127.0.0.1:11434",
            "http://[::1]:11434",
            "http://127.0.0.1",
            "http://127.0.0.1:11434/api/tags",
        ] {
            assert!(validate_local_base_url(url).is_ok(), "URL refusée à tort : {url}");
        }
    }

    #[test]
    fn refuse_un_hote_distant() {
        for url in [
            "http://192.0.2.10:11434",
            "http://10.0.0.7:11434",
            "https://example.com",
            "http://localhost:11434",
            "http://127.0.0.5:11434",
            "http://0.0.0.0:11434",
            "http://[::]:11434",
            "http://[::ffff:127.0.0.1]:11434",
        ] {
            assert!(validate_local_base_url(url).is_err(), "URL acceptée à tort : {url}");
        }
    }

    #[test]
    fn refuse_identifiants_requete_fragment_et_schema() {
        for url in [
            "ftp://127.0.0.1:11434",
            "http://user:secret@127.0.0.1:11434",
            "http://127.0.0.1:11434/?x=1",
            "http://127.0.0.1:11434/#frag",
            "pas une url",
        ] {
            assert!(validate_local_base_url(url).is_err(), "URL acceptée à tort : {url}");
        }
    }

    #[test]
    fn le_client_reste_sur_la_boucle_locale() {
        let client = OllamaClient::new(DEFAULT_BASE_URL).expect("client local");
        assert_eq!(client.base_url(), "http://127.0.0.1:11434");
        for path in ["api/chat", "/api/tags", "../../etc/passwd", "//example.com/x"] {
            let url = client.endpoint(path).expect("route locale");
            assert_eq!(url.host_str(), Some("127.0.0.1"), "hôte modifié par {path}");
            assert_eq!(url.scheme(), "http");
        }
    }

    #[test]
    fn le_client_refuse_une_base_distante() {
        assert!(OllamaClient::new("http://192.0.2.10:11434").is_err());
    }
}
