# Installation sur Fedora Server

Guide détaillé pour installer, configurer, mettre à jour et dépanner NOVA Server Manager sur Fedora Server.

---

## 1. Prérequis

- Fedora Server 39+ (testé pour Fedora 40/41, DNF4 et DNF5), systemd, `firewalld` recommandé.
- Le backend est un binaire **Rust** (`nova-server`, Axum). L'archive fournit `rust/bin/nova-server` (Linux x86_64, glibc récente) ; s'il est absent ou incompatible, `install.sh` installe `cargo`/`rust`/`gcc` via dnf et compile `rust/` (accès Internet requis pour les crates).
- Python **3.11 ou supérieur** (`python3`, `python3-pip`, `python3-virtualenv`) : utilisé par le terminal IA, les venvs de projets, Ruff, et par le backend Python de repli.
- `openssl`, `sudo`, `acl` (ACL sur le dossier Minecraft), `curl` (vérification de santé).
- **Aucun certificat à approuver** : HTTPS par défaut avec un certificat auto-signé généré par `install.sh` ; l'application Windows accepte automatiquement le certificat du serveur configuré. `--no-tls` désactive TLS (HTTP direct).
- Accès `sudo` pour l'installation.
- Facultatif : `nodejs` + `npm` (uniquement si `frontend/dist` est absent), `tailscale` pour l'accès distant, `git` pour l'historique Git local d'AI Studio, `ruff` (diagnostics de l'éditeur IA).

```bash
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl curl
# Facultatif mais recommandé pour un accès distant de confiance :
sudo dnf install -y tailscale && sudo systemctl enable --now tailscaled && sudo tailscale up
```

---

## 2. Récupérer et extraire l'archive

L'archive `NOVA-Server-Manager.zip` se trouve dans votre espace de travail Freebuff. Sur Windows, extrayez-la dans `D:\jeux` (par exemple `D:\jeux\nova`). Pour l'installer sur Fedora, copiez le dossier `nova` sur le serveur :

```bash
scp -r nova utilisateur@serveur:/tmp/nova
ssh utilisateur@serveur
cd /tmp/nova
```

> Le dossier `frontend/dist` (interface compilée) est déjà inclus. `node_modules` et `.venv` ne sont pas inclus.

---

## 3. Installation

```bash
chmod +x scripts/install.sh scripts/update.sh scripts/uninstall.sh scripts/helpers/*
sudo ./scripts/install.sh --admin-user admin
```

Le script demande le mot de passe du compte administrateur (10 caractères minimum et au moins 3 types de caractères parmi minuscules, majuscules, chiffres et symboles ; il ne doit pas contenir le nom d'utilisateur ni être un mot de passe courant). Pour une installation non interactive :

```bash
NOVA_ADMIN_PASSWORD='MotDePasseSolide!2026' sudo -E ./scripts/install.sh --admin-user admin
```

### Options

| Option | Défaut | Rôle |
| --- | --- | --- |
| `--admin-user <nom>` | `admin` | Compte administrateur initial |
| `--port <port>` | `8443` | Port d'écoute HTTP/HTTPS (évitez `9090`, utilisé par Cockpit sur Fedora Server ; `install.sh` refuse un port déjà occupé) |
| `--no-tls` | désactivé | Désactiver TLS : HTTP direct sans certificat (`http://<ip>:<port>`). Par défaut : HTTPS avec certificat auto-signé (accepté automatiquement par l'application Windows) |
| `--minecraft-dir <chemin>` | `/home/nova-admin/minecraft/celestech` | Dossier du serveur Minecraft (monde, `server.properties`, mods) |
| `--discord-dir <chemin>` | `/home/nova-admin/bots/discord` | Dossier du bot Discord (jamais accessible directement à `nova`) |
| `--terminal-cwd <chemin>` | `/home/nova-admin` | Répertoire initial du terminal |
| `--terminal-runas <utilisateur>` | — (vide : utilisateur `nova`) | Le terminal ouvre un shell sous cet utilisateur Fedora au lieu de `nova` (lanceur `/usr/local/sbin/nova-terminal-shell`, règle `sudoers` limitée, `NOVA_TERMINAL_RUNAS_USER`) |
| `--ai-dir <chemin>` | `/var/lib/nova/ai` | Dossier des projets **NOVA AI Studio** : créé, ACL pour `nova`, écrit dans `NOVA_AI_DIR` |
| `--file-roots <chemins>` | `<minecraft>:/srv:/opt` | Racines autorisées du gestionnaire de fichiers, séparées par `:` |
| `--managed-units <liste>` | `celestech.service,discord-bot.service,playit.service` | Unités systemd gérables par NOVA |
| `--reset-admin-password` | — | Redéfinir le mot de passe du compte administrateur (relance) |
| `-h`, `--help` | — | Aide |

### Déplacer le dossier IA (exemple : `/home/nova-admin/nova`)

Le dossier IA contient les projets de NOVA AI Studio. Pour le déplacer sans perdre de données :

```bash
sudo systemctl stop nova
sudo mkdir -p /home/nova-admin/nova
sudo cp -a /var/lib/nova/ai/. /home/nova-admin/nova/
sudo setfacl -m u:nova:--x /home/nova-admin
sudo setfacl -R -m u:nova:rwX /home/nova-admin/nova
sudo setfacl -R -d -m u:nova:rwX /home/nova-admin/nova
if grep -q '^NOVA_AI_DIR=' /etc/nova/nova.env; then
  sudo sed -i 's|^NOVA_AI_DIR=.*|NOVA_AI_DIR=/home/nova-admin/nova|' /etc/nova/nova.env
else
  echo 'NOVA_AI_DIR=/home/nova-admin/nova' | sudo tee -a /etc/nova/nova.env
fi
sudo systemctl start nova
```

Plus simple : `sudo ./scripts/install.sh --ai-dir /home/nova-admin/nova` (dossier, ACL et `NOVA_AI_DIR` sont appliqués, puis le service redémarre).

### Terminal sous un utilisateur Fedora

Par défaut le terminal PTY tourne sous l'utilisateur système `nova`. Pour retrouver votre compte Linux (variables, historique, `sudo`) :

```bash
sudo ./scripts/install.sh --terminal-runas nova-admin
```

Ce que cela change :

- `install.sh` installe le lanceur `/usr/local/sbin/nova-terminal-shell`, qui exécute `sudo -n -H -u nova-admin /bin/bash -i` ;
- il ajoute la règle limitée `nova ALL=(nova-admin) NOPASSWD: /bin/bash -i` dans `/etc/sudoers.d/nova` (validée par `visudo -cf`) ;
- `NOVA_TERMINAL_RUNAS_USER=nova-admin` est écrit dans `/etc/nova/nova.env`, et `NOVA_TERMINAL_SHELLS_RAW` / `NOVA_TERMINAL_DEFAULT_SHELL` pointent sur ce lanceur ;
- `NOVA_TERMINAL_CWD` doit être le home de cet utilisateur (`--terminal-cwd /home/nova-admin`), et `nova` reçoit une ACL de traversée (`u:nova:--x`) sur ce home.

Conséquence : tout compte NOVA qui a la permission `terminal.use` obtient les droits de l'utilisateur cible dans le terminal.

Pour revenir en arrière : relancez `sudo ./scripts/install.sh` **sans** l'option (le terminal repasse sous `nova`).

### Ce que fait `install.sh`

1. Vérifie Python ≥ 3.11 et construit l'interface si `frontend/dist` manque (nécessite `npm`).
2. Crée l'utilisateur système **`nova`** (sans mot de passe, shell `/bin/bash` requis pour le PTY) et l'ajoute au groupe `systemd-journal`.
3. Crée l'arborescence :
   - `/opt/nova` : binaire Rust `/opt/nova/bin/nova-server`, code Python de repli `/opt/nova/backend`, interface compilée `/opt/nova/frontend/dist`, venv Python (tout appartient à `root`, non modifiable par `nova`).
   - `/etc/nova` (`0750 root:nova`) : `nova.env` (`0640`), `helpers.conf`, `managed-units`, `tls/` (certificat auto-signé par défaut, ou Tailscale / Let's Encrypt).
   - `/var/lib/nova` (`0700 nova:nova`) : base `nova.db`, `backups/`, `backups/auto/`, `backups/staging/`.
4. **Par défaut (HTTPS)** : génère un certificat auto-signé (825 jours, SAN : FQDN, hostname, `localhost`, `127.0.0.1` et **toutes les adresses IPv4 locales**) s'il n'existe pas ; un certificat de confiance existant (Tailscale, Let's Encrypt) n'est jamais modifié. **Avec `--no-tls`** : `nova.env` reçoit `NOVA_SSL_CERTFILE=`, `NOVA_SSL_KEYFILE=` et `NOVA_COOKIE_SECURE=false` (y compris sur une installation existante, qui repasse ainsi en HTTP).
5. Écrit `/etc/nova/nova.env` (clé de signature aléatoire de 96 caractères hexadécimaux) s'il n'existe pas, puis applique le port et le mode HTTPS ou HTTP aux variables correspondantes (et `NOVA_AI_DIR` si `--ai-dir` est fourni).
6. Installe les 5 helpers dans `/usr/local/sbin` et les règles `sudoers` validées par `visudo -cf`.
7. Applique les ACL : traversée seule (`--x`) sur les parents du dossier Minecraft, `rwX` récursif + ACL par défaut sur le dossier Minecraft (et sur le dossier IA si `--ai-dir` est fourni). Le dossier Discord **ne reçoit aucun accès** pour `nova`.
8. Installe le backend Rust (binaire précompilé sinon compilation `cargo build --release --locked`) ; en cas d'échec, replie l'unité systemd sur le backend Python. Installe et active `nova.service` (`ExecStart=/opt/nova/bin/nova-server`), crée le compte administrateur (CLI Rust), démarre le service et vérifie son état.
9. Ouvre le port `8443/tcp` dans firewalld s'il est actif (accès depuis le réseau local et Tailscale).

### Fichiers importants

| Chemin | Contenu |
| --- | --- |
| `/etc/nova/nova.env` | Configuration de production (`NOVA_*`, `0640 root:nova`) |
| `/etc/nova/managed-units` | Allowlist des unités systemd que `nova-ctl` peut piloter (une par ligne) |
| `/etc/nova/helpers.conf` | `DISCORD_DIR`, `BACKUP_STAGING_DIR`, `NOVA_GROUP` pour les helpers Discord |
| `/etc/nova/tls/nova.crt`, `nova.key` | Certificat et clé TLS (`0640 root:nova`), générés par défaut (inutilisés avec `--no-tls`) |
| `/etc/sudoers.d/nova` | Règles sudo strictement limitées (`0440`) |
| `/etc/systemd/system/nova.service` | Unité systemd durcie |
| `/usr/local/sbin/nova-*` | Helpers root |
| `/var/lib/nova/nova.db` | Base SQLite (utilisateurs, sessions, audit, préférences, notifications, sauvegardes) |
| `/var/lib/nova/backups/` | Archives `tar.gz` et copies de sécurité automatiques (`auto/`) |

---

## 4. Réseau, accès distant et HTTPS

### Accès réseau local (HTTPS par défaut, aucun certificat à approuver)

`install.sh` ouvre le port `8443/tcp` dans firewalld (si actif) et refuse un port déjà utilisé par un autre service (`--port` pour en choisir un autre ; sur Fedora Server, `9090` appartient à Cockpit). Adresse à utiliser dans le navigateur ou l'application Windows : **`https://<ip-locale-du-serveur>:8443`** (adresses visibles avec `hostname -I`). Le certificat auto-signé est généré automatiquement (toutes les adresses IPv4 locales y figurent) et l'application Windows l'accepte **sans aucune étape d'approbation** : saisissez simplement l'adresse.

Dans un navigateur (Chrome, Edge), le certificat auto-signé affiche un avertissement : cliquez sur « Paramètres avancés → Continuer » (ou utilisez `tailscale cert` pour un certificat reconnu).

Depuis l'application Windows, vous pouvez aussi choisir l'onglet **Connexion SSH (recommandée)** : compte Linux `nova-admin`, port SSH 22, port NOVA laissé vide (détection automatique : `9090`, `8443`, puis les autres ports en écoute sur le serveur). L'application ouvre un tunnel SSH jusqu'à `127.0.0.1` sur le serveur (aucun port à ouvrir en plus, aucun certificat à approuver).

Pour un serveur déjà installé, relancez `sudo ./scripts/install.sh` : il régénère le certificat auto-signé si une adresse locale manque, ouvre le port, applique le port et le mode dans `nova.env`, puis redémarre le service. Vérification ou ajout manuel :

```bash
sudo firewall-cmd --query-port=8443/tcp
sudo firewall-cmd --permanent --add-port=8443/tcp && sudo firewall-cmd --reload
```

### Mode HTTP sans certificat (optionnel) : `--no-tls`

```bash
sudo ./scripts/install.sh --no-tls    # NOVA_SSL_CERTFILE=, NOVA_SSL_KEYFILE=, NOVA_COOKIE_SECURE=false
```

Le serveur écoute alors en `http://<ip>:8443` (aucun certificat). Le mot de passe et les cookies circulent en clair : réservez ce mode au réseau local de confiance ou à Tailscale. Pour revenir en HTTPS : `sudo ./scripts/install.sh` sans `--no-tls`.

### Tailscale (recommandé pour Internet)

1. Installez Tailscale sur le serveur et connectez-le à votre tailnet.
2. **Avec le certificat auto-signé (par défaut)** : utilisez `https://nova.tailXXXX.ts.net:8443` ou `https://100.x.y.z:8443` dans l'application Windows (certificat accepté automatiquement). Le trafic est chiffré par Tailscale (WireGuard) et par HTTPS.
3. **Certificat public reconnu (navigateur, recommandé)** : récupérez un certificat Let's Encrypt automatique via Tailscale :

```bash
sudo tailscale cert \
  --cert-file /etc/nova/tls/nova.crt \
  --key-file /etc/nova/tls/nova.key \
  nova.tailXXXX.ts.net
sudo chown root:nova /etc/nova/tls/nova.crt /etc/nova/tls/nova.key
sudo chmod 0640 /etc/nova/tls/nova.crt /etc/nova/tls/nova.key
sudo ./scripts/install.sh --tls
```

   Puis utilisez `https://nova.tailXXXX.ts.net:8443`. Le certificat est reconnu par les navigateurs sans manipulation.

> Certificat auto-signé : l'application Windows accepte automatiquement le certificat du serveur qu'elle est configurée à utiliser (aucune approbation), y compris s'il change après réinstallation. Les requêtes HTTPS vers tout autre hôte gardent la vérification normale. N'exposez jamais le port directement sur Internet.

### Vérifier

```bash
curl -sk https://127.0.0.1:8443/api/health
# {"status":"ok","app":"NOVA Server Manager","version":"1.0.0","tls":true,...}
# Mode --no-tls : curl -s http://127.0.0.1:8443/api/health  ("tls":false)
sudo systemctl status nova.service
journalctl -u nova.service -n 50 --no-pager
```

---

## 5. Adapter à votre installation

### Variables principales (`/etc/nova/nova.env`)

```ini
NOVA_PORT=8443
NOVA_MANAGED_UNITS_RAW=celestech.service,discord-bot.service,playit.service
NOVA_MINECRAFT_DIR=/home/nova-admin/minecraft/celestech
NOVA_MINECRAFT_UNIT=celestech.service
NOVA_DISCORD_DIR=/home/nova-admin/bots/discord
NOVA_DISCORD_UNIT=discord-bot.service
NOVA_PLAYIT_UNIT=playit.service
NOVA_FILE_ROOTS_RAW=/home/nova-admin/minecraft/celestech:/srv:/opt
NOVA_RCON_HOST=127.0.0.1
NOVA_RCON_PORT=25575
```

Après modification : `sudo systemctl restart nova.service`.

Si vous ajoutez une unité, mettez-la **à la fois** dans `NOVA_MANAGED_UNITS_RAW` et dans `/etc/nova/managed-units` (une par ligne). Sans cela, `nova-ctl` la refuse.

### RCON Minecraft

- Le mot de passe est lu dans `<NOVA_MINECRAFT_DIR>/server.properties` (`rcon.password`), ou à défaut dans `NOVA_RCON_PASSWORD`.
- `server.properties` doit contenir `enable-rcon=true`, `rcon.port=25575` (ou `NOVA_RCON_PORT`), `rcon.password=...`.
- La console fonctionne même serveur arrêté côté interface (erreur explicite), mais les commandes nécessitent Minecraft démarré.
- Le mot de passe n'est jamais renvoyé en clair par l'API (valeur masquée à l'édition).

### Dossier du bot Discord

- Le dossier n'est **pas** une racine du gestionnaire de fichiers (pour ne jamais exposer `.env`).
- `nova-backup-discord` crée une archive sans `.env`, `.env.*`, `*.pem`, `*.key`, `tokens.json`, `credentials.json`, `node_modules`, `logs`, bases de données et caches.
- `nova-restore-discord` n'accepte que les archives de `/var/lib/nova/backups/`, refuse chemins absolus, `..` et liens, puis restaure sans jamais toucher `.env`. Les fichiers restaurés prennent le propriétaire du dossier Discord pour que le bot puisse les lire.

### NOVA AI Studio

NOVA AI Studio est intégré au menu principal de NOVA (page `/ai`) et partage l'authentification, les rôles, les notifications et les préférences. Il est **activé par défaut** (`NOVA_AI_ENABLED=true` dans `/etc/nova/nova.env`).

- **Données** : `/var/lib/nova/ai/projects/<id>/` (propriétaire `nova`), créé automatiquement. Chaque projet contient son code, ses datasets (`data/*.dataset.json`), ses modèles (`models/`), ses résultats (`results/runs/`), ses logs, ses révisions (`.history/`), sa documentation et, à la demande, son propre environnement virtuel `.venv` et un dépôt Git local optionnel. Aucune table SQLite supplémentaire n'est créée.
- **Dépendances** : avec le backend Rust, le moteur de neurones, l'entraînement, l'évaluation et les fichiers `.npz` sont natifs (aucun NumPy requis côté serveur). `python3` (et `python3-virtualenv`) sert à exécuter les scripts des projets et à créer le venv isolé depuis l'onglet Terminal IA (`python -m venv` + `numpy`). `ruff`, s'il est installé (`/opt/nova/venv/bin/ruff`, `NOVA_RUFF_BIN` ou dans le `PATH`), est utilisé pour les diagnostics et le formatage ; `git` est utilisé s'il est présent.
- **Permissions** : `ai.view` (lecture : projets, datasets, entraînements, modèles, historique, assistant, ressources) pour `viewer`, `operator`, `admin` ; `ai.use` (créer, modifier, exécuter, entraîner, enregistrer, commiter) pour `operator` et `admin`.
- **Isolation et limites** : jamais root ; terminal sans shell (allowlist `python` / `pip`) ; un venv par projet ; limites CPU, mémoire, nombre de tâches et priorité (`nice`) pour ne pas perturber Minecraft ; environnement nettoyé de tout secret `NOVA_*` ; arrêt possible d'un script ou d'un entraînement à tout moment.
- **Matériel cible** : i5-6200, 16 Go de RAM, SSD 256 Go, sans GPU CUDA. Le moteur intégré (neurones, MLP classification/régression, entraînement, évaluation) est écrit en Rust et s'exécute sur CPU ; un éventuel GPU est seulement signalé dans l'onglet Ressources.
- **Git** : les commits créés depuis l'onglet Historique sont **locaux** (aucun envoi distant). `git` est optionnel : sans lui, l'historique interne des révisions reste disponible.
- **Assistant** : local et déterministe (règles et analyse statique, aucun service externe, aucune clé). Il ne modifie jamais le code automatiquement : copier ou insérer une suggestion reste un choix explicite de l'utilisateur.

Variables principales de `/etc/nova/nova.env` (valeurs par défaut) :

```ini
NOVA_AI_ENABLED=true
# NOVA_AI_DIR=/var/lib/nova/ai
NOVA_AI_SEED_DEFAULT_PROJECT=true
NOVA_AI_MAX_CONCURRENT_JOBS=2
NOVA_AI_MAX_MEMORY_MB=3072
NOVA_AI_JOB_CPU_SECONDS=1800
NOVA_AI_JOB_TIMEOUT_SECONDS=3600
NOVA_AI_MAX_THREADS=2
NOVA_AI_NICE=10
NOVA_AI_MAX_FILE_KB=512
NOVA_AI_MAX_UPLOAD_MB=20
NOVA_AI_MAX_DATASET_ROWS=50000
NOVA_AI_MAX_EPOCHS=5000
NOVA_AI_PROJECT_IMPORT_MAX_MB=200
NOVA_AI_TRAINING_HISTORY_LIMIT=30
```

> Guide complet (onglets, parcours, limitations, dépannage) : [AI_STUDIO.md](AI_STUDIO.md).

### SELinux

- Les fichiers créés dans `/etc/nova` et `/var/lib/nova` héritent des contextes standard (`etc_t`, `var_lib_t`) ; `nova.service` tourne sans unité SELinux personnalisée.
- Si vous déplacez les données ou certificats hors de ces dossiers, vérifiez les contextes : `sudo restorecon -Rv /etc/nova /var/lib/nova /opt/nova`.
- Un refus d'accès à un dossier utilisateur (Minecraft) se diagnostique avec `sudo ausearch -m avc -ts recent` ; corrigez avec `restorecon` ou `setsebool -P httpd_read_user_content on` n'est **pas** nécessaire ici (NOVA n'est pas un service HTTPd).

---

## 6. Exploitation

### Commandes utiles

```bash
sudo systemctl status nova.service
sudo systemctl restart nova.service
journalctl -u nova.service -f

# Comptes (gestion hors ligne — CLI du backend Rust)
sudo -u nova env $(grep -v '^#' /etc/nova/nova.env | xargs) /opt/nova/bin/nova-server list-users
sudo -u nova env $(grep -v '^#' /etc/nova/nova.env | xargs) NOVA_NEW_PASSWORD='...' \
  /opt/nova/bin/nova-server set-password --username admin
#   (repli Python : cd /opt/nova/backend && /opt/nova/venv/bin/python -m app.cli ...)
#   Version du backend : /opt/nova/bin/nova-server --version
#   Mise à jour manuelle du binaire sans archive : cd rust && cargo build --release --locked
#     puis installer rust/target/release/nova-server vers /opt/nova/bin/nova-server
```

### Mise à jour

```bash
# Archive plus récente extraite dans /tmp/nova-new
cd /tmp/nova-new
sudo ./scripts/update.sh
# Options : --build-frontend (reconstruire l'interface depuis les sources), --no-restart
```

`update.sh` archive le code précédent dans `/var/lib/nova/backups/auto/pre-update-*.tar.gz`, remplace `/opt/nova/backend` et `/opt/nova/frontend`, installe le nouveau binaire Rust dans `/opt/nova/bin/nova-server` (binaire précompilé de l'archive, sinon compilation `cargo build --release --locked`), met à jour les dépendances et les helpers, puis redémarre le service. `/etc/nova/*` et `/var/lib/nova/*` sont conservés.

### Désinstallation

Le script retire d'abord un inventaire de l'installation (unités `nova*` et leurs
drop-ins, helpers `/usr/local/sbin/nova-*` dont le lanceur de terminal, règles
`/etc/sudoers.d/nova*` avec contrôle `visudo -c`, `/etc/pam.d/nova`, `/run/nova`,
ACL `u:nova`, code `/opt/nova`, port `8443/tcp` dans firewalld). Les éléments prévus
par NEON (broker, groupes `nova-admin`/`nova-operator`/`nova-viewer`, Ollama) sont
traités seulement s'ils existent. Minecraft, Discord, Playit, Tailscale et SELinux ne
sont jamais modifiés.

```bash
sudo ./scripts/uninstall.sh --dry-run      # affiche le plan, ne modifie rien
sudo ./scripts/uninstall.sh                # retire service, code, helpers, sudoers, ACL ; garde les données
sudo ./scripts/uninstall.sh --purge        # supprime aussi /etc/nova, /var/lib/nova et l'utilisateur nova
sudo ./scripts/uninstall.sh --backup /root --purge --yes   # archive d'abord /etc/nova et /var/lib/nova
sudo ./scripts/uninstall.sh --deploy-dir   # retire aussi /home/nova-admin/nova-deploy
sudo ./scripts/uninstall.sh --remove-ollama  # Ollama uniquement, avec confirmation
```

Le script refuse de supprimer un chemin inconnu, est idempotent, et affiche OK / ÉCHEC
pour chaque étape. Il finit par un contrôle : aucune unité `nova*` chargée, port
libre, et les services protégés (`celestech`, `discord-bot`, `playit`, `tailscaled`)
toujours actifs.

**Copie autonome :** `/opt/nova` est supprimé par le script. Copiez-le d'abord dans
un dossier stable, par exemple :

```bash
sudo cp /home/nova-admin/nova-deploy/desinstaller.sh /root/
sudo bash /root/desinstaller.sh --dry-run
sudo bash /root/desinstaller.sh --purge
```

---

## 7. Dépannage

| Symptôme | Cause probable | Solution |
| --- | --- | --- |
| `nova.service` redémarre en boucle | Erreur du backend (Rust ou Python de repli), port occupé, permission, binaire absent | `journalctl -u nova.service -n 100 --no-pager` ; vérifier `/opt/nova/bin/nova-server --version` ; en cas d'échec de compilation Rust, `install.sh` bascule sur le backend Python |
| Page blanche / 404 | `frontend/dist` absent ou `/opt/nova/frontend/dist` incorrect | Reconstruire (`cd frontend && npm ci && npm run build`), copier, `NOVA_FRONTEND_DIST=/opt/nova/frontend/dist` |
| « Le serveur ne répond pas en HTTPS sur ce port » (Windows) | Adresse ou port incorrect, ou serveur installé avec `--no-tls` | Vérifier `NOVA_PORT` dans `/etc/nova/nova.env` (relancer `sudo ./scripts/install.sh --port <port>`), ou utiliser `http://…` si le serveur est en `--no-tls` |
| Services : « Unité non gérée par NOVA » | Unité absente de `NOVA_MANAGED_UNITS_RAW` ou de `/etc/nova/managed-units` | Ajouter aux deux, redémarrer |
| Service : « sudo: un mot de passe est requis » | Règle sudoers absente ou modifiée | Relancer `sudo ./scripts/install.sh` (réinstalle helpers + sudoers) |
| Sauvegarde Discord en échec | `DISCORD_DIR` incorrect dans `/etc/nova/helpers.conf` | Corriger, vérifier `sudo -u nova sudo -n /usr/local/sbin/nova-backup-discord` |
| Terminal : shell absent | Shell non listé dans `NOVA_TERMINAL_SHELLS_RAW` | Ajouter le chemin, redémarrer |
| « Permission refusée » sur un fichier Minecraft | ACL manquantes | Relancer `install.sh` ou `setfacl -R -m u:nova:rwX <dossier>` |
| Monitoring vide | `NOVA_METRICS_ENABLED=false` ou lecture `/proc` impossible | Vérifier la variable et `journalctl` |
| Mise à jour DNF qui échoue | `dnf` occupé (autre transaction) ou réseau | Relancer depuis la page Mises à jour, vérifier `journalctl -u nova.service` |
| AI Studio : « module désactivé » | `NOVA_AI_ENABLED=false` dans `/etc/nova/nova.env` | Passer à `true` puis `sudo systemctl restart nova.service` |
| AI Studio : Ruff « absent » | `ruff` n'est pas installé ou introuvable | Facultatif : `sudo /opt/nova/venv/bin/pip install ruff` (ou paquet `ruff`), définir `NOVA_RUFF_BIN=/chemin/ruff` dans `/etc/nova/nova.env` puis redémarrer |
| AI Studio : boutons d'édition / exécution grisés | Compte `viewer` (`ai.view` seul) | Utiliser un compte `operator` ou `admin` (`ai.use`) |
| AI Studio : « environnement du projet requis » | Venv du projet pas encore créé | Onglet Terminal IA → « Créer l'environnement Python » |
| AI Studio : script ou entraînement interrompu après redémarrage | Tâches en mémoire (threads daemon / processus du service) | Relancer l'entraînement ou le script ; les révisions, datasets, modèles et runs déjà enregistrés sont conservés |
| AI Studio : commande refusée par le terminal | Seuls `python`, `python3`, `pip`, `pip3` sont autorisés, sans opérateur shell | Utiliser par exemple `python train.py` puis `pip install <paquet>` (jamais `;`, `&&`, `|`, `>`) |

### Journaux et audit

- Journaux applicatifs : `journalctl -u nova.service` (rédaction automatique des secrets).
- Journal d'audit : page **Paramètres → Audit** ou table `audit_logs` de `/var/lib/nova/nova.db`.
- Sauvegardes automatiques : `/var/lib/nova/backups/auto/`.

---

## 8. Désinstallation manuelle de secours

Si `uninstall.sh` n'est pas disponible :

```bash
sudo systemctl disable --now nova.service
sudo rm -f /etc/systemd/system/nova.service /etc/sudoers.d/nova /usr/local/sbin/nova-{ctl,power,dnf,backup-discord,restore-discord}
sudo systemctl daemon-reload
sudo rm -rf /opt/nova
# Données et configuration :
sudo rm -rf /var/lib/nova /etc/nova
sudo userdel nova
```
---

## 9. Broker root et authentification PAM

Le broker `nova-broker` est un démon root qui écoute sur
`/run/nova/broker.sock`. Il remplace peu à peu `sudo` pour les actions
privilégiées (voir `docs/SECURITY-PAM.md`).

### Installation

```bash
sudo ./scripts/install.sh --broker-users nova-admin:admin
```

Le script crée les groupes `nova-admin` (GID 970), `nova-operator` (971) et
`nova-viewer` (972), installe `/etc/nova/broker.toml` (seulement s'il n'existe
pas), le démon `/usr/local/lib/nova/nova_broker.py`, l'unité
`nova-broker.service`, `/etc/tmpfiles.d/nova-broker.conf` et le service PAM
`/etc/pam.d/nova`.

Sans `--broker-users`, aucun compte humain n'est ajouté. Le compte système
`nova` n'est jamais membre d'un groupe du broker. Le fichier sudoers existant
est conservé.

### Vérification

```bash
sudo ./scripts/verify-fedora.sh          # lecture seule, code 0 si tout est OK
sudo ./scripts/verify-fedora.sh --ping   # envoie une requête réelle sur le socket
sudo journalctl -u nova-broker.service -f
```

Le script contrôle : groupes, `/etc/nova/broker.toml` (`0640 root:root`), unité
active et activée, socket (`0660 root:nova-admin`, visible par `ss -xl`),
`/etc/pam.d/nova` (`0644`, sans `nullok`), absence de `NOPASSWD: ALL`, SELinux
en `Enforcing`, journal accessible, absence de trace d'erreur Python.

### Test PAM manuel

```bash
sudo dnf install pamtester     # facultatif, jamais installé automatiquement
pamtester nova <utilisateur> authenticate
```

### Points d'attention

- `ProtectHome=read-only` : une action qui doit écrire dans `/home` exige
  d'ajouter un `ReadWritePaths=` explicite dans l'unité.
- Ne passez jamais SELinux en `Permissive`. En cas de refus, consultez
  `sudo ausearch -m avc -ts recent` et ajoutez la règle nécessaire.
- Le broker n'est pas encore utilisé par le backend : la bascule se fait dans
  une phase ultérieure, après validation sur le serveur.

## 10. Vérification finale

Lancez :

    bash scripts/verify-fedora.sh

Code de sortie 0 si tout est OK, 1 sinon. Avec l'option `--ping`, le script
envoie une requête réelle au broker.

Tableau des états : voir `docs/PROGRESS-NEON.md`.
