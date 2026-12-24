# PROGRESS-NEON

Suivi des phases de la mise à niveau « NEON ».
Addendum de référence : `docs/NEON-PROMPT.md`.

## PHASE 0 — Audit : terminée

Fichiers créés : `docs/AUDIT-NEON.md`, `docs/NEON-PROMPT.md`, `docs/PROGRESS-NEON.md`.
Fichiers modifiés : aucun code applicatif.
Commande lancée et résultat : `npm run typecheck` → code 0 ; `npm run build` → code 0 (`✓ built in 16.30s`).
États : TESTÉ ICI = build + typecheck frontend. AVEC DOUBLES = aucun. À TESTER SUR FEDORA = tout le Rust, PAM, broker, Ollama, SELinux.
Limites : pas de `cargo`, pas de `pytest`, pas de tests frontend, pas de Playwright.
Prochaine phase : Phase 1 — thème NEON. En attente du « continue ».

### Écarts par rapport à `rust/PORTING.md`

- Aucun pour l'instant.
- Décidé (réponse 1 de l'utilisateur) : crate `reqwest` **sans TLS**
  (`default-features = false`, `features = ["json", "stream"]`). Ollama est en HTTP
  sur `127.0.0.1`, donc pas de rustls. Ajout de rustls seulement si un besoin HTTPS
  sortant apparaît. Pas de client HTTP écrit à la main.

## Préparation avant la phase 1 (réponses aux 3 questions)

### Git

- `.gitignore` renforcé : `.tools/`, `target/`, `rust/target/`, `*.zip` (sauf
  `node20/*.zip`), `.env`, `*.db`, `*.sqlite*`, `__pycache__/`, `.venv/`, `dist/`,
  logs, captures de test.
- Branche `neon` créée depuis le commit `État initial avant NEON.` (278 fichiers,
  aucun secret, base ni binaire, hormis le zip Node 20 voulu).
- Commits par chemins explicites, jamais `git add -A` ni `git add .`.

### Node 20 portable

- `scripts/windows/preparer-node20.ps1` : SHA-256 du zip comparé à
  `node20/SHASUMS256.txt`, extraction dans `.tools/node20/` (ignoré par git),
  marqueur `.verifie`, idempotent, PATH de session seulement.
- `lancer-nova.bat` et `installer-nova.bat` : Node installé → `.tools/node20` →
  copie du profil utilisateur. Rien n'est installé sur la machine.

### Client Ollama (base de la phase 3)

- `rust/Cargo.toml` : `reqwest = { version = "0.12", default-features = false, features = ["json", "stream"] }`.
- `rust/src/ai/llm.rs` : `validate_local_base_url` (hôte strictement `127.0.0.1` ou
  `::1`, pas de nom, ni identifiants, ni requête, ni fragment) + `OllamaClient`
  (`no_proxy`, redirections interdites, délai de connexion 3 s, flux NDJSON).
  5 tests unitaires.
- `scripts/install.sh` : `cargo build --release --locked` peut échouer si le
  `Cargo.lock` ne connaît pas `reqwest`. Repli ajouté : message + reconstruction du
  verrou (`cargo build --release`), puis même contrôle d'échec qu'avant.
- Aucun `cargo`/`rustc` sur la machine Windows : **rien n'est compilé ni testé ici**.

## PHASE 5 — Qualité, documentation, livraison : terminée

Fichiers créés : `docs/NEON-DESIGN.md`, `docs/AUTH-FEDORA.md`, `docs/LOCAL-AI.md`,
`docs/AGENT.md`, `CHANGELOG.md`.
Fichiers modifiés : `README.md`, `docs/INSTALL_FEDORA.md`, `frontend/package.json`,
`backend/app/__init__.py`, `rust/Cargo.toml` (version 1.1.0).

Commandes lancées et résultats :

- `grep -n "1.1.0"` sur les 3 fichiers de version → présents.
- `npm run build` → code 0 ; `check-contrast.mjs` → 0 échec.
- `python -m unittest` : 75 (backend) + 43 (broker) + 14 (politique) → OK.

## Rapport final

| Fonction | État | Preuve |
| --- | --- | --- |
| Thème NEON + contraste | TESTÉ ICI | `npm run build` 0 ; `check-contrast.mjs` 0 échec |
| Page de connexion (web + Windows) | TESTÉ ICI | captures à ~820 px ; build 0 |
| Broker root + PAM | À TESTER SUR FEDORA | 43 tests avec doubles (OK) |
| IA locale (Ollama) | À TESTER SUR FEDORA | 75 tests Python (OK) ; Rust non compilé |
| RAG et exclusion des secrets | TESTÉ ICI | `test_local_secrets` + `test_local_rag` OK |
| Palette Ctrl+K | TESTÉ ICI | build 0 |
| Politique de commandes | TESTÉ ICI | 93 sous-cas OK |
| PTY sous l'utilisateur | À TESTER SUR FEDORA | 22 tests avec doubles (OK) |
| Agent IA | À TESTER SUR FEDORA | dépend du moteur local |

Limites connues : `cargo` absent du poste (Rust non compilé ni testé) ; aucune
fenêtre Electron lancée ; captures limitées à ~820 px ; broker/PTY/Ollama non
lancés hors Fedora.

Ce que je dois lancer sur le serveur :

    sudo bash scripts/install.sh --broker-users nova-admin:admin --with-ai
    bash scripts/verify-fedora.sh --ping
    cd rust && cargo build --release && cargo test

## PHASE 4 — Commandes depuis l'app : terminée (tests locaux uniquement)

Fichiers créés : `backend/app/ai/policy.py`, `backend/tests/test_policy.py`,
`rust/src/commands/policy.rs`, `rust/src/commands/mod.rs`, `frontend/src/components/CommandPalette.tsx`.
Fichiers modifiés : `broker/nova_broker.py`, `broker/broker.toml.exemple`, `broker/tests/test_broker.py`,
`docs/SECURITY-PAM.md`, `frontend/src/layouts/AppLayout.tsx`, `frontend/src/hooks/usePreferences.tsx`,
`frontend/src/pages/SettingsPage.tsx`, `rust/src/main.rs`.

Commandes lancées et résultats :

- `cd backend && python -m unittest tests.test_policy` → **14 tests, OK** (93 sous-cas).
- `cd backend && python -m unittest discover -s tests -t . -p "test_local_*.py"` → **75 tests, OK**.
- `python -m unittest discover -s broker/tests -t broker/tests` → **65 tests, OK** (43 + 22 PTY).
- `npm run build` → code 0 (`✓ built in 18.91s`).
- `check-contrast.mjs` → 0 échec.

États : TESTÉ ICI = politique de commandes (93 cas), PTY via doubles, palette Ctrl+K,
autonomie IA (0/1). À TESTER SUR FEDORA = PTY réel, `runuser`/`su`, `SCM_RIGHTS`,
compilation Rust, agent IA avec un vrai modèle.

Décision : pas de niveau « tout automatique » pour l'autonomie ; les commandes
modifiantes demandent toujours confirmation.

## PHASE 3 — NOVA AI locale : terminée (tests locaux uniquement, Rust non compilé)

Fichiers créés : `rust/src/ai/engine.rs`, `rust/src/ai/hardware.rs`, `rust/src/ai/store.rs`,
`rust/src/routes/ai/local.rs`, `backend/app/ai/ollama_client.py`, `backend/app/ai/rag.py`,
`backend/app/ai/secrets_exclusion.py`, `backend/app/ai/hardware.py`, `backend/app/api/ai_local.py`,
`backend/tests/test_local_{secrets,rag,ollama,hardware}.py`, `frontend/src/pages/AiLocalPage.tsx`,
`scripts/ollama-resources.conf`, `docs/AI-LOCAL.md`.
Fichiers modifiés : `rust/src/ai/llm.rs`, `rust/src/ai/mod.rs`, `rust/src/routes/ai/mod.rs`,
`rust/src/auth.rs` (permissions `ai.chat`, `ai.build`, `ai.manage`), `backend/app/main.py`
(routeur `ai_local`), `frontend/src/{App.tsx,layouts/AppLayout.tsx,pages/SettingsPage.tsx,services/api.ts,services/i18n.ts}`,
`scripts/install.sh` (`--with-ai`), `scripts/verify-fedora.sh`.

Commandes lancées et résultats :

- `cd backend && python -m unittest discover -s tests -t . -p "test_local_*.py"` → **75 tests, OK**.
- `python -m unittest discover -s broker/tests -t broker/tests` → **43 tests, OK**.
- `py_compile` sur `ai_local.py`, `main.py`, `rag.py` → code 0.
- `npm run build` → code 0 (`✓ built in 15.63s`).
- `node scripts/check-contrast.mjs` → **0 échec**.
- `bash -n` sur `install.sh` et `verify-fedora.sh` → code 0, aucun CR.

États : TESTÉ ICI = 75 tests Python avec faux serveur HTTP local, exclusion des secrets,
RAG, recommandations selon la RAM, plus le build et le contraste du frontend.
À TESTER SUR FEDORA = tout le Rust (**aucun `cargo` ici : rien n'est compilé**), vrai Ollama,
WebSockets de progression, installation `--with-ai`, `verify-fedora.sh`, PAM du broker.

Décision : aucun téléchargement de modèle par défaut, aucun nom de modèle codé en dur comme
« vrai » ; les suggestions viennent du catalogue réel et de la RAM libre. `--with-ai` est
optionnel, affiche l'empreinte du script officiel et demande une confirmation.

## PHASE 2 — Broker root et PAM : terminée (tests locaux uniquement)

Fichiers créés : `broker/nova_broker.py`, `broker/broker.toml.exemple`,
`broker/tests/test_broker.py`, `broker/README.md`, `scripts/verify-fedora.sh`,
`docs/SECURITY-PAM.md`, `rust/src/broker.rs`.
Fichiers modifiés : `scripts/install.sh`, `docs/INSTALL_FEDORA.md`, `rust/src/main.rs`
(deux lignes : `#[cfg(unix)] mod broker;`).

Commandes lancées et résultats :

- `python -m unittest discover -s broker/tests -t broker/tests` → **43 tests, OK**.
- `python -m py_compile broker/nova_broker.py` → code 0.
- `python broker/nova_broker.py --check-config --config broker/broker.toml.exemple` → code 0.
- `bash -n scripts/install.sh` et `bash -n scripts/verify-fedora.sh` → code 0, aucun CR.

États : TESTÉ ICI = tests avec doubles (`unittest`, sans root, sans PAM, sans socket système),
validation de la config TOML, syntaxe des scripts. À TESTER SUR FEDORA = socket réel, `SO_PEERCRED`,
PAM `/etc/pam.d/nova`, unité `nova-broker.service`, exécution réelle des actions,
`scripts/verify-fedora.sh`, et **compilation** de `rust/src/broker.rs` (pas de `cargo` ici).

Choix : le démon est en Python 3 (bibliothèque standard seule) parce que `cargo` est absent
sur le poste, ce qui permet de tester la logique ici. Le client Rust parle au socket.
Le sudoers existant est conservé, aucune règle `NOPASSWD` nouvelle.

## PHASE 1 — Design NEON : terminée (partielle sur les preuves visuelles)

Fichiers créés : `frontend/src/components/NeonSignature.tsx`, `frontend/src/components/StatusRing.tsx`,
`scripts/check-contrast.mjs`.
Fichiers modifiés : `frontend/src/styles/index.css`, `frontend/tailwind.config.js`,
`frontend/src/hooks/usePreferences.tsx`, `frontend/src/pages/SettingsPage.tsx`,
`frontend/src/services/i18n.ts`, `frontend/src/layouts/AppLayout.tsx`, `frontend/src/pages/LoginPage.tsx`,
`frontend/src/terminal/theme.ts`, `frontend/src/terminal/TerminalTab.tsx`, `frontend/src/ai/monaco.ts`,
`frontend/src/ai/NetworkGraph.tsx`, `frontend/src/ai/AiCodeEditor.tsx`, `frontend/src/ai/AiTerminal.tsx`,
`frontend/src/pages/AiStudioPage.tsx`, `frontend/index.html`, `desktop/electron/connect.html`,
`rust/src/routes/settings.rs`, `backend/app/api/settings.py`.

Commandes lancées et résultats :

- `npm run build` → code 0 (`✓ built in 17.91s`).
- `node scripts/check-contrast.mjs` → **0 échec** sur les 6 thèmes × 15 paires.
- `grep -rnE '#[0-9a-fA-F]{3,8}' frontend/src --include=*.ts --include=*.tsx` → aucun résultat.

États : TESTÉ ICI = build, typecheck, contraste calculé, absence d'hexadécimal dans le TS/TSX,
serveur de développement Vite lancé sur `127.0.0.1:5199` et page de connexion rendue en thème `neon`.
AUCUN DOUBLE nécessaire. À TESTER SUR FEDORA = validation des valeurs `neon` / `neon-light`
côté Rust et Python (pas de `cargo` ni `pytest` ici).

Captures (navigateur local, Chromium du poste) : `docs/captures/neon-login-1440.png`,
`neon-login-820.png`, `neon-login-390.png`. Contrôlé dans le navigateur :
`data-theme=neon`, `data-effects=full`, fond `rgb(7, 9, 15)`, carte centrée 1024 px sur 1440.

Limites / risques restants :

- Seule la page de connexion est capturée (3 largeurs). Les autres pages (tableau de bord, services,
  terminal, AI Studio…) n'ont pas été ouvertes : elles demandent un compte sur le serveur.
- L'aperçu du thème clair `neon-light` n'a pas été capturé.
- Le thème par défaut est maintenant `neon` ; les anciens thèmes restent disponibles.
- `--c-ink` a été ajouté : en `dark`, `midnight` et `custom`, le texte des boutons colorés est noir
  (le blanc n'atteignait pas 4,5:1). Le thème `light` a vu `success`, `warning` et `muted` légèrement
  assombris pour la même raison.
- Jauges circulaires `.gauge` et compteurs animés : classes CSS prêtes, pas encore branchées sur le
  tableau de bord. L'anneau `StatusRing` n'est utilisé que dans la barre supérieure.
- Les couleurs restantes hors `index.css` sont les défauts statiques de `frontend/index.html`
  (`<meta name="theme-color">`, remplacés par JS au chargement) et le bloc de jetons de
  `desktop/electron/connect.html` (fenêtre Electron séparée, même palette NEON).

Prochaine phase : Phase 2 — connexion avec le compte Fedora (PAM + broker).

## Journal

| Date | Phase | Événement |
| --- | --- | --- |
| 2026-12-22 | 0 | Audit terminé, en attente du feu vert |
| 2026-12-22 | 1 | Thème `neon` + variante claire, primitives HUD, signature 4 couleurs, réglage des effets, script de contraste à 0 échec |
| 2026-12-22 | — | Réponses aux 3 questions : .gitignore + branche `neon` ; Node 20 vérifié dans `.tools/` ; client Ollama `reqwest` sans TLS + garde-fou SSRF |
