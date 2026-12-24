# nova-broker

Démon privilégié de NOVA Server Manager. Il remplace l'appel direct à `sudo`
depuis le backend : le backend envoie une requête JSON sur une socket UNIX
locale, le broker vérifie l'identité de l'appelant et n'exécute qu'une action
d'une liste blanche, avec un `argv` fixe et sans shell.

Bibliothèque standard Python 3.11+ (`tomllib`). Aucune dépendance externe.

## Fichiers

| Fichier | Rôle |
| --- | --- |
| `nova_broker.py` | Le démon, la validation, l'exécution, PAM, la journalisation. |
| `broker.toml.exemple` | Liste blanche d'exemple, copiée par `install.sh` vers `/etc/nova/broker.toml`. |
| `tests/test_broker.py` | 43 tests `unittest` avec doubles (sans root, sans PAM, sans socket). |

## Modèle de sécurité

1. **Socket** : `/run/nova/broker.sock`, `AF_UNIX`/`SOCK_STREAM`, mode `0660`,
   propriétaire `root:nova-admin`, `umask(0o007)` avant `bind`. Le dossier
   `/run/nova` est créé par `tmpfiles.d`, pas par le broker.
2. **Identité** : `SO_PEERCRED` donne l'UID réel de l'appelant. Refus si UID = 0,
   si UID < 1000, si le compte est inconnu, ou si l'utilisateur n'est dans aucun
   groupe `nova-viewer` / `nova-operator` / `nova-admin`.
3. **Rôles hiérarchiques** : viewer < operator < admin. Chaque action déclare le
   rôle minimal.
4. **Liste blanche** : seules les actions du fichier TOML existent. Programme
   absolu, `argv` fixe avec substitutions typées, paramètres inconnus refusés.
5. **Unités** : un paramètre de type `unit` doit exister exactement dans
   `/etc/nova/managed-units` (comparaison ligne à ligne, commentaires ignorés).
6. **Exécution** : `subprocess.run(argv, shell=False, cwd="/", env` minimal`,
   timeout`), sortie tronquée à 64 Kio. Aucun shell, aucune concaténation.
7. **Journal** : une ligne par décision dans `journald`/syslog (facilité
   `auth`) : `uid`, utilisateur, action, résultat, durée. Jamais de mot de passe.
8. **Débit** : 30 requêtes par minute et par UID, réponse `rate_limited` au-delà.

## Protocole

Une connexion = une requête = une réponse. Une ligne JSON UTF-8 dans chaque sens,
8 Kio maximum, délai de lecture 2 s.

Requête :

```json
{"v": 1, "action": "service.restart", "params": {"unit": "nginx.service"}}
```

Succès :

```json
{"ok": true, "data": {"status": "ok", "exit_code": 0, "stdout": "...", "argv": "/usr/bin/systemctl"}}
```

Échec :

```json
{"ok": false, "error": "forbidden_role", "message": "rôle operator requis"}
```

Codes d'erreur : `bad_request`, `line_too_long`, `root_forbidden`,
`uid_forbidden`, `group_forbidden`, `unknown_action`, `forbidden_role`,
`invalid_param`, `forbidden_unit`, `rate_limited`, `timeout`, `exec_failed`,
`pam_failed`, `pam_unavailable`, `internal`.

`data.status` vaut `ok` ou `failed` : un programme lancé qui sort en code non nul
n'est pas une erreur de protocole, le code et `stderr` sont renvoyés.

## Actions d'exemple

| Action | Rôle | Commande |
| --- | --- | --- |
| `system.info` | viewer | `/usr/bin/uname -a` |
| `service.status` | viewer | `/usr/bin/systemctl is-active <unit>` |
| `journal.tail` | viewer | `/usr/bin/journalctl --unit <unit> --lines <n> --no-pager` |
| `service.start` / `service.stop` / `service.restart` | operator | `/usr/bin/systemctl …` |
| `auth.login` | viewer | PAM, service `nova`, via `libpam.so.0` |

## Authentification PAM

`auth.login` appelle `pam_start("nova", …)`, `pam_authenticate` puis
`pam_acct_mgmt`. La conversation ne répond qu'à `PAM_PROMPT_ECHO_OFF` et refuse
tout autre message. Le mot de passe est un `bytearray` remis à zéro après usage.
Un échec attend au moins 300 ms. Si `libpam.so.0` est absente, la réponse est
`pam_unavailable` : aucun repli permissif.

## Utilisation

```bash
sudo python3 nova_broker.py --check-config --config /etc/nova/broker.toml
sudo python3 nova_broker.py --print-actions --config /etc/nova/broker.toml
sudo python3 nova_broker.py --config /etc/nova/broker.toml
```

Jupe systemd et fichier `/etc/pam.d/nova` : voir `scripts/install.sh`.

## Tests

```bash
python -m unittest discover -s broker/tests -t broker/tests -v
python broker/nova_broker.py --check-config --config broker/broker.toml.exemple
```

Résultat actuel : 43 tests, tous verts, `--check-config` code 0.

## Ce qui n'est pas testable hors Fedora

- Le vrai socket `/run/nova/broker.sock`, ses droits et `SO_PEERCRED`.
- La vraie PAM et `/etc/pam.d/nova`.
- Les vrais appels `systemctl` et `journalctl`.
- Le socket UNIX n'existe pas sous Windows : les tests remplacent la socket,
  `subprocess.run` et PAM par des doubles. À vérifier sur Fedora avec
  `scripts/verify-fedora.sh`.
