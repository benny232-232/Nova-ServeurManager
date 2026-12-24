'use strict';

/**
 * Pont sécurisé entre l'interface NOVA et Electron.
 * Aucune API Node.js n'est exposée à la page : uniquement des fonctions contrôlées.
 */

const { contextBridge, ipcRenderer } = require('electron');

const versionArg = process.argv.find((arg) => arg.startsWith('--nova-app-version='));
const appVersion = versionArg ? versionArg.split('=').slice(1).join('=') : '1.0.0';

contextBridge.exposeInMainWorld('novaDesktop', {
  isDesktop: true,
  platform: process.platform,
  versions: {
    app: appVersion,
    electron: process.versions.electron,
    chrome: process.versions.chrome,
  },
  notify: (title, body) => {
    ipcRenderer.send('nova:notify', {
      title: String(title || 'NOVA').slice(0, 200),
      body: String(body || '').slice(0, 1000),
    });
  },
  getSettings: () => ipcRenderer.invoke('nova:get-settings'),
  setAutoStart: (enabled) => ipcRenderer.invoke('nova:set-autostart', Boolean(enabled)),
  openServerSettings: () => ipcRenderer.send('nova:open-server-settings'),
  checkForUpdates: () => ipcRenderer.invoke('nova:check-updates'),
  onUpdateStatus: (callback) => {
    if (typeof callback !== 'function') return () => undefined;
    const listener = (_event, status) => callback(status);
    ipcRenderer.on('nova:update-status', listener);
    return () => ipcRenderer.removeListener('nova:update-status', listener);
  },
  setFullScreen: (enabled) => ipcRenderer.send('nova:set-fullscreen', Boolean(enabled)),
  toggleFullScreen: () => ipcRenderer.send('nova:toggle-fullscreen'),
  testServer: (url) => ipcRenderer.invoke('nova:test-server', String(url || '')),
  saveServer: (url) => ipcRenderer.invoke('nova:save-server', String(url || '')),
  testSsh: (config, options) => ipcRenderer.invoke('nova:test-ssh', config, options),
  connectSsh: (config, options) => ipcRenderer.invoke('nova:connect-ssh', config, options),
  chooseKeyFile: () => ipcRenderer.invoke('nova:choose-key-file'),
  getLastError: () => ipcRenderer.invoke('nova:get-last-error'),
});
