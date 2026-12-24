import type { ITheme } from '@xterm/xterm';

/** Lit une variable CSS de thème (canaux RGB "11 13 18") et retourne ses canaux. */
function readChannels(variable: string, fallback: string): [number, number, number] {
  if (typeof window === 'undefined') {
    return parseChannels(fallback) ?? [148, 163, 196];
  }
  let raw = '';
  try {
    raw = getComputedStyle(document.documentElement).getPropertyValue(variable).trim();
  } catch {
    raw = '';
  }
  return parseChannels(raw) ?? parseChannels(fallback) ?? [148, 163, 196];
}

function parseChannels(raw: string): [number, number, number] | null {
  if (!raw) return null;
  const parts = raw
    .trim()
    .replace(/\s+/g, ' ')
    .split(/[\s,]+/)
    .map((part) => Number(part.replace(/,/g, '')));
  if (parts.length >= 3 && parts.slice(0, 3).every((value) => Number.isFinite(value))) {
    return [parts[0], parts[1], parts[2]];
  }
  return null;
}

/** Mélange deux couleurs de thème (t = 0 → base, t = 1 → cible). */
function mix(base: [number, number, number], target: [number, number, number], t: number): [number, number, number] {
  const amount = Math.max(0, Math.min(1, t));
  return [
    Math.round(base[0] + (target[0] - base[0]) * amount),
    Math.round(base[1] + (target[1] - base[1]) * amount),
    Math.round(base[2] + (target[2] - base[2]) * amount),
  ];
}

function rgb(color: [number, number, number]): string {
  return `rgb(${color[0]}, ${color[1]}, ${color[2]})`;
}

/** Couleur CSS (rgb/rgba classique, acceptée par xterm.js) dérivée d'une variable de thème NOVA. */
export function cssRgb(variable: string, fallback: string, alpha?: number): string {
  const [r, g, b] = readChannels(variable, fallback);
  if (alpha === undefined) return `rgb(${r}, ${g}, ${b})`;
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

/** Palette ANSI construite à partir des jetons du thème actif (aucune couleur en dur). */
function ansiPalette() {
  const background = readChannels('--c-bg', '7 9 15');
  const text = readChannels('--c-text', '241 245 255');
  const border = readChannels('--c-border', '34 48 74');
  const primary = readChannels('--c-primary', '59 130 255');
  const secondary = readChannels('--c-secondary', '88 166 255');
  const success = readChannels('--c-success', '46 229 157');
  const warning = readChannels('--c-warning', '255 201 60');
  const danger = readChannels('--c-danger', '255 61 87');
  return {
    black: border,
    red: danger,
    green: success,
    yellow: warning,
    blue: primary,
    magenta: secondary,
    cyan: mix(primary, text, 0.45),
    white: mix(text, background, 0.12),
    brightBlack: mix(border, text, 0.35),
    brightRed: mix(danger, text, 0.3),
    brightGreen: mix(success, text, 0.3),
    brightYellow: mix(warning, text, 0.3),
    brightBlue: mix(primary, text, 0.3),
    brightMagenta: mix(secondary, text, 0.3),
    brightCyan: mix(primary, text, 0.6),
    brightWhite: text,
  };
}

/**
 * Construit le thème du terminal à partir des variables CSS actives
 * (Dark, Light, Midnight, Neon ou couleurs personnalisées).
 */
export function buildTerminalTheme(): ITheme {
  const palette = ansiPalette();
  return {
    background: cssRgb('--c-input', '11 16 28'),
    foreground: cssRgb('--c-text', '241 245 255'),
    cursor: cssRgb('--c-primary', '59 130 255'),
    cursorAccent: cssRgb('--c-input', '11 16 28'),
    selectionBackground: cssRgb('--c-primary', '59 130 255', 0.35),
    selectionInactiveBackground: cssRgb('--c-primary', '59 130 255', 0.18),
    black: rgb(palette.black),
    red: rgb(palette.red),
    green: rgb(palette.green),
    yellow: rgb(palette.yellow),
    blue: rgb(palette.blue),
    magenta: rgb(palette.magenta),
    cyan: rgb(palette.cyan),
    white: rgb(palette.white),
    brightBlack: rgb(palette.brightBlack),
    brightRed: rgb(palette.brightRed),
    brightGreen: rgb(palette.brightGreen),
    brightYellow: rgb(palette.brightYellow),
    brightBlue: rgb(palette.brightBlue),
    brightMagenta: rgb(palette.brightMagenta),
    brightCyan: rgb(palette.brightCyan),
    brightWhite: rgb(palette.brightWhite),
  };
}
