'use strict';

/**
 * NOVA Server Manager - processus principal Electron (Windows).
 *
 * Deux modes de connexion au serveur Fedora :
 *  1. SSH (recommandé, comme Celestech Server Manager) : connexion SSH à
 *     utilisateur@adresse:22 (mot de passe ou clé privée), vérification de la clé
 *     d'hôte, puis tunnel TCP local vers le port de NOVA sur le serveur.
 *     Aucun port à ouvrir, aucun certificat à approuver.
 *  2. Adresse directe HTTPS/HTTP : l'application charge l'interface servie par
 *     le serveur et accepte automatiquement son certificat (auto-signé accepté).
 *
 * Sécurité :
 *  - contextIsolation, sandbox, nodeIntegration désactivés
 *  - navigation limitée à l'origine du serveur configuré (ou du tunnel local)
 *  - mots de passe SSH jamais écrits en clair : mémorisation chiffrée par le
 *    compte Windows (safeStorage / DPAPI), sinon gardés en mémoire seulement
 *  - seules les permissions notifications / plein écran / presse-papiers sont accordées
 */

const { app, BrowserWindow, Menu, Notification, dialog, ipcMain, safeStorage, session, shell } = require('electron');
const path = require('path');
const fs = require('fs');
const http = require('http');
const https = require('https');
const { autoUpdater } = require('electron-updater');
const sshTunnel = require('./ssh-tunnel');

// Dépôt GitHub qui publie les versions de l'application (releases + latest.yml).
const UPDATE_OWNER = 'benny232-232';
const UPDATE_REPO = 'Nova-ServeurManager';

// HTTP/2 désactivé : derrière le tunnel SSH, le serveur (axum/hyper) reçoit l'autorité
// en pseudo-en-tête :authority, sans en-tête Host, et refuse alors l'origine en 403.
app.commandLine.appendSwitch('disable-http2');

const isDev = !app.isPackaged;
let mainWindow = null;
let lastError = null;

const DEFAULT_SETTINGS = {
  serverUrl: null, // mode adresse directe : https://… ou http://…
  ssh: null, // mode SSH : { host, port, username, novaPort, authMethod, keyPath }
  sshSecret: null, // secret SSH chiffré (safeStorage) — jamais en clair
  autoStart: false,
  updateUrl: null,
  credentialsSavedAt: null, // horodatage (ms) de la dernière sauvegarde des identifiants
};

// Durée de conservation des identifiants de connexion : 2 jours.
const CREDENTIALS_TTL_MS = 2 * 24 * 60 * 60 * 1000;
let appSettings = { ...DEFAULT_SETTINGS };

// Secrets gardés en mémoire pour la session (mot de passe / phrase secrète).
let runtimeSecrets = { password: '', passphrase: '' };
// Tunnel SSH actif : { conn, server, localPort, closing, config }
let tunnel = null;
// URL actuellement autorisée (adresse directe ou tunnel local).
let activeBaseUrl = null;

function settingsPath() {
  return path.join(app.getPath('userData'), 'settings.json');
}

function knownHostsPath() {
  return path.join(app.getPath('userData'), 'known_hosts.json');
}

function credentialsExpired() {
  const savedAt = Number(appSettings.credentialsSavedAt);
  if (!savedAt || !Number.isFinite(savedAt)) {
    // Identifiants présents sans horodatage : on accorde 2 jours à partir de maintenant.
    if (appSettings.ssh || appSettings.serverUrl || appSettings.sshSecret) {
      appSettings.credentialsSavedAt = Date.now();
      return false;
    }
    return true;
  }
  return Date.now() - savedAt > CREDENTIALS_TTL_MS;
}

function clearExpiredCredentials() {
  if (!credentialsExpired()) return false;
  appSettings.serverUrl = null;
  appSettings.ssh = null;
  appSettings.sshSecret = null;
  appSettings.credentialsSavedAt = null;
  runtimeSecrets = { password: '', passphrase: '' };
  return true;
}

function loadSettings() {
  try {
    const raw = fs.readFileSync(settingsPath(), 'utf8');
    const parsed = JSON.parse(raw);
    appSettings = {
      ...DEFAULT_SETTINGS,
      ...(parsed && typeof parsed === 'object' ? parsed : {}),
    };
  } catch {
    appSettings = { ...DEFAULT_SETTINGS };
  }
  clearExpiredCredentials();
}

function saveSettings() {
  try {
    fs.mkdirSync(path.dirname(settingsPath()), { recursive: true });
    fs.writeFileSync(settingsPath(), JSON.stringify(appSettings, null, 2), { mode: 0o600 });
  } catch (error) {
    console.error('Impossible d’enregistrer les paramètres :', error.message);
  }
}

/* ------------------------------------------------------------------ Secrets (chiffrés) */
function canEncryptSecret() {
  try {
    return Boolean(safeStorage && safeStorage.isEncryptionAvailable());
  } catch {
    return false;
  }
}

function encryptSecret(value) {
  try {
    if (!canEncryptSecret()) return null;
    return safeStorage.encryptString(JSON.stringify(value)).toString('base64');
  } catch {
    return null;
  }
}

function decryptSecret(raw) {
  try {
    if (!raw || !canEncryptSecret()) return null;
    const parsed = JSON.parse(safeStorage.decryptString(Buffer.from(raw, 'base64')));
    if (!parsed || typeof parsed !== 'object') return null;
    return {
      password: typeof parsed.password === 'string' ? parsed.password : '',
      passphrase: typeof parsed.passphrase === 'string' ? parsed.passphrase : '',
    };
  } catch {
    return null;
  }
}

function storedSecrets() {
  const decrypted = decryptSecret(appSettings.sshSecret);
  return decrypted || { password: '', passphrase: '' };
}

function resolveSecrets(input) {
  const options = input && typeof input === 'object' ? input : {};
  const stored = storedSecrets();
  const givenPassword = typeof options.password === 'string' ? options.password : '';
  const givenPassphrase = typeof options.passphrase === 'string' ? options.passphrase : '';
  return {
    password: givenPassword || runtimeSecrets.password || stored.password || '',
    passphrase: givenPassphrase || runtimeSecrets.passphrase || stored.passphrase || '',
  };
}

/* ------------------------------------------------------------------ Validation d'adresses */
function normalizeServerUrl(raw) {
  if (typeof raw !== 'string' || !raw.trim()) {
    return { ok: false, error: 'Indiquez l’adresse du serveur NOVA.' };
  }
  let text = raw.trim();
  if (!/^https?:\/\//i.test(text)) text = `https://${text}`;
  let parsed;
  try {
    parsed = new URL(text);
  } catch {
    return { ok: false, error: 'Adresse invalide.' };
  }
  if (parsed.username || parsed.password) {
    return { ok: false, error: 'N’indiquez pas d’identifiants dans l’adresse.' };
  }
  if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') {
    return { ok: false, error: 'Seuls HTTP et HTTPS sont acceptés.' };
  }
  if ((parsed.pathname && parsed.pathname !== '/') || parsed.search || parsed.hash) {
    return { ok: false, error: 'Indiquez uniquement l’adresse et le port (sans chemin ni paramètres).' };
  }
  return { ok: true, url: `${parsed.protocol}//${parsed.host}` };
}

function normalizeUpdateUrl(raw) {
  if (typeof raw !== 'string' || !raw.trim()) return null;
  try {
    const parsed = new URL(raw.trim());
    if (parsed.protocol !== 'https:') return null;
    if (parsed.username || parsed.password) return null;
    return parsed.toString().replace(/\/+$/, '');
  } catch {
    return null;
  }
}

function normalizeUpdateRepo(raw) {
  if (typeof raw !== 'string') return null;
  const match = raw.trim().match(/^([A-Za-z0-9_.-]{1,100})\/([A-Za-z0-9_.-]{1,100})$/);
  return match ? { owner: match[1], repo: match[2] } : null;
}

/** Source de mise à jour GitHub (provider natif d'electron-updater). */
function updateToken() {
  return String(appSettings.updateToken || process.env.NOVA_UPDATE_TOKEN || '').trim();
}

function githubFeed() {
  const override = normalizeUpdateRepo(process.env.NOVA_UPDATE_REPO);
  return {
    provider: 'github',
    owner: override ? override.owner : UPDATE_OWNER,
    repo: override ? override.repo : UPDATE_REPO,
    private: Boolean(updateToken()),
  };
}

/** Dépôt privé : le jeton est envoyé dans l'en-tête Authorization (jamais journalisé). */
function applyUpdateToken() {
  const token = updateToken();
  autoUpdater.requestHeaders = token ? { Authorization: `token ${token}` } : {};
}

function friendlyNetworkError(error) {
  const code = String((error && error.code) || '').replace(/^net::/, '');
  if (code === 'ECONNREFUSED' || code === 'ERR_CONNECTION_REFUSED') return 'Connexion refusée : vérifiez que NOVA est démarré et que le port est ouvert.';
  if (code === 'ENOTFOUND' || code === 'EAI_AGAIN' || code === 'ERR_NAME_NOT_RESOLVED') return 'Serveur introuvable : vérifiez l’adresse (Tailscale actif ?).';
  if (code === 'ETIMEDOUT' || code === 'ESOCKETTIMEDOUT' || code === 'ERR_CONNECTION_TIMED_OUT') return 'Délai de connexion dépassé.';
  if (code === 'EHOSTUNREACH' || code === 'ENETUNREACH' || code === 'ERR_ADDRESS_UNREACHABLE') return 'Serveur injoignable sur le réseau.';
  if (code === 'EPROTO' || /^ERR_SSL|WRONG_VERSION_NUMBER/.test(code)) {
    return 'Le serveur ne répond pas en HTTPS sur ce port. Vérifiez l’adresse (ou essayez http://…).';
  }
  return `Connexion impossible${code ? ` (${code})` : ''}.`;
}

/* ------------------------------------------------------------------ Certificats
 * L'application se connecte à un seul serveur : celui configuré par l'utilisateur
 * (ou le tunnel SSH local vers ce serveur). Le certificat TLS présenté par ce
 * serveur est accepté automatiquement (auto-signé, adresse IP absente du certificat,
 * etc.) : aucun certificat à approuver ni à importer.
 */
function originOf(rawUrl) {
  try {
    return new URL(rawUrl).origin;
  } catch {
    return null;
  }
}

function hostOf(rawUrl) {
  try {
    return new URL(rawUrl).hostname.toLowerCase().replace(/^\[|\]$/g, '');
  } catch {
    return '';
  }
}

function isTrustedCertHost(hostname) {
  const requested = String(hostname || '').toLowerCase().replace(/^\[|\]$/g, '');
  if (!requested) return false;
  // Le tunnel SSH est créé par l'application elle-même sur 127.0.0.1.
  if (requested === '127.0.0.1' || requested === 'localhost' || requested === '::1') return true;
  const allowed = new Set();
  if (appSettings.serverUrl) allowed.add(hostOf(appSettings.serverUrl));
  if (activeBaseUrl) allowed.add(hostOf(activeBaseUrl));
  if (appSettings.ssh && appSettings.ssh.host) allowed.add(String(appSettings.ssh.host).toLowerCase());
  allowed.delete('');
  return allowed.has(requested);
}

function requestHealth(target, timeoutMs) {
  return new Promise((resolve) => {
    let settled = false;
    const finish = (value) => {
      if (!settled) {
        settled = true;
        resolve(value);
      }
    };
    const isHttps = target.protocol === 'https:';
    const lib = isHttps ? https : http;
    const timeout = Number.isInteger(timeoutMs) && timeoutMs > 0 ? timeoutMs : 8000;
    const options = { method: 'GET', timeout, headers: { Accept: 'application/json' } };
    // HTTPS : accepte le certificat du serveur sans vérification (auto-signé accepté).
    if (isHttps) options.rejectUnauthorized = false;
    const request = lib.request(
      target,
      options,
      (response) => {
        let body = '';
        response.setEncoding('utf8');
        response.on('data', (chunk) => {
          body += chunk;
          if (body.length > 65536) request.destroy();
        });
        response.on('end', () => {
          if (response.statusCode !== 200) {
            finish({ ok: false, reachable: true, error: `Le serveur répond avec le code HTTP ${response.statusCode}.` });
            return;
          }
          try {
            const data = JSON.parse(body);
            if (data && data.status === 'ok' && typeof data.app === 'string' && data.app.includes('NOVA')) {
              finish({ ok: true, url: target.origin, version: data.version || '', message: `Serveur NOVA ${data.version || ''} joignable.` });
            } else {
              finish({ ok: false, reachable: true, error: 'Ce serveur ne semble pas être NOVA Server Manager.' });
            }
          } catch {
            finish({ ok: false, reachable: true, error: 'Réponse du serveur illisible.' });
          }
        });
      },
    );
    request.on('timeout', () => {
      request.destroy();
      finish({ ok: false, reachable: false, error: 'Délai de connexion dépassé.' });
    });
    request.on('error', (error) => {
      finish({ ok: false, reachable: false, error: friendlyNetworkError(error) });
    });
    request.end();
  });
}

async function testServerUrl(baseUrl, timeoutMs) {
  let target;
  try {
    target = new URL('/api/health', baseUrl);
  } catch {
    return { ok: false, error: 'Adresse invalide.' };
  }
  return requestHealth(target, timeoutMs);
}

async function testServer(rawUrl) {
  const normalized = normalizeServerUrl(rawUrl);
  if (!normalized.ok) return normalized;
  const hadScheme = /^https?:\/\//i.test(String(rawUrl || '').trim());
  const first = await testServerUrl(normalized.url);
  if (first.ok || hadScheme) return first;
  // Adresse saisie sans schéma : si HTTPS échoue, essayer HTTP (serveur en --no-tls).
  const alt = await testServerUrl(normalized.url.replace(/^https:/, 'http:'));
  return alt.ok ? alt : first;
}

/* ------------------------------------------------------------------ Tunnel SSH */
function closeTunnel() {
  const current = tunnel;
  tunnel = null;
  if (!current) return;
  current.closing = true;
  try {
    current.server.close();
  } catch {
    // serveur local déjà fermé
  }
  try {
    current.conn.end();
  } catch {
    // connexion SSH déjà fermée
  }
}

function onTunnelClosed(current) {
  if (tunnel !== current) return;
  tunnel = null;
  try {
    current.server.close();
  } catch {
    // déjà fermé
  }
  lastError = 'Connexion SSH perdue. Vérifiez le réseau puis reconnectez-vous.';
  if (mainWindow && !mainWindow.isDestroyed()) showConnectPage();
}

async function probeNova(localPort, timeoutMs) {
  const httpsResult = await testServerUrl(`https://127.0.0.1:${localPort}`, timeoutMs);
  if (httpsResult.ok) return httpsResult;
  const httpResult = await testServerUrl(`http://127.0.0.1:${localPort}`, timeoutMs);
  if (httpResult.ok) return httpResult;
  // « reachable » : un service répond sur ce port, mais ce n'est pas NOVA (ex. Cockpit).
  const reachableResult = [httpsResult, httpResult].find((result) => result.reachable);
  return { ok: false, reachable: Boolean(reachableResult), error: 'NOVA ne répond pas.' };
}

const RESERVED_REMOTE_PORTS = new Set([22, 25, 53, 111, 323, 631]);
const MAX_DISCOVERED_PORTS = 12;

async function discoverListeningSockets(conn) {
  const result = await sshTunnel.runRemoteCommand(
    conn,
    'ss -tlnH 2>/dev/null || /usr/sbin/ss -tlnH 2>/dev/null || true',
    5000,
  );
  if (!result.ok) return [];
  return sshTunnel.parseListeningSockets(result.stdout);
}

async function remoteServiceState(conn) {
  const result = await sshTunnel.runRemoteCommand(
    conn,
    'systemctl is-active nova.service 2>/dev/null || true',
    5000,
  );
  if (!result.ok) return '';
  const value = String(result.stdout || '').split(/\r?\n/)[0].trim().toLowerCase();
  return ['active', 'activating', 'reloading', 'inactive', 'failed', 'deactivating', 'maintenance'].includes(value) ? value : '';
}

/** Message d'erreur détaillé quand SSH fonctionne mais que NOVA ne répond sur aucun port. */
async function novaDiagnostic(conn, config, candidates, tried) {
  const lines = [];
  if (config.autoPort) {
    lines.push(`La connexion SSH fonctionne, mais NOVA ne répond sur aucun des ports testés (${candidates.join(', ')}) du serveur.`);
  } else {
    lines.push(`La connexion SSH fonctionne, mais NOVA ne répond pas sur le port ${config.novaPort} du serveur.`);
  }
  if (tried.length > 0 && tried.every((item) => item.forward === 'blocked')) {
    lines.push('Le serveur SSH refuse les redirections de port. Sur le serveur, vérifiez AllowTcpForwarding dans /etc/ssh/sshd_config, puis rechargez : sudo systemctl reload sshd.');
    return lines.join(' ');
  }
  const state = await remoteServiceState(conn);
  if (state === 'active') {
    lines.push('Le service nova.service est actif, mais son port est introuvable.');
    if (!config.autoPort) {
      lines.push('Le port est peut-être incorrect (8443 par défaut sur Fedora Server, 9090 est souvent Cockpit) : laissez « Port de NOVA » vide pour une détection automatique.');
    } else {
      lines.push('Saisissez le port exact dans « Port de NOVA » (visible sur le serveur avec : sudo ss -tlnp | grep nova).');
    }
  } else if (state) {
    lines.push(`Le service nova.service n’est pas démarré sur le serveur (état : ${state}).`);
    lines.push('Sur le serveur : sudo systemctl status nova --no-pager ; sudo journalctl -u nova -n 30 --no-pager ; sudo systemctl start nova.');
  } else {
    lines.push('Vérifiez que NOVA est démarré sur le serveur (sudo systemctl status nova).');
  }
  if (config.autoPort) {
    const occupied = tried.find((item) => item.port === 9090 && item.forward === 'ok' && item.reachable);
    if (occupied) {
      lines.push('Le port 9090 est déjà occupé par un autre service (souvent Cockpit sur Fedora Server) : utilisez le port 8443 (sudo ./scripts/install.sh --port 8443, ou NOVA_PORT=8443 dans /etc/nova/nova.env puis sudo systemctl restart nova).');
    }
  }
  return lines.join(' ');
}

async function sshAttempt(rawConfig, rawOptions, keep) {
  const normalized = sshTunnel.normalizeSshConfig(rawConfig);
  if (!normalized.ok) return normalized;
  const config = normalized.config;
  const options = rawOptions && typeof rawOptions === 'object' ? rawOptions : {};
  const secrets = resolveSecrets(options);
  const trustFingerprint = typeof options.trustFingerprint === 'string' && options.trustFingerprint
    ? options.trustFingerprint
    : null;

  let privateKey = null;
  if (config.authMethod === 'key') {
    try {
      privateKey = fs.readFileSync(config.keyPath);
    } catch {
      return { ok: false, error: `Clé privée SSH introuvable ou illisible : ${config.keyPath}` };
    }
  } else if (!secrets.password) {
    return { ok: false, error: 'Indiquez le mot de passe SSH.' };
  }

  let connection;
  try {
    connection = await sshTunnel.connectSsh(config, {
      password: secrets.password,
      passphrase: secrets.passphrase,
      privateKey,
      knownHostsPath: knownHostsPath(),
      trustFingerprint,
    });
  } catch (error) {
    if (error && error.hostKey) {
      const info = error.hostKey;
      if (info.status === 'unknown') {
        return {
          ok: false,
          hostKeyUnknown: true,
          host: info.host,
          port: info.port,
          fingerprint: info.fingerprint,
          error: 'Première connexion à ce serveur : validez l’empreinte de sa clé SSH.',
        };
      }
      if (info.status === 'changed') {
        return { ok: false, hostKeyChanged: true, error: error.friendly };
      }
    }
    return { ok: false, error: (error && error.friendly) || `Connexion SSH impossible : ${(error && error.message) || error}` };
  }

  const { conn, fingerprint } = connection;
  const closeConnection = () => {
    try {
      conn.end();
    } catch {
      // déjà fermée
    }
  };

  // Port NOVA : celui saisi, ou détection automatique (9090, 8443, puis ports en écoute
  // sur le serveur trouvés par SSH) si le champ est vide.
  const candidates = sshTunnel.novaPortCandidates(config);
  let parts = null;
  let probe = null;
  let novaPort = null;
  const tried = [];

  const runAttempts = async (list, discovered) => {
    for (const attempt of list) {
      if (tried.some((item) => item.port === attempt.port && item.destHost === attempt.destHost)) continue;
      let forwardError = null;
      let attemptParts;
      try {
        attemptParts = await sshTunnel.createTunnel(conn, attempt.port, attempt.destHost, (error) => {
          if (!forwardError) forwardError = error;
        });
      } catch (error) {
        return `Tunnel SSH impossible : ${(error && error.message) || error}`;
      }
      const attemptProbe = await probeNova(attemptParts.localPort, discovered ? 4000 : undefined);
      if (attemptProbe.ok) {
        parts = attemptParts;
        probe = attemptProbe;
        novaPort = attempt.port;
        return null;
      }
      try {
        attemptParts.server.close();
      } catch {
        // déjà fermé
      }
      const forward = forwardError ? sshTunnel.classifyForwardError(forwardError) : 'ok';
      tried.push({
        port: attempt.port,
        destHost: attempt.destHost,
        forward,
        reachable: Boolean(attemptProbe.reachable),
      });
      // Redirection refusée par sshd : inutile d'essayer les autres ports.
      if (forward === 'blocked') break;
    }
    return null;
  };

  const firstFatal = await runAttempts(
    candidates.map((port) => ({ port, destHost: '127.0.0.1' })),
    false,
  );
  if (firstFatal) {
    closeConnection();
    return { ok: false, error: firstFatal };
  }

  // Détection automatique : si 9090 et 8443 ne répondent pas, essayer aussi les ports
  // réellement en écoute sur le serveur (ex. NOVA configuré sur un autre port).
  if (!probe && config.autoPort && !tried.some((item) => item.forward === 'blocked')) {
    const sockets = await discoverListeningSockets(conn);
    const extras = [];
    for (const socket of sockets) {
      if (RESERVED_REMOTE_PORTS.has(socket.port)) continue;
      if (extras.length >= MAX_DISCOVERED_PORTS) break;
      const destHost = sshTunnel.preferredDestHost(socket);
      const known = candidates.includes(socket.port);
      if (known && destHost === '127.0.0.1') continue;
      extras.push({ port: socket.port, destHost });
      if (!candidates.includes(socket.port)) candidates.push(socket.port);
    }
    if (extras.length > 0) {
      const secondFatal = await runAttempts(extras, true);
      if (secondFatal) {
        closeConnection();
        return { ok: false, error: secondFatal };
      }
    }
  }

  if (!probe || !parts) {
    const error = await novaDiagnostic(conn, config, candidates, tried);
    closeConnection();
    return { ok: false, error };
  }

  // Mémorise le port trouvé (la détection automatique reste active pour la suite).
  config.novaPort = novaPort;
  const detected = Boolean(config.autoPort);
  const portNote = detected
    ? ` (port ${novaPort} détecté automatiquement)`
    : ` (port ${novaPort})`;

  if (!keep) {
    try {
      parts.server.close();
    } catch {
      // déjà fermé
    }
    closeConnection();
    return {
      ok: true,
      url: probe.url,
      fingerprint,
      novaPort,
      autoDetected: detected,
      message: `Connexion SSH et tunnel OK${portNote} — ${probe.message}`,
    };
  }

  closeTunnel();
  const current = { conn, server: parts.server, localPort: parts.localPort, closing: false, config };
  tunnel = current;
  runtimeSecrets = { password: secrets.password, passphrase: secrets.passphrase };
  conn.on('close', () => onTunnelClosed(current));
  conn.on('error', () => onTunnelClosed(current));

  appSettings.ssh = config;
  appSettings.serverUrl = null;
  if (options.remember) {
    const encrypted = encryptSecret({ password: secrets.password, passphrase: secrets.passphrase });
    appSettings.sshSecret = encrypted || null;
  } else {
    appSettings.sshSecret = null;
  }
  // Mémorise la date de sauvegarde des identifiants (expiration 2 jours).
  appSettings.credentialsSavedAt = Date.now();
  saveSettings();

  loadServer(probe.url);
  const extra = options.remember && !appSettings.sshSecret ? ' (mot de passe non mémorisé : coffre Windows indisponible)' : '';
  return {
    ok: true,
    url: probe.url,
    fingerprint,
    novaPort,
    autoDetected: detected,
    storedSecret: Boolean(appSettings.sshSecret),
    message: `Connecté en SSH à ${config.username}@${config.host}${portNote} — ${probe.message}${extra}`,
  };
}

function hasAutoCredentials(config) {
  if (credentialsExpired()) return false;
  if (!config || typeof config !== 'object') return false;
  if (config.authMethod === 'key') return Boolean(config.keyPath) && fs.existsSync(config.keyPath);
  const stored = storedSecrets();
  return Boolean(runtimeSecrets.password || stored.password);
}

async function autoConnectSavedSsh() {
  if (!appSettings.ssh) return;
  if (!hasAutoCredentials(appSettings.ssh)) return;
  const result = await sshAttempt(appSettings.ssh, { remember: Boolean(appSettings.sshSecret) }, true);
  if (!result.ok) {
    lastError = result.error || 'Connexion SSH impossible.';
    if (mainWindow && !mainWindow.isDestroyed()) showConnectPage();
  }
}

/* ------------------------------------------------------------------ Fenêtre principale */
function currentOrigin() {
  const target = activeBaseUrl || appSettings.serverUrl;
  if (!target) return null;
  try {
    return new URL(target).origin;
  } catch {
    return null;
  }
}

function connectPagePath() {
  return path.join(__dirname, 'connect.html');
}

function showConnectPage() {
  if (!mainWindow) return;
  mainWindow.loadFile(connectPagePath()).catch(() => undefined);
}

function loadServer(url) {
  if (!mainWindow) return;
  lastError = null;
  activeBaseUrl = url;
  mainWindow.loadURL(url).catch(() => undefined);
}

function createWindow() {
  mainWindow = new BrowserWindow({
    width: 1360,
    height: 860,
    minWidth: 980,
    minHeight: 640,
    show: false,
    backgroundColor: '#07090F',
    title: 'NOVA Server Manager',
    icon: path.join(__dirname, '..', 'assets', 'icon.ico'),
    autoHideMenuBar: true,
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      webSecurity: true,
      spellcheck: false,
      additionalArguments: [`--nova-app-version=${app.getVersion()}`],
    },
  });

  mainWindow.once('ready-to-show', () => mainWindow.show());
  mainWindow.on('closed', () => {
    mainWindow = null;
  });

  const contents = mainWindow.webContents;

  contents.setWindowOpenHandler(({ url }) => {
    if (/^https:\/\//i.test(url)) shell.openExternal(url);
    return { action: 'deny' };
  });

  contents.on('will-navigate', (event, url) => {
    const localPage = url.startsWith('file://');
    const origin = currentOrigin();
    if (localPage) return;
    if (origin && url.startsWith(origin)) return;
    event.preventDefault();
    if (/^https:\/\//i.test(url)) shell.openExternal(url);
  });

  contents.on('will-attach-webview', (event) => event.preventDefault());

  contents.on('did-fail-load', (_event, errorCode, errorDescription, validatedURL, isMainFrame) => {
    if (!isMainFrame || errorCode === -3) return; // -3 = navigation annulée volontairement
    if (typeof validatedURL === 'string' && validatedURL.startsWith('file://')) return;
    lastError = friendlyNetworkError({ code: String(errorDescription || '').replace('net::ERR_', 'ERR_') }) +
      (/ERR_CERT|ERR_SSL/i.test(errorDescription || '') ? '' : ` (${errorDescription})`);
    showConnectPage();
  });

  contents.on('before-input-event', (event, input) => {
    if (input.type !== 'keyDown') return;
    if (input.key === 'F11') {
      event.preventDefault();
      mainWindow.setFullScreen(!mainWindow.isFullScreen());
    }
    if (input.key === 'F12' && isDev) {
      contents.toggleDevTools();
    }
  });

  Menu.setApplicationMenu(
    Menu.buildFromTemplate([
      {
        label: 'Fichier',
        submenu: [
          {
            label: 'Adresse du serveur…',
            accelerator: 'CmdOrCtrl+,',
            click: () => {
              lastError = null;
              showConnectPage();
            },
          },
          { type: 'separator' },
          { label: 'Rechercher des mises à jour…', click: () => runManualUpdateCheck() },
          { type: 'separator' },
          { label: 'Quitter', role: 'quit' },
        ],
      },
      {
        label: 'Affichage',
        submenu: [
          {
            label: 'Plein écran',
            accelerator: 'F11',
            click: () => mainWindow && mainWindow.setFullScreen(!mainWindow.isFullScreen()),
          },
          { role: 'zoomIn' },
          { role: 'zoomOut' },
          { role: 'resetZoom' },
        ],
      },
      {
        label: 'Aide',
        submenu: [
          {
            label: 'À propos de NOVA Server Manager',
            click: () => {
              new Notification({
                title: 'NOVA Server Manager',
                body: `Version ${app.getVersion()} · Electron ${process.versions.electron}`,
              }).show();
            },
          },
        ],
      },
    ]),
  );

  if (appSettings.ssh) {
    showConnectPage();
    autoConnectSavedSsh();
  } else if (appSettings.serverUrl) {
    loadServer(appSettings.serverUrl);
  } else {
    showConnectPage();
  }
}

/* ------------------------------------------------------------------ Notifications & mises à jour */
function sendUpdateStatus(status) {
  if (mainWindow && !mainWindow.isDestroyed()) {
    mainWindow.webContents.send('nova:update-status', status);
  }
}

function setupUpdaterEvents() {
  autoUpdater.autoDownload = true;
  autoUpdater.autoInstallOnAppQuit = true;
  autoUpdater.allowPrerelease = false;
  autoUpdater.on('checking-for-update', () => sendUpdateStatus({ status: 'checking' }));
  autoUpdater.on('update-available', (info) => sendUpdateStatus({ status: 'available', version: info.version }));
  autoUpdater.on('update-not-available', () => sendUpdateStatus({ status: 'none' }));
  autoUpdater.on('download-progress', (progress) =>
    sendUpdateStatus({ status: 'downloading', percent: Math.round(progress.percent || 0) }),
  );
  autoUpdater.on('update-downloaded', (info) => {
    sendUpdateStatus({ status: 'downloaded', version: info.version });
    try {
      new Notification({
        title: 'Mise à jour prête',
        body: `NOVA ${info.version} sera installé à la prochaine fermeture de l’application.`,
        icon: path.join(__dirname, '..', 'assets', 'icon.png'),
      }).show();
    } catch {
      // notification indisponible
    }
  });
  autoUpdater.on('error', (error) => sendUpdateStatus({ status: 'error', message: String((error && error.message) || error) }));
}

async function runManualUpdateCheck() {
  const result = await checkForUpdates();
  const feed = resolveUpdateFeed();
  const source = feed.provider === 'github' ? `GitHub ${feed.owner}/${feed.repo}` : feed.url;
  try {
    await dialog.showMessageBox(mainWindow, {
      type: result.ok ? 'info' : 'warning',
      title: 'Mises à jour',
      message: result.ok ? 'Recherche de mise à jour lancée.' : 'Recherche impossible.',
      detail: `${result.message}\n\nSource : ${source}\nVersion installée : ${app.getVersion()}`,
      buttons: ['OK'],
    });
  } catch {
    // dialogue indisponible
  }
}

function resolveUpdateFeed() {
  const configured = normalizeUpdateUrl(appSettings.updateUrl || process.env.NOVA_UPDATE_URL || '');
  return configured ? { provider: 'generic', url: configured } : githubFeed();
}

async function checkForUpdates() {
  if (!app.isPackaged) {
    return { ok: false, message: 'La mise à jour automatique est disponible uniquement dans l’application installée.' };
  }
  const feed = resolveUpdateFeed();
  if (!feed) {
    return {
      ok: false,
      message: 'Aucune source de mise à jour configurée. Définissez NOVA_UPDATE_URL (HTTPS), NOVA_UPDATE_REPO (owner/depot) ou updateUrl dans settings.json.',
    };
  }
  try {
    applyUpdateToken();
    autoUpdater.setFeedURL(feed);
    await autoUpdater.checkForUpdates();
    return { ok: true, message: 'Recherche de mise à jour lancée. Vous serez averti si une nouvelle version est disponible.' };
  } catch (error) {
    return { ok: false, message: `Vérification impossible : ${String((error && error.message) || error)}` };
  }
}

function silentUpdateCheck() {
  if (!app.isPackaged) return;
  const feed = resolveUpdateFeed();
  if (!feed) return;
  setTimeout(async () => {
    try {
      applyUpdateToken();
      autoUpdater.setFeedURL(feed);
      await autoUpdater.checkForUpdates();
    } catch {
      // échec silencieux au démarrage
    }
  }, 15000);
}

/* ------------------------------------------------------------------ IPC */
function registerIpc() {
  ipcMain.handle('nova:get-settings', () => {
    const sshLabel = appSettings.ssh
      ? `SSH ${appSettings.ssh.username}@${appSettings.ssh.host} (tunnel local)`
      : null;
    return {
      serverUrl: appSettings.serverUrl || sshLabel,
      connectionLabel: appSettings.serverUrl || sshLabel || null,
      serverUrlConfigured: Boolean(appSettings.serverUrl || appSettings.ssh),
      mode: appSettings.ssh ? 'ssh' : appSettings.serverUrl ? 'direct' : null,
      ssh: appSettings.ssh,
      hasStoredSecret: Boolean(appSettings.sshSecret),
      canRemember: canEncryptSecret(),
      autoStart: app.getLoginItemSettings().openAtLogin,
      updateUrl: appSettings.updateUrl || null,
      versions: { app: app.getVersion(), electron: process.versions.electron, chrome: process.versions.chrome },
      isPackaged: app.isPackaged,
    };
  });

  ipcMain.handle('nova:test-server', (_event, url) => testServer(url));

  ipcMain.handle('nova:test-ssh', async (_event, config, options) => {
    try {
      return await sshAttempt(config, options, false);
    } catch (error) {
      return { ok: false, error: `Connexion SSH impossible : ${(error && error.message) || error}` };
    }
  });

  ipcMain.handle('nova:connect-ssh', async (_event, config, options) => {
    try {
      return await sshAttempt(config, options, true);
    } catch (error) {
      return { ok: false, error: `Connexion SSH impossible : ${(error && error.message) || error}` };
    }
  });

  ipcMain.handle('nova:choose-key-file', async () => {
    try {
      const result = await dialog.showOpenDialog(mainWindow, {
        title: 'Choisir la clé privée SSH',
        properties: ['openFile'],
      });
      if (result.canceled || !result.filePaths || result.filePaths.length === 0) return null;
      return result.filePaths[0];
    } catch {
      return null;
    }
  });

  ipcMain.handle('nova:save-server', async (_event, rawUrl) => {
    const normalized = normalizeServerUrl(rawUrl);
    if (!normalized.ok) return normalized;
    closeTunnel();
    appSettings.serverUrl = normalized.url;
    appSettings.ssh = null;
    appSettings.sshSecret = null;
    appSettings.credentialsSavedAt = Date.now();
    saveSettings();
    loadServer(normalized.url);
    return { ok: true, url: normalized.url };
  });

  ipcMain.handle('nova:get-last-error', () => lastError);

  ipcMain.handle('nova:set-autostart', (_event, enabled) => {
    const value = Boolean(enabled);
    app.setLoginItemSettings({ openAtLogin: value, path: process.execPath, args: [] });
    appSettings.autoStart = value;
    saveSettings();
    return { autoStart: app.getLoginItemSettings().openAtLogin };
  });

  ipcMain.handle('nova:check-updates', () => checkForUpdates());

  ipcMain.on('nova:open-server-settings', () => {
    lastError = null;
    showConnectPage();
  });

  ipcMain.on('nova:notify', (_event, payload) => {
    try {
      if (!Notification.isSupported()) return;
      const title = String((payload && payload.title) || 'NOVA').slice(0, 180);
      const body = String((payload && payload.body) || '').slice(0, 800);
      new Notification({ title, body, icon: path.join(__dirname, '..', 'assets', 'icon.png') }).show();
    } catch {
      // notification indisponible
    }
  });

  ipcMain.on('nova:set-fullscreen', (_event, enabled) => {
    if (mainWindow) mainWindow.setFullScreen(Boolean(enabled));
  });

  ipcMain.on('nova:toggle-fullscreen', () => {
    if (mainWindow) mainWindow.setFullScreen(!mainWindow.isFullScreen());
  });
}

/* ------------------------------------------------------------------ Cycle de vie */
const gotLock = app.requestSingleInstanceLock();
if (!gotLock) {
  app.quit();
} else {
  app.on('second-instance', () => {
    if (mainWindow) {
      if (mainWindow.isMinimized()) mainWindow.restore();
      mainWindow.focus();
    }
  });

  // Certificat du serveur configuré (ou du tunnel local) accepté automatiquement.
  // Les autres hôtes gardent la vérification par défaut.
  app.on('certificate-error', (event, _webContents, url, _error, _certificate, callback) => {
    let host = '';
    try {
      host = new URL(url).hostname;
    } catch {
      host = '';
    }
    if (isTrustedCertHost(host)) {
      event.preventDefault();
      callback(true);
      return;
    }
    callback(false);
  });

  app.whenReady().then(() => {
    loadSettings();
    // Toutes les requêtes HTTPS vers le serveur configuré ou le tunnel local
    // (page, API, WebSocket) acceptent son certificat sans vérification.
    session.defaultSession.setCertificateVerifyProc((request, callback) => {
      const requested = String((request && request.hostname) || '').toLowerCase().replace(/^\[|\]$/g, '');
      if (requested && isTrustedCertHost(requested)) {
        callback(0);
        return;
      }
      callback(-3);
    });
    session.defaultSession.setPermissionRequestHandler((_wc, permission, callback) => {
      callback(['notifications', 'fullscreen', 'clipboard-sanitized-write'].includes(permission));
    });
    session.defaultSession.setPermissionCheckHandler((_wc, permission) => {
      return ['notifications', 'fullscreen', 'clipboard-sanitized-write'].includes(permission);
    });
    registerIpc();
    setupUpdaterEvents();

    if (appSettings.autoStart) {
      app.setLoginItemSettings({ openAtLogin: true, path: process.execPath, args: [] });
    }

    createWindow();
    silentUpdateCheck();

    app.on('activate', () => {
      if (BrowserWindow.getAllWindows().length === 0) createWindow();
    });
  });

  app.on('before-quit', () => {
    closeTunnel();
  });

  app.on('window-all-closed', () => {
    if (process.platform !== 'darwin') app.quit();
  });
}
