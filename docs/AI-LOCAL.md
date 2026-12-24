# NOVA AI — moteur de langage local (Ollama)

Ce document décrit l'installation **optionnelle** du moteur IA local, le garde-fou
ressources et la vérification. Le moteur reste sur le serveur : aucune donnée ne
part vers un service externe.

## 1. Ce que fait `--with-ai`

```bash
sudo ./scripts/install.sh --with-ai
```

Le script :

1. vérifie si `ollama` est déjà installé (dans ce cas, aucune réinstallation) ;
2. télécharge le script officiel, **affiche son empreinte SHA-256** et demande une
   confirmation explicite (`o`/`n`). Sans terminal interactif, il faut
   `NOVA_AI_CONFIRM=1` ;
3. installe le drop-in de ressources
   `/etc/systemd/system/ollama.service.d/nova-resources.conf` ;
4. active et démarre `ollama.service` ;
5. contrôle que l'écoute est bien limitée à `127.0.0.1:11434` (avertissement
   seulement, le service n'est jamais arrêté).

Sans `--with-ai`, **rien n'est installé** et le reste de l'installation ne change pas.

## 2. Méthode officielle retenue

Source vérifiée le **22 décembre 2026** :

- Page officielle : <https://ollama.com/download/linux>
- Script officiel : <https://ollama.com/install.sh>
- Documentation Linux : <https://docs.ollama.com/linux>
- Empreintes publiées par version :
  <https://github.com/ollama/ollama/releases> (section Assets).

Empreinte notée le 22/12/2026 pour le script de la version 0.40.21 :
`17659c2456c9e65a3b11056b76da51774911cb822f47bf44f7f3ecc0c40528a8`.

L'empreinte change à chaque version. Le script NOVA affiche donc toujours
l'empreinte réelle et prévient quand elle diffère de la référence.

Prérequis Fedora : `zstd` (le script officiel décompresse une archive `.tar.zst`).

```bash
sudo dnf install zstd
```

**Ne pas utiliser le paquet Fedora `ollama`** : sur Fedora 45 il est en 0.24.0
alors que l'amont est en 0.40.x, et il range les modèles ailleurs
(`/var/lib/ollama`). Deux installations sur le même port 11434 se gênent.

### Procédure manuelle (sans script NOVA)

```bash
curl -fsSL https://ollama.com/install.sh -o /tmp/ollama-install.sh
sha256sum /tmp/ollama-install.sh     # comparer avec la page des versions
less /tmp/ollama-install.sh          # relire avant d'exécuter
sudo sh /tmp/ollama-install.sh
```

## 3. Garde-fou ressources

`scripts/ollama-resources.conf` est copié dans
`/etc/systemd/system/ollama.service.d/nova-resources.conf`. Le jeton
`@MEMORY_MAX@` est remplacé par **55 % de la RAM totale** lue dans
`/proc/meminfo`, avec un plancher de 512 Mo et aucun plafond si la RAM est
inconnue (le drop-in n'est alors pas écrit).

| Ligne | Effet |
| --- | --- |
| `MemoryMax` | plafond mémoire : au-delà, le noyau termine Ollama au lieu d'étouffer Minecraft. |
| `CPUWeight=50` | poids CPU inférieur au défaut (100) : les autres services passent avant. |
| `Nice=10` | priorité de calcul plus basse. |
| `OLLAMA_HOST=127.0.0.1:11434` | écoute limitée à la boucle locale, jamais exposée au réseau. |
| `OLLAMA_KEEP_ALIVE=5m` | le modèle est déchargé après 5 minutes sans requête. |
| `OLLAMA_MAX_LOADED_MODELS=1` | un seul modèle en mémoire. |
| `OLLAMA_NUM_PARALLEL=1` | une seule requête à la fois : RAM prévisible. |

Exemple de calcul : 16 Go de RAM → `16 × 55 / 100 = 8,8 Go` → `MemoryMax=9011M`.
Une petite machine (2 Go) obtient 1,1 Go, ce qui suffit à un petit modèle et
laisse le reste au système.

Vérifier après installation :

```bash
systemctl cat ollama.service | grep -A2 nova-resources
systemctl show ollama.service -p MemoryMax -p Nice -p CPUWeight
ss -tlnp | grep 11434
```

## 4. Vérification complète

```bash
sudo ./scripts/verify-fedora.sh
ollama list
```

Les contrôles Ollama sont **ignorés proprement** (mention « non installé ») quand
le moteur est absent : ce n'est pas un échec.

## 5. Désinstallation

```bash
sudo systemctl disable --now ollama.service
sudo rm -f /etc/systemd/system/ollama.service.d/nova-resources.conf
sudo systemctl daemon-reload
sudo rm -f /usr/local/bin/ollama /usr/local/lib/ollama -r
sudo rm -f /etc/systemd/system/ollama.service
sudo userdel ollama 2>/dev/null || true
sudo systemctl daemon-reload
```

Les modèles se trouvent dans `/usr/share/ollama/.ollama/models` (compte `ollama`).
Supprimez ce dossier seulement si vous ne voulez plus aucun modèle : les fichiers
peuvent peser plusieurs gigaoctets.

## 6. Ce qui reste à tester sur Fedora

- Installation réelle avec `--with-ai` et confirmation interactive.
- Empreinte du script au jour de l'installation (comparaison avec GitHub).
- Démarrage de `ollama.service` avec le drop-in (une machine avec peu de RAM
  peut refuser le plafond : vérifier `journalctl -u ollama.service`).
- Écoute réelle `127.0.0.1:11434` via `ss`.
- `ollama list` et téléchargement d'un modèle.
- `scripts/verify-fedora.sh` avec puis sans Ollama installé.
