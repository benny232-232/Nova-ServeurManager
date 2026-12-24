# Module Musique NOVA

L'onglet **Musique** lit les fichiers audio du serveur Fedora **et les sources en ligne** (YouTube, Spotify, SoundCloud et les milliers de sites gérés par `yt-dlp`), avec une file d'attente persistante et un contrôle complet depuis l'interface NOVA. La lecture est assurée par un service dédié (`nova-music.service`) : elle continue même si le navigateur ou l'application Windows est fermé, ou si l'utilisateur change d'onglet.

---

## 1. Architecture

```
┌────────────────────────┐   HTTP(S) + WebSocket /api/ws/music   ┌──────────────────────────┐
│ Interface NOVA         │ ────────────────────────────────────▶ │ nova-server (Rust/Python)│
│ (onglet Musique)       │ ◀──────────────────────────────────── │ auth + CSRF + permissions│
└────────────────────────┘                                       └────────────┬─────────────┘
                                                                              │ 127.0.0.1:8787
                                                                              │ X-Music-Token
                                                                 ┌────────────▼─────────────┐
                                                                 │ nova-music.service       │
                                                                 │ moteur audio (Python)    │
                                                                 │ • file d'attente persist.│
                                                                 │ • métadonnées ffprobe    │
                                                                 │ • lecture ffmpeg         │
                                                                 └────────────┬─────────────┘
                                                                              │
                                                       /home/nova-admin/Musique (fichiers audio)
                                                       /var/lib/nova/music (état, cache, pochettes)
```

- Le moteur est un processus **indépendant** sans interface graphique, lancé par systemd avec l'utilisateur système `nova`.
- Il n'écoute que sur **127.0.0.1** (aucun port exposé dans firewalld) et exige le jeton partagé `NOVA_MUSIC_ENGINE_TOKEN`.
- Le backend NOVA (Rust Axum principal, Python FastAPI de repli) expose l'API publique avec l'authentification, le CSRF et les permissions NOVA existantes, puis relaie vers le moteur local.
- La lecture est faite côté serveur par **FFmpeg** (`ffprobe` pour les métadonnées). Si un périphérique audio est disponible (ALSA/PulseAudio), le son sort sur le serveur ; sinon le moteur décode en temps réel vers une sortie nulle (`null`) : l'état et la progression restent réels et la file avance normalement.

---

## 2. Dépendances (Fedora Server)

- **ffmpeg** et **ffprobe** :
  ```bash
  sudo dnf install -y ffmpeg-free
  # ou, si ffmpeg-free n'est pas disponible dans vos dépôts (RPM Fusion) :
  sudo dnf install -y ffmpeg
  ```
- **yt-dlp** (sources en ligne : YouTube, Spotify, SoundCloud…) :
  ```bash
  sudo dnf install -y yt-dlp
  ```
- Python 3.11+ (déjà installé par NOVA, utilisé via `/opt/nova/venv/bin/python`). Le moteur n'utilise que la bibliothèque standard Python.
- `acl` (`setfacl`) pour l'accès de l'utilisateur `nova` au dossier musical.

`scripts/install.sh` installe automatiquement ffmpeg/ffprobe et yt-dlp s'ils manquent et configure le reste.

---

## 3. Installation

```bash
sudo ./scripts/install.sh                      # dossier par défaut : /home/nova-admin/Musique
sudo ./scripts/install.sh --music-dir /srv/musique
```

Le script :

1. installe ffmpeg/ffprobe si nécessaire ;
2. copie le moteur dans `/opt/nova/music-engine/nova_music_engine.py` ;
3. crée le dossier musical s'il n'existe pas et accorde une ACL `rwX` à `nova` (et la traversée des parents) ;
4. ajoute `nova` au groupe `audio` s'il existe ;
5. génère `/etc/nova/music.env` (`0640 root:nova`) avec un jeton aléatoire, et ajoute les variables `NOVA_MUSIC_*` dans `/etc/nova/nova.env` (même jeton) ;
6. installe et active `nova-music.service`.

Le script est idempotent : relancé, il conserve le jeton et la configuration existants.

Mise à jour / désinstallation :

```bash
sudo ./scripts/update.sh                # met à jour le moteur, l'unité et redémarre nova-music.service
sudo ./scripts/uninstall.sh --dry-run   # simulation
sudo ./scripts/uninstall.sh             # retire service, unité, configuration du moteur ; conserve les données
```

**Les fichiers musicaux de `/home/nova-admin/Musique` ne sont jamais supprimés par le désinstalleur.**

---

## 4. Service et commandes utiles

```bash
sudo systemctl status nova-music.service
sudo systemctl restart nova-music.service
journalctl -u nova-music.service -n 100 --no-pager -f
TOKEN="$(grep -E '^NOVA_MUSIC_ENGINE_TOKEN=' /etc/nova/music.env | cut -d= -f2-)"
curl -fsS -H "X-Music-Token: $TOKEN" http://127.0.0.1:8787/health    # sonde locale (jeton requis)
```

Le moteur sauvegarde la file d'attente, le volume, la répétition et l'ordre aléatoire dans `/var/lib/nova/music/state.json` : ils sont restaurés au redémarrage (lecture arrêtée, prête à reprendre).

---

## 5. Configuration

### `/etc/nova/music.env` (moteur)

| Variable | Défaut | Rôle |
| --- | --- | --- |
| `NOVA_MUSIC_HOST` | `127.0.0.1` | Adresse d'écoute (ne pas exposer). |
| `NOVA_MUSIC_ENGINE_PORT` | `8787` | Port local du moteur. |
| `NOVA_MUSIC_ROOT` | `/home/nova-admin/Musique` | Seul dossier musical autorisé. |
| `NOVA_MUSIC_DATA_DIR` | `/var/lib/nova/music` | État, cache des métadonnées et pochettes. |
| `NOVA_MUSIC_ENGINE_TOKEN` | généré | Jeton partagé avec le backend. |
| `NOVA_MUSIC_OUTPUT` | `auto` | Sortie audio : `auto`, `alsa`, `pulse` ou `null`. |

L'onglet **Audio** de NOVA (API : `GET /api/audio/outputs` puis `POST /api/audio/outputs`) liste les sorties de lecture ALSA du serveur (`/proc/asound/pcm`) et permet d'en choisir une. Le choix est gardé dans l'état du moteur (`output_device`) et appliqué à la piste en cours, sans redémarrer le service. Sans choix, le moteur utilise la sortie par défaut du système.
| `NOVA_MUSIC_FFMPEG` / `NOVA_MUSIC_FFPROBE` | `/usr/bin/...` | Chemins des binaires. |
| `NOVA_MUSIC_YTDLP` | `/usr/bin/yt-dlp` | Binaire yt-dlp pour les sources en ligne (YouTube, Spotify, SoundCloud…). |

### `/etc/nova/nova.env` (backend NOVA)

| Variable | Défaut | Rôle |
| --- | --- | --- |
| `NOVA_MUSIC_ENABLED` | `true` | Active l'API et l'onglet Musique. |
| `NOVA_MUSIC_ROOT` | `/home/nova-admin/Musique` | Dossier cible des imports (doit être le même que le moteur). |
| `NOVA_MUSIC_ENGINE_URL` | `http://127.0.0.1:8787` | URL locale du moteur. |
| `NOVA_MUSIC_ENGINE_TOKEN` | — | Doit être identique au jeton du moteur. |
| `NOVA_MUSIC_UPLOAD_MAX_MB` | `256` | Taille maximale d'un fichier importé. |

---

## 6. Formats et fonctions

- Formats : **MP3, WAV, FLAC, OGG, OPUS, M4A, AAC**.
- Bibliothèque : exploration des dossiers, recherche par titre/artiste/album, filtrage par artiste, tri alphabétique ou par album, pochettes intégrées ou `cover.jpg`/`folder.jpg`, import de fichiers audio.
- File d'attente : ajout simple ou multiple, lecture immédiate, suppression, déplacement (glisser-déposer), vidage, prochaine musique, sauvegarde après redémarrage, passage automatique.
- Commandes : lecture/pause, précédent/suivant, arrêt, répéter une musique, répéter toute la file, aléatoire, volume.
- **Sources en ligne** (section « Musiques en ligne ») : collez un lien YouTube, Spotify (titre ou playlist), SoundCloud ou un autre site géré par `yt-dlp`, ou tapez simplement le nom d'une chanson. Les résultats s'ajoutent à la file ou se lisent immédiatement, avec les mêmes commandes que les fichiers locaux et la sauvegarde de la file après redémarrage. Les pistes en ligne sont mémorisées dans `/var/lib/nova/music/online.json`.
  - **Spotify** : l'audio Spotify est protégé par DRM et ne peut pas être lu directement. Le moteur lit les métadonnées publiques du lien (titre, artiste, pochette, durée) puis retrouve l'audio correspondant sur YouTube via `yt-dlp`. Les playlists/albums Spotify sont limités à 25 titres.
  - **YouTube et autres sites** : le lien est résolu directement par `yt-dlp` (playlists limitées à 25 entrées) ; le flux audio est lu par ffmpeg sans téléchargement permanent.

---

## 7. API

Toutes les routes exigent la session NOVA (cookie) ; les mutations exigent aussi le jeton CSRF (`X-CSRF-Token`). Permissions : `music.view` (rôles viewer, operator, admin) et `music.manage` (operator, admin).

| Méthode | Route | Permission | Rôle |
| --- | --- | --- | --- |
| GET | `/api/music/library` | `music.view` | Bibliothèque (`path`, `q`, `artist`, `sort`, `order`). |
| POST | `/api/music/library/rescan` | `music.manage` | Relance l'analyse des fichiers. |
| POST | `/api/music/library/import` | `music.manage` | Import multipart (`file`, `folder` optionnel). |
| GET | `/api/music/cover?id=…` | `music.view` | Pochette d'une piste. |
| GET | `/api/music/queue` | `music.view` | File d'attente et piste en cours. |
| POST | `/api/music/queue/add` | `music.manage` | Ajoute `{"paths": [...]}` ou `{"path": "..."}`. |
| POST | `/api/music/queue/remove` | `music.manage` | Retire `{"index": n}`. |
| POST | `/api/music/queue/reorder` | `music.manage` | Déplace `{"from": i, "to": j}`. |
| DELETE | `/api/music/queue` | `music.manage` | Vide la file. |
| POST | `/api/music/play` | `music.manage` | Reprend, ou lit `{"path": "..."}` / `{"index": n}`. |
| POST | `/api/music/pause` | `music.manage` | Met en pause. |
| POST | `/api/music/next` / `/previous` | `music.manage` | Piste suivante / précédente. |
| POST | `/api/music/stop` | `music.manage` | Arrête la lecture. |
| POST | `/api/music/volume` | `music.manage` | Volume `{"volume": 0..100}`. |
| POST | `/api/music/repeat` | `music.manage` | `{"mode": "off" \| "one" \| "all"}`. |
| POST | `/api/music/shuffle` | `music.manage` | `{"enabled": true \| false}`. |
| GET | `/api/music/online` | `music.view` | Dernières pistes en ligne mémorisées. |
| POST | `/api/music/online/resolve` | `music.manage` | Résout `{"input": "lien ou titre"}` (YouTube, Spotify, SoundCloud…) et retourne `{"query", "tracks"}`. |
| GET | `/api/music/status` | `music.view` | État complet (piste, position, file, volume, modes). |
| WS | `/api/ws/music` | `music.view` | Messages `{"type":"music.status","data":{…}}` en temps réel. |

Les chemins de fichiers sont toujours **relatifs à `NOVA_MUSIC_ROOT`** ; les chemins absolus et `..` sont refusés.

---

## 8. Sécurité

- **Authentification** : toutes les routes et le WebSocket passent par le système de sessions NOVA (cookie HttpOnly, CSRF, origine vérifiée).
- **Permissions** : consultation avec `music.view`, contrôle avec `music.manage`.
- **Chemins** : le moteur résout chaque chemin relatif dans le dossier autorisé (`realpath` vérifié, liens symboliques hors dossier refusés). Les noms d'import sont nettoyés et les extensions contrôlées.
- **Aucune commande shell** : ffmpeg/ffprobe/yt-dlp sont lancés avec des listes d'arguments fixes, jamais via un shell, et les noms de fichiers ne sont jamais interprétés.
- **Sources en ligne** : seules les URL `http(s)://` sont transmises à `yt-dlp` (le texte libre est préfixé par une recherche `ytsearch` interne, les entrées commençant par `-` sont refusées, les caractères de contrôle interdits, taille limitée à 300 caractères). Les pochettes distantes ne sont téléchargées que depuis une liste blanche de domaines d'images (`ytimg.com`, `spotifycdn.com`, `scdn.co`, `sndcdn.com`…), en HTTPS, avec taille et type contrôlés. `yt-dlp` est lancé avec `--no-config` et sans accès à d'autres arguments que ceux du moteur.
- **Réseau** : le moteur écoute uniquement sur `127.0.0.1`, protégé par un jeton partagé à 64 caractères hexadécimaux. Aucun port supplémentaire n'est ouvert dans firewalld.
- **Interface** : aucun état de lecture fictif ; l'interface affiche uniquement l'état réel du moteur.

---

## 9. Dépannage

| Problème | Cause probable | Solution |
| --- | --- | --- |
| Erreur 503 « Moteur musical indisponible » | `nova-music.service` arrêté ou jeton différent | `systemctl status nova-music`, `journalctl -u nova-music -n 80` ; vérifier que `NOVA_MUSIC_ENGINE_TOKEN` est identique dans `/etc/nova/nova.env` et `/etc/nova/music.env`, puis redémarrer les deux services. |
| Aucun son sur le serveur | Pas de carte audio ou sortie mal détectée | Vérifier `aplay -l`, `pactl info` ; forcer `NOVA_MUSIC_OUTPUT=alsa`, `pulse` ou `null` dans `/etc/nova/music.env` puis redémarrer le moteur. En mode `null`, la lecture avance sans son (état réel). |
| « ffmpeg introuvable » | Paquet absent | `sudo dnf install ffmpeg-free` (ou `ffmpeg` via RPM Fusion) puis `sudo systemctl restart nova-music`. |
| Bibliothèque vide | Dossier musical vide ou droits insuffisants | Vérifier `NOVA_MUSIC_ROOT`, `getfacl /home/nova-admin/Musique`, puis « Relancer l'analyse ». |
| Le moteur redémarre en boucle | Jeton ou port invalide | Consulter `journalctl -u nova-music -n 100 --no-pager`. Le service refuse de démarrer sans jeton. |
| Import refusé | Extension non prise en charge ou fichier trop gros | Utiliser mp3/wav/flac/ogg/opus/m4a/aac et respecter `NOVA_MUSIC_UPLOAD_MAX_MB`. |
| « yt-dlp est introuvable sur le serveur » | Paquet `yt-dlp` absent | `sudo dnf install yt-dlp` puis `sudo systemctl restart nova-music.service` (ou vérifier `NOVA_MUSIC_YTDLP` dans `/etc/nova/music.env`). |
| YouTube/Spotify échoue (« Source en ligne non prise en charge ou inaccessible ») | Lien privé/retiré, réseau du serveur bloqué, ou version de `yt-dlp` trop ancienne | Tester `yt-dlp --version`, mettre à jour `sudo dnf upgrade yt-dlp`, vérifier l'accès Internet du serveur ; pour Spotify, préférer un lien public de titre, d'album ou de playlist. |
