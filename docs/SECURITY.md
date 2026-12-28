# Sécurité — NOVA Server Manager

Ce document décrit le modèle de sécurité, les permissions, les helpers privilégiés et les limites connues.

---

## 1. Principes

1. **Moindre privilège** : le backend tourne sous l'utilisateur système `nova` (pas de shell root, mot de passe verrouillé, aucun `NOPASSWD: ALL`).
2. **Allowlists explicites** : les actions privilégiées passent par 5 helpers root (`/usr/local/sbin/nova-*`) et des commandes de diagnostic en lecture seule.
3. **Secrets jamais exposés** : `.env`, jetons Discord, clés privées, mot de passe RCON, clé de signature, `.env` du serveur ne sont jamais renvoyés en clair, jamais inclus dans les sauvegardes et jamais copiés vers Windows.
4. **Défense en profondeur** : contrôle des rôles sur chaque route, validation stricte des entrées, en-têtes de sécurité, CSRF, limitation de débit, journal d'audit, rédaction des secrets dans les journaux.
5. **Aucune confiance implicite côté client** : l'interface Electron et le navigateur ne sont jamais la seule barrière ; le backend revérifie permissions et confirmations.

---

## 2. Authentification et sessions

| Élément | Implémentation |
| --- | --- |
| Hachage des mots de passe | Argon2id (`argon2-cffi`), sel aléatoire, paramètres par défaut sûrs |
| Politique de mot de passe | 10 caractères minimum, au moins 3 types de caractères (minuscules, majuscules, chiffres, symboles), interdiction des mots de passe courants et du nom d'utilisateur |
| Sessions | Jeton aléatoire 256 bits ; seul son hachage SHA-256 est stocké en SQLite |
| Cookie de session | `nova_session` — `HttpOnly`, `SameSite=Strict`, `Secure` (dès que TLS est configuré ; sans TLS, `NOVA_COOKIE_SECURE=false`), `Path=/` |
| CSRF | Jeton `nova_csrf` (cookie lisible) + en-tête `X-CSRF-Token` exigé sur toutes les mutations authentifiées ; vérification d'origine (`Origin`/`Referer`) |
| Expiration | Durée absolue (`NOVA_SESSION_TTL_HOURS`, 12 h) + inactivité (`NOVA_SESSION_IDLE_MINUTES`, 60 min) |
| Limitation de débit | 5 tentatives échouées max par couple utilisateur/IP sur 5 minutes → verrouillage 5 minutes |
| Révocation | Déconnexion, révocation d'une session (Paramètres → Sécurité), révocation de toutes les sessions au changement de mot de passe, désactivation d'un compte |
| Réponses | Message générique en cas d'échec de connexion, temps de réponse constant, audit de chaque tentative |

---

## 3. Rôles et permissions

Trois rôles hiérarchiques (héritage récursif) :

| Permission | viewer | operator | admin |
| --- | :---: | :---: | :---: |
| `system.view`, `metrics.view`, `services.view`, `logs.view`, `files.view`, `apps.view`, `network.view`, `updates.view`, `backups.view`, `notifications.view`, `minecraft.files.view`, `terminal.view`, `ai.view` | ✔ | ✔ | ✔ |
| `terminal.use`, `services.manage`, `apps.manage`, `minecraft.console`, `minecraft.files.manage`, `files.manage`, `process.manage`, `updates.manage`, `backups.manage`, `network.tools`, `power.manage`, `notifications.manage`, `ai.use` | — | ✔ | ✔ |
| `users.manage`, `audit.view`, `settings.manage` | — | — | ✔ |

- `viewer` : consultation, téléchargement de fichiers, lecture des journaux, lecture seule de NOVA AI Studio (`ai.view`). Il ne peut ni ouvrir de terminal interactif ni exécuter de code IA.
- `operator` : terminal, actions systemd (unités gérées uniquement), console RCON, gestion de fichiers, sauvegardes, mises à jour, alimentation (double confirmation), outils réseau, création et exécution dans NOVA AI Studio (`ai.use`).
- `admin` : tout, plus la gestion des comptes, le journal d'audit et les paramètres serveur.

L'utilisateur ne peut ni se supprimer lui-même, ni retirer le dernier administrateur actif. Chaque contrôle est effectué côté serveur par dépendance FastAPI (`require_permission`).

---

## 4. Helpers root et sudoers

`/etc/sudoers.d/nova` (validé par `visudo -cf`, mode `0440`) autorise uniquement :

```
Defaults:nova !requiretty, env_reset, lecture=never
nova ALL=(root) NOPASSWD: /usr/local/sbin/nova-ctl
nova ALL=(root) NOPASSWD: /usr/local/sbin/nova-power
nova ALL=(root) NOPASSWD: /usr/local/sbin/nova-dnf
nova ALL=(root) NOPASSWD: /usr/local/sbin/nova-backup-discord
nova ALL=(root) NOPASSWD: /usr/local/sbin/nova-restore-discord
nova ALL=(root) NOPASSWD: /usr/bin/ss -tulpn
nova ALL=(root) NOPASSWD: /usr/bin/firewall-cmd --state
nova ALL=(root) NOPASSWD: /usr/bin/firewall-cmd --list-all
nova ALL=(root) NOPASSWD: /usr/bin/tailscale status --json
nova ALL=(root) NOPASSWD: /usr/bin/tailscale status
# Uniquement avec --terminal-runas <utilisateur> :
nova ALL=(nova-admin) NOPASSWD: /bin/bash -il
```

La dernière règle n'est écrite que si `install.sh --terminal-runas <utilisateur>` est demandé. Elle permet au service d'ouvrir un shell interactif sous l'utilisateur cible : tout compte NOVA qui possède `terminal.use` obtient alors **les droits de cet utilisateur** (fichiers, `sudo` si l'utilisateur est dans `wheel`). Sans l'option, la règle est absente et le terminal reste sous `nova`.

### Contrôles dans les helpers

| Helper | Contrôles |
| --- | --- |
| `nova-ctl <action> <unit>` | Exactement 2 arguments ; action ∈ {start, stop, restart, enable, disable} ; nom d'unité limité à `[A-Za-z0-9_.@:-]+\.service` ; unité présente dans `/etc/nova/managed-units` (comparaison exacte) ; exécution directe de `/usr/bin/systemctl` sans shell. |
| `nova-power <poweroff\|reboot> <delay>` / `cancel` | Délai ∈ {0, 1, 5, 10, 15, 30, 60} ; 0 → `systemctl poweroff/reboot`, sinon `shutdown -h/-r +N` ; `cancel` → `shutdown -c` ; aucun argument supplémentaire. |
| `nova-dnf <action>` | `check-update`, `installed-count`, `history` sans argument ; `search` avec terme validé `[A-Za-z0-9][A-Za-z0-9._+*? -]{0,63}` (pas d'option, pas de métacaractère shell) ; `upgrade`, `autoremove` sans argument. |
| `nova-backup-discord` | Lit `/etc/nova/helpers.conf` (root) ; crée `tar.gz` dans `staging` en excluant `.env`, `.env.*`, `*.env`, `*.pem`, `*.key`, `*.p12/pfx`, `*.sqlite`, `*.db`, `tokens.json`, `token.json`, `auth.json`, `credentials.json`, `secrets.json`, `node_modules`, `.git`, `logs`, caches ; fichier `root:nova 0640` ; imprime le chemin. |
| `nova-restore-discord <archive>` | Archive obligatoirement dans `/var/lib/nova/backups/` (chemin résolu) ; refuse `..`, chemins absolus et liens symboliques/durs avant extraction ; extraction dans un dossier temporaire puis copie contrôlée ; `.env` et `.env.*` jamais écrasés ; propriétaire du dossier Discord conservé. |

Le dossier Discord n'est **jamais** dans `NOVA_FILE_ROOTS_RAW` : l'utilisateur `nova` n'a aucun accès direct à ses fichiers. Seuls les helpers root le lisent, avec filtrage des secrets.

### Accès direct (sans root)

- `journalctl` : via l'appartenance de `nova` au groupe `systemd-journal` (lecture des journaux).
- `psutil` : métriques système.
- Dossier Minecraft : ACL `u:nova:rwX` (récursif + défaut) et traversée seule `--x` sur les parents.

---

## 5. Terminal PTY

- Réservé aux détenteurs de `terminal.use` (operator/admin).
- PTY réel (`os.openpty` + `subprocess.Popen([shell, "-l"])`) exécuté sous l'utilisateur `nova` — **jamais root**. `-l` charge le profil de connexion, comme un terminal du bureau.
- Environnement nettoyé : toutes les variables `NOVA_*` (clé de signature, mots de passe) sont supprimées ; `HOME`, `TERM`, `LANG`, `PATH` contrôlés.
- Shell limité à la liste blanche `NOVA_TERMINAL_SHELLS_RAW` et vérifié exécutable.
- WebSocket authentifié (cookie de session), origines vérifiées, nombre de sessions limité par utilisateur (`NOVA_TERMINAL_MAX_SESSIONS_PER_USER`), expiration d'inactivité (`NOVA_TERMINAL_IDLE_TIMEOUT_MINUTES`).
- Le terminal est isolé de l'interface : il ne peut pas élever ses privilèges (sauf via les helpers autorisés par sudoers).
- Avec `--terminal-runas <utilisateur>`, la liste des shells propose deux entrées : `<utilisateur>` (lanceur `/usr/local/sbin/nova-terminal-shell`, `sudo -n -H -u <utilisateur> /bin/bash -il`) et `nova` (lanceur `/usr/local/sbin/nova-terminal-shell-nova`, `/bin/bash -il` sans sudo). Le shell est lancé par le lanceur `/usr/local/sbin/nova-terminal-shell` (`sudo -n -H -u <utilisateur> /bin/bash -il`, règle sudoers limitée). `-il` charge `/etc/profile` et `~/.bash_profile` de cet utilisateur : même invite, alias et PATH que dans un terminal ouvert sur la machine. Le terminal a alors les droits de cet utilisateur Fedora, pas ceux de `nova` : à réserver à un utilisateur de confiance, et `NOVA_TERMINAL_CWD` doit pointer sur son home.

---

## 6. Gestionnaire de fichiers

- Racines limitées à `NOVA_FILE_ROOTS_RAW`. Toute résolution passe par `realpath` et vérifie l'appartenance à une racine (protection contre `..`, liens symboliques sortants).
- Noms interdits (`.env`, secrets, clés, jetons) refusés en lecture, écriture, upload, copie, renommage et sauvegarde personnalisée.
- Taille limitée : texte `NOVA_FILE_TEXT_MAX_MB` (2 Mo), upload `NOVA_FILE_UPLOAD_MAX_MB` (128 Mo), corps de requête `NOVA_MAX_BODY_MB` (256 Mo).
- Écritures atomiques (fichier temporaire + remplacement) ; copie de sécurité automatique avant écrasement/suppression.
- Téléchargements : `Content-Disposition: attachment`, type MIME neutre ; servi par FastAPI après contrôle de permission et de racine.

---

## 7. RCON Minecraft

- Client du protocole Source implémenté localement (paquet d'authentification + commande), sans dépendance externe.
- Mot de passe lu dans `server.properties` (`rcon.password`) ou `NOVA_RCON_PASSWORD` ; jamais renvoyé par l'API (valeur masquée dans l'édition de `server.properties`).
- Permission `minecraft.console` (operator/admin) pour les commandes ; `minecraft.files.view` / `minecraft.files.manage` pour les fichiers.
- Les commandes sont envoyées telles quelles au serveur Minecraft (console d'administration) ; l'accès est donc réservé aux opérateurs de confiance.

---

## 8. Sauvegardes et restaurations

- Archives stockées dans `/var/lib/nova/backups/` (`0700 nova:nova`), nom de fichier généré par le serveur (jamais fourni par le client), empreinte SHA-256 enregistrée.
- Avant toute restauration : **sauvegarde de sécurité automatique** (`auto/`) ; confirmation explicite `{confirm: true}` + contrôle de permission `backups.manage` (operator/admin).
- Extraction sécurisée : refus des chemins absolus, `..`, liens symboliques/durs, appareils ; les noms interdits sont ignorés.
- Monde Minecraft : arrêt du service géré si actif, restauration, redémarrage automatique.
- Configuration NOVA : `/etc/nova` restauré ; la base SQLite contenue dans l'archive **n'est pas** écrasée pendant l'exécution (conservée dans l'archive pour une restauration hors ligne).
- Bot Discord : via helpers root ; `.env` jamais touché.
- Alimentation : confirmations fortes (texte exact `ETEINDRE`, `REDEMARRER`, `ANNULER` + mot de passe du compte + délai autorisé) vérifiées côté serveur.

---

## 9. Journalisation et rédaction des secrets

- Journal d'audit en base : date, utilisateur, action, cible, succès/échec, adresse IP, détail tronqué (consultable via `audit.view`).
- Filtre `redact_secrets` appliqué aux sorties de commandes, journaux, erreurs et notifications : jetons Discord (`Bot ...`, `mfa....`), mots de passe RCON, clés, `Authorization: ...`, variables sensibles.
- Les journaux applicatifs partent vers stdout/stderr → `journald`.

---

## 10. Sécurité réseau et en-têtes

- **HTTPS par défaut** (`install.sh` sans option) : certificat auto-signé généré sur le serveur, HSTS ajouté quand TLS est actif ; jamais de port exposé directement sur Internet. **HTTP sans chiffrement** disponible avec `install.sh --no-tls`, à réserver au réseau local de confiance ou à Tailscale (transport chiffré).
- En-têtes : `Content-Security-Policy` stricte (`default-src 'self'`, `frame-ancestors 'none'`, etc.), `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, `Permissions-Policy` restrictive, `Cross-Origin-Opener-Policy: same-origin`.
- CORS limité aux origines de développement configurées (`NOVA_CORS_ORIGINS_RAW`) ; en production tout est same-origin.
- WebSockets protégés par la session et le contrôle d'origine.
- Application Windows : navigation limitée à l'origine du serveur, `contextIsolation`, `sandbox`, pas de `<webview>`.
- HTTPS dans l'application Windows : le certificat du serveur configuré par l'utilisateur est accepté automatiquement (`setCertificateVerifyProc` + `certificate-error` limités à l'hôte du serveur configuré ; toute autre destination garde la vérification Chromium ou est bloquée par la restriction de navigation). Aucun certificat à approuver ni à importer. Limite connue et acceptée : l'application ne détecte pas une usurpation du serveur sur le réseau local (attaque de type « homme du milieu ») ; utilisez Tailscale ou un certificat de confiance pour un réseau non sûr.

---

## 11. Fichiers sensibles et permissions

| Fichier | Permissions | Remarque |
| --- | --- | --- |
| `/etc/nova/nova.env` | `0640 root:nova` | Contient `NOVA_SECRET_KEY` (générée aléatoirement) |
| `/etc/nova/tls/nova.key` | `0640 root:nova` | Clé privée TLS |
| `/etc/nova/helpers.conf` | `0644 root:root` | Chemins pour les helpers (non modifiable par `nova`) |
| `/etc/nova/managed-units` | `0644 root:root` | Allowlist systemd |
| `/etc/sudoers.d/nova` | `0440 root:root` | Règles sudo validées |
| `/var/lib/nova` | `0700 nova:nova` | Base SQLite, sauvegardes |
| `/opt/nova` | `root:root`, `0755/0644` | Code non modifiable par le service |

Le fichier `.env` du bot Discord n'est jamais copié, lu ou exposé par NOVA.

---

## 12. NOVA AI Studio

- **Permissions** : `ai.view` (viewer, operator, admin) pour consulter projets, fichiers, datasets, entraînements, modèles, historique, assistant et ressources ; `ai.use` (operator, admin) pour créer / modifier / supprimer, exécuter des scripts, entraîner, enregistrer des modèles et créer des commits Git locaux. Contrôle côté serveur sur chaque route REST et chaque WebSocket (`ai.view` / `ai.use`).
- **Jamais root** : les scripts, entraînements et créations de venv tournent sous l'utilisateur du service (`nova`) ; aucun helper root n'est utilisé par AI Studio et aucun accès `sudo` n'est accordé.
- **Terminal sans shell** : découpage strict avec `shlex`, allowlist d'exécutables (`python`, `python3`, `pip`, `pip3`), opérateurs shell refusés (`;`, `&&`, `|`, `>`, `&`…), sous-commandes `pip` limitées (`install`, `uninstall`, `list`, `show`, `freeze`, `check`), noms de paquets validés. Aucun shell interactif n'est lancé.
- **Environnements isolés** : un venv par projet (`NOVA_DATA_DIR/ai/projects/<id>/.venv`), créé à la demande ; le code s'exécute à la racine du projet avec un répertoire de travail contrôlé et un environnement nettoyé (toutes les variables `NOVA_*` sont retirées).
- **Limites de ressources** : mémoire (`RLIMIT_AS`, `NOVA_AI_MAX_MEMORY_MB`), temps CPU (`RLIMIT_CPU`, `NOVA_AI_JOB_CPU_SECONDS`), délai global (`NOVA_AI_JOB_TIMEOUT_SECONDS`), priorité réduite (`nice`, `NOVA_AI_NICE`), threads BLAS limités (`NOVA_AI_MAX_THREADS`), nombre de tâches simultanées limité (`NOVA_AI_MAX_CONCURRENT_JOBS`), sortie plafonnée et processus tués par groupe (SIGTERM puis SIGKILL) à l'arrêt.
- **Fichiers et projets** : chemins résolus dans le dossier du projet (`realpath`, refus de `..`, des chemins absolus et des liens sortants), dossiers internes (`.venv`, `.git`, `.history`, caches) non modifiables, tailles limitées (`NOVA_AI_MAX_FILE_KB`, `NOVA_AI_MAX_UPLOAD_MB`, `NOVA_AI_MAX_DATASET_ROWS`, `NOVA_AI_MAX_EPOCHS`), archives d'import/export contrôlées (pas de `..`, pas de liens, taille `NOVA_AI_PROJECT_IMPORT_MAX_MB`).
- **Secrets** : aucune clé ni service externe ; l'assistant est local et déterministe, ne lit que le code fourni et ne l'exécute jamais ; les réponses sont des suggestions (`applied: false`).
- **Git local optionnel** : commits locaux uniquement (aucun envoi vers un serveur distant), identité technique `NOVA AI Studio`, exclusions `.venv`, `.history`, logs et caches.
- **Ressources** : les GPU sont signalés pour information ; le moteur d'entraînement intégré (NumPy) fonctionne sur CPU et ne nécessite pas CUDA.

---

## 13. Vérifications effectuées et limites

**Vérifié automatiquement**

- 80 tests backend (`pytest`, dont 20 pour NOVA AI Studio) : authentification, CSRF, rôles et héritage récursif, rate limiting, fichiers (traversée de chemin, secrets refusés), terminal PTY réel, client RCON réel (serveur TCP de test), sauvegardes (création, restauration, archives malveillantes), notifications, alimentation (adaptateur simulé), monitoring, réseau, permissions ; AI Studio : projets, fichiers et révisions, datasets et splits, entraînement et pause/reprise/arrêt, modèles et évaluation, assistant, ressources, terminal sans shell (allowlist, limites, arrêt), permissions `ai.view` / `ai.use`.
- 37 vérifications des helpers root dans un espace utilisateur isolé (`unshare -r`) : allowlists, refus d'injection, propagation des codes DNF, archive Discord sans `.env`/clés/dépendances, restauration préservant `.env`, refus des archives avec `..` ou liens symboliques.
- Syntaxe `sudoers` validée avec `visudo -cf`.
- Frontend : `tsc --noEmit` sans erreur et build de production Vite réussi.
- Application Electron : syntaxe JavaScript validée (`node --check`) ; logique de validation d'adresse et d'appel santé relue.

**Non vérifiable dans l'environnement de développement**

- Exécution réelle de `install.sh` sur un Fedora Server avec systemd, SELinux et `firewalld` actifs.
- Construction et exécution de l'installateur `.exe` Windows (pas de Windows ni de Wine disponibles).
- Tests avec les vrais services `celestech.service`, `discord-bot.service`, `playit.service` et un vrai serveur Minecraft.

**Recommandations d'exploitation**

- Le port 8443/tcp est ouvert dans firewalld par `install.sh` pour le réseau local et Tailscale ; n'exposez jamais ce port directement sur Internet sans protection (utilisez Tailscale ou un VPN).
- Pour un accès distant de confiance : Tailscale (transport chiffré) et/ou un certificat `tailscale cert` / Let's Encrypt à la place du certificat auto-signé (recommandé pour les navigateurs).
- Limitez les comptes au strict nécessaire ; auditez régulièrement la page **Paramètres → Audit**.
- Sauvegardez `/etc/nova/nova.env` (clé de signature) et `/var/lib/nova/` par un moyen externe.
- Mettez à jour Fedora et NOVA régulièrement.
