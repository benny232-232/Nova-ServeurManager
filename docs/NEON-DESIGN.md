# Design NEON — NOVA Server Manager

## Jetons de couleur

Toutes les couleurs passent par des variables CSS (`--c-*`). Aucune couleur en dur
dans le TypeScript ou le TSX. Les seuls hexadécimaux restants sont les défauts
statiques de `frontend/index.html` et le bloc de jetons de `desktop/electron/connect.html`.

- `--c-primary` (bleu) : action et focus.
- `--c-success` (vert) : succès.
- `--c-warning` (jaune) : attention et état en cours.
- `--c-danger` (rouge) : erreur uniquement.
- `--c-ink` : texte noir sur bouton coloré.
- `--c-ember`, `--c-amber` : accents décoratifs (rouge/jaune) utilisés par les halos.

Les quatre couleurs ensemble servent seulement à la ligne en haut de la fenêtre
et au logo. Le rouge et le jaune ne servent jamais à un état qui n'est pas une
erreur ou une attention.

## Thèmes

Six thèmes : `dark`, `light`, `midnight`, `custom`, `neon` (défaut), `neon-light`.
Le thème par défaut est `neon`. Les anciens thèmes sont conservés.

En thème clair, `success`, `warning` et `muted` sont assombris pour atteindre 4,5:1.
Les jetons sont définis pour les six thèmes dans `frontend/src/styles/index.css`.

## Effets visuels

Réglage `effects` : `full`, `reduced`, `none`. Respecte aussi `prefers-reduced-motion`.
Les animations se coupent quand le réglage est `reduced` ou `none`.

## Composants

- `NeonSignature` : signature quatre couleurs animée.
- `StatusRing` : pastille d'état.
- `NeonLogo` : logo NOVA.

## Contraste

`scripts/check-contrast.mjs` vérifie 6 thèmes × 15 paires. Résultat attendu : 0 échec.

## Règles

- Aucun hexadécimal dans `frontend/src` (TS/TSX).
- Champs ≥ 44 px, boutons ≥ 48 px, libellés ≥ 12 px, aide ≥ 13 px, saisie ≥ 15 px.
- Zoom 200 % sans défilement horizontal.
- Focus visible sur tous les contrôles.