'use strict';

/**
 * Tunnel SSH vers NOVA — même principe que Celestech Server Manager :
 *  - connexion SSH à host:port avec mot de passe ou clé privée ;
 *  - vérification de la clé d'hôte (fichier known_hosts propre à l'application :
 *    première connexion à valider, clé modifiée ensuite refusée) ;
 *  - tunnel TCP local 127.0.0.1:<port libre> -> 127.0.0.1:<port NOVA> via SSH.
 *
 * Aucun port supplémentaire n'est ouvert sur le serveur : NOVA reste sur 127.0.0.1.
 */

const crypto = require('crypto');
const fs = require('fs');
const net = require('net');
const path = require('path');
const { Client } = require('ssh2');

const HOST_RE = /^[A-Za-z0-9]([A-Za-z0-9.\-]{0,251}[A-Za-z0-9])?$/;
const USER_RE = /^[a-z_][a-z0-9_\-]{0,31}$/;
// Ports de NOVA essayés automatiquement, dans cet ordre, quand le port n'est pas connu.
const AUTO_NOVA_PORTS = [9090, 8443];
// Ports système ignorés pendant la détection des ports en écoute sur le serveur.
const RESERVED_REMOTE_PORTS = new Set([22, 25, 53, 111, 323, 631]);

function normalizeSshConfig(raw) {
  const value = raw && typeof raw === 'object' ? raw : {};
  const host = String(value.host || '').trim();
  const username = String(value.username || '').trim();
  const authMethod = value.authMethod === 'key' ? 'key' : 'password';
  const port = Number(value.port);
  const rawNovaPort = value.novaPort;
  const novaPortText = rawNovaPort === null || rawNovaPort === undefined ? '' : String(rawNovaPort).trim();
  const parsedNovaPort = Number(novaPortText);
  // Détection automatique : champ vide, « auto », ou réglage mémorisé autoPort (le port
  // déjà détecté sert alors de premier choix, puis 9090 et 8443).
  const autoPort = value.autoPort === true || novaPortText === '' || /^auto$/i.test(novaPortText);
  const novaPort = autoPort
    ? (Number.isInteger(parsedNovaPort) && parsedNovaPort >= 1 && parsedNovaPort <= 65535 ? parsedNovaPort : null)
    : parsedNovaPort;
  const keyPath = String(value.keyPath || '').trim();
  if (!HOST_RE.test(host)) {
    return { ok: false, error: 'Adresse du serveur invalide (IP ou nom d’hôte, sans port).' };
  }
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    return { ok: false, error: 'Le port SSH doit être compris entre 1 et 65535.' };
  }
  if (!USER_RE.test(username)) {
    return { ok: false, error: 'Nom d’utilisateur Linux invalide (minuscules, chiffres, _ et -).' };
  }
  if (!autoPort && (!Number.isInteger(novaPort) || novaPort < 1 || novaPort > 65535)) {
    return { ok: false, error: 'Le port de NOVA doit être compris entre 1 et 65535 (ou laissez-le vide pour une détection automatique).' };
  }
  if (authMethod === 'key' && !keyPath) {
    return { ok: false, error: 'Sélectionnez un fichier de clé privée SSH.' };
  }
  return {
    ok: true,
    config: {
      host,
      port,
      username,
      novaPort,
      autoPort,
      authMethod,
      keyPath: authMethod === 'key' ? keyPath : '',
    },
  };
}

/**
 * Ports de NOVA à essayer, dans l'ordre :
 *  - port saisi : [port] ;
 *  - détection automatique (champ vide ou « auto ») : port déjà détecté s'il y en a un,
 *    puis 9090, puis 8443 (sans doublon).
 */
function novaPortCandidates(config) {
  const ports = [];
  const add = (value) => {
    const number = Number(value);
    if (Number.isInteger(number) && number >= 1 && number <= 65535 && !ports.includes(number)) {
      ports.push(number);
    }
  };
  if (config && config.autoPort) {
    add(config.novaPort);
    for (const port of AUTO_NOVA_PORTS) add(port);
  } else {
    add(config && config.novaPort);
  }
  return ports;
}

function hostKeyId(config) {
  return `${config.host}:${config.port}`;
}

/** Empreinte SHA-256 au format OpenSSH : SHA256:<base64 sans =». */
function fingerprintOf(key) {
  const hash = crypto.createHash('sha256').update(key).digest('base64').replace(/=+$/, '');
  return `SHA256:${hash}`;
}

function loadKnownHosts(filePath) {
  try {
    const parsed = JSON.parse(fs.readFileSync(filePath, 'utf8'));
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
      const clean = {};
      for (const [key, value] of Object.entries(parsed)) {
        if (typeof value === 'string') clean[key] = value;
      }
      return clean;
    }
  } catch {
    // fichier absent ou illisible : aucune clé connue
  }
  return {};
}

function saveKnownHosts(filePath, hosts) {
  try {
    fs.mkdirSync(path.dirname(filePath), { recursive: true });
    const tmp = `${filePath}.tmp`;
    fs.writeFileSync(tmp, JSON.stringify(hosts, null, 2), { mode: 0o600 });
    fs.renameSync(tmp, filePath);
  } catch {
    // écriture impossible : la validation vaudra pour cette session seulement
  }
}

function friendlySshError(error, config, hostKeyInfo) {
  if (hostKeyInfo && hostKeyInfo.status === 'changed') {
    return 'La clé d’hôte du serveur a changé. Connexion refusée par sécurité (réinstallation du serveur ou tentative d’usurpation).';
  }
  const message = String((error && error.message) || '');
  const code = String((error && error.code) || '');
  if (code === 'ENOTFOUND' || code === 'EAI_AGAIN') return `Adresse introuvable : ${config.host}.`;
  if (code === 'ECONNREFUSED') {
    return `Connexion refusée par ${config.host}:${config.port} (SSH est-il démarré sur le serveur ?).`;
  }
  if (code === 'ETIMEDOUT' || /timed out/i.test(message)) {
    return `Délai dépassé en joignant ${config.host}:${config.port}.`;
  }
  if (code === 'EHOSTUNREACH' || code === 'ENETUNREACH') return 'Serveur injoignable sur le réseau.';
  if (
    /authentication methods failed|authentication failed/i.test(message) ||
    (error && error.level === 'client-authentication')
  ) {
    return config.authMethod === 'key'
      ? 'Authentification par clé refusée (clé non autorisée sur le serveur ou phrase secrète incorrecte).'
      : 'Authentification refusée : nom d’utilisateur ou mot de passe incorrect.';
  }
  if (/private ?key|passphrase|decrypt/i.test(message)) {
    return 'Clé privée SSH illisible ou phrase secrète incorrecte.';
  }
  return `Connexion SSH impossible : ${message || 'erreur inconnue'}.`;
}

/**
 * Ouvre une connexion SSH.
 * options : { password, passphrase, privateKey (Buffer), knownHostsPath, trustFingerprint }
 * Résout { conn, fingerprint }. En cas d'erreur, rejette une Error avec
 *   .friendly (message affichable) et éventuellement .hostKey
 *   { status: 'unknown' | 'changed', fingerprint, expected?, host, port }.
 */
function connectSsh(config, options) {
  const opts = options || {};
  return new Promise((resolve, reject) => {
    const conn = new Client();
    const id = hostKeyId(config);
    const saved = loadKnownHosts(opts.knownHostsPath)[id] || null;
    let hostKeyInfo = null;
    let settled = false;

    const fail = (error) => {
      if (settled) return;
      settled = true;
      try {
        conn.end();
      } catch {
        // connexion déjà fermée
      }
      const err = error instanceof Error ? error : new Error(String(error));
      if (hostKeyInfo && hostKeyInfo.status !== 'known' && hostKeyInfo.status !== 'trusted') {
        err.hostKey = { ...hostKeyInfo, host: config.host, port: config.port };
      }
      err.friendly = friendlySshError(err, config, hostKeyInfo);
      reject(err);
    };

    conn.on('ready', () => {
      if (settled) return;
      settled = true;
      resolve({ conn, fingerprint: hostKeyInfo ? hostKeyInfo.fingerprint : null });
    });
    conn.on('error', fail);
    conn.on('close', () => {
      if (!settled) fail(new Error('Connexion SSH fermée avant l’établissement.'));
    });

    const connectConfig = {
      host: config.host,
      port: config.port,
      username: config.username,
      readyTimeout: 15000,
      keepaliveInterval: 20000,
      keepaliveCountMax: 3,
      tryKeyboard: false,
      hostVerifier: (key) => {
        const fingerprint = fingerprintOf(key);
        if (saved) {
          if (saved === fingerprint) {
            hostKeyInfo = { status: 'known', fingerprint };
            return true;
          }
          hostKeyInfo = { status: 'changed', fingerprint, expected: saved };
          return false;
        }
        if (opts.trustFingerprint && opts.trustFingerprint === fingerprint) {
          const updated = { ...loadKnownHosts(opts.knownHostsPath), [id]: fingerprint };
          saveKnownHosts(opts.knownHostsPath, updated);
          hostKeyInfo = { status: 'trusted', fingerprint };
          return true;
        }
        hostKeyInfo = { status: 'unknown', fingerprint };
        return false;
      },
    };
    if (opts.privateKey) {
      connectConfig.privateKey = opts.privateKey;
      if (opts.passphrase) connectConfig.passphrase = opts.passphrase;
    } else {
      connectConfig.password = opts.password || '';
    }
    try {
      conn.connect(connectConfig);
    } catch (error) {
      // Erreur immédiate (clé privée illisible, phrase secrète incorrecte…)
      fail(error);
    }
  });
}

/**
 * Crée un serveur TCP local (127.0.0.1, port libre) qui relaie chaque connexion
 * vers destHost:<novaPort> vu depuis le serveur SSH (forwardOut / direct-tcpip).
 * destHost vaut 127.0.0.1 par défaut ; onForwardError reçoit les erreurs de redirection.
 */
function createTunnel(conn, novaPort, destHost, onForwardError) {
  const targetHost = typeof destHost === 'string' && destHost.trim() ? destHost.trim() : '127.0.0.1';
  return new Promise((resolve, reject) => {
    const server = net.createServer((socket) => {
      socket.on('error', () => undefined);
      conn.forwardOut('127.0.0.1', 0, targetHost, novaPort, (error, stream) => {
        if (error) {
          if (typeof onForwardError === 'function') {
            try {
              onForwardError(error);
            } catch {
              // rappel ignoré
            }
          }
          socket.destroy();
          return;
        }
        stream.on('error', () => socket.destroy());
        stream.on('close', () => socket.destroy());
        socket.on('close', () => {
          try {
            stream.end();
          } catch {
            // canal déjà fermé
          }
        });
        socket.pipe(stream);
        stream.pipe(socket);
      });
    });
    server.once('error', (error) => reject(error));
    server.listen(0, '127.0.0.1', () => {
      server.on('error', () => undefined);
      resolve({ server, localPort: server.address().port });
    });
  });
}

/** Classe une erreur ssh2 de redirection de port : 'blocked' (serveur SSH), 'refused' (port fermé) ou 'error'. */
function classifyForwardError(error) {
  const message = String((error && error.message) || error || '');
  const reason = Number(error && error.reason);
  if (reason === 1 || /administratively prohibited|channel open failure:\s*1\b/i.test(message)) return 'blocked';
  if (reason === 2 || /connect failed|channel open failure:\s*2\b/i.test(message)) return 'refused';
  return 'error';
}

/** Exécute une commande sur le serveur via la connexion SSH et renvoie { ok, stdout, stderr, code }. */
function runRemoteCommand(conn, command, timeoutMs) {
  const limit = Number.isInteger(timeoutMs) && timeoutMs > 0 ? timeoutMs : 5000;
  return new Promise((resolve) => {
    let settled = false;
    let activeStream = null;
    const timer = setTimeout(() => {
      try {
        if (activeStream) activeStream.close();
      } catch {
        // flux déjà fermé
      }
      finish({ ok: false, timedOut: true, stdout: '', stderr: '', code: null });
    }, limit);
    function finish(value) {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      resolve(value);
    }
    try {
      conn.exec(command, (error, stream) => {
        if (error) {
          finish({ ok: false, stdout: '', stderr: '', code: null, error: String((error && error.message) || error) });
          return;
        }
        activeStream = stream;
        let stdout = '';
        let stderr = '';
        stream.on('data', (chunk) => {
          if (stdout.length < 65536) stdout += chunk.toString('utf8');
        });
        if (stream.stderr) {
          stream.stderr.on('data', (chunk) => {
            if (stderr.length < 16384) stderr += chunk.toString('utf8');
          });
        }
        stream.on('error', () => undefined);
        stream.on('close', (code) => {
          finish({
            ok: true,
            stdout: stdout.trim(),
            stderr: stderr.trim(),
            code: typeof code === 'number' ? code : null,
          });
        });
      });
    } catch (error) {
      finish({ ok: false, stdout: '', stderr: '', code: null, error: String((error && error.message) || error) });
    }
  });
}

/**
 * Analyse la sortie de `ss -tlnH` : renvoie [{ port, hosts }] pour chaque port >= 1024 en écoute.
 * Exemple de ligne : LISTEN 0 4096 127.0.0.1:8443 0.0.0.0:*
 */
function parseListeningSockets(output) {
  const sockets = [];
  const byPort = new Map();
  for (const line of String(output || '').split(/\r?\n/)) {
    const fields = line.trim().split(/\s+/);
    if (fields.length < 4 || !/^LISTEN/i.test(fields[0])) continue;
    const local = fields[3];
    const idx = local.lastIndexOf(':');
    if (idx <= 0) continue;
    const port = Number(local.slice(idx + 1));
    if (!Number.isInteger(port) || port < 1024 || port > 65535) continue;
    const host = local.slice(0, idx).replace(/^\[|\]$/g, '').replace(/%.*$/, '');
    if (!host) continue;
    let entry = byPort.get(port);
    if (!entry) {
      entry = { port, hosts: [] };
      byPort.set(port, entry);
      sockets.push(entry);
    }
    if (!entry.hosts.includes(host)) entry.hosts.push(host);
  }
  return sockets;
}

/** Adresse à donner à sshd pour joindre un port en écoute : 127.0.0.1 si le port écoute sur toute interface. */
function preferredDestHost(socket) {
  const hosts = socket && Array.isArray(socket.hosts) ? socket.hosts : [];
  if (hosts.length === 0) return '127.0.0.1';
  const anyInterface = hosts.some(
    (host) => host === '*' || host === '0.0.0.0' || host === '::' || host === 'localhost' || /^127\./.test(host),
  );
  if (anyInterface) return '127.0.0.1';
  return hosts[0];
}

module.exports = {
  AUTO_NOVA_PORTS,
  RESERVED_REMOTE_PORTS,
  normalizeSshConfig,
  novaPortCandidates,
  hostKeyId,
  fingerprintOf,
  loadKnownHosts,
  saveKnownHosts,
  connectSsh,
  createTunnel,
  classifyForwardError,
  runRemoteCommand,
  parseListeningSockets,
  preferredDestHost,
};
