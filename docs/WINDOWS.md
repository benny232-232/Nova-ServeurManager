# Application Windows (Electron) — construction et utilisation

L'application Windows **NOVA Server Manager** est une fenêtre native Electron qui charge l'interface NOVA servie par votre serveur Fedora. Elle se connecte de deux façons :

- **SSH (recommandée, comme Celestech Server Manager)** : connexion SSH au serveur Fedora avec votre compte Linux (par défaut `192.0.2.10`, port 22, `nova-admin`, mot de passe ou clé privée), vérification de la clé d'hôte, puis tunnel TCP local vers le port de NOVA (`8443` par défaut ; `9090` est souvent Cockpit sur Fedora Server). Aucun port à ouvrir, aucun certificat à approuver.
- **Adresse directe HTTPS/HTTP** : l'application charge l'interface servie par le serveur et accepte automatiquement son certificat (auto-signé accepté).

Elle n'embarque aucun secret en clair : le mot de passe SSH n'est mémorisé, si vous le demandez, que chiffré par le compte Windows (DPAPI via `safeStorage`) ; sinon il reste en mémoire pour la session. Les dépendances incluent `ssh2`. 

---

## 1. Construire l'installateur `.exe`

Prérequis sur la machine Windows de build :

- Windows 10/11 x64
- [Node.js 20 LTS ou supérieur](https://nodejs.org/) (npm inclus)
- Accès Internet pour télécharger Electron et NSIS (première construction)

```powershell
cd D:\jeux\nova\desktop
npm install
npm run dist:win
```

Résultat : `desktop\release\NOVA-Server-Manager-Setup-1.0.0.exe` (installateur NSIS x64).

> Raccourci sans droits administrateur : double-cliquez sur **`construire-installateur.bat`** à la racine de `nova`. Il utilise le Node.js 20 portable installé par `installer-nova.bat` (`%LOCALAPPDATA%\NOVA\node20`), exécute `npm install` si besoin puis `npm run dist:win`, et affiche le chemin de l'installateur. La première construction télécharge Electron et NSIS dans `%LOCALAPPDATA%` (connexion Internet requise).

> Pour tout faire en un seul double-clic, utilisez **`installer-nova.bat`** à la racine du dossier `nova` : il installe Node.js 20 LTS s'il manque ou est trop ancien, en version portable dans `%LOCALAPPDATA%\NOVA\node20` (archive ZIP incluse dans `node20\`, sinon téléchargée depuis nodejs.org et vérifiée par empreinte SHA-256). **Aucun droit administrateur n'est demandé** : pas d'installation système, pas de modification du PATH Windows. Il lance ensuite **`lancer-nova.bat`**, qui ouvre la version présente dans le dossier : `desktop\release\win-unpacked\NOVA Server Manager.exe` sinon les sources via Electron (avec `npm install` au premier démarrage pour Electron et le module SSH `ssh2`), sinon l'application installée ; si les dépendances manquent et que Node.js est absent, il indique de lancer `installer-nova.bat`.

Autres scripts :

| Commande | Effet |
| --- | --- |
| `npm start` | Lance l'application sans la packager (développement) |
| `npm run dist:win` | Installateur NSIS x64 dans `release/` |
| `npm run dist:portable` | Version portable `.exe` |
| `npm run pack` | Dossier non compressé (`release\win-unpacked\`) pour test rapide |

Caractéristiques de l'installateur :

- Installation par utilisateur (pas besoin de droits administrateur), choix du dossier d'installation.
- Raccourci sur le Bureau et dans le menu Démarrer (`NOVA Server Manager`).
- Icône `assets/icon.ico` (générée par `assets/generate_icon.py`, fournie dans l'archive).
- Désinstallation propre ; les préférences locales sont conservées (dossier `%APPDATA%\nova-desktop`).

> **Non signé par défaut** : SmartScreen peut afficher un avertissement au premier lancement. Pour signer, configurez `CSC_LINK` et `CSC_KEY_PASSWORD` (certificat de signature de code) avant `npm run dist:win`, ou `win.certificateFile` / `win.certificatePassword` dans `desktop/package.json`.
>
> La construction a été vérifiée pour la syntaxe JavaScript et la configuration, mais **pas** exécutée dans l'environnement de développement Linux (pas de Wine ni de Windows disponibles). Lancez `npm run dist:win` sous Windows et testez l'installateur.

---

## 2. Premier lancement

1. Démarrez l'installateur, puis ouvrez **NOVA Server Manager**.
2. L'écran local **« Connexion au serveur »** s'affiche (fichier local `connect.html`, aucune ressource distante). L'onglet **Connexion SSH (recommandée)** est sélectionné par défaut (mêmes réglages que Celestech Server Manager) :
   - Adresse IP / nom d'hôte : `192.0.2.10` (ou l'adresse de votre serveur)
   - Port SSH : `22`
   - Utilisateur Linux : `nova-admin`
   - Authentification : **Mot de passe** (celui de `nova-admin` sur le serveur Fedora, le même que pour `ssh` / `scp`), ou **Clé SSH** (fichier privé + phrase secrète éventuelle)
   - Port de NOVA (facultatif) : laissez vide pour une **détection automatique** (`9090`, `8443`, puis les autres ports en écoute sur le serveur, lus par SSH). Vous pouvez aussi saisir le port exact (voir `/etc/nova/nova.env` sur le serveur)
3. Cliquez sur **Tester la connexion**.
   - Première connexion : l'application affiche l'empreinte SHA-256 de la clé d'hôte du serveur. Comparez-la avec `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` sur le serveur, puis cliquez sur **Faire confiance à ce serveur**. Si la clé change plus tard, la connexion est refusée (protection contre l'usurpation), comme dans Celestech Server Manager.
   - Le tunnel SSH puis le test trouvent automatiquement le port de NOVA (`9090`, `8443`, puis les ports en écoute sur le serveur). Si SSH fonctionne mais que NOVA ne répond sur aucun port, l'application indique l'état du service `nova` et la cause probable (service arrêté, port 9090 occupé par Cockpit…).
4. Cliquez sur **Se connecter** : l'application ouvre le tunnel SSH, charge l'interface NOVA, et se reconnecte automatiquement au prochain démarrage (avec le secret mémorisé s'il a été chiffré par Windows). Connectez-vous ensuite avec votre compte NOVA.

> NOVA doit être installé et démarré sur le serveur Fedora (`sudo ./scripts/install.sh --port 8443 --admin-user nova-admin`). Sur Fedora Server, le port `9090` est déjà utilisé par Cockpit : gardez `8443`. Le tunnel SSH joint `127.0.0.1:<port NOVA>` sur le serveur : le port NOVA n'a pas besoin d'être exposé sur le réseau.

### Onglet « Adresse HTTPS / HTTP » (mode direct)

Si vous préférez ne pas passer par SSH, cliquez sur l'onglet **Adresse HTTPS / HTTP** et saisissez l'adresse du serveur, par exemple `https://192.0.2.10:8443` (le port est celui configuré à l'installation : `8443` par défaut ; sur Fedora Server, `9090` est Cockpit, pas NOVA). Un simple `192.0.2.10:8443` est accepté : l'application essaie HTTPS puis HTTP.
   - `https://192.0.2.10:8443` (réseau local, **configuration par défaut de `install.sh`**)
   - `https://nova.tailXXXX.ts.net:8443` (Tailscale, certificat auto-signé ou `tailscale cert`)
   - `http://192.0.2.10:8443` (uniquement si le serveur a été installé avec `install.sh --no-tls`)

La fin de l'installation sur Fedora et `hostname -I` affichent l'adresse IPv4 locale et le port du serveur.
Cliquez sur **Tester la connexion** : l'application appelle `GET /api/health` et confirme qu'il s'agit bien de NOVA. Le certificat HTTPS du serveur est accepté automatiquement. Cliquez sur **Se connecter** : l'adresse est enregistrée et l'interface NOVA s'affiche.

### Règles de validation de l'adresse

- `https://` et `http://` sont acceptés pour toutes les adresses. Sans préfixe, l'application essaie `https://` puis `http://`.
- Pas d'identifiants dans l'URL, pas de chemin ni de paramètres.
- **Aucun certificat à approuver ni à importer** : en HTTPS, l'application accepte automatiquement le certificat du serveur qu'elle est configurée à utiliser (auto-signé, adresse IP absente du certificat, certificat remplacé après réinstallation…). Les autres hôtes ne sont pas chargés.
- En HTTP (`--no-tls`), aucune donnée n'est chiffrée : réservez ce mode au réseau local de confiance ou à Tailscale.

### Dépannage de connexion

- **« Connexion refusée »** : NOVA n'est pas démarré, ou le port indiqué n'est pas celui de NOVA. Vérifiez sur le serveur : `sudo systemctl status nova.service` et `sudo ss -tlnp | grep nova`. Pour changer de port : `sudo ./scripts/install.sh --port 8443`.
- **« Le serveur ne répond pas en HTTPS sur ce port »** : le serveur est en mode HTTP (`--no-tls`) ; utilisez `http://…`, ou relancez `sudo ./scripts/install.sh` sur le serveur pour revenir en HTTPS.
- **Le port par défaut est `8443`** : `install.sh` ouvre ce port dans firewalld et vérifie qu'il est libre. Le port `9090` est déjà utilisé par Cockpit sur Fedora Server : ne l'utilisez pas pour NOVA (vérifiez avec `sudo ss -tlnp | grep -E '9090|8443'` et `curl -sk https://127.0.0.1:8443/api/health` sur le serveur).
- Dans un navigateur (Chrome, Edge), l'avertissement de certificat auto-signé se franchit via « Paramètres avancés → Continuer », ou utilisez `tailscale cert`.

---

## 3. Fonctionnalités propres à l'application Windows

| Fonction | Accès |
| --- | --- |
| Changer de serveur / de mode de connexion | Menu **Fichier → Adresse du serveur…** (Ctrl+,) ou bouton en bas de l'écran de connexion, ou **Paramètres → Serveur** |
| Démarrage automatique avec Windows | **Paramètres → Serveur → Toggle « Démarrage automatique avec Windows »** (démarre à l'ouverture de session) |
| Notifications système | Automatiques pour les événements critiques (service en échec, sauvegarde, mise à jour, RAM/disque) via `window.novaDesktop.notify` |
| Plein écran | **F11** (ou menu Affichage) |
| Zoom | Ctrl + / Ctrl − / Ctrl 0 |
| Rechercher des mises à jour | **Paramètres → Serveur** ou menu (voir section 4) |

### Sécurité de la fenêtre Electron

- `contextIsolation: true`, `sandbox: true`, `nodeIntegration: false`, `webSecurity: true`.
- Préchargement minimal (`preload.js`) exposant uniquement `window.novaDesktop` (pas d'accès Node.js arbitraire).
- Navigation limitée à l'origine du serveur configuré (ou au tunnel SSH local `127.0.0.1`) ; les liens externes s'ouvrent dans le navigateur système.
- `<webview>` interdit ; nouvelles fenêtres refusées ; seules les permissions `notifications`, `fullscreen` et `clipboard-sanitized-write` sont accordées.
- **SSH** : la clé d'hôte du serveur est vérifiée à chaque connexion (`%APPDATA%\nova-desktop\known_hosts.json` : première connexion à valider, clé modifiée refusée). Le mot de passe SSH n'est jamais écrit en clair : mémorisation chiffrée par Windows (`safeStorage`/DPAPI) si la case est cochée, sinon mémoire de session uniquement.
- **Adresse directe** : le certificat HTTPS du seul serveur configuré est accepté automatiquement (auto-signé, IP absente du certificat…) ; les autres hôtes ne sont pas chargés.

---

## 4. Mises à jour automatiques

Par défaut, l'application lit les **releases GitHub** du dépôt `benny232-232/Nova-ServeurManager` (provider `github` d'`electron-updater`, fichiers `latest.yml` + installateur publiés par `npm run release` ou par le workflow `.github/workflows/release.yml`). Menu **Fichier → Rechercher des mises à jour…** pour lancer une vérification à la demande.

- Autre dépôt : variable `NOVA_UPDATE_REPO=owner/depot` au lancement de l'application.
- Dépôt privé : renseignez un jeton en lecture seule via la variable `NOVA_UPDATE_TOKEN` (ou `"updateToken"` dans `settings.json`). Il est envoyé dans l'en-tête `Authorization` et n'est jamais affiché.
- Serveur Fedora : `sudo ./scripts/update-github.sh` (ou `--check`) lit la même release et met à jour le service.

Variante serveur HTTP générique (hébergement de votre choix) :

L'application utilise `electron-updater` avec un **flux générique HTTPS** (fichiers `latest.yml` + installateur + bloc `sha512`).

1. Publiez sur un espace HTTPS les artefacts générés par `npm run dist:win` : `NOVA-Server-Manager-Setup-<version>.exe`, `latest.yml` (et `*.blockmap`).
2. Configurez la source :
   - au build : variable d'environnement `NOVA_UPDATE_URL=https://updates.exemple.tld/nova/windows` ;
   - ou au démarrage de l'application : variable `NOVA_UPDATE_URL` ;
   - ou dans `%APPDATA%\nova-desktop\settings.json` : `{ "updateUrl": "https://updates.exemple.tld/nova/windows" }`.
3. L'application vérifie au démarrage (15 s après le lancement) et via **Paramètres → Serveur → Rechercher des mises à jour**. La mise à jour est téléchargée automatiquement, une notification prévient, puis elle s'installe à la fermeture.
4. Sans source configurée, le bouton indique simplement qu'aucune source n'est définie.

Sécurité : l'URL doit être en HTTPS sans identifiants. `electron-updater` vérifie l'empreinte SHA-512 de l'installateur. Pour une chaîne de confiance complète, signez l'application et hébergez `latest.yml` sur un serveur que vous contrôlez. Incrémentez `"version"` dans `desktop/package.json` à chaque publication.

---

## 5. Dépannage

| Symptôme | Solution |
| --- | --- |
| SSH : « Authentification refusée » | Vérifiez l'utilisateur (`nova-admin`) et le mot de passe Linux du serveur (celui de `ssh` / `scp`), ou la clé privée et sa phrase secrète |
| SSH : « Connexion refusée par … :22 » | `sshd` n'écoute pas ou le port SSH est différent : sur le serveur, `sudo systemctl status sshd` et `ss -tlnp | grep sshd` |
| SSH : « NOVA ne répond sur aucun des ports testés… » | Lisez la fin du message (état de `nova.service`, Cockpit sur `9090`…). Sur le serveur : `sudo systemctl status nova --no-pager ; sudo journalctl -u nova -n 30 --no-pager ; sudo ss -tlnp | grep nova`. Si NOVA tourne sur `9090` (déjà pris par Cockpit) : `sudo sed -i 's/^NOVA_PORT=.*/NOVA_PORT=8443/' /etc/nova/nova.env && sudo systemctl restart nova` |
| SSH : « La clé d'hôte du serveur a changé » | Le serveur a été réinstallé ou son adresse a changé de machine. Vérifiez `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` sur le serveur, puis supprimez `%APPDATA%\nova-desktop\known_hosts.json` et reconnectez-vous |
| Mode adresse directe : échec | Vérifiez l'adresse, le port, `nova.service` et le pare-feu ; testez `https://<serveur>:8443/api/health` (certificat à accepter dans le navigateur) ou `http://` en mode `--no-tls` ; ou utilisez l'onglet SSH |
| Erreur `npm run dist:win` : `Cannot find module electron-builder` | Exécutez `npm install` dans `desktop/` |
| Erreur `Cannot create symbolic link` pendant `dist:win` | Activez le Mode développeur (Paramètres → Confidentialité et sécurité → Pour les développeurs), puis relancez `construire-installateur.bat` |
| Téléchargement d'Electron bloqué | Proxy d'entreprise : configurez `ELECTRON_MIRROR` / `HTTPS_PROXY` |
| SmartScreen bloque l'installateur | Normal pour un binaire non signé : « Informations complémentaires → Exécuter quand même » ou signez l'application |
| L'application ne se lance pas au démarrage | Vérifiez le Toggle dans Paramètres → Serveur ; Windows peut demander une confirmation dans le Gestionnaire des tâches → Applications de démarrage |
| Les notifications Windows n'apparaissent pas | Activez les notifications pour « NOVA Server Manager » dans les paramètres Windows |
| Réinitialiser la connexion | Menu **Fichier → Adresse du serveur…**, ou supprimez `%APPDATA%\nova-desktop\settings.json` (et `known_hosts.json` pour oublier la clé SSH du serveur) |
