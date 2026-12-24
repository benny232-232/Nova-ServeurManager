# NOVA Music Engine

Démon autonome de lecture musicale pour NOVA Server Manager. Il tourne sans interface
graphique sur Fedora Server, lit l'audio avec **ffmpeg**, les métadonnées avec
**ffprobe**, et les sources en ligne (YouTube, Spotify, SoundCloud…) avec **yt-dlp**.
Il n'utilise que la bibliothèque standard Python 3.11+.

Le backend NOVA (Rust Axum, ou Python FastAPI en repli) relaie `/api/music/*` vers ce
moteur et vérifie l'authentification NOVA. Le moteur n'écoute que sur `127.0.0.1` et
exige le jeton `NOVA_MUSIC_ENGINE_TOKEN` (en-tête `X-Music-Token`).

## Lancement manuel

```bash
NOVA_MUSIC_ROOT="$HOME/Musique" \
NOVA_MUSIC_DATA_DIR="/tmp/nova-music" \
NOVA_MUSIC_ENGINE_TOKEN="jeton-de-test" \
python3 music-engine/nova_music_engine.py
```

En production : service `nova-music.service`, configuration `/etc/nova/music.env`,
installation par `scripts/install.sh`.

## Variables d'environnement

| Variable | Défaut | Rôle |
| --- | --- | --- |
| `NOVA_MUSIC_ROOT` | `/home/nova-admin/Musique` | Dossier musical autorisé (seul dossier accessible). |
| `NOVA_MUSIC_DATA_DIR` | `/var/lib/nova/music` | État, cache des métadonnées et pochettes extraites. |
| `NOVA_MUSIC_HOST` | `127.0.0.1` | Adresse d'écoute (boucle locale uniquement). |
| `NOVA_MUSIC_ENGINE_PORT` | `8787` | Port local du moteur. |
| `NOVA_MUSIC_ENGINE_TOKEN` | vide | Jeton partagé exigé sur chaque requête. |
| `NOVA_MUSIC_FFMPEG` | `ffmpeg` | Chemin de ffmpeg. |
| `NOVA_MUSIC_FFPROBE` | `ffprobe` | Chemin de ffprobe. |
| `NOVA_MUSIC_YTDLP` | `yt-dlp` | Chemin de yt-dlp (sources en ligne : YouTube, Spotify, SoundCloud…). |
| `NOVA_MUSIC_OUTPUT` | `auto` | Sortie audio : `auto`, `pulse`, `alsa` ou `null` (sans carte son). |

## Sortie audio

- `auto` : PulseAudio si un serveur Pulse est détecté, sinon ALSA si `/dev/snd` existe,
  sinon `null` (décodage cadencé en temps réel, sans son : utile sur un serveur sans
  carte son). L'état réel de ffmpeg reste la source de vérité.

## API interne

`GET /health`, `GET /status`, `GET /library`, `GET /queue`, `GET /cover?id=`, `GET /online`,
`POST /rescan`, `POST /online/resolve`, `POST /queue/add`, `POST /queue/remove`,
`POST /queue/reorder`, `DELETE /queue`, `POST /play`, `POST /pause`, `POST /next`,
`POST /previous`, `POST /stop`, `POST /volume`, `POST /repeat`, `POST /shuffle`.

Les pistes en ligne ont un chemin logique `web:<sha1>` et sont mémorisées dans
`NOVA_MUSIC_DATA_DIR/online.json`. Un lien Spotify est résolu via ses métadonnées
publiques (oEmbed + page embed) puis par une recherche YouTube ; l'audio provient
de YouTube via yt-dlp.

## Sécurité

- Chemins relatifs uniquement, extension audio obligatoire, résolution `realpath` et
  vérification d'appartenance à la racine (liens symboliques hors racine refusés).
- ffmpeg/ffprobe/yt-dlp lancés avec une liste d'arguments, jamais via un shell ; yt-dlp
  tourne avec `--no-config` et ne reçoit que des URL `http(s)` ou une recherche interne.
- Pochettes distantes limitées à une liste blanche de domaines HTTPS d'images, taille et
  type contrôlés.
- Écoute limitée à `127.0.0.1` + jeton partagé.

## Test

```bash
python3 music-engine/test_engine.py
```
