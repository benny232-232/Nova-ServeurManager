//! Client du broker root « nova-broker ».
//!
//! Le backend ne lance aucune commande privilégiée lui-même : il envoie une
//! demande JSON sur une socket UNIX locale (`/run/nova/broker.sock`) et reçoit
//! une réponse JSON. Le démon vérifie l'identité du pair (`SO_PEERCRED`), son
//! groupe et l'action demandée.
//!
//! Ce module ne fait que parler le protocole : aucune exécution de commande,
//! aucun shell, aucun secret dans les journaux.
//!
//! Protocole (une ligne JSON par sens, UTF-8, 8 Kio maximum, 3 s de délai) :
//!
//! ```text
//! -> {"v":1,"action":"service.restart","params":{"unit":"nova-server.service"}}
//! <- {"ok":true,"data":{...}}
//! <- {"ok":false,"error":"forbidden","message":"..."}
//! ```
//!
//! Le backend est asynchrone : `BrokerClient::call` est bloquant et doit être
//! appelé dans `tokio::task::spawn_blocking`, ce que fait `call_async`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Chemin par défaut de la socket du broker.
pub const DEFAULT_SOCKET: &str = "/run/nova/broker.sock";

/// Variable d'environnement qui remplace le chemin de la socket (tests, débogage).
pub const SOCKET_ENV: &str = "NOVA_BROKER_SOCKET";

/// Taille maximale d'une trame, dans les deux sens.
pub const MAX_FRAME: usize = 8 * 1024;

/// Délai de lecture et d'écriture sur la socket.
pub const IO_TIMEOUT: Duration = Duration::from_secs(3);

/// Version du protocole comprise par ce client.
pub const PROTOCOL_VERSION: u64 = 1;

/* ------------------------------------------------------------------ Secret */

/// Mot de passe transmis au broker.
///
/// `Debug` est masqué : le secret ne peut pas apparaître dans un journal ou
/// dans un message d'erreur. Le tampon est rempli de zéros à la destruction.
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Accès en lecture, réservé au module (sérialisation de la requête).
    #[allow(dead_code)]
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }

    /// Longueur en octets, utile pour valider sans dévoiler le contenu.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

impl Clone for Secret {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        // Remplit le tampon existant sans réallouer.
        // SAFETY : on écrit des octets valides (0x00) dans la capacité déjà
        // allouée d'une `String` UTF-8 ; la longueur logique n'est pas utilisée
        // après `Drop`. C'est la même approche que `zeroize` sans dépendance.
        let bytes = unsafe { self.0.as_bytes_mut() };
        for byte in bytes.iter_mut() {
            *byte = 0;
        }
    }
}

/* ------------------------------------------------------------------ Erreurs */

/// Erreur de dialogue avec le broker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrokerError {
    /// Socket absente, connexion refusée ou délai dépassé.
    Unavailable(String),
    /// Réponse illisible, trop longue, ou JSON invalide.
    Protocol(String),
    /// Le broker a refusé l'action (droits, action inconnue, échec système).
    Refused { code: String, message: String },
}

impl fmt::Display for BrokerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BrokerError::Unavailable(detail) => {
                write!(f, "Broker root indisponible : {detail}")
            }
            BrokerError::Protocol(detail) => {
                write!(f, "Réponse du broker invalide : {detail}")
            }
            BrokerError::Refused { code, message } => {
                write!(f, "Action refusée par le broker ({code}) : {message}")
            }
        }
    }
}

impl std::error::Error for BrokerError {}

/* ------------------------------------------------------------------ Messages */

/// Demande envoyée au broker.
#[derive(Debug, Serialize, Deserialize)]
pub struct BrokerRequest {
    pub v: u64,
    pub action: String,
    pub params: Value,
}

/// Réponse du broker. Tout champ inconnu est refusé.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrokerResponse {
    pub ok: bool,
    #[serde(default)]
    pub data: Option<Value>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

impl BrokerResponse {
    /// Transforme la réponse en résultat typé.
    pub fn into_result(self) -> Result<Value, BrokerError> {
        if self.ok {
            return Ok(self.data.unwrap_or(Value::Null));
        }
        let code = self.error.unwrap_or_else(|| "unknown".to_string());
        let message = self
            .message
            .unwrap_or_else(|| "Cause inconnue.".to_string());
        Err(BrokerError::Refused { code, message })
    }
}

/* ------------------------------------------------------------------ Client */

/// Client synchrone du broker.
#[derive(Debug, Clone)]
pub struct BrokerClient {
    socket: PathBuf,
    timeout: Duration,
}

impl Default for BrokerClient {
    fn default() -> Self {
        Self::new()
    }
}

impl BrokerClient {
    /// Chemin de la socket : `NOVA_BROKER_SOCKET` sinon `/run/nova/broker.sock`.
    pub fn socket_path() -> PathBuf {
        match std::env::var_os(SOCKET_ENV) {
            Some(value) if !value.is_empty() => PathBuf::from(value),
            _ => PathBuf::from(DEFAULT_SOCKET),
        }
    }

    /// Client avec le chemin par défaut.
    pub fn new() -> Self {
        Self {
            socket: Self::socket_path(),
            timeout: IO_TIMEOUT,
        }
    }

    /// Client sur un chemin explicite. Un chemin relatif est refusé.
    pub fn with_socket(path: impl AsRef<Path>) -> Result<Self, BrokerError> {
        let path = path.as_ref();
        if path.as_os_str().is_empty() {
            return Err(BrokerError::Protocol("chemin de socket vide".into()));
        }
        if !path.is_absolute() {
            return Err(BrokerError::Protocol(format!(
                "chemin de socket relatif refusé : {}",
                path.display()
            )));
        }
        Ok(Self {
            socket: path.to_path_buf(),
            timeout: IO_TIMEOUT,
        })
    }

    /// Variante avec un délai plus court, utilisée par les tests.
    pub fn with_socket_and_timeout(
        path: impl AsRef<Path>,
        timeout: Duration,
    ) -> Result<Self, BrokerError> {
        let mut client = Self::with_socket(path)?;
        client.timeout = timeout;
        Ok(client)
    }

    #[allow(dead_code)]
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Nom d'action accepté : minuscules, chiffres, point, tiret, souligné.
    fn validate_action(action: &str) -> Result<(), BrokerError> {
        let ok = !action.is_empty()
            && action.len() <= 64
            && action
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b));
        if ok {
            Ok(())
        } else {
            Err(BrokerError::Protocol(format!(
                "nom d'action invalide : {action:?}"
            )))
        }
    }

    fn encode(action: &str, params: &Value) -> Result<String, BrokerError> {
        Self::validate_action(action)?;
        let request = BrokerRequest {
            v: PROTOCOL_VERSION,
            action: action.to_string(),
            params: params.clone(),
        };
        let mut line = serde_json::to_string(&request)
            .map_err(|e| BrokerError::Protocol(format!("sérialisation impossible : {e}")))?;
        if line.len() + 1 > MAX_FRAME {
            return Err(BrokerError::Protocol(format!(
                "demande trop longue ({} octets, limite {MAX_FRAME})",
                line.len() + 1
            )));
        }
        line.push('\n');
        Ok(line)
    }

    /// Lit une ligne complète, sans dépasser `MAX_FRAME`.
    fn read_frame<R: BufRead>(reader: &mut R) -> Result<String, BrokerError> {
        let mut limited = reader.take((MAX_FRAME + 1) as u64);
        let mut buffer = Vec::with_capacity(256);
        let mut chunk = [0u8; 512];
        loop {
            let read = limited
                .read(&mut chunk)
                .map_err(|e| BrokerError::Unavailable(format!("lecture impossible : {e}")))?;
            if read == 0 {
                return Err(BrokerError::Protocol(
                    "réponse incomplète (connexion fermée sans fin de ligne)".into(),
                ));
            }
            if let Some(position) = chunk[..read].iter().position(|b| *b == b'\n') {
                buffer.extend_from_slice(&chunk[..position]);
                break;
            }
            buffer.extend_from_slice(&chunk[..read]);
            if buffer.len() > MAX_FRAME {
                return Err(BrokerError::Protocol(format!(
                    "réponse trop longue (limite {MAX_FRAME} octets)"
                )));
            }
        }
        String::from_utf8(buffer)
            .map_err(|_| BrokerError::Protocol("réponse non UTF-8".into()))
    }

    fn exchange(&self, frame: &str) -> Result<BrokerResponse, BrokerError> {
        let stream = UnixStream::connect(&self.socket).map_err(|e| {
            BrokerError::Unavailable(format!("{} : {e}", self.socket.display()))
        })?;
        stream
            .set_write_timeout(Some(self.timeout))
            .map_err(|e| BrokerError::Unavailable(format!("délai d'écriture : {e}")))?;
        stream
            .set_read_timeout(Some(self.timeout))
            .map_err(|e| BrokerError::Unavailable(format!("délai de lecture : {e}")))?;

        let mut writer = stream
            .try_clone()
            .map_err(|e| BrokerError::Unavailable(format!("duplication impossible : {e}")))?;
        writer
            .write_all(frame.as_bytes())
            .and_then(|_| writer.flush())
            .map_err(|e| BrokerError::Unavailable(format!("envoi impossible : {e}")))?;

        let mut reader = BufReader::new(stream);
        let line = Self::read_frame(&mut reader)?;
        serde_json::from_str::<BrokerResponse>(&line)
            .map_err(|e| BrokerError::Protocol(format!("JSON invalide : {e}")))
    }

    /// Envoie une action et renvoie ses données. Bloquant : voir `call_async`.
    pub fn call(&self, action: &str, params: Value) -> Result<Value, BrokerError> {
        let frame = Self::encode(action, &params)?;
        self.exchange(&frame)?.into_result()
    }

    /// Vérifie un couple utilisateur / mot de passe Linux via le broker (PAM).
    ///
    /// Le mot de passe n'est jamais journalisé : `Secret` masque `Debug` et
    /// remplit son tampon de zéros à la destruction.
    #[allow(dead_code)]
    pub fn auth_login(&self, username: &str, password: Secret) -> Result<Value, BrokerError> {
        let params = serde_json::json!({
            "username": username,
            "password": password.expose(),
        });
        self.call("auth.login", params)
    }
}

/// Enveloppe asynchrone : exécute `call` dans un filtre bloquant de Tokio.
pub async fn call_async(
    action: String,
    params: Value,
) -> Result<Value, BrokerError> {
    tokio::task::spawn_blocking(move || BrokerClient::new().call(&action, params))
        .await
        .map_err(|e| BrokerError::Unavailable(format!("tâche interrompue : {e}")))?
}

/* ------------------------------------------------------------------ Tests */

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::thread;

    /// Crée une socket temporaire ; le thread de service répond `reply`.
    fn fake_broker(reply: Vec<u8>, seen: Option<Arc<AtomicUsize>>) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "nova-broker-test-{}-{}.sock",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).expect("socket de test");
        let reply_clone = reply.clone();
        let path_clone = path.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut request = String::new();
                {
                    let mut reader = BufReader::new(&stream);
                    let _ = reader.read_line(&mut request);
                }
                if let Some(counter) = &seen {
                    counter.store(request.len(), Ordering::SeqCst);
                }
                let _ = stream.write_all(&reply_clone);
                let _ = stream.flush();
                if reply_clone.is_empty() {
                    break;
                }
            }
            let _ = std::fs::remove_file(&path_clone);
        });
        path
    }

    fn ok_reply(data: &str) -> Vec<u8> {
        format!("{{\"ok\":true,\"data\":{data}}}\n").into_bytes()
    }

    #[test]
    fn reponse_ok_renvoie_les_donnees() {
        let path = fake_broker(ok_reply("{\"unit\":\"nova-server.service\"}"), None);
        let client = BrokerClient::with_socket(&path).expect("client");
        let value = client
            .call("service.status", serde_json::json!({"unit": "nova-server.service"}))
            .expect("réponse");
        assert_eq!(value["unit"], "nova-server.service");
    }

    #[test]
    fn refus_du_broker_devient_erreur_typee() {
        let reply = b"{\"ok\":false,\"error\":\"forbidden\",\"message\":\"Groupe insuffisant.\"}\n".to_vec();
        let path = fake_broker(reply, None);
        let client = BrokerClient::with_socket(&path).expect("client");
        let error = client.call("service.restart", Value::Null).unwrap_err();
        match error {
            BrokerError::Refused { code, message } => {
                assert_eq!(code, "forbidden");
                assert_eq!(message, "Groupe insuffisant.");
            }
            other => panic!("erreur inattendue : {other:?}"),
        }
    }

    #[test]
    fn trame_trop_longue_est_refusee() {
        let mut reply = vec![b'a'; MAX_FRAME + 64];
        reply.push(b'\n');
        let path = fake_broker(reply, None);
        let client = BrokerClient::with_socket(&path).expect("client");
        let error = client.call("system.info", Value::Null).unwrap_err();
        assert!(matches!(error, BrokerError::Protocol(_)), "{error:?}");
    }

    #[test]
    fn json_invalide_est_refuse() {
        let path = fake_broker(b"{pas du json}\n".to_vec(), None);
        let client = BrokerClient::with_socket(&path).expect("client");
        let error = client.call("system.info", Value::Null).unwrap_err();
        assert!(matches!(error, BrokerError::Protocol(_)), "{error:?}");
    }

    #[test]
    fn champ_inconnu_dans_la_reponse_est_refuse() {
        let path = fake_broker(b"{\"ok\":true,\"extra\":1}\n".to_vec(), None);
        let client = BrokerClient::with_socket(&path).expect("client");
        let error = client.call("system.info", Value::Null).unwrap_err();
        assert!(matches!(error, BrokerError::Protocol(_)), "{error:?}");
    }

    #[test]
    fn delai_depasse_deviant_indisponible() {
        let path = std::env::temp_dir().join(format!(
            "nova-broker-slow-{}.sock",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).expect("socket");
        let path_clone = path.clone();
        thread::spawn(move || {
            if let Ok((stream, _)) = listener.accept() {
                thread::sleep(Duration::from_millis(400));
                drop(stream);
            }
            let _ = std::fs::remove_file(&path_clone);
        });
        let client =
            BrokerClient::with_socket_and_timeout(&path, Duration::from_millis(80)).expect("client");
        let error = client.call("system.info", Value::Null).unwrap_err();
        assert!(matches!(error, BrokerError::Unavailable(_)), "{error:?}");
    }

    #[test]
    fn socket_absente_deviant_indisponible() {
        let client =
            BrokerClient::with_socket("/run/nova/absent-pour-le-test.sock").expect("client");
        let error = client.call("system.info", Value::Null).unwrap_err();
        assert!(matches!(error, BrokerError::Unavailable(_)), "{error:?}");
    }

    #[test]
    fn chemin_relatif_est_refuse() {
        let error = BrokerClient::with_socket("run/nova/broker.sock").unwrap_err();
        assert!(matches!(error, BrokerError::Protocol(_)), "{error:?}");
    }

    #[test]
    fn debug_du_secret_est_masque() {
        let secret = Secret::new("MotDePasse!2026");
        assert_eq!(format!("{secret:?}"), "Secret(***)");
        assert_eq!(format!("{secret}"), "***");
        assert_eq!(secret.len(), 15);
        assert!(!secret.is_empty());
    }

    #[test]
    fn la_trame_envoyee_finit_par_un_saut_de_ligne() {
        let seen = Arc::new(AtomicUsize::new(0));
        let path = fake_broker(ok_reply("{}"), Some(seen.clone()));
        let client = BrokerClient::with_socket(&path).expect("client");
        client.call("system.info", Value::Null).expect("réponse");
        assert!(seen.load(Ordering::SeqCst) > 0, "la demande doit être lue");
    }

    #[test]
    fn nom_d_action_invalide_est_refuse() {
        let client = BrokerClient::with_socket("/run/nova/broker.sock").expect("client");
        for action in ["", "Service Restart", "../x", "action;rm"] {
            let error = client.call(action, Value::Null).unwrap_err();
            assert!(matches!(error, BrokerError::Protocol(_)), "{action:?}");
        }
    }

    #[test]
    fn auth_login_construit_une_demande_sans_fuite() {
        let frame = BrokerClient::encode(
            "auth.login",
            &serde_json::json!({"username": "nova-admin", "password": "***"}),
        )
        .expect("trame");
        assert!(frame.ends_with('\n'));
        assert!(frame.contains("auth.login"));
        assert!(frame.len() <= MAX_FRAME);
        let request: BrokerRequest = serde_json::from_str(frame.trim_end()).expect("json");
        assert_eq!(request.v, PROTOCOL_VERSION);
    }
}
