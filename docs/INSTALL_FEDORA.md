# Installer NOVA sur Fedora Server

Ce guide vous fait passer d'un Fedora Server vide à une interface NOVA ouverte dans le navigateur. Suivez les étapes dans l'ordre. Chaque étape indique ce que vous faites, la commande à lancer et le résultat attendu.

Les valeurs affichées (`nova-admin`, `192.0.2.10`, `/srv/minecraft`) sont des **exemples**. Remplacez-les par celles de votre serveur.

---

## 1. Ce dont vous avez besoin

| Élément | Détail |
| --- | --- |
| Système | Fedora Server 39 ou plus récent (`firewalld` recommandé). |
| Accès | Un compte Linux avec `sudo`. |
| Réseau | Internet pendant l'installation (paquets DNF, bibliothèques Rust si le binaire précompilé manque). |
| Paquets | `python3`, `python3-pip`, `python3-virtualenv`, `openssl`, `sudo`, `policycoreutils`, `acl`, `curl`. |

Le backend de NOVA est un binaire Rust (`nova-server`). L'archive contient une version compilée pour x86_64. Si elle manque ou ne démarre pas, `install.sh` installe `cargo` et compile le backend (plus long, mais automatique).

Python 3.11 ou plus récent sert aux terminaux des projets IA, aux environnements virtuels et au backend Python de secours.

```bash
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl curl
```

Facultatif : `tailscale` pour un accès distant, `nodejs` + `npm` seulement si `frontend/dist` manque, `git` pour l'historique local de l'éditeur IA.

---

## 2. Mettre le code de NOVA sur le serveur

Deux méthodes. Choisissez-en une.

### Méthode A : installation directe depuis GitHub (la plus simple)

Sur le serveur, une seule commande télécharge et installe NOVA :

```bash
curl -fsSL -o installer-nova-github.sh \
  https://raw.githubusercontent.com/benny232-232/Nova-ServeurManager/main/installer-nova-github.sh
chmod +x installer-nova-github.sh
sudo ./installer-nova-github.sh --admin-user nova-admin
```

Pour voir la version disponible sans rien installer : `./installer-nova-github.sh --check`.
Le dépôt est privé : exportez d'abord `GITHUB_TOKEN` (jeton en lecture seule) si le téléchargement est refusé.

### Méthode B : copier l'archive

Décompressez l'archive `NOVA-Server-Manager.zip` sur votre poste, puis copiez le dossier sur le serveur :

```bash
scp -r nova votre-compte@192.0.2.10:/tmp/nova
ssh votre-compte@192.0.2.10
cd /tmp/nova
```

Le dossier `frontend/dist` (interface déjà compilée) est inclus. `node_modules` et `.venv` ne le sont pas.

---

## 3. Lancer l'installation

Avec la méthode B, rendez les scripts exécutables puis lancez l'installateur :

```bash
chmod +x scripts/install.sh scripts/update.sh scripts/uninstall.sh scripts/helpers/*
sudo ./scripts/install.sh --admin-user nova-admin
```

Le script demande le mot de passe du compte administrateur. Règles : 10 caractères minimum, au moins 3 types de caractères (minuscules, majuscules, chiffres, symboles), sans le nom d'utilisateur et sans mot de passe courant.

Pour une installation sans question (scripts, déploiement automatique) :

```bash
NOVA_ADMIN_PASSWORD='MotDePasseSolide!2026' sudo -E ./scripts/install.sh --admin-user nova-admin
```

Le script est **idempotent** : vous pouvez le relancer. Il met à jour le code et les helpers sans écraser `/etc/nova/nova.env`, la liste des unités gérées ni la base de données.

À la fin, il affiche l'adresse d'accès, le nom du compte administrateur et les étapes recommandées.

Il écrit aussi un fichier récapitulatif : `/etc/nova/nova-installation.txt`. Il liste l'adresse IP, le port, le compte admin, les emplacements (serveur Minecraft, bot Discord, dossier musical, dossiers du gestionnaire de fichiers) et les points à renseigner à la main. Quand l'installation est terminée, le script affiche « INSTALLATION TERMINÉE SUR FEDORA » puis ouvre ce fichier automatiquement (avec `less` dans un terminal). Pour le relire plus tard :

```bash
sudo less /etc/nova/nova-installation.txt
```

Ce fichier ne contient aucun mot de passe.

---

## 4. Se connecter à NOVA

Ouvrez dans un navigateur :

```
https://192.0.2.10:8443
```

Remplacez l'adresse par celle du serveur (`hostname -I` la donne). Connectez-vous avec le compte créé à l'étape 3.

Le certificat est auto-signé. Le navigateur affiche donc un avertissement : cliquez sur **Paramètres avancés → Continuer**. L'application Windows, elle, accepte ce certificat sans aucune étape.

Vérification rapide en ligne de commande :

```bash
curl -sk https://127.0.0.1:8443/api/health
# {"status":"ok","app":"NOVA Server Manager",...,"tls":true}
sudo systemctl status nova.service
```

---

## 5. Options de `install.sh`

Ajoutez les options après la commande. Exemple : `sudo ./scripts/install.sh --port 9443 --minecraft-dir /srv/minecraft`.

| Option | Défaut | Rôle |
| --- | --- | --- |
| `--admin-user <nom>` | `admin` | Nom du premier compte administrateur. |
| `--port <port>` | `8443` | Port d'écoute. Évitez `9090` (Cockpit). Le script refuse un port déjà utilisé. |
| `--no-tls` | désactivé | HTTP direct, sans certificat. |
| `--tls` | actif | HTTPS avec certificat auto-signé. |
| `--minecraft-dir <chemin>` | indiqué par `--help` | Dossier du serveur Minecraft (monde, `server.properties`, mods). Précisez le vôtre, par exemple `/srv/minecraft`. |
| `--discord-dir <chemin>` | `/home/nova-admin/bots/discord` | Dossier du bot Discord. Jamais accessible directement par `nova`. |
| `--terminal-cwd <chemin>` | `/home/nova-admin` | Dossier d'ouverture du terminal. |
| `--terminal-runas <utilisateur>` | vide (utilisateur `nova`) | Ajoute un choix « <utilisateur> » dans le terminal, en plus du choix « nova » (compte du service). |
| `--ai-dir <chemin>` | `/var/lib/nova/ai` | Dossier des projets NOVA AI Studio. |
| `--music-dir <chemin>` | `/home/nova-admin/Musique` | Dossier musical autorisé. |
| `--file-roots <chemins>` | dossier Minecraft, `/srv`, `/opt` | Dossiers visibles dans le gestionnaire de fichiers, séparés par `:`. |
| `--managed-units <liste>` | unités Minecraft, Discord et Playit | Unités systemd que NOVA peut piloter (voir `--help` pour la valeur exacte). |
| `--broker-users <liste>` | aucun | Comptes autorisés sur le broker root (`nom` ou `nom:role`). |
| `--with-ai` | non | Installe Ollama (IA locale) après confirmation. |
| `--reset-admin-password` | — | Redéfinit le mot de passe administrateur. |
| `-h`, `--help` | — | Affiche l'aide complète. |

---

## 6. Ce que fait le script, étape par étape

1. Vérifie Python ≥ 3.11 et compile l'interface si `frontend/dist` manque.
2. Crée l'utilisateur système `nova`, sans mot de passe et sans droits root.
3. Crée les dossiers :
   - `/opt/nova` : code, interface compilée et binaire. Appartient à `root`, non modifiable par `nova`.
   - `/etc/nova` : configuration (`0750 root:nova`).
   - `/var/lib/nova` : base SQLite, sauvegardes, données IA (`0700 nova:nova`).
4. Génère un certificat TLS auto-signé (825 jours) couvrant le nom d'hôte et toutes les adresses IPv4 locales. Un certificat déjà installé (Tailscale, Let's Encrypt) n'est jamais modifié.
5. Écrit `/etc/nova/nova.env` et y applique le port et le mode HTTP ou HTTPS.
6. Installe les 5 helpers root dans `/usr/local/sbin` et les règles `sudoers` limitées, contrôlées par `visudo`.
7. Applique les ACL : lecture et écriture pour `nova` sur le dossier Minecraft, rien sur le dossier Discord.
8. Installe le service `nova.service`, crée le compte administrateur, démarre le service.
9. Ouvre le port dans `firewalld` s'il est actif.

### Fichiers importants

| Chemin | Contenu |
| --- | --- |
| `/etc/nova/nova-installation.txt` | Récapitulatif à remplir : adresse, port, compte admin, emplacements, points à vérifier (`0644`). |
| `/etc/nova/nova.env` | Configuration de production (`NOVA_*`, `0640 root:nova`). |
| `/etc/nova/managed-units` | Unités systemd que NOVA peut piloter, une par ligne. |
| `/etc/nova/helpers.conf` | Dossiers utilisés par les helpers Discord. |
| `/etc/nova/tls/nova.crt`, `nova.key` | Certificat et clé TLS. |
| `/etc/sudoers.d/nova` | Règles sudo limitées (`0440`). |
| `/etc/systemd/system/nova.service` | Unité systemd du service. |
| `/usr/local/sbin/nova-*` | Helpers root. |
| `/var/lib/nova/nova.db` | Base SQLite : comptes, sessions, audit, préférences, sauvegardes. |
| `/var/lib/nova/backups/` | Archives `tar.gz` et copies automatiques. |

---

## 7. Accès réseau et HTTPS

### Réseau local

L'adresse est `https://<ip-du-serveur>:8443`. Le port est ouvert dans `firewalld` par l'installateur.

Pour l'ouvrir à la main :

```bash
sudo firewall-cmd --permanent --add-port=8443/tcp && sudo firewall-cmd --reload
sudo firewall-cmd --query-port=8443/tcp
```

### Application Windows en SSH (recommandé)

Dans l'application : onglet **Connexion SSH**. Renseignez l'adresse du serveur, le port 22, votre compte Linux, et laissez le port NOVA vide (détection automatique). Aucun port à ouvrir et aucun certificat à accepter : tout passe par un tunnel SSH vers `127.0.0.1`.

### HTTP sans certificat (`--no-tls`)

```bash
sudo ./scripts/install.sh --no-tls
```

Le serveur répond en `http://<ip>:8443`. Le mot de passe circule en clair : réservez ce mode au réseau local de confiance ou à Tailscale. Pour revenir en HTTPS : `sudo ./scripts/install.sh` sans l'option.

### Tailscale

1. Installez Tailscale sur le serveur et connectez-le à votre réseau.
2. Avec le certificat auto-signé, utilisez `https://<nom-tailscale>:8443`.
3. Pour un certificat reconnu par tous les navigateurs, demandez-le à Tailscale :

```bash
sudo tailscale cert \
  --cert-file /etc/nova/tls/nova.crt \
  --key-file /etc/nova/tls/nova.key \
  <nom-tailscale>.ts.net
sudo chown root:nova /etc/nova/tls/nova.crt /etc/nova/tls/nova.key
sudo chmod 0640 /etc/nova/tls/nova.crt /etc/nova/tls/nova.key
sudo ./scripts/install.sh --tls
```

N'exposez jamais le port de NOVA directement sur Internet.

---

## 8. Adapter NOVA à votre serveur

### Variables principales

Les variables sont dans `/etc/nova/nova.env`. Exemple avec des valeurs d'illustration :

```ini
NOVA_PORT=8443
NOVA_MANAGED_UNITS_RAW=minecraft.service,discord-bot.service,playit.service
NOVA_MINECRAFT_DIR=/srv/minecraft
NOVA_MINECRAFT_UNIT=minecraft.service
NOVA_DISCORD_DIR=/srv/bots/discord
NOVA_DISCORD_UNIT=discord-bot.service
NOVA_PLAYIT_UNIT=playit.service
NOVA_FILE_ROOTS_RAW=/srv/minecraft:/srv:/opt
NOVA_RCON_HOST=127.0.0.1
NOVA_RCON_PORT=25575
```

Après une modification : `sudo systemctl restart nova.service`.

Si vous ajoutez une unité, mettez-la **dans les deux endroits** : `NOVA_MANAGED_UNITS_RAW` et `/etc/nova/managed-units`. Sinon `nova-ctl` la refuse.

### Console Minecraft (RCON)

- Dans `server.properties`, activez `enable-rcon=true` et définissez `rcon.port` et `rcon.password`.
- NOVA lit le mot de passe dans ce fichier, ou utilise `NOVA_RCON_PASSWORD`.
- La page console fonctionne même serveur arrêté : elle affiche alors une erreur claire.
- Le mot de passe n'est jamais renvoyé en clair par l'API.

### Bot Discord

- Le dossier du bot n'est pas une racine du gestionnaire de fichiers : `.env` et les jetons restent cachés.
- La sauvegarde exclut `.env`, les clés, les jetons et `node_modules`.
- La restauration refuse les chemins absolus, `..` et les liens.

### Musique

Le module Musique lit un dossier audio et des sources en ligne (YouTube, SoundCloud, Spotify). Il utilise `ffmpeg`, `ffprobe` et `yt-dlp`, installés par l'installateur.

```bash
sudo ./scripts/install.sh --music-dir /srv/musique
```

Le moteur écoute uniquement `127.0.0.1:8787` et protège l'accès par un jeton. Guide complet : [MUSIQUE.md](MUSIQUE.md).

### NOVA AI Studio

Le module est activé par défaut (`NOVA_AI_ENABLED=true`). Il est fermé dans le menu tant que le **mode Alpha** n'est pas activé dans **Paramètres → Interface**. Il peut encore avoir des bugs.

- Données : `/var/lib/nova/ai/projects/<id>/` (code, datasets, modèles, résultats, historique).
- Permissions : `ai.view` pour tous les rôles, `ai.use` pour `operator` et `admin`.
- Isolation : jamais root, terminal sans shell, un environnement Python par projet, limites CPU et mémoire.
- L'assistant est local et ne modifie jamais le code tout seul.

Guide complet : [AI_STUDIO.md](AI_STUDIO.md). Variables dans `/etc/nova/nova.env` :

```ini
NOVA_AI_ENABLED=true
NOVA_AI_MAX_CONCURRENT_JOBS=2
NOVA_AI_MAX_MEMORY_MB=3072
NOVA_AI_MAX_EPOCHS=5000
NOVA_AI_MAX_DATASET_ROWS=50000
```

### SELinux

NOVA utilise les contextes standards de `/etc/nova`, `/var/lib/nova` et `/opt/nova`. Si vous déplacez des données :

```bash
sudo restorecon -Rv /etc/nova /var/lib/nova /opt/nova
sudo ausearch -m avc -ts recent    # en cas de refus
```

---

## 9. Exploitation courante

```bash
sudo systemctl status nova.service
sudo systemctl restart nova.service
journalctl -u nova.service -f
```

### Comptes (ligne de commande)

```bash
sudo -u nova env $(grep -v '^#' /etc/nova/nova.env | xargs) /opt/nova/bin/nova-server list-users
sudo -u nova env $(grep -v '^#' /etc/nova/nova.env | xargs) NOVA_NEW_PASSWORD='...' \
  /opt/nova/bin/nova-server set-password --username admin
```

Version du backend : `/opt/nova/bin/nova-server --version`.

### Mise à jour

```bash
sudo ./scripts/update.sh                 # depuis une archive extraite
sudo ./scripts/update-github.sh          # depuis la dernière release GitHub
sudo ./scripts/update-github.sh --check  # compare les versions, ne change rien
```

`update.sh` archive l'ancien code dans `/var/lib/nova/backups/auto/`, remplace `/opt/nova/backend` et `/opt/nova/frontend`, installe le nouveau binaire, met à jour les helpers, puis redémarre le service. `/etc/nova` et `/var/lib/nova` sont conservés.

### Désinstallation

```bash
sudo ./scripts/uninstall.sh --dry-run     # affiche le plan, ne modifie rien
sudo ./scripts/uninstall.sh               # retire service, code, helpers ; garde les données
sudo ./scripts/uninstall.sh --purge       # supprime aussi configuration, données et compte nova
sudo ./scripts/uninstall.sh --backup /root --purge --yes   # archive avant de supprimer
```

Minecraft, Discord, Playit, Tailscale et SELinux ne sont jamais modifiés. Le script affiche OK ou ÉCHEC pour chaque étape.

---

## 10. Broker root et authentification PAM

Le broker `nova-broker` est un démon root qui écoute sur `/run/nova/broker.sock`. Il doit, à terme, remplacer `sudo` pour les actions privilégiées. Détails : [SECURITY-PAM.md](SECURITY-PAM.md).

```bash
sudo ./scripts/install.sh --broker-users nova-admin:admin
```

Le script crée les groupes `nova-admin`, `nova-operator` et `nova-viewer`, le fichier `/etc/nova/broker.toml`, le démon, l'unité `nova-broker.service` et le service PAM `/etc/pam.d/nova`. Sans `--broker-users`, aucun compte humain n'est ajouté.

Vérification (lecture seule, code 0 si tout va bien) :

```bash
sudo ./scripts/verify-fedora.sh
sudo ./scripts/verify-fedora.sh --ping    # envoie une requête réelle au broker
```

Le broker n'est pas encore utilisé par le backend : la bascule viendra plus tard.

---

## 11. Dépannage

| Symptôme | Cause probable | Solution |
| --- | --- | --- |
| `nova.service` redémarre en boucle | Erreur du backend, port occupé, binaire absent | `journalctl -u nova.service -n 100 --no-pager` ; vérifier `/opt/nova/bin/nova-server --version`. |
| Page blanche ou 404 | Interface compilée absente | `cd frontend && npm ci && npm run build`, puis relancer `install.sh`. |
| « Le serveur ne répond pas en HTTPS » (Windows) | Mauvais port, ou serveur en `--no-tls` | Vérifier `NOVA_PORT` dans `/etc/nova/nova.env` ; utiliser `http://` si TLS est désactivé. |
| « Unité non gérée par NOVA » | Unité absente de `NOVA_MANAGED_UNITS_RAW` ou de `managed-units` | Ajouter aux deux, redémarrer. |
| « sudo : un mot de passe est requis » | Règles sudoers absentes | Relancer `sudo ./scripts/install.sh`. |
| Sauvegarde Discord en échec | Mauvais `DISCORD_DIR` | Corriger `/etc/nova/helpers.conf`, puis relancer la sauvegarde. |
| « Permission refusée » sur Minecraft | ACL manquantes | Relancer `install.sh` ou `sudo setfacl -R -m u:nova:rwX <dossier>`. |
| Monitoring vide | `NOVA_METRICS_ENABLED=false` | Passer à `true`, redémarrer. |
| Mise à jour DNF en échec | Autre transaction DNF en cours | Relancer depuis la page Mises à jour, puis lire `journalctl -u nova.service`. |
| Musique : « yt-dlp est introuvable » | Paquet absent | `sudo dnf install yt-dlp` puis `sudo systemctl restart nova-music.service`. |
| Musique : « Source en ligne non prise en charge » | Lien privé, ou `yt-dlp` trop ancien | `sudo dnf upgrade yt-dlp`, vérifier l'accès Internet du serveur. |
| IA : « module désactivé » | `NOVA_AI_ENABLED=false` | Passer à `true`, redémarrer. |
| IA : boutons grisés | Compte `viewer` | Utiliser un compte `operator` ou `admin`. |
| IA : « environnement du projet requis » | Environnement Python non créé | Onglet Terminal IA → « Créer l'environnement Python ». |
| IA : commande refusée | Seuls `python` et `pip` sont autorisés, sans opérateur shell | Lancer par exemple `python train.py`, puis `pip install <paquet>`. |

Journaux : `journalctl -u nova.service` (secrets masqués). Journal d'audit : page **Paramètres → Audit**.

---

## 12. Désinstallation manuelle de secours

Si `uninstall.sh` n'est plus disponible :

```bash
sudo systemctl disable --now nova.service
sudo rm -f /etc/systemd/system/nova.service /etc/sudoers.d/nova
sudo rm -f /usr/local/sbin/nova-{ctl,power,dnf,backup-discord,restore-discord}
sudo systemctl daemon-reload
sudo rm -rf /opt/nova
sudo rm -rf /var/lib/nova /etc/nova
sudo userdel nova
```

Copiez d'abord le script dans un dossier stable si vous voulez le garder après la suppression de `/opt/nova` :

```bash
sudo cp scripts/uninstall.sh /root/
```

---

## 13. Vérification finale

```bash
bash scripts/verify-fedora.sh
```

Le code de sortie est 0 si tout est correct, 1 sinon. Avec `--ping`, le script envoie une requête réelle au broker.

Tableau d'avancement de la version NEON : [PROGRESS-NEON.md](PROGRESS-NEON.md).
