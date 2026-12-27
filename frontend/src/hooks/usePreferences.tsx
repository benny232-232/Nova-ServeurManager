import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';
import { api } from '../services/api';
import { isLanguage, type Language } from '../services/i18n';
import { useAuth } from './useAuth';

export interface TerminalPreferences {
  font_size: number;
  cursor_style: 'block' | 'underline' | 'bar';
  cursor_blink: boolean;
  scrollback: number;
  shell: string;
  save_history: boolean;
}

export type ThemeId =
  | 'dark'
  | 'light'
  | 'midnight'
  | 'custom'
  | 'neon'
  | 'neon-light'
  | 'forest'
  | 'sunset'
  | 'ocean'
  | 'paper';
export type EffectsLevel = 'full' | 'reduced' | 'none';

/** Préférence système : animations réduites demandées par le poste. */
function prefersReducedMotion(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return false;
  try {
    return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  } catch {
    return false;
  }
}

/** Convertit des canaux RGB ("7 9 15") en code hexadécimal, sans valeur codée en dur. */
function channelsToHex(raw: string): string {
  const parts = raw.trim().split(/\s+/).map((part) => Number(part));
  if (parts.length < 3 || parts.slice(0, 3).some((value) => !Number.isFinite(value))) return '';
  return `#${parts
    .slice(0, 3)
    .map((value) => Math.max(0, Math.min(255, Math.round(value))).toString(16).padStart(2, '0'))
    .join('')
    .toUpperCase()}`;
}

/** Variables CSS qui portent les couleurs personnalisables (11 couleurs). */
const CUSTOM_COLOR_VARS: Array<[string, string]> = [
  ['primary', '--c-primary'],
  ['secondary', '--c-secondary'],
  ['success', '--c-success'],
  ['error', '--c-danger'],
  ['warning', '--c-warning'],
  ['background', '--c-bg'],
  ['surface', '--c-surface'],
  ['card', '--c-card'],
  ['border', '--c-border'],
  ['text', '--c-text'],
  ['muted', '--c-muted'],
];

let customDefaultsCache: Record<string, string> | null = null;

/**
 * Couleurs par défaut du thème « custom », lues dans la feuille de style
 * (aucune couleur n'est codée en dur dans ce fichier).
 */
export function getDefaultCustomColors(): Record<string, string> {
  if (customDefaultsCache) return customDefaultsCache;
  if (typeof document === 'undefined' || !document.body) return {};
  const probe = document.createElement('div');
  probe.setAttribute('data-theme', 'custom');
  probe.setAttribute('aria-hidden', 'true');
  probe.style.position = 'absolute';
  probe.style.width = '0';
  probe.style.height = '0';
  probe.style.opacity = '0';
  probe.style.pointerEvents = 'none';
  document.body.appendChild(probe);
  const computed = getComputedStyle(probe);
  const colors: Record<string, string> = {};
  for (const [key, varName] of CUSTOM_COLOR_VARS) {
    colors[key] = channelsToHex(computed.getPropertyValue(varName));
  }
  probe.remove();
  customDefaultsCache = colors;
  return colors;
}

export interface Preferences {
  theme: ThemeId;
  custom_colors: Record<string, string>;
  language: Language;
  effects: EffectsLevel;
  font_size: number;
  notifications: boolean;
  auto_refresh_seconds: number;
  terminal: TerminalPreferences;
  dashboard_compact: boolean;
  autonomy: 0 | 1;
  /** Mode alpha : affiche les fonctions non terminees (NOVA AI Studio). */
  alpha: 0 | 1;
}

/**
 * Couleurs personnalisées par défaut : lues depuis les jetons CSS du thème
 * « custom ». Utiliser `getDefaultCustomColors()` (la lecture a besoin du DOM).
 */
export const DEFAULT_CUSTOM_COLORS: Record<string, string> = {};

export const CUSTOM_COLOR_LABELS: Record<string, string> = {
  primary: 'Couleur principale',
  secondary: 'Accent secondaire',
  success: 'Succès',
  error: 'Erreur',
  warning: 'Avertissement',
  background: 'Fond principal',
  surface: 'Fond secondaire',
  card: 'Cartes',
  border: 'Bordures',
  text: 'Texte principal',
  muted: 'Texte secondaire',
};

const COLOR_VAR_MAP: Record<string, string> = {
  primary: '--c-primary',
  secondary: '--c-secondary',
  success: '--c-success',
  error: '--c-danger',
  warning: '--c-warning',
  background: '--c-bg',
  surface: '--c-surface',
  card: '--c-card',
  border: '--c-border',
  text: '--c-text',
  muted: '--c-muted',
};

export const DEFAULT_PREFERENCES: Preferences = {
  theme: 'neon',
  custom_colors: {},
  language: 'fr',
  effects: prefersReducedMotion() ? 'reduced' : 'full',
  font_size: 16,
  notifications: true,
  auto_refresh_seconds: 5,
  terminal: {
    font_size: 14,
    cursor_style: 'block',
    cursor_blink: true,
    scrollback: 5000,
    shell: '/bin/bash',
    save_history: true,
  },
  dashboard_compact: false,
  autonomy: 0,
  alpha: 0,
};

const CACHE_KEY = 'nova.preferences';

export function hexToRgbChannels(hex: string): string | null {
  const match = /^#?([0-9a-fA-F]{6})$/.exec((hex || '').trim());
  if (!match) return null;
  const value = parseInt(match[1], 16);
  return `${(value >> 16) & 255} ${(value >> 8) & 255} ${value & 255}`;
}

export function mergePreferences(base: Preferences, patch: Partial<Preferences> | Record<string, unknown>): Preferences {
  const incoming = (patch || {}) as Partial<Preferences>;
  return {
    ...base,
    ...incoming,
    terminal: { ...base.terminal, ...(incoming.terminal || {}) },
    custom_colors: { ...base.custom_colors, ...(incoming.custom_colors || {}) },
    language: isLanguage(incoming.language) ? incoming.language : base.language,
    autonomy: incoming.autonomy === 1 ? 1 : 0,
    alpha: incoming.alpha === 1 ? 1 : 0,
  };
}

export function applyPreferences(prefs: Preferences): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  root.dataset.theme = prefs.theme;
  root.dataset.effects = prefs.effects ?? 'full';
  root.style.setProperty('--base-font-size', `${prefs.font_size}px`);
  root.lang = prefs.language;
  if (prefs.theme === 'custom') {
    const defaults = getDefaultCustomColors();
    const colors = { ...defaults, ...prefs.custom_colors };
    const used = new Set<string>();
    for (const [key, varName] of Object.entries(COLOR_VAR_MAP)) {
      const channels = hexToRgbChannels(colors[key] ?? '');
      if (channels) {
        root.style.setProperty(varName, channels);
        used.add(varName);
      }
    }
    // Une couleur absente laisse la valeur du thème « custom » s'appliquer.
    for (const varName of Object.values(COLOR_VAR_MAP)) {
      if (!used.has(varName)) root.style.removeProperty(varName);
    }
  } else {
    for (const varName of Object.values(COLOR_VAR_MAP)) {
      root.style.removeProperty(varName);
    }
  }
  const meta = document.querySelector('meta[name="theme-color"]');
  if (meta) {
    // Couleur de barre lue dans le jeton de fond du thème actif.
    const hex = channelsToHex(getComputedStyle(root).getPropertyValue('--c-bg'));
    if (hex) meta.setAttribute('content', hex);
  }
}

function loadCachedPreferences(): Preferences {
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<Preferences>;
      return mergePreferences(DEFAULT_PREFERENCES, parsed);
    }
  } catch {
    // cache illisible : on repart des valeurs par défaut
  }
  return DEFAULT_PREFERENCES;
}

interface PreferencesContextValue {
  prefs: Preferences;
  updatePreferences: (patch: Partial<Preferences>) => void;
  saving: boolean;
  resetLocalCache: () => void;
}

const PreferencesContext = createContext<PreferencesContextValue | null>(null);

export function PreferencesProvider({ children }: { children: ReactNode }) {
  const { user } = useAuth();
  const [prefs, setPrefs] = useState<Preferences>(loadCachedPreferences);
  const [saving, setSaving] = useState(false);
  const timerRef = useRef<number | null>(null);
  const pendingRef = useRef<Preferences | null>(null);

  useEffect(() => {
    applyPreferences(prefs);
    try {
      localStorage.setItem(CACHE_KEY, JSON.stringify(prefs));
    } catch {
      // stockage local indisponible
    }
  }, [prefs]);

  useEffect(() => {
    if (!user) return;
    let cancelled = false;
    api<{ preferences: Partial<Preferences> }>('/settings/preferences')
      .then((response) => {
        if (cancelled) return;
        setPrefs((prev) => mergePreferences(mergePreferences(DEFAULT_PREFERENCES, prev), response.preferences || {}));
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [user?.id]);

  useEffect(() => {
    return () => {
      if (timerRef.current) window.clearTimeout(timerRef.current);
    };
  }, []);

  const persist = useCallback((next: Preferences) => {
    pendingRef.current = next;
    if (timerRef.current) window.clearTimeout(timerRef.current);
    timerRef.current = window.setTimeout(async () => {
      const payload = pendingRef.current;
      if (!payload) return;
      setSaving(true);
      try {
        await api('/settings/preferences', { method: 'PUT', json: { preferences: payload } });
      } catch {
        // Les préférences restent appliquées localement ; la prochaine modification réessaiera.
      } finally {
        setSaving(false);
      }
    }, 350);
  }, []);

  const updatePreferences = useCallback(
    (patch: Partial<Preferences>) => {
      setPrefs((prev) => {
        const next = mergePreferences(prev, patch);
        persist(next);
        return next;
      });
    },
    [persist],
  );

  const resetLocalCache = useCallback(() => {
    try {
      localStorage.removeItem(CACHE_KEY);
    } catch {
      // ignore
    }
  }, []);

  const value = useMemo(
    () => ({ prefs, updatePreferences, saving, resetLocalCache }),
    [prefs, updatePreferences, saving, resetLocalCache],
  );

  return <PreferencesContext.Provider value={value}>{children}</PreferencesContext.Provider>;
}

export function usePreferences(): PreferencesContextValue {
  const ctx = useContext(PreferencesContext);
  if (!ctx) throw new Error('usePreferences doit être utilisé dans PreferencesProvider');
  return ctx;
}
