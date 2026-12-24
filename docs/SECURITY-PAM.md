# Sécurité — broker root et authentification PAM

Ce document décrit le broker `nova-broker` (phase 2 de la mise à niveau NEON).
Il complète `docs/SECURITY.md`, qui décrit le modèle de rôles de l'application.

**État :** code écrit sur Windows, non exécuté sur Fedora. Voir la section 8.

---

## 1. Pourquoi un broker

Aujourd'hui le backend obtient ses droits root par `sudo` et cinq helpers
(`/usr/local/sbin/nova-*`). Un helper est un script : chaque nouvelle action
demande un nouveau script, une nouvelle règle `sudoers` et une nouvelle revue.

Le broker remplace cette mécanique par un seul point d'entrée :

- un démon root écoute sur un socket Unix local `/run/nova/broker.sock` ;
- il vérifie l'identité de l'appelant avec `SO_PEERCRED` (UID réel, non
  falsifiable) ;
- il n'exécute que des actions d'une liste blanche, avec des arguments fixés,
  sans shell ;
- il journalise chaque demande et chaque refus.

Les helpers et le fichier `sudoers` existants sont **conservés** pendant la
transition. Aucune règle `NOPASSWD: ALL` n'existe et aucune n'est ajoutée.

---

## 2. Modèle de menace

| Menace | Réponse |
| --- | --- |
| Un utilisateur local non autorisé appelle le broker | Socket en `0660 root:nova-admin` + contrôle `SO_PEERCRED` : UID ≥ 1000 et membre d'un groupe du broker |
| Le processus `nova` (backend) est compromis | `nova` n'est membre d'aucun groupe du broker ; ses droits restent ceux des helpers actuels |
| Root ou un compte système appelle le broker | Refus : UID 0 et UID < 1000 rejetés |
| Injection de commande | Aucun shell : `execve` avec un tableau d'arguments, valeurs validées par expression régulière, unités limitées à `/etc/nova/managed-units` |
| Élévation via l'environnement | Environnement minimal imposé au processus enfant, `PATH` fixe |
| Vol de mot de passe Linux | Le mot de passe ne quitte jamais le socket local et n'est jamais journalisé ; seul le résultat PAM est consigné |
| Déni de service | Un seul client par connexion, délai de lecture/écriture, taille de requête limitée, plafond de requêtes par UID |
| Redémarrage du serveur en boucle | `Restart=on-failure` avec `RestartSec=2`, socket recréé par `systemd-tmpfiles` |

Ce que le broker **ne protège pas** : un processus root compromis, ou un membre
légitime du groupe `nova-admin` (il obtient les droits de la liste blanche).

---

## 3. Qui peut appeler le broker

| Condition | Résultat |
| --- | --- |
| UID 0 (root) | Refus |
| UID < 1000 (compte système) | Refus |
| UID ≥ 1000, groupe `nova-viewer` | Actions de lecture (`system.info`, `service.status`, `logs.tail`) |
| UID ≥ 1000, groupe `nova-operator` | Lecture + `service.start/stop/restart`, `power.*` |
| UID ≥ 1000, groupe `nova-admin` | Toutes les actions de la liste blanche |
| Aucun groupe du broker | Refus |

Le socket appartient à `root:nova-admin` en `0660` : seuls les membres de
`nova-admin` peuvent même ouvrir la connexion. Les rôles `operator` et `viewer`
sont donc utilisés quand un opérateur ou un lecteur doit passer par un compte
membre de `nova-admin` mais avec des droits réduits côté broker — sinon, ajoutez
le compte au groupe correspondant et élargissez le socket avec précaution.

Aucun compte n'est ajouté par défaut. `install.sh --broker-users nom:role`
ajoute un compte humain.

---

## 4. Protocole

Une requête JSON par ligne, une réponse JSON par ligne.

```json
{"v":1,"action":"service.restart","params":{"unit":"celestech.service"}}
```

```json
{"ok":true,"action":"service.restart","data":{"unit":"celestech.service"}}
```

Erreur :

```json
{"ok":false,"error":{"code":"forbidden","message":"action non autorisée pour ce rôle"}}
```

Codes prévus : `denied`, `forbidden`, `invalid_request`, `invalid_params`,
`not_allowed_unit`, `pam_failed`, `rate_limited`, `internal`.

La description exacte des actions et des champs se trouve dans
`broker/nova_broker.py` et `broker/broker.toml.exemple` : en cas de doute, ces
fichiers font foi, pas ce document.

---

## 5. Liste blanche

Le broker ne connaît que les noms d'action de la liste blanche. Une action
inconnue est refusée avant toute autre vérification.

- Chaque action est liée à un rôle minimum et à des paramètres typés.
- Les unités systemd sont comparées à `/etc/nova/managed-units` (égalité stricte).
- Les délais d'extinction sont limités à un ensemble fermé de valeurs.
- Aucun nom d'action ne permet d'exécuter une commande arbitraire.

Les unités `celestech`, `discord-bot`, `playit` et `tailscaled` ne sont jamais
modifiées par l'installation et ne sont arrêtées que par une action explicite
d'un opérateur.

---

## 6. Authentification PAM

- Service PAM dédié : `/etc/pam.d/nova` (`0644`, `root:root`).
- Contenu : `auth required pam_unix.so` et `account required pam_unix.so`.
  Pas de `pam_deny` supplémentaire : une ligne `required` en échec suffit à
  refuser, et un `pam_deny` ajouté après `pam_unix` refuserait aussi les bons
  mots de passe.
- Pas de `nullok` : un compte Linux sans mot de passe ne peut pas s'authentifier.
- Pas de repli vers un autre service PAM et pas de `pam_permit`.
- Le broker, exécuté en root, appelle ce service et ne renvoie que
  `ok`/`refus` ; le mot de passe n'est jamais écrit dans un journal.
- Un fichier existant différent est sauvegardé en `.bak.<date>` avant
  remplacement ; `install.sh` ne réécrit jamais un fichier identique.

Vérification manuelle de la syntaxe PAM (aucun paquet n'est installé
automatiquement) :

```bash
sudo dnf install pamtester        # uniquement si vous l'acceptez
pamtester nova <utilisateur> authenticate
```

---

## 7. Journalisation, SELinux, limites

- Journal : `journalctl -u nova-broker.service`. Chaque demande consigne l'UID,
  le groupe utilisé, l'action, le résultat, sans secret.
- SELinux reste en `Enforcing`. `install.sh` avertit si le mode n'est pas
  `Enforcing` mais ne change jamais le mode.
- Durcissement de l'unité : `ProtectSystem=strict`, `ProtectHome=read-only`,
  `PrivateTmp=yes`, `PrivateDevices=yes`, `RestrictAddressFamilies=AF_UNIX`,
  `RestrictSUIDSGID=yes`, `NoNewPrivileges=yes` (compatible avec `systemctl`,
  joignable par D-Bus en root), `SystemCallFilter=@system-service`,
  `CapabilityBoundingSet=` vide, `ReadWritePaths=/run/nova`.
- `ProtectHome=read-only` empêche une action d'écrire dans `/home`. Si une action
  doit écrire dans `/home/nova-admin/...`, ajoutez un `ReadWritePaths=` explicite
  et documentez-le : ne désactivez pas `ProtectHome` en entier.
- Le socket et son dossier `/run/nova` (`0750 root:nova-admin`) sont recréés au
  démarrage par `/etc/tmpfiles.d/nova-broker.conf`.

---

## 7. Terminal interactif (PTY) sous l'identité de l'utilisateur

Le broker ouvre un pseudo-terminal (PTY) pour le compte Linux connecté et transmet
le descripteur maître au service `nova` via `SCM_RIGHTS` sur le socket auxiliaire
`/run/nova/pty.sock` (mode `0660 root:nova`).

- Action `spawn_pty` (rôle `operator`) : valide l'utilisateur (UID ≥ 1000, pas root,
  compte connu), le shell (doit être dans `/etc/shells`), les dimensions (1–512).
  Lance le shell sous l'identité de l'utilisateur via `fork` + `setuid` (pas de
  mot de passe capturé ni stocké). Limite : 4 sessions par utilisateur, fermeture
  après 15 min d'inactivité.
- Action `resize_pty` (rôle `operator`) : redimensionne le PTY (TIOCSWINSZ),
  refusé si la session appartient à un autre utilisateur.
- Action `close_pty` (rôle `operator`) : fermeture propre (SIGHUP puis SIGKILL
  après 5 s), idempotente.
- `NoNewPrivileges` reste actif sur `nova.service` et `nova-broker.service`, mais
  **pas** sur les sessions PTY (sinon `sudo` casse dans le terminal). Les sessions
  PTY tournent sous l'utilisateur et ne sont pas des services systemd.
- Si le broker est indisponible, le backend se rabat sur le terminal actuel
  (utilisateur `nova`) avec un bandeau d'avertissement visible.
- Aucune liste blanche dans le PTY interactif : toutes les commandes Linux normales
  fonctionnent. Seules les actions « boutons » de l'interface restent des actions
  backend contrôlées.
- Le mot de passe sudo de l'utilisateur est saisi dans le PTY et n'est jamais
  capturé ni journalisé (seule l'ouverture/fermeture de session est journalisée).

---

## 8. Ce qui reste à tester sur Fedora

1. `sudo ./scripts/install.sh --broker-users <compte>:admin` : groupes, unité,
   socket, `/etc/pam.d/nova`.
2. `sudo ./scripts/verify-fedora.sh` : tous les contrôles OK.
3. `sudo ./scripts/verify-fedora.sh --ping` : réponse `{"ok":true,...}`.
4. Refus attendus : `sudo socat - UNIX-CONNECT:/run/nova/broker.sock` depuis root
   (refus UID 0), appel depuis un compte hors groupe (refus), action inconnue
   (refus), unité hors `/etc/nova/managed-units` (refus).
5. `pamtester nova <utilisateur> authenticate` : bon mot de passe accepté,
   mauvais mot de passe refusé.
6. Après un redémarrage : socket présent, unité active, aucun refus AVC
   (`sudo ausearch -m avc -ts recent`).
7. Non testé ici : tout le code Python du broker (pas de Fedora, pas de PAM sur
   Windows) et l'appel depuis le backend Rust (pas de `cargo` sur le poste).
