# Authentification Fedora — NOVA Server Manager

## Principe

Le backend tourne sous l'utilisateur système `nova`. Les actions privilégiées passent
par le broker root `nova-broker`, jamais par `sudo` arbitraire. Aucune règle
`NOPASSWD: ALL`.

## Comptes et groupes

- Groupes système : `nova-admin`, `nova-operator`, `nova-viewer`.
- L'utilisateur `nova` n'est dans aucun de ces groupes.
- Rôles hiérarchiques : viewer < operator < admin.

## PAM

Fichier `/etc/pam.d/nova` :

```
auth required pam_unix.so
account required pam_unix.so
```

Pas de `nullok`. Pas de repli permissif.

## Broker root

- Socket UNIX `/run/nova/broker.sock`, mode `0660`, propriétaire `root:nova-admin`.
- Contrôle `SO_PEERCRED` : refuse root, UID < 1000, compte inconnu, compte sans groupe NOVA.
- Liste blanche d'actions dans `/etc/nova/broker.toml`.
- Aucune commande shell : argv fixe, `shell=False`.
- Journalisation par décision, jamais le mot de passe.

## PTY sous l'identité de l'utilisateur

- Action `spawn_pty` du broker, rôle operator minimum.
- Shell choisi dans `/etc/shells`, défaut = shell de connexion.
- Le broker ne capture ni ne stocke le mot de passe sudo.
- `NoNewPrivileges` reste sur `nova.service` et `nova-broker.service`, mais pas sur les sessions PTY.

## Sudoers existant

Les règles de `/etc/sudoers.d/nova` sont conservées. Aucune règle nouvelle n'est ajoutée.

## SELinux

SELinux doit rester en mode `Enforcing`. Le script d'installation n'applique jamais `setenforce`.

## Vérification

```
bash scripts/verify-fedora.sh
```

Code de sortie 0 si tout est OK, 1 sinon.