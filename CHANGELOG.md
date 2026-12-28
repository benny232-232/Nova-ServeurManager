# Changelog

## 1.1.1

- Terminal : même invite et mêmes alias que le terminal Fedora (shell de connexion).
- Terminal : deux choix dans l'interface, le compte Fedora (`--terminal-runas`) et le compte `nova`.
- `install.sh` : contrôle du terminal après installation, `lecture=never` dans sudoers.
- Paquets Linux : `homepage`, e-mail d'auteur et `maintainer` ajoutés (le `.deb` se construit).
- Release GitHub publiée directement, plus en brouillon.

## 1.1.0 — NEON

### Phase 0 — Audit
- Audit initial et cahier des charges NEON.

### Phase 1 — Design NEON
- Thème `neon` par défaut et variante `neon-light`.
- Jetons de couleur uniques, aucun hexadécimal dans le TS/TSX.
- Composants `NeonSignature`, `StatusRing`, `NeonLogo`.
- Script `check-contrast.mjs` : 0 échec.
- Refonte de la page de connexion (web et Windows).

### Phase 2 — Broker root et PAM
- Démon `nova-broker` (socket `/run/nova/broker.sock`, `SO_PEERCRED`).
- `/etc/pam.d/nova`, groupes `nova-admin`, `nova-operator`, `nova-viewer`.
- Client Rust du broker.
- 43 tests avec doubles.

### Phase 3 — IA locale
- Moteur Ollama local, garde-fou RAM/Minecraft.
- Chat en flux, historique, assistants personnalisés (Modelfile).
- Base de connaissances (RAG) avec exclusion des secrets.
- Page `/ai/local`.
- Installation optionnelle `--with-ai`.
- 75 tests Python.

### Phase 4 — Commandes depuis l'app
- Palette de commandes (Ctrl+K).
- Politique de commandes (3 niveaux, 93 cas adverses).
- PTY sous l'identité de l'utilisateur.
- Autonomie IA (0 ou 1).

### Phase 5 — Qualité et livraison
- Documentation : NEON-DESIGN, AUTH-FEDORA, LOCAL-AI, AGENT.
- Version 1.1.0.