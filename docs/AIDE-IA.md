# Aide IA (nova-help-ai)

Le bouton **Aide** de NOVA (en bas à gauche) ouvre une petite IA. Cette IA ne tourne **pas** dans NOVA : elle vit dans un service séparé, le dépôt public [benny232-232/nova-help-ai](https://github.com/benny232-232/nova-help-ai). NOVA envoie la question par HTTP. L'application ne contient donc aucun modèle.

Le service a un routeur et six agents (`services`, `network`, `ai`, `files`, `diagnostic`, `general`). Chaque agent cherche dans le guide `knowledge/`. Si `GITHUB_TOKEN` est défini sur le service, GitHub Models rédige la réponse. Sinon, le service renvoie les passages du guide.

## Installer le service

Sur le serveur NOVA (Fedora), en compte utilisateur normal :

```bash
git clone https://github.com/benny232-232/nova-help-ai.git ~/nova-help-ai
cd ~/nova-help-ai
python3 -m venv .venv
.venv/bin/pip install -r requirements.txt
```

Créer le fichier de réglages :

```bash
cp .env.example .env
```

Remplir `.env` :

```bash
NOVA_HELP_API_KEY=une-cle-longue-et-aleatoire
# Facultatif : rédaction par GitHub Models (aucun poids local).
GITHUB_TOKEN=
NOVA_HELP_MODEL=openai/gpt-4o-mini
```

Test rapide à la main :

```bash
.venv/bin/uvicorn app.main:app --host 127.0.0.1 --port 8090
```

```bash
curl -s http://127.0.0.1:8090/health
curl -s -X POST http://127.0.0.1:8090/v1/chat \
  -H 'Content-Type: application/json' \
  -H 'X-Api-Key: une-cle-longue-et-aleatoire' \
  -d '{"question":"Comment redémarrer un service ?"}'
```

Avec Docker, remplacer les deux dernières commandes par :

```bash
docker build -t nova-help-ai .
docker run -d --name nova-help-ai --restart unless-stopped \
  -p 127.0.0.1:8090:8090 --env-file .env nova-help-ai
```

## Lancer le service au démarrage (systemd)

Créer `/etc/systemd/system/nova-help-ai.service` :

```ini
[Unit]
Description=NOVA Help AI
After=network.target

[Service]
User=nova-admin
WorkingDirectory=/home/nova-admin/nova-help-ai
EnvironmentFile=/home/nova-admin/nova-help-ai/.env
ExecStart=/home/nova-admin/nova-help-ai/.venv/bin/uvicorn app.main:app --host 127.0.0.1 --port 8090
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

Puis :

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now nova-help-ai.service
sudo systemctl status nova-help-ai.service
```

Le service écoute seulement sur `127.0.0.1` : il n'est pas visible depuis le réseau.

## Brancher NOVA

Ajouter ces lignes dans `/etc/nova/nova.env` :

```bash
NOVA_HELP_AI_URL=http://127.0.0.1:8090
NOVA_HELP_AI_KEY=une-cle-longue-et-aleatoire
# Facultatif : délai maximal d'attente en secondes (30 par défaut).
NOVA_HELP_AI_TIMEOUT_SECONDS=30
```

`NOVA_HELP_AI_KEY` doit avoir **la même valeur** que `NOVA_HELP_API_KEY` du service.

Puis :

```bash
sudo systemctl restart nova.service
```

Le bouton **Aide** pose la question à `POST /api/help/ask`. Cette route demande la permission `system.view`, donc tous les rôles y ont accès.

Si `NOVA_HELP_AI_URL` est vide, la route répond `503` et le bouton affiche « Aide indisponible ». Si le service est arrêté ou si la clé ne correspond pas, la route répond `502` avec un message lisible.

## Ajouter une réponse dans knowledge/

Le guide est dans `knowledge/`, un fichier Markdown par agent :

| Fichier | Sujet |
| --- | --- |
| `services.md` | Services systemd, redémarrage, journaux |
| `network.md` | IP, ports, pare-feu, DNS, Tailscale |
| `files.md` | Fichiers, dossiers, droits, téléchargement |
| `diagnostic.md` | Rapport de diagnostic, note de santé |
| `ai.md` | NOVA AI Studio |
| `general.md` | Compte, sauvegardes, mises à jour |

Chaque réponse est une section qui commence par `## Titre`. Le titre et le texte servent à la recherche : écrivez les mots que l'utilisateur va taper.

```markdown
## Redémarrer un service

1. Ouvrez **Services**.
2. Cherchez le service, par exemple `minecraft`.
3. Cliquez sur **Redémarrer**.
```

Règles simples :

- Une section = une question.
- Phrases courtes, étapes numérotées.
- Pas de valeur réelle : utilisez des exemples comme `192.0.2.10` ou `nova-admin`.

Aucun redémarrage du code n'est nécessaire : les fichiers sont relus au besoin. Redémarrez quand même `nova-help-ai.service` si vous voulez repartir d'un état propre.

## Vérifier

```bash
cd ~/nova-help-ai
.venv/bin/python -m unittest discover -s tests
```

Les tests vérifient le routeur d'agents, sans réseau ni FastAPI.
