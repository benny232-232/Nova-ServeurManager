# AUDIT-NEON — Phase 0

Audit du dépôt NOVA Server Manager avant la mise à niveau « NEON ».
Date : 22 décembre 2026. Aucun code applicatif modifié.

---

## (a) Commandes de build et de test : état réel

Machine de développement : Windows, Git Bash. Dépôt : worktree Git, travailler sur la branche `main`.

| Commande | Disponible | Résultat actuel |
| --- | --- | --- |
| `node`, `npm`, `npx` | non (hors PATH) | échec `command not found` |
| Node 20 portable fourni | oui (`node20/node-v20.20.2-win-x64.zip`) | extrait dans `%TEMP%/nova-node20/node-v20.20.2-win-x64` → `node -v` = `v20.20.2` |
| `npm ci --no-audit --no-fund` (dans `frontend/`) | oui (après PATH) | **code 0**, 187 paquets, 240 Mo de `frontend/node_modules` |
| `npm run typecheck` (`tsc --noEmit`) | oui | **code 0**, aucune erreur |
| `npm run build` (`tsc --noEmit && vite build`) | oui | **code 0**, `✓ built in 16.30s` ; avertissements de taille : `AiStudioPage` 2 572 kB, `index` 1 214 kB |
| Tests frontend (`vitest`, `jest`, Playwright) | non | **aucun** script `test`, aucun fichier `*.test.*` / `*.spec.*`, Playwright non installé |
| `cargo`, `rustc` | non | `cargo check` / `cargo test` **impossibles ici** ; pas de `rust/target` |
| `python3` | oui (3.12.10) | `pytest` absent (`No module named pytest`), `fastapi` absent → les tests `backend/tests/` ne tournent pas sans installation |
| `backend/requirements.txt` | oui | fastapi, uvicorn, sqlalchemy, pydantic-settings, argon2-cffi, psutil, httpx, python-multipart, pytest, numpy, ruff |

Commandes à utiliser pour reproduire un build frontend sur cette machine :

```bash
export PATH="$TEMP/nova-node20/node-v20.20.2-win-x64:$PATH"
cd frontend && npm ci --no-audit --no-fund && npm run build
```

Conséquence pour les phases suivantes : le seul contrôle automatique possible ici est `npm run typecheck` + `npm run build`. Tout le Rust (P2, P3, P4) et tout PAM/systemd/SELinux/Ollama sera `À TESTER SUR FEDORA`, avec doubles et `scripts/verify-fedora.sh`.

### État Git (important pour les commits de fin de phase)

- `git ls-files` renvoie **1 fichier** (`README.md`) ; un seul commit (`38d1844 Initial commit`).
- `backend/`, `rust/`, `frontend/`, `docs/`, `scripts/`, `desktop/` ne sont **pas suivis**.
- Le premier `git commit` de phase ajoutera donc tout le dépôt (sauf `.gitignore`). À valider avant la fin de la phase 1.

---

## (b) Fichiers à modifier ou créer, par phase

### Phase 1 — Thème NEON

| Fichier | Action |
| --- | --- |
| `frontend/src/styles/index.css` (l.7-63) | blocs `[data-theme='neon']` sombre + variante claire ; effets HUD, grille, signature 4 couleurs, scanlines |
| `frontend/src/hooks/usePreferences.tsx` | union de thèmes (l.25), `'neon'` dans `applyPreferences` (l.136-152), nouveau réglage `visual_effects`, fusion (l.106-113) |
| `frontend/src/pages/SettingsPage.tsx` (l.150-181, 221-274) | carte d'aperçu NEON + réglage Effets visuels |
| `rust/src/routes/settings.rs` (l.27-28) et `backend/app/api/settings.py` | liste blanche des thèmes et des clés de préférences |
| `frontend/src/terminal/theme.ts` (l.31-56) | palette ANSI dérivée des jetons |
| `frontend/src/ai/monaco.ts` (l.88-120) | thème Monaco paramétré et réappliqué au changement de thème |
| `frontend/src/pages/DashboardPage.tsx`, `MonitoringPage.tsx`, `ai/AiTrainingPanel.tsx`, `ai/NetworkGraph.tsx`, `components/Logo.tsx` | couleurs Recharts/SVG depuis les jetons |
| `desktop/electron/connect.html` (l.9-21, 30-32, 78…) | palette de l'écran de connexion |
| `frontend/public/favicon.svg`, `desktop/assets/generate_icon.py`, icônes `.ico/.png` | marque NEON |
| `index.html` (l.2, l.8) | `data-theme` initial et `theme-color` |
| **Nouveaux** `frontend/src/styles/tokens.ts`, `scripts/check-contrast.mjs`, `docs/NEON-DESIGN.md` | source unique des couleurs, contrôle WCAG, doc |

### Phase 2 — Connexion compte Fedora (PAM + broker root)

| Fichier | Action |
| --- | --- |
| `rust/src/config.rs` (l.32-119, 230-330) | `NOVA_AUTH_MODE`, groupes `nova-admin/operator/viewer`, chemin de la socket, option `wheel` |
| `rust/src/db.rs` (l.83-92, 176-184) | **mécanisme de migration** (absent aujourd'hui), colonne `users.auth_source`, `password_hash` nullable, resynchronisation |
| `rust/src/auth.rs` (l.31-96, 230-350) | client broker, `pam_authenticate`, mapping groupes→rôle, révocation |
| `rust/src/routes/auth.rs` (l.44-160) | branchement `pam`/`both`, message d'erreur unique, refus hors HTTPS |
| `rust/src/main.rs` (l.82-108) | contrôleur de revérification périodique |
| `rust/Cargo.toml` | dépendance client Unix socket (décision orchestrateur) |
| `rust/src/broker.rs` (client) + crate/binaire `nova-broker` | nouveau |
| `scripts/install.sh`, `scripts/uninstall.sh`, `scripts/update.sh`, `scripts/nova-broker.service`, fichier `/etc/pam.d/nova`, groupe NOVA | nouveaux blocs + réversibilité |
| `docs/SECURITY-PAM.md`, `docs/AUTH-FEDORA.md` | nouveaux |
| `scripts/verify-fedora.sh` | nouveau (utilisateur temporaire `novatest`) |

### Phase 3 — IA locale (Ollama)

| Fichier | Action |
| --- | --- |
| `rust/src/ai/llm/mod.rs`, `ollama.rs` | trait `LlmEngine` + adaptateur Ollama |
| `rust/src/ai/rag.rs` | découpage, embeddings, sources |
| `rust/src/routes/ai/chat.rs`, `models_llm.rs`, `knowledge.rs`, `hardware.rs` | nouvelles routes |
| `rust/src/db.rs` | tables conversations, messages, « Mes IA », index RAG |
| `rust/src/config.rs` | `NOVA_LLM_*`, limites, `keep_alive`, contexte |
| `rust/src/auth.rs` (l.31-96) | permissions `ai.chat`, `ai.build`, `ai.manage` |
| `rust/src/ai/resources.rs` (l.1-60) | base pour `/api/ai/hardware` (RAM, GPU, disque) |
| `frontend/src/pages/AiStudioPage.tsx` + nouveaux composants chat/modèles/base de connaissances | nouvelle interface |
| `scripts/install.sh` `--with-ai`, drop-in `ollama.service`, `docs/LOCAL-AI.md` | nouveaux |

Point dur : **aucun client HTTP dans `rust/Cargo.toml`** (pas de `reqwest`). Il faut soit l'ajouter, soit écrire un client minimal sur `tokio`. `rust/PORTING.md` interdit d'ajouter des crates sans validation : **question posée**.

### Phase 4 — Commandes depuis l'app

| Fichier | Action |
| --- | --- |
| `rust/src/broker.rs` + broker | opération `spawn_pty`, `SCM_RIGHTS`, `runuser`/session PAM |
| `rust/src/terminal.rs` (l.60-79, 445-490, 513) | remplacer `portable-pty` par un fd reçu (lecture/écriture/resize/kill), garder `portable-pty` en repli |
| `rust/src/routes/terminal.rs`, `routes/ws.rs` (l.112-147) | sessions liées à l'utilisateur PAM, bandeau de repli |
| `rust/src/ai/policy.rs`, `ai/tools.rs`, `routes/ai/agent.rs` | politique 3 niveaux, outils à schéma, garde-fous |
| `frontend/src/components/CommandPalette.tsx` + intégration `AppLayout.tsx` | palette Ctrl+K |
| `frontend/src/pages/TerminalPage.tsx`, `terminal/TerminalTab.tsx` | identité utilisateur, scanlines désactivables |
| `docs/AGENT.md`, suite de 40 cas adverses | nouveaux |

---

## (c) Risques

1. **Pas de migration SQLite.** `init_db` ne fait qu'un `execute_batch(SCHEMA)` ; aucun `ALTER TABLE` dans le dépôt. Ajouter `auth_source` cassera les bases existantes. Il faut un mécanisme de migration versionnée avant la phase 2.
2. **`users.password_hash NOT NULL`** : un compte PAM ne peut pas être inséré tel quel. Colonne à rendre nullable (ou valeur sentinelle documentée).
3. **Pas de client HTTP Rust** pour Ollama, et `PORTING.md` limite les crates. Sans décision, la phase 3 est bloquée.
4. **Rust non compilable ici** (pas de `cargo`). Toute la phase 2-4 sera livrée non compilée : risque d'erreurs de compilation découvertes seulement sur le serveur.
5. **Terminal actuel fonctionnel à ne pas casser** : `terminal.rs` repose sur `portable-pty` (`MasterPty`, `ChildKiller`). Le passage à un fd `SCM_RIGHTS` touche `write_input`, `resize`, le thread de lecture et la fermeture.
6. **Pas de tests frontend** : le critère « tests front passent » de la phase 1 ne peut viser que `tsc` + `vite build`. Playwright n'est pas installé.
7. **Contraste** : les boutons pleins utilisent du texte blanc sur `bg-danger` et `bg-success`. Avec `#FF3D57` et `#2EE59D`, on tombe sous 4,5:1. Il faut du texte sombre sur vert/jaune, ou des variantes assombries.
8. **Liste blanche de thèmes côté backend** (`rust/src/routes/settings.rs`, `backend/app/api/settings.py`) : sans mise à jour, choisir `neon` renvoie une erreur et le thème n'est pas mémorisé.
9. **Palettes figées** xterm et Monaco : Monaco est configuré une seule fois ; risque d'ancienne palette après changement de thème.
10. **Variables personnalisées** : `applyPreferences` supprime les variables inline pour tout thème autre que `custom` ; tout nouveau jeton NEON doit suivre la même règle.
11. **Scripts** : `uninstall.sh` ne supprime pas `/usr/local/sbin/nova-terminal-shell` ; `update.sh` ne réécrit ni `/etc/sudoers.d/nova` ni le lanceur ; `.env.example` n'a pas `NOVA_TERMINAL_RUNAS_USER`. À corriger en phase 5.
12. **Git** : 1 seul fichier suivi. Le premier commit de phase ajoutera tout le dépôt.
13. **`docs/CAHIER-DES-CHARGES.md` absent** : l'addendum y fait référence. J'ai enregistré l'addendum dans `docs/NEON-PROMPT.md` pour la suite.

---

## (d) Hypothèses

1. **Broker root en Rust** (même outillage que le reste, pas de dépendance nouvelle) sauf avis contraire. Il sera un binaire séparé dans `rust/src/bin/nova-broker.rs`, avec son unité systemd.
2. **HTTP pour Ollama** : j'ajoute `reqwest` (rustls, sans OpenSSL) avec `default-features = false`. C'est la seule entorse à `PORTING.md` et elle sera notée dans `PROGRESS-NEON.md`. Alternative si refus : client HTTP minimal maison.
3. **Thème clair NEON** : identifiant séparé `neon-light` plutôt qu'un mode dans `neon`, pour rester compatible avec la structure actuelle `data-theme`.
4. **`neon` devient le thème par défaut** des nouvelles installations ; les préférences existantes (`dark/light/midnight/custom`) restent valables.
5. **`data-theme` initial** dans `index.html` : je pose `neon` et j'accepte un très bref flash avant l'application des préférences (pas de script inline supplémentaire).
6. **Version** : passage de `1.0.0` à `1.1.0` en phase 5 (`rust/Cargo.toml`, `frontend/package.json`, `desktop/package.json`).
7. **Tests frontend** : pas d'ajout de framework de test sans demande explicite ; le contrôle reste `typecheck` + `build` + `check-contrast.mjs`.
8. **Commits** : un commit par phase, sur `main`, sans `git push`.

---

## Questions (3 maximum)

1. **Crate HTTP** : j'ajoute `reqwest` (rustls) pour Ollama, ou j'écris un client HTTP minimal sans nouvelle dépendance ?
2. **Git** : le dépôt ne suit que `README.md`. J'ajoute tout le dépôt au premier commit de phase, ou vous préférez un `.gitignore` plus strict et un ajout fichier par fichier ?
3. **`node_modules`** : je garde le Node 20 portable extrait dans `%TEMP%` pour les builds suivants, ou vous voulez un `node` installé sur la machine ?

---

## État par fonction

| Fonction | État |
| --- | --- |
| Build frontend (`npm run build`) | **TESTÉ ICI** — code 0 |
| Typecheck frontend | **TESTÉ ICI** — code 0 |
| Tests frontend | inexistants |
| Rust (`cargo check`, `cargo test`) | **À TESTER SUR FEDORA** (pas de cargo ici) |
| Tests Python (`pytest`) | non exécutables ici (dépendances absentes) |
| PAM, broker, systemd, SELinux, Ollama | **À TESTER SUR FEDORA** |
