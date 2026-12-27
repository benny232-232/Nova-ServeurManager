#!/usr/bin/env node
/**
 * NOVA — contrôle de contraste WCAG des thèmes.
 *
 * Usage : node scripts/check-contrast.mjs [--quiet]
 *   --quiet   n'affiche que les échecs (et le résumé)
 *
 * Lit les variables --c-* de frontend/src/styles/index.css (aucune couleur
 * codée en dur ici), puis vérifie chaque paire texte/fond ou élément/fond :
 *   - 4,5:1 pour du texte ;
 *   - 3:1 pour les icônes, états et accents d'interface.
 * Code de sortie : 0 si tout passe, 1 si au moins une paire échoue ou si un
 * thème ou une variable manque.
 */
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const CSS_FILE = resolve(ROOT, 'frontend/src/styles/index.css');

const THEMES = [
  'dark', 'light', 'midnight', 'custom', 'neon', 'neon-light',
  'forest', 'sunset', 'ocean', 'paper',
];
const VARS = [
  'bg', 'surface', 'card', 'border', 'text', 'muted',
  'primary', 'secondary', 'success', 'warning', 'danger', 'ink',
];

// paire [texte/fond] -> seuil minimal
const TEXT_PAIRS = [
  ['text', 'bg'],
  ['text', 'surface'],
  ['text', 'card'],
  ['muted', 'bg'],
  ['muted', 'surface'],
  ['muted', 'card'],
  ['ink', 'primary'],
  ['ink', 'success'],
  ['ink', 'warning'],
  ['ink', 'danger'],
];
const UI_PAIRS = [
  ['primary', 'bg'],
  ['primary', 'card'],
  ['success', 'bg'],
  ['warning', 'bg'],
  ['danger', 'bg'],
];
const TEXT_MIN = 4.5;
const UI_MIN = 3;

const quiet = process.argv.includes('--quiet');
const unknown = process.argv.slice(2).filter((arg) => arg !== '--quiet');
if (unknown.length > 0) {
  console.error(`Option inconnue : ${unknown.join(' ')}`);
  console.error('Usage : node scripts/check-contrast.mjs [--quiet]');
  process.exit(2);
}

/** Extrait, pour chaque thème, les canaux RGB des variables --c-*. */
function parseThemes(css) {
  const themes = new Map();
  const rule = /([^{}]+)\{([^{}]*)\}/g;
  let match;
  while ((match = rule.exec(css)) !== null) {
    const selectors = match[1].trim();
    const body = match[2];
    let name = null;
    const explicit = /\[data-theme=['"]([a-z-]+)['"]\]/.exec(selectors);
    if (explicit) name = explicit[1];
    else if (/:root\b/.test(selectors)) name = 'dark';
    if (!name) continue;
    const vars = themes.get(name) || {};
    const decl = /(--c-[a-z-]+)\s*:\s*([0-9]{1,3})\s+([0-9]{1,3})\s+([0-9]{1,3})\s*;/g;
    let m;
    while ((m = decl.exec(body)) !== null) {
      const rgb = [Number(m[2]), Number(m[3]), Number(m[4])];
      if (rgb.every((v) => v >= 0 && v <= 255)) vars[m[1].slice(4)] = rgb;
    }
    themes.set(name, vars);
  }
  return themes;
}

function channel(value) {
  const c = value / 255;
  return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

function luminance([r, g, b]) {
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
}

function contrast(a, b) {
  const la = luminance(a);
  const lb = luminance(b);
  const [hi, lo] = la >= lb ? [la, lb] : [lb, la];
  return (hi + 0.05) / (lo + 0.05);
}

let css;
try {
  css = readFileSync(CSS_FILE, 'utf8');
} catch (err) {
  console.error(`Impossible de lire ${CSS_FILE} : ${err.message}`);
  process.exit(1);
}
const themes = parseThemes(css);

const rows = [];
const problems = [];
const failures = [];

const pad = (text, size) => String(text).padEnd(size, ' ');

function checkPair(theme, fgKey, bgKey, min) {
  const vars = themes.get(theme) || {};
  const fg = vars[fgKey];
  const bg = vars[bgKey];
  // Une variable absente est déjà signalée une seule fois par la boucle VARS.
  if (!fg || !bg) return;
  const ratio = contrast(fg, bg);
  const pass = ratio >= min;
  const label = `${fgKey}/${bgKey}`;
  if (!pass) failures.push(`[${theme}] ${label} : ${ratio.toFixed(2)}:1 < ${min}:1 (${fg.join(' ')} sur ${bg.join(' ')})`);
  rows.push({ theme, label, ratio, min, pass });
}

for (const theme of THEMES) {
  if (!themes.has(theme)) {
    const msg = `[${theme}] thème absent de frontend/src/styles/index.css (bloc [data-theme='${theme}'])`;
    problems.push(msg);
    failures.push(msg);
    continue;
  }
  for (const key of VARS) {
    if (!themes.get(theme)[key]) {
      const msg = `[${theme}] variable manquante : --c-${key}`;
      problems.push(msg);
      failures.push(msg);
    }
  }
  for (const [fg, bg] of TEXT_PAIRS) checkPair(theme, fg, bg, TEXT_MIN);
  for (const [fg, bg] of UI_PAIRS) checkPair(theme, fg, bg, UI_MIN);
}

if (!quiet) {
  console.log(`Contraste WCAG — ${CSS_FILE}`);
  console.log('Texte ≥ 4,5:1 · éléments d\'interface ≥ 3:1\n');
  console.log(`${pad('THÈME', 12)} ${pad('PAIRE', 20)} ${pad('RATIO', 12)} ${pad('SEUIL', 7)} ÉTAT`);
  console.log('-'.repeat(62));
  for (const row of rows) {
    console.log(
      `${pad(row.theme, 12)} ${pad(row.label, 20)} ${pad(`${row.ratio.toFixed(2)}:1`, 12)} ${pad(`${row.min}:1`, 7)} ${row.pass ? 'OK' : 'ÉCHEC'}`,
    );
  }
}

if (quiet && failures.length > 0) {
  console.log('Échecs :');
  for (const f of failures) console.log(`  ÉCHEC ${f}`);
}

console.log(`\n${failures.length} échec(s)`);
if (problems.length > 0) {
  console.log('Thèmes ou variables manquants :');
  for (const p of problems) console.log(`  - ${p}`);
}
process.exit(failures.length > 0 ? 1 : 0);
