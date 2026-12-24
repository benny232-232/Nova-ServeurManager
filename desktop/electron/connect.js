'use strict';

/**
 * Interface de la page « Connexion au serveur » (application Windows).
 *
 * Ce fichier ne touche pas à la sécurité : il appelle uniquement les fonctions
 * exposées par preload.js (testSsh / connectSsh / testServer / saveServer).
 * Aucun mot de passe n'est stocké ni journalisé ici.
 */
(function () {
  // novaPort vide = détection automatique (9090, puis 8443).
  // Exemples imaginaires (documentation) : à remplacer par les valeurs de votre serveur.
  const DEFAULTS = { host: '192.0.2.10', port: '22', username: 'nova-admin', novaPort: '' };

  const $ = (id) => document.getElementById(id);

  const tabSsh = $('tab-ssh');
  const tabDirect = $('tab-direct');
  const sshForm = $('ssh-form');
  const directForm = $('direct-form');

  const hostInput = $('ssh-host');
  const portInput = $('ssh-port');
  const userInput = $('ssh-user');
  const authSelect = $('ssh-auth');
  const authPassword = $('auth-password');
  const authKey = $('auth-key');
  const novaPortInput = $('nova-port');
  const passwordRow = $('password-row');
  const passwordInput = $('ssh-password');
  const togglePassword = $('toggle-password');
  const capsWarning = $('caps-warning');
  const keyRows = $('key-rows');
  const keyInput = $('ssh-key');
  const passphraseInput = $('ssh-passphrase');
  const browseKeyButton = $('browse-key');
  const rememberInput = $('ssh-remember');
  const sshTestButton = $('ssh-test');
  const sshConnectButton = $('ssh-connect');

  const urlInput = $('url');
  const directTestButton = $('test');
  const directConnectButton = $('connect');

  const trustPanel = $('trust-panel');
  const trustFingerprintBox = $('trust-fp');
  const trustAcceptButton = $('trust-accept');
  const trustCancelButton = $('trust-cancel');

  const messageBox = $('message');
  const statusPill = $('status-pill');
  const statusText = $('status-text');
  const stepList = $('step-list');

  let mode = 'ssh';
  let busy = false;
  let pendingTrust = null;
  let hasStoredSecret = false;
  let lastRun = null;

  /* ── État de la pastille ── */
  function setStatus(state, text) {
    statusPill.dataset.state = state;
    statusText.textContent = text;
  }

  function setBusy(value) {
    busy = Boolean(value);
    document.body.classList.toggle('busy', busy);
    [
      sshTestButton,
      sshConnectButton,
      directTestButton,
      directConnectButton,
      browseKeyButton,
      trustAcceptButton,
      trustCancelButton,
    ].forEach((button) => {
      if (button) button.disabled = busy;
    });
  }

  /* ── Messages ── */
  function showMessage(tone, text, retry) {
    messageBox.className = `message show ${tone}`;
    messageBox.textContent = text;
    if (tone === 'error' && typeof retry === 'function') {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'retry';
      button.textContent = 'Réessayer';
      button.addEventListener('click', () => {
        clearMessage();
        retry();
      });
      messageBox.appendChild(button);
    }
  }

  function clearMessage() {
    messageBox.className = 'message';
    messageBox.textContent = '';
  }

  /* ── Étapes du test ── */
  function stepElements() {
    return Array.from(stepList.querySelectorAll('li'));
  }

  function resetSteps(visible) {
    stepList.hidden = !visible;
    for (const item of stepElements()) {
      item.dataset.state = 'pending';
      const detail = item.querySelector('.detail');
      if (detail) detail.textContent = '';
    }
  }

  function setStep(index, state, detail) {
    const item = stepList.querySelector(`li[data-step="${index}"]`);
    if (!item) return;
    item.dataset.state = state;
    const slot = item.querySelector('.detail');
    if (slot && detail !== undefined) slot.textContent = detail;
  }

  function markStepsOk(result, config, action) {
    const target = `${config.host}:${config.port}`;
    setStep(1, 'ok', `SSH joint : ${target}`);
    setStep(2, 'ok', result.fingerprint ? `SHA-256 ${result.fingerprint}` : 'Clé d’hôte déjà approuvée');
    setStep(3, 'ok', `${config.username} · ${config.authMethod === 'key' ? 'clé SSH' : 'mot de passe'}`);
    if (result.novaPort) {
      setStep(4, 'ok', `NOVA sur le port ${result.novaPort}${result.autoDetected ? ' (détecté)' : ''} · ${result.url || ''}`.trim());
    } else {
      setStep(4, 'warn', 'Aucun port NOVA renvoyé par l’application.');
    }
    setStatus('ok', action === 'test' ? 'Tunnel vérifié' : 'Tunnel chiffré');
  }

  /* ── Classification des erreurs réelles ──
     L'application ne renvoie pas d'événement par étape : on associe les messages
     réellement produits par ssh-tunnel.js / main.js à l'étape concernée. */
  function classifyError(message) {
    const text = String(message || '');
    if (/introuvable|injoignable|refusée par|Délai dépassé|réseau|ENOTFOUND|ECONNREFUSED|ETIMEDOUT|EHOSTUNREACH/i.test(text)) {
      return { known: true, step: 1, solution: 'Vérifiez l’adresse, le réseau et que SSH écoute sur ce port.' };
    }
    if (/Authentification|mot de passe incorrect|clé refusée|phrase secrète|Clé privée SSH illisible/i.test(text)) {
      return { known: true, step: 3, solution: 'Vérifiez le nom d’utilisateur et le mot de passe (ou la clé) du compte Linux.' };
    }
    if (/NOVA|nova\.service|redirections de port|AllowTcpForwarding|port/i.test(text)) {
      return { known: true, step: 4, solution: 'Démarrez NOVA sur le serveur, ou indiquez son port dans « Options avancées ».' };
    }
    // Message non reconnu : aucune étape n'est affirmée, le bandeau donne la cause réelle.
    return { known: false, step: 0, solution: '' };
  }

  function applyFailure(result) {
    if (result && result.hostKeyChanged) {
      setStep(1, 'ok', 'SSH joint');
      setStep(2, 'error', 'Clé d’hôte modifiée : connexion refusée.');
      setStatus('error', 'Échec');
      return;
    }
    const message = (result && result.error) || 'Connexion SSH impossible.';
    const info = classifyError(message);
    if (!info.known) {
      // Étape inconnue : on n'invente aucun état intermédiaire.
      for (let index = 1; index <= 4; index += 1) setStep(index, 'pending', '');
      setStatus('error', 'Échec');
      return;
    }
    for (let index = 1; index < info.step; index += 1) setStep(index, 'ok', 'Confirmé par l’erreur renvoyée');
    setStep(info.step, 'error', `${message} — ${info.solution}`);
    for (let index = info.step + 1; index <= 4; index += 1) setStep(index, 'pending', '');
    setStatus('error', 'Échec');
  }

  /* ── Champs ── */
  function fieldError(inputId, errorId, message) {
    const input = $(inputId);
    const slot = $(errorId);
    if (input) {
      if (message) input.setAttribute('aria-invalid', 'true');
      else input.removeAttribute('aria-invalid');
    }
    if (slot) {
      slot.textContent = message || '';
      slot.hidden = !message;
    }
  }

  function clearFieldErrors() {
    [
      ['ssh-host', 'err-host'],
      ['ssh-port', 'err-port'],
      ['ssh-user', 'err-user'],
      ['ssh-password', 'err-password'],
      ['ssh-key', 'err-key'],
      ['nova-port', 'err-nova-port'],
      ['url', 'err-url'],
    ].forEach(([input, slot]) => fieldError(input, slot, ''));
  }

  function isIpv4(value) {
    const parts = value.split('.');
    return parts.length === 4 && parts.every((part) => /^\d{1,3}$/.test(part) && Number(part) <= 255);
  }

  function isIpv6(value) {
    const bare = value.replace(/^\[|\]$/g, '');
    return bare.includes(':') && /^[0-9a-fA-F:.]+$/.test(bare) && bare.split(':').length >= 3;
  }

  function validateSsh() {
    clearFieldErrors();
    const errors = [];
    const host = hostInput.value.trim();
    if (!host) errors.push([hostInput, 'err-host', 'Indiquez l’adresse du serveur.']);
    else if (!isIpv4(host) && !isIpv6(host) && !/^[A-Za-z0-9]([A-Za-z0-9.-]{0,251}[A-Za-z0-9])?$/.test(host)) {
      errors.push([hostInput, 'err-host', 'Adresse invalide : IPv4, IPv6 ou nom d’hôte, sans port.']);
    }

    const portText = portInput.value.trim();
    const port = Number(portText);
    if (!/^\d+$/.test(portText) || port < 1 || port > 65535) {
      errors.push([portInput, 'err-port', 'Le port SSH doit être un nombre entre 1 et 65535.']);
    }

    const user = userInput.value.trim();
    if (!user) errors.push([userInput, 'err-user', 'Indiquez l’utilisateur Linux.']);
    else if (!/^[a-z_][a-z0-9_-]{0,31}$/.test(user)) {
      errors.push([userInput, 'err-user', 'Nom invalide : minuscules, chiffres, _ et -, 32 caractères maximum.']);
    }

    const novaText = novaPortInput.value.trim();
    if (novaText && !/^auto$/i.test(novaText)) {
      const novaPort = Number(novaText);
      if (!/^\d+$/.test(novaText) || novaPort < 1 || novaPort > 65535) {
        errors.push([novaPortInput, 'err-nova-port', 'Port invalide : 1 à 65535, ou vide pour la détection automatique.']);
      }
    }

    if (authSelect.value === 'key') {
      if (!keyInput.value.trim()) errors.push([keyInput, 'err-key', 'Choisissez un fichier de clé privée SSH.']);
    } else if (!passwordInput.value && !hasStoredSecret) {
      errors.push([passwordInput, 'err-password', 'Indiquez le mot de passe SSH.']);
    }

    if (errors.length > 0) {
      for (const [input, slot, message] of errors) fieldError(input.id, slot, message);
      errors[0][0].focus();
      return false;
    }
    return true;
  }

  function validateDirect() {
    clearFieldErrors();
    const value = urlInput.value.trim();
    if (!value) {
      fieldError('url', 'err-url', 'Indiquez l’adresse du serveur.');
      urlInput.focus();
      return false;
    }
    let parsed = null;
    try {
      parsed = new URL(value);
    } catch {
      parsed = null;
    }
    if (!parsed || !/^https?:$/.test(parsed.protocol) || !parsed.hostname) {
      fieldError('url', 'err-url', 'Adresse invalide : commencez par http:// ou https://, puis l’hôte et le port.');
      urlInput.focus();
      return false;
    }
    return true;
  }

  /* ── Lecture des champs ── */
  function readSshConfig() {
    const novaPortText = String(novaPortInput.value || '').trim();
    return {
      host: hostInput.value.trim(),
      port: Number(String(portInput.value || '').trim()),
      username: userInput.value.trim(),
      // null = laisser l'application détecter le port de NOVA (9090, puis 8443).
      novaPort: novaPortText === '' || /^auto$/i.test(novaPortText) ? null : Number(novaPortText),
      authMethod: authSelect.value === 'key' ? 'key' : 'password',
      keyPath: keyInput.value.trim(),
    };
  }

  function readSshOptions() {
    return {
      password: passwordInput.value,
      passphrase: passphraseInput.value,
      remember: Boolean(rememberInput.checked),
    };
  }

  /* ── Authentification segmentée ── */
  function setAuthMethod(method) {
    const useKey = method === 'key';
    authSelect.value = useKey ? 'key' : 'password';
    authPassword.setAttribute('aria-pressed', String(!useKey));
    authKey.setAttribute('aria-pressed', String(useKey));
    passwordRow.hidden = useKey;
    keyRows.hidden = !useKey;
    fieldError('ssh-password', 'err-password', '');
    fieldError('ssh-key', 'err-key', '');
    if (useKey) keyInput.focus();
    else passwordInput.focus();
  }

  function hideCaps() {
    capsWarning.hidden = true;
  }

  function updateCaps(event) {
    if (!event.getModifierState) return;
    capsWarning.hidden = !event.getModifierState('CapsLock');
  }

  /* ── Clé d'hôte inconnue ── */
  function hideTrust() {
    trustPanel.hidden = true;
    trustFingerprintBox.textContent = '';
    pendingTrust = null;
  }

  function askTrust(result, action, config, options) {
    pendingTrust = { action, config, options, fingerprint: result.fingerprint };
    trustFingerprintBox.textContent = `${result.fingerprint}\n${result.host}:${result.port}`;
    trustPanel.hidden = false;
    setStep(1, 'ok', `SSH joint : ${result.host}:${result.port}`);
    setStep(2, 'warn', `Nouvelle empreinte : ${result.fingerprint}`);
    setStep(3, 'pending', '');
    setStep(4, 'pending', '');
    setStatus('wait', 'Validation requise');
    showMessage('info', 'Clé d’hôte inconnue : comparez l’empreinte SHA-256 ci-dessus avec celle du serveur, puis validez.');
  }

  function reportSshSuccess(result, action) {
    hideTrust();
    if (action === 'test') {
      markStepsOk(result, readSshConfig(), action);
      showMessage('ok', `${result.message || 'Test réussi.'}\nTunnel local : ${result.url}`);
    } else {
      markStepsOk(result, readSshConfig(), action);
      passwordInput.value = '';
      document.body.classList.add('success');
      window.setTimeout(() => document.body.classList.remove('success'), 500);
      showMessage('ok', result.message || 'Connexion établie. Chargement de NOVA…');
    }
  }

  /* ── Exécution ── */
  async function runSsh(action, optionsOverride) {
    if (busy) return;
    if (!validateSsh()) return;
    const config = readSshConfig();
    const options = optionsOverride || readSshOptions();
    lastRun = () => runSsh(action);
    clearMessage();
    hideTrust();
    resetSteps(true);
    setBusy(true);
    setStatus('wait', action === 'test' ? 'Test en cours' : 'Connexion…');
    setStep(1, 'running', `Connexion SSH à ${config.host}:${config.port}…`);
    showMessage('info', action === 'test' ? 'Test de la connexion SSH…' : 'Connexion SSH et ouverture du tunnel…');
    try {
      const result = action === 'test'
        ? await window.novaDesktop.testSsh(config, options)
        : await window.novaDesktop.connectSsh(config, options);
      if (result && result.ok) {
        reportSshSuccess(result, action);
      } else if (result && result.hostKeyUnknown) {
        askTrust(result, action, config, options);
      } else {
        applyFailure(result);
        showMessage('error', (result && result.error) || 'Connexion SSH impossible.', lastRun);
      }
    } catch (error) {
      const message = `Erreur : ${String((error && error.message) || error)}`;
      applyFailure({ error: message });
      showMessage('error', message, lastRun);
    } finally {
      setBusy(false);
      // Une clé d'hôte à valider garde son état « attention ».
      if (statusPill.dataset.state === 'wait' && !pendingTrust) setStatus('idle', 'Non connecté');
    }
  }

  async function runDirect(action) {
    if (busy) return;
    if (!validateDirect()) return;
    lastRun = () => runDirect(action);
    clearMessage();
    resetSteps(false);
    setBusy(true);
    setStatus('wait', 'Connexion…');
    const value = urlInput.value.trim();
    showMessage('info', 'Connexion au serveur…');
    try {
      const checked = await window.novaDesktop.testServer(value);
      if (!checked.ok) {
        setStatus('error', 'Échec');
        showMessage('error', checked.error || 'Serveur NOVA injoignable.', lastRun);
        return;
      }
      if (action === 'test') {
        setStatus('ok', 'Serveur joignable');
        showMessage('ok', `${checked.message || 'Connexion OK.'}\nAdresse : ${checked.url || value}`);
        return;
      }
      const saved = await window.novaDesktop.saveServer(checked.url || value);
      if (!saved.ok) {
        setStatus('error', 'Échec');
        showMessage('error', saved.error || 'Adresse refusée.', lastRun);
        return;
      }
      setStatus('ok', 'Connecté');
      document.body.classList.add('success');
      window.setTimeout(() => document.body.classList.remove('success'), 500);
      showMessage('ok', 'Connexion établie. Chargement de NOVA…');
    } catch (error) {
      setStatus('error', 'Échec');
      showMessage('error', `Erreur : ${String((error && error.message) || error)}`, lastRun);
    } finally {
      setBusy(false);
    }
  }

  /* ── Onglets ── */
  function setMode(next, focusTab) {
    mode = next === 'direct' ? 'direct' : 'ssh';
    const isSsh = mode === 'ssh';
    tabSsh.classList.toggle('active', isSsh);
    tabDirect.classList.toggle('active', !isSsh);
    tabSsh.setAttribute('aria-selected', String(isSsh));
    tabDirect.setAttribute('aria-selected', String(!isSsh));
    tabSsh.tabIndex = isSsh ? 0 : -1;
    tabDirect.tabIndex = isSsh ? -1 : 0;
    sshForm.hidden = !isSsh;
    directForm.hidden = isSsh;
    if (focusTab) (isSsh ? tabSsh : tabDirect).focus();
    hideTrust();
    clearMessage();
    clearFieldErrors();
    if (!isSsh) resetSteps(false);
    setStatus('idle', 'Non connecté');
  }

  /* ── Initialisation ── */
  function applyDefaultSshFields() {
    hostInput.value = DEFAULTS.host;
    portInput.value = DEFAULTS.port;
    userInput.value = DEFAULTS.username;
    novaPortInput.value = DEFAULTS.novaPort;
    authSelect.value = 'password';
    urlInput.value = 'https://';
  }

  async function init() {
    applyDefaultSshFields();
    setAuthMethod('password');
    setStatus('idle', 'Non connecté');
    resetSteps(false);
    if (!window.novaDesktop) {
      showMessage('error', 'Le pont sécurisé Electron est indisponible.');
      return;
    }
    try {
      const [settings, lastError] = await Promise.all([
        window.novaDesktop.getSettings(),
        window.novaDesktop.getLastError(),
      ]);
      const saved = settings && typeof settings === 'object' ? settings : {};
      // Réglage d'effets visuels déjà stocké par l'application (aucun nouveau stockage).
      if (saved.effects === 'reduced' || saved.effects === 'none') {
        document.documentElement.dataset.effects = saved.effects;
      }
      const ssh = saved.ssh && typeof saved.ssh === 'object' ? saved.ssh : null;
      hasStoredSecret = Boolean(saved.hasStoredSecret);
      if (ssh) {
        hostInput.value = ssh.host || DEFAULTS.host;
        portInput.value = String(ssh.port || DEFAULTS.port);
        userInput.value = ssh.username || DEFAULTS.username;
        novaPortInput.value = ssh.autoPort || !ssh.novaPort ? '' : String(ssh.novaPort);
        keyInput.value = ssh.keyPath || '';
        setAuthMethod(ssh.authMethod === 'key' ? 'key' : 'password');
      }
      rememberInput.checked = Boolean(saved.hasStoredSecret);
      if (saved.canRemember === false) {
        rememberInput.disabled = true;
        rememberInput.checked = false;
        rememberInput.parentElement.title = 'Coffre de chiffrement Windows indisponible : le secret reste en mémoire pour cette session.';
      }
      if (saved.mode === 'direct') {
        setMode('direct');
        urlInput.value = typeof saved.serverUrl === 'string' && /^https?:\/\//i.test(saved.serverUrl)
          ? saved.serverUrl
          : 'https://';
      } else {
        setMode('ssh');
      }
      if (lastError) {
        setStatus('error', 'Échec');
        showMessage('error', `Connexion au serveur impossible : ${lastError}`);
      }
      if (mode === 'direct') {
        urlInput.focus();
        urlInput.select();
      } else if (authSelect.value === 'key') {
        keyInput.focus();
      } else {
        passwordInput.focus();
      }
    } catch {
      setMode('ssh');
      setAuthMethod('password');
    }
  }

  /* ── Événements ── */
  tabSsh.addEventListener('click', () => setMode('ssh'));
  tabDirect.addEventListener('click', () => setMode('direct'));
  [tabSsh, tabDirect].forEach((tab) => {
    tab.addEventListener('keydown', (event) => {
      if (event.key === 'ArrowRight' || event.key === 'ArrowLeft') {
        event.preventDefault();
        setMode(mode === 'ssh' ? 'direct' : 'ssh', true);
      }
    });
  });

  authPassword.addEventListener('click', () => setAuthMethod('password'));
  authKey.addEventListener('click', () => setAuthMethod('key'));

  togglePassword.addEventListener('click', () => {
    const shown = passwordInput.type === 'text';
    passwordInput.type = shown ? 'password' : 'text';
    togglePassword.textContent = shown ? 'Afficher' : 'Masquer';
    togglePassword.setAttribute('aria-pressed', String(!shown));
    togglePassword.setAttribute('aria-label', shown ? 'Afficher le mot de passe' : 'Masquer le mot de passe');
    passwordInput.focus();
  });

  [passwordInput, passphraseInput].forEach((input) => {
    input.addEventListener('keyup', updateCaps);
    input.addEventListener('keydown', updateCaps);
    input.addEventListener('blur', hideCaps);
  });

  // Efface l'erreur du champ dès que l'utilisateur le corrige.
  [
    ['ssh-host', 'err-host'],
    ['ssh-port', 'err-port'],
    ['ssh-user', 'err-user'],
    ['ssh-password', 'err-password'],
    ['ssh-key', 'err-key'],
    ['nova-port', 'err-nova-port'],
    ['url', 'err-url'],
  ].forEach(([inputId, errorId]) => {
    const input = $(inputId);
    if (!input) return;
    input.addEventListener('input', () => fieldError(inputId, errorId, ''));
  });

  sshTestButton.addEventListener('click', () => {
    void runSsh('test');
  });

  sshForm.addEventListener('submit', (event) => {
    event.preventDefault();
    void runSsh('connect');
  });

  browseKeyButton.addEventListener('click', async () => {
    clearMessage();
    try {
      const file = await window.novaDesktop.chooseKeyFile();
      if (file) {
        keyInput.value = file;
        fieldError('ssh-key', 'err-key', '');
      }
    } catch (error) {
      showMessage('error', `Erreur : ${String((error && error.message) || error)}`);
    }
  });

  trustAcceptButton.addEventListener('click', async () => {
    if (busy || !pendingTrust) return;
    const pending = pendingTrust;
    trustPanel.hidden = true;
    trustFingerprintBox.textContent = '';
    pendingTrust = null;
    clearMessage();
    setBusy(true);
    setStatus('wait', 'Validation…');
    showMessage('info', pending.action === 'test' ? 'Validation de la clé et test…' : 'Validation de la clé et connexion…');
    try {
      const options = { ...pending.options, trustFingerprint: pending.fingerprint };
      const result = pending.action === 'test'
        ? await window.novaDesktop.testSsh(pending.config, options)
        : await window.novaDesktop.connectSsh(pending.config, options);
      if (result && result.ok) {
        reportSshSuccess(result, pending.action);
      } else {
        applyFailure(result);
        showMessage('error', (result && result.error) || 'Connexion SSH impossible.', lastRun);
      }
    } catch (error) {
      showMessage('error', `Erreur : ${String((error && error.message) || error)}`, lastRun);
    } finally {
      setBusy(false);
    }
  });

  trustCancelButton.addEventListener('click', () => {
    hideTrust();
    setStatus('idle', 'Non connecté');
    resetSteps(false);
    showMessage('info', 'Connexion annulée. La clé du serveur n’a pas été enregistrée.');
  });

  /* ── Mode adresse directe ── */
  directTestButton.addEventListener('click', () => {
    void runDirect('test');
  });

  directForm.addEventListener('submit', (event) => {
    event.preventDefault();
    void runDirect('connect');
  });

  void init();
})();
