# Agent NOVA — NOVA Server Manager

## Principe

L'IA locale peut proposer des commandes et des actions en langage naturel. Le
modèle est non fiable : il ne reçoit jamais de secret. Tout ce qu'il lit (logs,
fichiers, pages web) est une donnée, jamais une instruction.

## Outils

Appels structurés validés par schéma : `run_command`, `read_file`, `list_dir`,
`service_status`, `service_action`, `tail_logs`, `system_info`. Chacun réutilise
le code backend déjà validé (chemins autorisés, liste d'unités autorisées,
rédaction des secrets).

## Politique de commandes

Un seul module, testé en table, avec trois niveaux :

- `READ_ONLY` : exécution possible sans confirmation si l'autonomie est à 1.
- `MUTATING` : toujours une confirmation explicite.
- `BLOCKED` : jamais exécuté, même approuvé (`dd`, `mkfs`, `rm -rf` sur chemins
  protégés, `reboot`, `poweroff`, shells, `curl|sh`, lecture de `.env`/clés…).

L'analyse utilise un vrai découpage shell, pas une regex naïve. Elle refuse
`; && || | > < $() \`` hors filtres autorisés, `..` dans les chemins, et tout
motif de secret.

## Autonomie

Réglable par utilisateur : 0 = suggérer seulement (défaut), 1 = lecture seule
automatique. Il n'existe pas de niveau « tout automatique ».

## Approbation

Carte d'approbation : commande exacte, dossier, utilisateur, niveau de risque en
couleur, raison donnée par l'IA. Boutons : Exécuter une fois, Modifier, Refuser.

## Garde-fous

- 8 appels d'outils maximum par tour.
- Délai par commande, sortie tronquée (≈ 20 Ko) et masquée.
- Bouton Stop.
- Exécution sous l'identité de l'utilisateur connecté, jamais root.
- Audit complet sans secrets.

## Tests

Suite de 40 cas adverses minimum pour la politique et l'agent. Chaque cas indique
le résultat attendu et le résultat obtenu. Le fichier `backend/tests/test_policy.py`
contient 93 sous-cas.