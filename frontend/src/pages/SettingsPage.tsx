import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { Link, useSearchParams } from 'react-router-dom';
import {
  Archive,
  Bell,
  Clock,
  Download,
  CheckCircle2,
  Eraser,
  Globe,
  Info,
  KeyRound,
  Laptop,
  Languages,
  Monitor,
  Palette,
  Pencil,
  RefreshCw,
  ScrollText,
  Server,
  Settings,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  SquareTerminal,
  Timer,
  Terminal,
  Trash2,
  Type,
  UserPlus,
  X,
  Users,
  Bot,
  FlaskConical,
} from 'lucide-react';
import {
  Alert,
  Badge,
  Button,
  Card,
  ConfirmDialog,
  EmptyState,
  Input,
  Modal,
  PageHeader,
  Spinner,
  Tabs,
  Toggle,
  cn,
  type BadgeTone,
  type TabItem,
} from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import {
  CUSTOM_COLOR_LABELS,
  getDefaultCustomColors,
  usePreferences,
  type EffectsLevel,
  type Preferences,
  type TerminalPreferences,
} from '../hooks/usePreferences';
import { LANGUAGES } from '../services/i18n';
import { aiLocalApi, api } from '../services/api';
import { errorMessage, formatDate } from '../services/format';
import type { TaskMeta, User } from '../services/types';

/* ------------------------------------------------------------------ Types */
type ThemeId = Preferences['theme'];
type RoleId = 'admin' | 'operator' | 'viewer';

interface ServerInfo {
  app_name: string;
  version: string;
  hostname: string;
  port: number;
  tls: boolean;
  environment: string;
  managed_units: string[];
  minecraft_label: string;
  minecraft_unit: string;
}

interface SessionItem {
  id: string;
  current: boolean;
  ip_address: string | null;
  user_agent: string | null;
  created_at: string | null;
  last_seen_at: string | null;
  expires_at: string | null;
}

interface ShellInfo {
  path: string;
  name: string;
}

interface ShellsResponse {
  enabled: boolean;
  shells: ShellInfo[];
  default_shell: string;
  can_use: boolean;
}

interface AuditEntry {
  id: number;
  created_at: string | null;
  username: string | null;
  action: string;
  target: string | null;
  detail: string | null;
  ip_address: string | null;
  success: boolean;
}

interface DesktopSettings {
  serverUrl: string | null;
  autoStart: boolean;
}

const ROLE_META: Record<string, { label: string; tone: BadgeTone; description: string }> = {
  admin: { label: 'Administrateur', tone: 'primary', description: 'Contrôle total : services, comptes, audit, paramètres.' },
  operator: { label: 'Opérateur', tone: 'info', description: 'Actions système, terminal, fichiers, sauvegardes.' },
  viewer: { label: 'Lecteur', tone: 'muted', description: 'Consultation uniquement, sans action ni terminal.' },
};

function InfoRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="text-[11px] font-semibold uppercase tracking-wider text-muted">{label}</dt>
      <dd className="mt-1 break-words text-sm text-text">{children}</dd>
    </div>
  );
}

/* ================================================================== Apparence */
interface ThemePreviewColors {
  bg: string;
  card: string;
  accent: string;
  text: string;
}

/** Aperçus des thèmes fixes : les couleurs viennent des classes `.theme-preview--*` du CSS. */
const THEME_CARDS: Array<{
  id: ThemeId;
  label: string;
  description: string;
  labelKey?: string;
  descriptionKey?: string;
  colors?: ThemePreviewColors;
}> = [
  {
    id: 'neon',
    label: 'NEON',
    description: 'Bleu, vert, jaune et rouge sur fond sombre',
    labelKey: 'settings.theme.neon',
    descriptionKey: 'settings.theme.neon_desc',
  },
  {
    id: 'neon-light',
    label: 'NEON clair',
    description: 'Variante claire du thème NEON',
    labelKey: 'settings.theme.neon_light',
    descriptionKey: 'settings.theme.neon_light_desc',
  },
  {
    id: 'dark',
    label: 'Sombre',
    description: 'Thème sombre historique de NOVA',
  },
  {
    id: 'light',
    label: 'Clair',
    description: 'Confort visuel en pleine lumière',
  },
  {
    id: 'midnight',
    label: 'Midnight',
    description: 'Très sombre, idéal de nuit',
  },
  {
    id: 'forest',
    label: 'Forêt',
    description: 'Verts profonds sur fond nuit',
  },
  {
    id: 'sunset',
    label: 'Coucher de soleil',
    description: 'Orange et rose sur fond prune',
  },
  {
    id: 'ocean',
    label: 'Océan',
    description: 'Cyan et bleu sur fond abyssal',
  },
  {
    id: 'paper',
    label: 'Papier',
    description: 'Thème clair chaud, couleurs terre',
  },
];

const EFFECTS_OPTIONS: Array<{ id: EffectsLevel; labelKey: string; descKey: string }> = [
  { id: 'full', labelKey: 'settings.effects.full', descKey: 'settings.effects.full_desc' },
  { id: 'reduced', labelKey: 'settings.effects.reduced', descKey: 'settings.effects.reduced_desc' },
  { id: 'none', labelKey: 'settings.effects.none', descKey: 'settings.effects.none_desc' },
];

function AppearanceSection() {
  const { prefs, updatePreferences } = usePreferences();
  const t = useT();
  const [drafts, setDrafts] = useState<Record<string, string>>({});

  // Couleurs par défaut lues dans le CSS (aucune couleur codée en dur ici).
  const defaultColors = getDefaultCustomColors();
  const mergedColors = { ...defaultColors, ...prefs.custom_colors };
  const customCard = {
    id: 'custom' as ThemeId,
    label: 'Personnalisé',
    description: 'Vos propres couleurs',
    colors: {
      bg: mergedColors.background ?? 'rgb(var(--c-bg))',
      card: mergedColors.card ?? 'rgb(var(--c-card))',
      accent: mergedColors.primary ?? 'rgb(var(--c-primary))',
      text: mergedColors.text ?? 'rgb(var(--c-text))',
    },
  };
  const themeCards: Array<(typeof THEME_CARDS)[number]> = [...THEME_CARDS, customCard];

  const clearDraft = (key: string) => {
    setDrafts((prev) => {
      if (!(key in prev)) return prev;
      const next = { ...prev };
      delete next[key];
      return next;
    });
  };

  const setCustomColor = (key: string, value: string) => {
    updatePreferences({
      custom_colors: { ...defaultColors, ...prefs.custom_colors, [key]: value.toUpperCase() },
    });
  };

  const handlePickerChange = (key: string, value: string) => {
    if (!/^#[0-9A-Fa-f]{6}$/.test(value)) return;
    clearDraft(key);
    setCustomColor(key, value);
  };

  const handleHexInput = (key: string, raw: string) => {
    const value = raw.startsWith('#') ? raw : `#${raw}`;
    setDrafts((prev) => ({ ...prev, [key]: value }));
    if (/^#[0-9A-Fa-f]{6}$/.test(value)) setCustomColor(key, value);
  };

  const resetColors = () => {
    setDrafts({});
    updatePreferences({ custom_colors: { ...getDefaultCustomColors() } });
  };

  return (
    <div className="space-y-5">
      <Card
        title="Thème de l’interface"
        subtitle="Le thème est appliqué immédiatement et mémorisé sur votre compte."
        icon={<Palette size={16} />}
      >
        <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
          {themeCards.map((theme) => {
            const selected = prefs.theme === theme.id;
            const label = theme.labelKey ? t(theme.labelKey) : theme.label;
            const description = theme.descriptionKey ? t(theme.descriptionKey) : theme.description;
            return (
              <button
                key={theme.id}
                type="button"
                aria-pressed={selected}
                onClick={() => updatePreferences({ theme: theme.id })}
                className={cn(
                  'rounded-2xl border-2 p-3 text-left transition-all duration-150 focus-visible:ring-2 focus-visible:ring-primary/60',
                  selected
                    ? 'border-primary bg-primary/10 shadow-glow'
                    : 'border-border bg-surface/60 hover:border-primary/40',
                )}
              >
                {(() => {
                  const pv = {
                    bg: theme.colors?.bg ?? 'rgb(var(--pv-bg))',
                    card: theme.colors?.card ?? 'rgb(var(--pv-card))',
                    accent: theme.colors?.accent ?? 'rgb(var(--pv-accent))',
                    text: theme.colors?.text ?? 'rgb(var(--pv-text))',
                  };
                  return (
                    <div
                      className={cn(
                        'theme-preview flex h-20 overflow-hidden rounded-xl border border-border/70',
                        !theme.colors && 'theme-preview--' + theme.id,
                      )}
                      style={{ background: pv.bg }}
                      aria-hidden="true"
                    >
                      <div
                        className="flex w-1/3 flex-col gap-1.5 border-r p-2"
                        style={{ borderColor: pv.card, background: pv.card }}
                      >
                        <span className="h-1.5 w-7 rounded-full" style={{ background: pv.accent }} />
                        <span className="h-1 w-full rounded-full opacity-30" style={{ background: pv.text }} />
                        <span className="h-1 w-2/3 rounded-full opacity-30" style={{ background: pv.text }} />
                        <span className="mt-auto h-1 w-3/4 rounded-full opacity-20" style={{ background: pv.text }} />
                      </div>
                      <div className="flex flex-1 flex-col justify-between p-2.5">
                        <div className="space-y-1.5">
                          <span className="block h-1.5 w-2/3 rounded-full opacity-40" style={{ background: pv.text }} />
                          <span className="block h-1.5 w-1/2 rounded-full opacity-20" style={{ background: pv.text }} />
                        </div>
                        <div className="flex gap-1.5">
                          <span className="h-5 flex-1 rounded-md" style={{ background: pv.card }} />
                          <span className="h-5 w-6 rounded-md" style={{ background: pv.accent }} />
                        </div>
                      </div>
                    </div>
                  );
                })()}
                <div className="mt-3 flex items-center justify-between gap-2">
                  <div className="min-w-0">
                    <p className="text-sm font-semibold text-text">{label}</p>
                    <p className="truncate text-[11px] text-muted">{description}</p>
                  </div>
                  {selected && <CheckCircle2 size={18} className="shrink-0 text-primary" />}
                </div>
              </button>
            );
          })}
        </div>
      </Card>

      <Card title={t('settings.effects.title')} subtitle={t('settings.effects.desc')} icon={<SlidersHorizontal size={16} />}>
        <div className="grid gap-3 sm:grid-cols-3" role="group" aria-label={t('settings.effects.title')}>
          {EFFECTS_OPTIONS.map((option) => {
            const selected = prefs.effects === option.id;
            return (
              <button
                key={option.id}
                type="button"
                aria-pressed={selected}
                onClick={() => updatePreferences({ effects: option.id })}
                className={cn(
                  'rounded-xl border-2 px-3 py-2.5 text-left transition-colors duration-150 focus-visible:ring-2 focus-visible:ring-primary/60',
                  selected
                    ? 'border-primary bg-primary/10'
                    : 'border-border bg-surface/60 hover:border-primary/40',
                )}
              >
                <span className="flex items-center justify-between gap-2">
                  <span className="text-sm font-semibold text-text">{t(option.labelKey)}</span>
                  {selected && <CheckCircle2 size={16} className="shrink-0 text-primary" />}
                </span>
                <span className="mt-0.5 block text-[11px] text-muted">{t(option.descKey)}</span>
              </button>
            );
          })}
        </div>
        <p className="mt-3 text-xs text-muted">
          « Réduit » est appliqué automatiquement si votre système demande moins d’animations.
        </p>
      </Card>

      {prefs.theme === 'custom' ? (
        <Card
          title="Couleurs personnalisées"
          subtitle="Choisissez chaque couleur de l’interface. Format hexadécimal #RRGGBB."
          icon={<Sparkles size={16} />}
          actions={
            <Button size="sm" variant="secondary" onClick={resetColors}>
              Réinitialiser les couleurs
            </Button>
          }
        >
          <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
            {Object.keys(defaultColors).map((key) => {
              const current = mergedColors[key] ?? defaultColors[key];
              const shown = drafts[key] ?? current;
              const label = CUSTOM_COLOR_LABELS[key] ?? key;
              return (
                <div
                  key={key}
                  className="flex items-center gap-3 rounded-xl border border-border bg-surface/60 p-3"
                >
                  <input
                    type="color"
                    aria-label={`Sélecteur de couleur : ${label}`}
                    value={current ? current.toLowerCase() : undefined}
                    onChange={(event) => handlePickerChange(key, event.target.value)}
                    className="h-10 w-12 shrink-0 cursor-pointer rounded-lg border border-border bg-transparent p-0.5"
                  />
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-sm font-medium text-text">{label}</p>
                    <input
                      type="text"
                      aria-label={`Code hexadécimal : ${label}`}
                      value={shown}
                      maxLength={7}
                      spellCheck={false}
                      onChange={(event) => handleHexInput(key, event.target.value)}
                      onBlur={() => clearDraft(key)}
                      className="mt-1 w-full rounded-lg border border-border bg-input px-2 py-1 font-mono text-xs uppercase text-text focus:border-primary focus:outline-none"
                    />
                  </div>
                </div>
              );
            })}
          </div>
        </Card>
      ) : (
        <p className="text-xs text-muted">
          Sélectionnez le thème « Personnalisé » pour définir vos propres couleurs d’interface.
        </p>
      )}

      <Card title="Typographie" icon={<Type size={16} />}>
        <div className="grid gap-6">
          <div>
            <div className="flex items-center justify-between gap-2">
              <label className="label !mb-0" htmlFor="ui-font-size">
                Taille de police de l’interface
              </label>
              <Badge tone="primary">{prefs.font_size} px</Badge>
            </div>
            <input
              id="ui-font-size"
              type="range"
              min={12}
              max={20}
              step={1}
              value={prefs.font_size}
              onChange={(event) => updatePreferences({ font_size: Number(event.target.value) })}
              className="mt-3 w-full accent-primary"
            />
            <div className="mt-1 flex justify-between text-[10px] text-muted">
              <span>12 px</span>
              <span>20 px</span>
            </div>
            <p className="mt-2 text-xs text-muted">
              Modifie la taille de tous les textes de l’interface (police Inter). Appliqué immédiatement.
            </p>
          </div>
        </div>
      </Card>

      <Alert tone="info" title="Langue de l’interface">
        Le choix de la langue se fait maintenant dans l’onglet{' '}
        <Link to="/settings?tab=language" className="font-medium text-primary underline-offset-2 hover:underline">
          Langue
        </Link>
        .
      </Alert>
    </div>
  );
}

/* ================================================================== Langue */
function LanguageSection() {
  const t = useT();
  const { prefs, updatePreferences } = usePreferences();
  const current = LANGUAGES.find((item) => item.code === prefs.language) ?? LANGUAGES[0];

  return (
    <div className="space-y-5">
      <Card title={t('language.title')} subtitle={t('language.desc')} icon={<Languages size={16} />}>
        <div className="grid gap-2.5 sm:grid-cols-2 xl:grid-cols-3">
          {LANGUAGES.map((option) => {
            const selected = prefs.language === option.code;
            return (
              <button
                key={option.code}
                type="button"
                onClick={() => updatePreferences({ language: option.code })}
                aria-pressed={selected}
                className={cn(
                  'flex items-center justify-between gap-3 rounded-xl border px-3.5 py-3 text-left transition',
                  selected
                    ? 'border-primary bg-primary/10'
                    : 'border-border bg-surface/60 hover:border-primary/40',
                )}
              >
                <span>
                  <span className="block text-sm font-medium text-text">{option.label}</span>
                  <span className="block text-[11px] text-muted">{option.french}</span>
                </span>
                <Badge tone={selected ? 'primary' : 'muted'}>
                  {option.complete ? t('language.full') : t('language.partial')}
                </Badge>
              </button>
            );
          })}
        </div>
        <p className="mt-4 text-xs text-muted">{t('language.partial_note')}</p>
      </Card>

      <Alert tone="info" title={t('language.current')}>
        {current.label} ({current.french})
      </Alert>
    </div>
  );
}

/* ================================================================== Interface */
function InterfaceSection() {
  const { prefs, updatePreferences } = usePreferences();

  const initialPermission: NotificationPermission | 'unsupported' =
    typeof Notification === 'undefined' ? 'unsupported' : Notification.permission;
  const [permission, setPermission] = useState<NotificationPermission | 'unsupported'>(initialPermission);

  const handleNotifications = async (value: boolean) => {
    updatePreferences({ notifications: value });
    if (value && typeof Notification !== 'undefined') {
      try {
        const result = await Notification.requestPermission();
        setPermission(result ?? Notification.permission);
      } catch {
        setPermission(Notification.permission);
      }
    }
  };

  const refreshOptions = Array.from(
    new Set([2, 5, 10, 30, 60, prefs.auto_refresh_seconds]),
  ).sort((a, b) => a - b);

  const permissionHint =
    permission === 'granted' ? (
      <Badge tone="success" dot>
        Autorisation navigateur accordée
      </Badge>
    ) : permission === 'denied' ? (
      <Badge tone="danger" dot>
        Notifications bloquées par le navigateur
      </Badge>
    ) : permission === 'default' ? (
      <Badge tone="muted" dot>
        Autorisation navigateur non demandée
      </Badge>
    ) : (
      <Badge tone="muted" dot>
        API Notification non prise en charge
      </Badge>
    );

  return (
    <div className="space-y-5">
      <Card
        title="Notifications"
        subtitle="Événements des services, seuils ressources, sauvegardes et mises à jour."
        icon={<Bell size={16} />}
      >
        <div className="space-y-4">
          <Toggle
            checked={prefs.notifications}
            onChange={(value) => void handleNotifications(value)}
            label="Activer les notifications"
            description="Affiche les toasts dans l’interface, les notifications système du navigateur (fenêtre en arrière-plan) et les notifications Windows dans l’application de bureau."
          />
          <div className="flex flex-wrap items-center gap-2 rounded-xl border border-border bg-surface/60 px-3.5 py-3">
            <span className="text-xs font-medium text-muted">Navigateur :</span>
            {window.novaDesktop ? (
              <Badge tone="info">Gérées par l’application Windows</Badge>
            ) : (
              permissionHint
            )}
            {permission === 'denied' && !window.novaDesktop && (
              <span className="text-xs text-muted">
                Autorisez les notifications pour ce site dans les réglages du navigateur, puis rechargez la page.
              </span>
            )}
          </div>
          <p className="text-xs leading-relaxed text-muted">
            Le centre de notifications de NOVA reste disponible à tout moment en haut de la page, même si les
            notifications système sont désactivées.
          </p>
        </div>
      </Card>

      <div className="grid gap-5 lg:grid-cols-2">
        <Card title="Actualisation automatique" icon={<Timer size={16} />}>
          <label className="label" htmlFor="auto-refresh">
            Intervalle d’actualisation
          </label>
          <select
            id="auto-refresh"
            className="input"
            value={prefs.auto_refresh_seconds}
            onChange={(event) => updatePreferences({ auto_refresh_seconds: Number(event.target.value) })}
          >
            {refreshOptions.map((seconds) => (
              <option key={seconds} value={seconds}>
                Toutes les {seconds} secondes{seconds >= 60 ? ' (1 minute)' : ''}
              </option>
            ))}
          </select>
          <p className="mt-2 text-xs leading-relaxed text-muted">
            Utilisé par les pages Surveillance, Services, Minecraft, Discord et Playit. Les métriques temps réel
            arrivent par WebSocket indépendamment de ce réglage.
          </p>
        </Card>

        <Card title="Affichage" icon={<Monitor size={16} />}>
          <Toggle
            checked={prefs.dashboard_compact}
            onChange={(value) => updatePreferences({ dashboard_compact: value })}
            label="Tableau de bord compact"
            description="Réduit les espacements pour afficher davantage d’informations sur les écrans de petite taille."
          />
          <div className="mt-4 flex flex-wrap gap-2">
            <Badge tone="muted">Inter</Badge>
            <Badge tone="muted">JetBrains Mono</Badge>
            <Badge tone="muted">Thème : {prefs.theme}</Badge>
            <Badge tone="muted">Langue : {prefs.language === 'fr' ? 'Français' : 'English'}</Badge>
          </div>
        </Card>
      </div>
    </div>
  );
}

/* ================================================================== Terminal */
const CURSOR_STYLES: Array<{ value: TerminalPreferences['cursor_style']; label: string }> = [
  { value: 'block', label: 'Bloc' },
  { value: 'underline', label: 'Souligné' },
  { value: 'bar', label: 'Barre' },
];

function TerminalSection() {
  const { prefs, updatePreferences } = usePreferences();
  const { hasPerm } = useAuth();
  const [shells, setShells] = useState<ShellInfo[]>([]);
  const [shellsError, setShellsError] = useState<string | null>(null);
  const [shellsLoading, setShellsLoading] = useState(false);
  const [confirmClear, setConfirmClear] = useState(false);
  const [historyFeedback, setHistoryFeedback] = useState<string | null>(null);

  useEffect(() => {
    if (!hasPerm('terminal.view')) return;
    let cancelled = false;
    setShellsLoading(true);
    api<ShellsResponse>('/terminal/shells')
      .then((response) => {
        if (cancelled) return;
        setShells(response.shells);
        setShellsError(null);
      })
      .catch((err: unknown) => {
        if (cancelled) return;
        setShellsError(errorMessage(err));
      })
      .finally(() => {
        if (!cancelled) setShellsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [hasPerm]);

  const updateTerminal = (patch: Partial<TerminalPreferences>) => {
    updatePreferences({ terminal: { ...prefs.terminal, ...patch } });
  };

  const shellOptions = useMemo(() => {
    const options = shells.map((shell) => ({ path: shell.path, label: shell.name || shell.path }));
    const current = prefs.terminal.shell;
    if (current && !options.some((option) => option.path === current)) {
      options.unshift({ path: current, label: current });
    }
    return options;
  }, [shells, prefs.terminal.shell]);

  const clearLocalHistory = () => {
    try {
      localStorage.removeItem('nova.terminal.history');
    } catch {
      // stockage local indisponible
    }
    setConfirmClear(false);
    setHistoryFeedback('Historique local du terminal effacé.');
  };

  return (
    <div className="space-y-5">
      <Card title="Apparence du terminal" subtitle="Ces réglages s’appliquent aux nouveaux onglets xterm.js." icon={<SquareTerminal size={16} />}>
        <div className="grid gap-6 lg:grid-cols-2">
          <div>
            <div className="flex items-center justify-between gap-2">
              <label className="label !mb-0" htmlFor="terminal-font-size">
                Taille de police du terminal
              </label>
              <Badge tone="primary">{prefs.terminal.font_size} px</Badge>
            </div>
            <input
              id="terminal-font-size"
              type="range"
              min={10}
              max={24}
              step={1}
              value={prefs.terminal.font_size}
              onChange={(event) => updateTerminal({ font_size: Number(event.target.value) })}
              className="mt-3 w-full accent-primary"
            />
            <div className="mt-1 flex justify-between text-[10px] text-muted">
              <span>10 px</span>
              <span>24 px</span>
            </div>
            <p className="mt-2 text-xs text-muted">Police JetBrains Mono, couleurs ANSI complètes.</p>
          </div>

          <div>
            <span className="label">Style du curseur</span>
            <div className="inline-flex rounded-xl border border-border bg-surface/70 p-1" role="group" aria-label="Style du curseur">
              {CURSOR_STYLES.map((option) => {
                const selected = prefs.terminal.cursor_style === option.value;
                return (
                  <button
                    key={option.value}
                    type="button"
                    aria-pressed={selected}
                    onClick={() => updateTerminal({ cursor_style: option.value })}
                    className={cn(
                      'rounded-lg px-3.5 py-1.5 text-xs font-medium transition-colors',
                      selected
                        ? 'bg-primary/15 text-text shadow-[inset_0_0_0_1px_rgb(var(--c-primary)/0.35)]'
                        : 'text-muted hover:text-text',
                    )}
                  >
                    {option.label}
                  </button>
                );
              })}
            </div>
            <div className="mt-4">
              <Toggle
                checked={prefs.terminal.cursor_blink}
                onChange={(value) => updateTerminal({ cursor_blink: value })}
                label="Curseur clignotant"
              />
            </div>
          </div>

          <div className="lg:col-span-2">
            <div className="flex items-center justify-between gap-2">
              <label className="label !mb-0" htmlFor="terminal-scrollback">
                Historique de défilement (scrollback)
              </label>
              <Badge tone="primary">{prefs.terminal.scrollback.toLocaleString('fr-FR')} lignes</Badge>
            </div>
            <input
              id="terminal-scrollback"
              type="range"
              min={500}
              max={20000}
              step={500}
              value={prefs.terminal.scrollback}
              onChange={(event) => updateTerminal({ scrollback: Number(event.target.value) })}
              className="mt-3 w-full accent-primary"
            />
            <div className="mt-1 flex justify-between text-[10px] text-muted">
              <span>500</span>
              <span>20 000</span>
            </div>
            <p className="mt-2 text-xs text-muted">
              Nombre de lignes conservées dans le tampon du terminal (côté navigateur et côté serveur pour le rejeu).
            </p>
          </div>
        </div>
      </Card>

      <Card title="Shell et historique" icon={<Eraser size={16} />}>
        <div className="space-y-5">
          <div className="grid gap-5 lg:grid-cols-2">
            <div>
              <label className="label" htmlFor="default-shell">
                Shell par défaut
              </label>
              <select
                id="default-shell"
                className="input font-mono text-xs"
                value={prefs.terminal.shell}
                onChange={(event) => updateTerminal({ shell: event.target.value })}
                disabled={shellsLoading && shellOptions.length === 0}
              >
                {shellOptions.length === 0 && <option value={prefs.terminal.shell}>{prefs.terminal.shell}</option>}
                {shellOptions.map((option) => (
                  <option key={option.path} value={option.path}>
                    {option.label} ({option.path})
                  </option>
                ))}
              </select>
              {shellsLoading ? (
                <p className="mt-2 flex items-center gap-1.5 text-xs text-muted">
                  <Spinner size={12} /> Chargement des shells disponibles…
                </p>
              ) : shellsError ? (
                <p className="mt-2 text-xs text-warning">
                  Liste des shells indisponible ({shellsError}). Le shell par défaut du serveur sera utilisé.
                </p>
              ) : !hasPerm('terminal.view') ? (
                <p className="mt-2 text-xs text-muted">La liste des shells nécessite la permission terminal.view.</p>
              ) : (
                <p className="mt-2 text-xs text-muted">
                  Seuls les shells installés et autorisés sur le serveur sont proposés (bash, sh, zsh, fish…).
                </p>
              )}
            </div>

            <div className="rounded-xl border border-border bg-surface/60 p-3.5">
              <Toggle
                checked={prefs.terminal.save_history}
                onChange={(value) => updateTerminal({ save_history: value })}
                label="Enregistrer l’historique local des commandes"
                description="Stocké uniquement dans ce navigateur. Les commandes contenant des mots de passe, jetons ou secrets ne sont jamais enregistrées."
              />
            </div>
          </div>

          {historyFeedback && (
            <Alert tone="success" title="Historique">
              {historyFeedback}
            </Alert>
          )}

          <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border bg-surface/60 p-3.5">
            <div className="min-w-0">
              <p className="text-sm font-medium text-text">Historique local du terminal</p>
              <p className="mt-0.5 text-xs text-muted">
                Supprime les commandes mémorisées dans ce navigateur (clé <span className="font-mono">nova.terminal.history</span>).
                L’historique bash du serveur (<span className="font-mono">~/.bash_history</span>) n’est pas modifié.
              </p>
            </div>
            <Button variant="danger" icon={<Trash2 size={14} />} onClick={() => setConfirmClear(true)}>
              Effacer l’historique local
            </Button>
          </div>
        </div>
      </Card>

      <ConfirmDialog
        open={confirmClear}
        title="Effacer l’historique local du terminal ?"
        message="Toutes les commandes enregistrées dans ce navigateur seront supprimées définitivement. Cette action n’affecte pas l’historique bash du serveur."
        tone="danger"
        confirmLabel="Effacer"
        onCancel={() => setConfirmClear(false)}
        onConfirm={clearLocalHistory}
      />
    </div>
  );
}

/* ================================================================== Serveur */
function ServerSection() {
  const [serverInfo, setServerInfo] = useState<ServerInfo | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const desktop = window.novaDesktop;
  const [desktopSettings, setDesktopSettings] = useState<DesktopSettings | null>(null);
  const [desktopMessage, setDesktopMessage] = useState<{ tone: 'success' | 'info' | 'danger'; text: string } | null>(null);
  const [autoStartBusy, setAutoStartBusy] = useState(false);
  const [checkingUpdates, setCheckingUpdates] = useState(false);

  const loadServerInfo = useCallback(async () => {
    setLoading(true);
    try {
      const response = await api<ServerInfo>('/settings/server-info');
      setServerInfo(response);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadServerInfo();
  }, [loadServerInfo]);

  useEffect(() => {
    if (!desktop) return;
    let cancelled = false;
    desktop
      .getSettings()
      .then((settings) => {
        if (cancelled) return;
        setDesktopSettings({ serverUrl: settings.serverUrl, autoStart: settings.autoStart });
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [desktop]);

  const handleAutoStart = async (value: boolean) => {
    if (!desktop) return;
    setAutoStartBusy(true);
    setDesktopMessage(null);
    try {
      const result = await desktop.setAutoStart(value);
      setDesktopSettings((prev) => (prev ? { ...prev, autoStart: result.autoStart } : prev));
      setDesktopMessage({
        tone: 'success',
        text: result.autoStart ? 'Démarrage automatique avec Windows activé.' : 'Démarrage automatique avec Windows désactivé.',
      });
    } catch (err) {
      setDesktopMessage({ tone: 'danger', text: errorMessage(err) });
    } finally {
      setAutoStartBusy(false);
    }
  };

  const handleCheckUpdates = async () => {
    if (!desktop) return;
    setCheckingUpdates(true);
    setDesktopMessage(null);
    try {
      const result = await desktop.checkForUpdates();
      setDesktopMessage({
        tone: result.ok ? 'success' : 'info',
        text: result.message || (result.ok ? 'Une mise à jour est disponible.' : 'Aucune mise à jour disponible.'),
      });
    } catch (err) {
      setDesktopMessage({ tone: 'danger', text: errorMessage(err) });
    } finally {
      setCheckingUpdates(false);
    }
  };

  return (
    <div className="space-y-5">
      <Card
        title="Informations serveur"
        subtitle="Paramètres de l’instance NOVA installée sur Fedora."
        icon={<Server size={16} />}
        actions={
          <Button
            size="sm"
            variant="ghost"
            icon={<RefreshCw size={13} className={loading ? 'animate-spin' : ''} />}
            onClick={() => void loadServerInfo()}
            disabled={loading}
          >
            Actualiser
          </Button>
        }
      >
        {error && (
          <Alert tone="danger" title="Impossible de charger les informations serveur" className="mb-4">
            {error}
          </Alert>
        )}
        {loading && !serverInfo ? (
          <div className="flex items-center gap-2 text-sm text-muted">
            <Spinner size={15} /> Chargement des informations…
          </div>
        ) : serverInfo ? (
          <dl className="grid gap-x-6 gap-y-4 sm:grid-cols-2 xl:grid-cols-3">
            <InfoRow label="Application">{serverInfo.app_name}</InfoRow>
            <InfoRow label="Version">
              <span className="font-mono text-[13px]">{serverInfo.version}</span>
            </InfoRow>
            <InfoRow label="Nom d’hôte">
              <span className="font-mono text-[13px]">{serverInfo.hostname}</span>
            </InfoRow>
            <InfoRow label="Port d’écoute">
              <span className="font-mono text-[13px]">{serverInfo.port}</span>
            </InfoRow>
            <InfoRow label="HTTPS (TLS)">
              {serverInfo.tls ? (
                <Badge tone="success" dot>
                  Activé
                </Badge>
              ) : (
                <Badge tone="warning" dot>
                  Désactivé
                </Badge>
              )}
            </InfoRow>
            <InfoRow label="Environnement">
              <span className="font-mono text-[13px]">{serverInfo.environment}</span>
            </InfoRow>
            <InfoRow label="Adresse actuelle">
              <span className="break-all font-mono text-xs">{window.location.origin}</span>
            </InfoRow>
            <InfoRow label="Serveur Minecraft">
              {serverInfo.minecraft_label}{' '}
              <span className="font-mono text-xs text-muted">({serverInfo.minecraft_unit})</span>
            </InfoRow>
            <div className="sm:col-span-2 xl:col-span-3">
              <dt className="text-[11px] font-semibold uppercase tracking-wider text-muted">
                Unités systemd gérées par NOVA
              </dt>
              <dd className="mt-1.5 flex flex-wrap gap-1.5">
                {serverInfo.managed_units.length > 0 ? (
                  serverInfo.managed_units.map((unit) => (
                    <span
                      key={unit}
                      className="rounded-lg border border-border bg-surface px-2 py-1 font-mono text-[11px] text-muted"
                    >
                      {unit}
                    </span>
                  ))
                ) : (
                  <span className="text-sm text-muted">Aucune unité gérée configurée.</span>
                )}
              </dd>
            </div>
          </dl>
        ) : null}
        <p className="mt-4 flex items-start gap-2 text-xs leading-relaxed text-muted">
          <Info size={14} className="mt-0.5 shrink-0" />
          L’adresse du serveur et le port se configurent côté serveur (NOVA_HOST, NOVA_PORT, NOVA_SSL_CERTFILE,
          NOVA_SSL_KEYFILE). Privilégiez HTTPS et Tailscale pour tout accès distant.
        </p>
      </Card>

      {desktop ? (
        <Card
          title="Application Windows (Electron)"
          subtitle="Fenêtre native connectée à ce serveur NOVA."
          icon={<Laptop size={16} />}
        >
          <div className="space-y-4">
            {desktopMessage && (
              <Alert tone={desktopMessage.tone} title={desktopMessage.tone === 'danger' ? 'Opération impossible' : undefined}>
                {desktopMessage.text}
              </Alert>
            )}
            <dl className="grid gap-x-6 gap-y-4 sm:grid-cols-2 xl:grid-cols-3">
              <InfoRow label="Serveur configuré">
                <span className="break-all font-mono text-xs">
                  {desktopSettings?.serverUrl ?? 'Non configuré (écran de connexion local)'}
                </span>
              </InfoRow>
              <InfoRow label="Version de l’application">
                <span className="font-mono text-[13px]">{desktop.versions.app}</span>
              </InfoRow>
              <InfoRow label="Electron / Chromium">
                <span className="font-mono text-[13px]">
                  {desktop.versions.electron} / {desktop.versions.chrome}
                </span>
              </InfoRow>
            </dl>
            <div className="flex flex-wrap items-center gap-2">
              <Button variant="secondary" icon={<Globe size={15} />} onClick={() => desktop.openServerSettings()}>
                Changer d’adresse du serveur
              </Button>
              <Button
                variant="secondary"
                icon={<RefreshCw size={15} />}
                loading={checkingUpdates}
                onClick={() => void handleCheckUpdates()}
              >
                Rechercher des mises à jour
              </Button>
            </div>
            <div className="rounded-xl border border-border bg-surface/60 p-3.5">
              <Toggle
                checked={desktopSettings?.autoStart ?? false}
                onChange={(value) => void handleAutoStart(value)}
                disabled={autoStartBusy || !desktopSettings}
                label="Démarrage automatique avec Windows"
                description="Lance NOVA automatiquement à l’ouverture de votre session Windows (désactivable à tout moment)."
              />
            </div>
            <p className="text-xs leading-relaxed text-muted">
              Les mises à jour de l’application Windows sont vérifiées de manière sécurisée et installées au
              redémarrage de l’application.
            </p>
          </div>
        </Card>
      ) : (
        <Card title="Application Windows" icon={<Laptop size={16} />}>
          <Alert tone="info" title="Connexion depuis un navigateur">
            Vous utilisez l’interface Web de NOVA. L’application Windows installe la même interface dans une fenêtre
            native et se connecte à ce serveur via son adresse HTTPS. Tailscale est recommandé pour l’accès distant.
          </Alert>
        </Card>
      )}
    </div>
  );
}

/* ================================================================== Mise à jour de l'application */
interface AppUpdateStatus {
  ok: boolean;
  source_dir: string | null;
  is_git_repo: boolean;
  branch?: string | null;
  commit?: string | null;
  commit_full?: string | null;
  remote?: string | null;
  last_commit_message?: string | null;
  last_commit_date?: string | null;
  dirty?: boolean;
  ahead?: number | null;
  behind?: number | null;
  upstream_error?: string | null;
  error?: string | null;
}

function AppUpdateSection() {
  const [status, setStatus] = useState<AppUpdateStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [tasks, setTasks] = useState<TaskMeta[]>([]);
  const [busy, setBusy] = useState(false);
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);
  const [selectedTask, setSelectedTask] = useState<TaskMeta | null>(null);
  const [starting, setStarting] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [actionMessage, setActionMessage] = useState<string | null>(null);
  const outputRef = useRef<HTMLPreElement | null>(null);

  const loadStatus = useCallback(async () => {
    setLoading(true);
    try {
      const response = await api<AppUpdateStatus>('/app-update/status');
      setStatus(response);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, []);

  const loadTasks = useCallback(async (selectId?: string) => {
    try {
      const response = await api<{ tasks: TaskMeta[]; busy: boolean }>('/app-update/tasks?kind=app.update');
      setTasks(response.tasks);
      setBusy(response.busy);
      setSelectedTaskId((prev) => {
        if (selectId) return selectId;
        const running = response.tasks.find((t) => t.status === 'running');
        if (running) return running.id;
        if (prev && response.tasks.some((t) => t.id === prev)) return prev;
        return response.tasks[0]?.id ?? null;
      });
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    void loadStatus();
    void loadTasks();
  }, [loadStatus, loadTasks]);

  useEffect(() => {
    if (!selectedTaskId) {
      setSelectedTask(null);
      return;
    }
    let cancelled = false;
    api<TaskMeta>(`/app-update/tasks/${selectedTaskId}`)
      .then((detail) => {
        if (!cancelled) setSelectedTask(detail);
      })
      .catch(() => {
        if (!cancelled) setSelectedTask(null);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedTaskId]);

  const selectedStatus = selectedTask?.status;
  const selectedId = selectedTask?.id;
  useEffect(() => {
    if (!selectedId || selectedStatus !== 'running') return;
    const taskId = selectedId;
    const timer = window.setInterval(async () => {
      try {
        const detail = await api<TaskMeta>(`/app-update/tasks/${taskId}`);
        setSelectedTask((prev) => (prev && prev.id === taskId ? detail : prev));
        if (detail.status !== 'running') {
          void loadTasks(taskId);
          void loadStatus();
        }
      } catch {
        // retry next cycle
      }
    }, 1000);
    return () => window.clearInterval(timer);
  }, [selectedId, selectedStatus, loadTasks, loadStatus]);

  const outputLines = selectedTask?.lines ?? [];
  useEffect(() => {
    const el = outputRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [outputLines.length, selectedId]);

  const startUpdate = async () => {
    if (starting || busy) return;
    setStarting(true);
    setActionError(null);
    setActionMessage(null);
    try {
      const response = await api<{ task: TaskMeta }>('/app-update/update', { method: 'POST' });
      const task = response.task;
      setSelectedTaskId(task.id);
      setSelectedTask({ ...task, lines: [] });
      setBusy(true);
      setTasks((prev) => [task, ...prev.filter((t) => t.id !== task.id)]);
      setActionMessage('Mise à jour lancée. Suivez sa progression ci-dessous. NOVA va redémarrer à la fin.');
      void loadTasks(task.id);
    } catch (err) {
      setActionError(errorMessage(err));
    } finally {
      setStarting(false);
    }
  };

  const canUpdate = status?.ok === true && !busy && !starting;

  return (
    <div className="space-y-5">
      <Card
        title="Mise à jour de NOVA"
        subtitle="Met à jour le dépôt git et applique le nouveau code (update.sh)."
        icon={<RefreshCw size={16} />}
        actions={
          <Button size="sm" variant="ghost" icon={<RefreshCw size={13} className={loading ? 'animate-spin' : ''} />} onClick={() => void loadStatus()} disabled={loading}>
            Actualiser
          </Button>
        }
      >
        {error && (
          <Alert tone="danger" title="Impossible de charger l'état de mise à jour" className="mb-4">
            {error}
          </Alert>
        )}
        {loading && !status ? (
          <div className="flex items-center gap-2 text-sm text-muted">
            <Spinner size={15} /> Chargement…
          </div>
        ) : status ? (
          <div className="space-y-3">
            <dl className="grid gap-x-6 gap-y-4 sm:grid-cols-2 xl:grid-cols-3">
              <InfoRow label="Dossier source">
                <span className="break-all font-mono text-xs">{status.source_dir || '—'}</span>
              </InfoRow>
              <InfoRow label="Dépôt git">
                {status.is_git_repo ? (
                  <Badge tone="success" dot>Dépôt git</Badge>
                ) : (
                  <Badge tone="muted" dot>Pas de dépôt git</Badge>
                )}
              </InfoRow>
              <InfoRow label="Branche">
                <span className="font-mono text-[13px]">{status.branch || '—'}</span>
              </InfoRow>
              <InfoRow label="Commit actuel">
                <span className="font-mono text-[13px]">{status.commit || '—'}</span>
              </InfoRow>
              <InfoRow label="Distant (origin)">
                <span className="break-all font-mono text-xs">{status.remote || '—'}</span>
              </InfoRow>
              <InfoRow label="Dernier commit">
                <span className="text-xs text-text">{status.last_commit_message || '—'}</span>
                {status.last_commit_date && <span className="block text-[10px] text-muted">{status.last_commit_date}</span>}
              </InfoRow>
              {status.is_git_repo && (
                <InfoRow label="Mises à jour disponibles">
                  {status.behind == null ? (
                    <Badge tone="muted" dot>Inconnu</Badge>
                  ) : status.behind > 0 ? (
                    <Badge tone="warning" dot>{status.behind} commit(s) en retard</Badge>
                  ) : (
                    <Badge tone="success" dot>À jour</Badge>
                  )}
                </InfoRow>
              )}
              {status.is_git_repo && (
                <InfoRow label="Modifications locales">
                  {status.dirty ? <Badge tone="warning" dot>Modifications non commitées</Badge> : <Badge tone="muted" dot>Propre</Badge>}
                </InfoRow>
              )}
            </dl>
            {status.error && (
              <Alert tone="warning" title="État du dépôt">
                {status.error}
                {status.upstream_error && <span className="block text-xs">{status.upstream_error}</span>}
              </Alert>
            )}
            {!status.source_dir && (
              <Alert tone="info" title="Source non configurée">
                Définissez NOVA_SOURCE_DIR dans /etc/nova/nova.env (chemin du dépôt cloné), puis relancez l'installation.
              </Alert>
            )}
          </div>
        ) : null}
      </Card>

      {actionMessage && (
        <Alert tone="success" action={<button type="button" className="btn-icon h-6 w-6" onClick={() => setActionMessage(null)} aria-label="Fermer"><X size={13} /></button>}>
          {actionMessage}
        </Alert>
      )}
      {actionError && (
        <Alert tone="danger" title="Opération refusée" action={<button type="button" className="btn-icon h-6 w-6" onClick={() => setActionError(null)} aria-label="Fermer"><X size={13} /></button>}>
          {actionError}
        </Alert>
      )}

      <Card title="Opération de mise à jour" subtitle="Progression en direct" icon={<Terminal size={16} />}>
        {selectedTask ? (
          <>
            <div className="flex flex-wrap items-start justify-between gap-2">
              <p className="text-sm font-semibold text-text">{selectedTask.title}</p>
              <Badge tone={selectedTask.status === 'running' ? 'info' : selectedTask.status === 'success' ? 'success' : 'danger'} dot pulse={selectedTask.status === 'running'}>
                {selectedTask.status === 'running' ? 'En cours' : selectedTask.status === 'success' ? 'Terminée' : 'En échec'}
              </Badge>
            </div>
            <dl className="mt-3 grid grid-cols-2 gap-x-4 gap-y-2 text-xs">
              <div>
                <dt className="text-muted">Démarrée</dt>
                <dd className="mt-0.5 text-text">{formatDate(selectedTask.created_at)}</dd>
              </div>
              <div>
                <dt className="text-muted">Terminée</dt>
                <dd className="mt-0.5 text-text">{selectedTask.finished_at ? formatDate(selectedTask.finished_at) : '—'}</dd>
              </div>
              <div>
                <dt className="text-muted">Code de sortie</dt>
                <dd className="mt-0.5 font-mono text-text">{selectedTask.returncode !== null && selectedTask.returncode !== undefined ? selectedTask.returncode : '—'}</dd>
              </div>
              <div>
                <dt className="text-muted">Lancée par</dt>
                <dd className="mt-0.5 text-text">{selectedTask.created_by || '—'}</dd>
              </div>
            </dl>
            {selectedTask.error && (
              <Alert tone="danger" className="mt-3" title="Échec de l'opération">{selectedTask.error}</Alert>
            )}
            {selectedTask.status === 'running' && (
              <Alert tone="info" className="mt-3">La mise à jour s'exécute en arrière-plan. NOVA va redémarrer à la fin.</Alert>
            )}
            <pre ref={outputRef} className="code-block mt-3 max-h-72 min-h-[110px] overflow-auto whitespace-pre-wrap" aria-live="polite">
              {outputLines.length > 0 ? outputLines.join('\n') : selectedTask.status === 'running' ? 'En attente de la sortie…' : 'Aucune sortie enregistrée.'}
            </pre>
          </>
        ) : (
          <EmptyState compact icon={<Terminal size={18} />} title="Aucune opération" description="Lancez une mise à jour pour suivre la progression en direct." />
        )}

        <div className="mt-4">
          <Button
            variant="primary"
            icon={<Download size={14} />}
            disabled={!canUpdate}
            loading={starting}
            onClick={() => void startUpdate()}
            className="w-full sm:w-auto"
          >
            Mettre à jour NOVA
          </Button>
          <p className="mt-2 text-[11px] leading-relaxed text-muted">
            {busy ? 'Une opération est déjà en cours : attendez sa fin.' : 'Exécute git pull (si dépôt) puis update.sh. NOVA redémarre automatiquement à la fin.'}
          </p>
        </div>
      </Card>

      {tasks.length > 0 && (
        <Card title="Historique des mises à jour" subtitle="Opérations lancées depuis NOVA" icon={<Clock size={16} />}>
          <ul className="max-h-60 space-y-2 overflow-y-auto pr-1">
            {tasks.map((task) => (
              <li key={task.id}>
                <button
                  type="button"
                  onClick={() => setSelectedTaskId(task.id)}
                  className={cn('flex w-full items-start justify-between gap-3 rounded-xl border px-3 py-2.5 text-left transition-colors', selectedTaskId === task.id ? 'border-primary/40 bg-primary/10' : 'border-border/60 bg-surface/40 hover:border-border hover:bg-surface')}
                >
                  <span className="min-w-0">
                    <span className="block truncate text-sm font-medium text-text">{task.title}</span>
                    <span className="mt-0.5 block text-[11px] text-muted">{task.kind} · {formatDate(task.created_at)}{task.created_by ? ` · ${task.created_by}` : ''}</span>
                  </span>
                  <Badge tone={task.status === 'running' ? 'info' : task.status === 'success' ? 'success' : 'danger'} dot>
                    {task.status === 'running' ? 'En cours' : task.status === 'success' ? 'Terminée' : 'En échec'}
                  </Badge>
                </button>
              </li>
            ))}
          </ul>
        </Card>
      )}
    </div>
  );
}

/* ================================================================== Sécurité */
function SecuritySection() {
  const [currentPassword, setCurrentPassword] = useState('');
  const [newPassword, setNewPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [passwordLoading, setPasswordLoading] = useState(false);
  const [passwordError, setPasswordError] = useState<string | null>(null);
  const [passwordSuccess, setPasswordSuccess] = useState<string | null>(null);

  const [sessions, setSessions] = useState<SessionItem[]>([]);
  const [sessionsLoading, setSessionsLoading] = useState(true);
  const [sessionsError, setSessionsError] = useState<string | null>(null);
  const [revokeTarget, setRevokeTarget] = useState<SessionItem | null>(null);
  const [revoking, setRevoking] = useState(false);
  const [sessionFeedback, setSessionFeedback] = useState<{ tone: 'success' | 'danger'; text: string } | null>(null);

  const loadSessions = useCallback(async () => {
    setSessionsLoading(true);
    try {
      const response = await api<{ sessions: SessionItem[] }>('/auth/sessions');
      setSessions(response.sessions);
      setSessionsError(null);
    } catch (err) {
      setSessionsError(errorMessage(err));
    } finally {
      setSessionsLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadSessions();
  }, [loadSessions]);

  const submitPassword = async (event: FormEvent) => {
    event.preventDefault();
    setPasswordError(null);
    setPasswordSuccess(null);
    if (!currentPassword || !newPassword || !confirmPassword) {
      setPasswordError('Veuillez remplir tous les champs.');
      return;
    }
    if (newPassword.length < 10) {
      setPasswordError('Le nouveau mot de passe doit contenir au moins 10 caractères.');
      return;
    }
    if (newPassword !== confirmPassword) {
      setPasswordError('La confirmation ne correspond pas au nouveau mot de passe.');
      return;
    }
    if (newPassword === currentPassword) {
      setPasswordError('Le nouveau mot de passe doit être différent de l’actuel.');
      return;
    }
    setPasswordLoading(true);
    try {
      const response = await api<{ ok: boolean; message: string; revoked_sessions: number }>('/auth/password', {
        method: 'POST',
        json: { current_password: currentPassword, new_password: newPassword },
      });
      setPasswordSuccess(
        `${response.message}${response.revoked_sessions > 0 ? ` (${response.revoked_sessions} session(s) fermée(s))` : ''}`,
      );
      setCurrentPassword('');
      setNewPassword('');
      setConfirmPassword('');
      await loadSessions();
    } catch (err) {
      setPasswordError(errorMessage(err));
    } finally {
      setPasswordLoading(false);
    }
  };

  const confirmRevoke = async () => {
    const target = revokeTarget;
    if (!target) return;
    setRevokeTarget(null);
    setRevoking(true);
    setSessionFeedback(null);
    try {
      await api(`/auth/sessions/${target.id}`, { method: 'DELETE' });
      if (target.current) {
        window.dispatchEvent(new CustomEvent('nova:unauthorized'));
        return;
      }
      setSessionFeedback({ tone: 'success', text: 'Session révoquée. L’appareil devra se reconnecter.' });
      await loadSessions();
    } catch (err) {
      setSessionFeedback({ tone: 'danger', text: errorMessage(err) });
    } finally {
      setRevoking(false);
    }
  };

  return (
    <div className="space-y-5">
      <Card
        title="Mot de passe"
        subtitle="Le mot de passe est haché avec Argon2id. Les autres sessions sont déconnectées après modification."
        icon={<KeyRound size={16} />}
      >
        <form onSubmit={(event) => void submitPassword(event)} className="max-w-xl space-y-4" noValidate>
          {passwordError && (
            <Alert tone="danger" title="Modification impossible">
              {passwordError}
            </Alert>
          )}
          {passwordSuccess && (
            <Alert tone="success" title="Mot de passe modifié">
              {passwordSuccess}
            </Alert>
          )}
          <Input
            id="pwd-current"
            type="password"
            label="Mot de passe actuel"
            value={currentPassword}
            onChange={(event) => setCurrentPassword(event.target.value)}
            autoComplete="current-password"
          />
          <div className="grid gap-4 sm:grid-cols-2">
            <Input
              id="pwd-new"
              type="password"
              label="Nouveau mot de passe"
              value={newPassword}
              onChange={(event) => setNewPassword(event.target.value)}
              autoComplete="new-password"
              hint="Min. 10 caractères, 3 types de caractères, sans votre nom d’utilisateur."
            />
            <Input
              id="pwd-confirm"
              type="password"
              label="Confirmer le nouveau mot de passe"
              value={confirmPassword}
              onChange={(event) => setConfirmPassword(event.target.value)}
              autoComplete="new-password"
              error={confirmPassword.length > 0 && confirmPassword !== newPassword ? 'Les mots de passe ne correspondent pas.' : null}
            />
          </div>
          <Button type="submit" variant="primary" icon={<ShieldCheck size={15} />} loading={passwordLoading}>
            Modifier le mot de passe
          </Button>
        </form>
      </Card>

      <Card
        title="Sessions actives"
        subtitle="Appareils et navigateurs actuellement connectés à votre compte."
        icon={<Laptop size={16} />}
        actions={
          <Button
            size="sm"
            variant="ghost"
            icon={<RefreshCw size={13} className={sessionsLoading ? 'animate-spin' : ''} />}
            onClick={() => void loadSessions()}
            disabled={sessionsLoading}
          >
            Actualiser
          </Button>
        }
        padded={false}
      >
        {sessionFeedback && (
          <div className="px-4 pt-4">
            <Alert tone={sessionFeedback.tone}>{sessionFeedback.text}</Alert>
          </div>
        )}
        {sessionsError && (
          <div className="px-4 pt-4">
            <Alert tone="danger" title="Impossible de charger les sessions">
              {sessionsError}
            </Alert>
          </div>
        )}
        {sessionsLoading && sessions.length === 0 ? (
          <div className="flex items-center justify-center gap-2 py-10 text-sm text-muted">
            <Spinner size={16} /> Chargement des sessions…
          </div>
        ) : sessions.length === 0 ? (
          <EmptyState icon={<Laptop size={20} />} title="Aucune session active" description="Aucune session valide n’a été trouvée pour votre compte." compact />
        ) : (
          <div className="overflow-x-auto">
            <table className="table-pro min-w-[760px]">
              <thead>
                <tr>
                  <th>Appareil / navigateur</th>
                  <th>Adresse IP</th>
                  <th>Connexion</th>
                  <th>Dernière activité</th>
                  <th>Statut</th>
                  <th className="text-right">Action</th>
                </tr>
              </thead>
              <tbody>
                {sessions.map((session) => (
                  <tr key={session.id}>
                    <td>
                      <span
                        className="block max-w-[260px] truncate text-xs text-text"
                        title={session.user_agent ?? 'Client inconnu'}
                      >
                        {session.user_agent || 'Client inconnu'}
                      </span>
                    </td>
                    <td className="font-mono text-xs text-muted">{session.ip_address || '—'}</td>
                    <td className="text-xs text-muted">{formatDate(session.created_at)}</td>
                    <td className="text-xs text-muted">{formatDate(session.last_seen_at)}</td>
                    <td>
                      {session.current ? <Badge tone="primary">Session actuelle</Badge> : <Badge tone="muted">Active</Badge>}
                    </td>
                    <td className="text-right">
                      <Button
                        size="sm"
                        variant="danger"
                        loading={revoking && revokeTarget === null && session.current}
                        onClick={() => setRevokeTarget(session)}
                      >
                        Révoquer
                      </Button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>

      <ConfirmDialog
        open={revokeTarget !== null}
        title="Révoquer cette session ?"
        tone="danger"
        confirmLabel="Révoquer"
        loading={revoking}
        onCancel={() => setRevokeTarget(null)}
        onConfirm={() => void confirmRevoke()}
        message={
          revokeTarget?.current
            ? 'Vous allez fermer votre session actuelle. Vous serez redirigé vers la page de connexion.'
            : 'Cet appareil devra saisir à nouveau ses identifiants pour accéder à NOVA.'
        }
      >
        {revokeTarget && (
          <div className="rounded-xl border border-border bg-surface/60 px-3.5 py-3 text-xs text-muted">
            <p className="break-words">{revokeTarget.user_agent || 'Client inconnu'}</p>
            <p className="mt-1 font-mono">
              {revokeTarget.ip_address || 'IP inconnue'} · depuis {formatDate(revokeTarget.created_at)}
            </p>
          </div>
        )}
      </ConfirmDialog>
    </div>
  );
}

/* ================================================================== Mode alpha */
function AlphaSection() {
  const { prefs, updatePreferences } = usePreferences();
  return (
    <Card
      title="Mode Alpha"
      subtitle="Voir les fonctions encore en fabrication, avant tout le monde."
      icon={<FlaskConical size={16} />}
    >
      <Toggle
        checked={prefs.alpha === 1}
        onChange={(value) => updatePreferences({ alpha: value ? 1 : 0 })}
        label="Afficher les fonctions alpha"
        description="NOVA AI Studio n’est pas terminé : il est fermé par défaut. En activant le mode Alpha, vous voyez ces pages en avant-première. Attention : des bugs sont encore possibles, ne les utilisez pas en production."
      />
    </Card>
  );
}

/* ================================================================== Confidentialité IA */
function AiAutonomySection() {
  const { prefs, updatePreferences } = usePreferences();
  const { hasPerm } = useAuth();
  if (!hasPerm('ai.view')) return null;
  return (
    <Card title="Autonomie de l'agent IA" subtitle="Niveau 0 = suggérer seulement (par défaut). Niveau 1 = exécution automatique des commandes en lecture seule. Il n'existe pas de niveau « tout automatique »." icon={<Bot size={16} />}>
      <Toggle
        checked={prefs.autonomy === 1}
        onChange={(value) => updatePreferences({ autonomy: value ? 1 : 0 })}
        label="Activer l'exécution automatique en lecture seule"
        description="Les commandes modifiantes demandent toujours une confirmation explicite."
      />
    </Card>
  );
}

function AiPrivacySection() {
  const { hasPerm } = useAuth();
  const [open, setOpen] = useState(false);
  const [loading, setLoading] = useState(false);
  const [message, setMessage] = useState<{ tone: 'success' | 'danger'; text: string } | null>(null);

  if (!hasPerm('ai.manage')) return null;

  const clear = async () => {
    setLoading(true);
    setMessage(null);
    try {
      const result = await aiLocalApi.clearPrivacy();
      setMessage({
        tone: 'success',
        text: `Effacement terminé : ${result.conversations} conversation(s) et ${result.documents} document(s) supprimés.`,
      });
      setOpen(false);
    } catch (issue) {
      setMessage({ tone: 'danger', text: errorMessage(issue) });
    } finally {
      setLoading(false);
    }
  };

  return (
    <Card
      title="Confidentialité IA"
      subtitle="Les conversations et la base de connaissances restent sur ce serveur. Aucune donnée ne part vers un service externe."
      icon={<Sparkles size={16} />}
    >
      <div className="space-y-3">
        {message && <Alert tone={message.tone}>{message.text}</Alert>}
        <p className="text-sm leading-relaxed text-muted">
          « Tout effacer » supprime l’historique des conversations et l’index de connaissances de Mon IA locale. Les
          modèles téléchargés ne sont pas supprimés.
        </p>
        <div className="flex flex-wrap items-center gap-2">
          <Button variant="danger" icon={<Trash2 size={15} />} onClick={() => setOpen(true)}>
            Tout effacer
          </Button>
          <Link to="/ai/local" className="text-xs text-primary underline">
            Ouvrir Mon IA locale
          </Link>
        </div>
      </div>

      <ConfirmDialog
        open={open}
        title="Tout effacer pour Mon IA locale ?"
        message="L’historique des conversations et l’index de la base de connaissances seront supprimés définitivement. Cette action est irréversible."
        tone="danger"
        confirmLabel="Tout effacer"
        loading={loading}
        onCancel={() => setOpen(false)}
        onConfirm={() => void clear()}
      />
    </Card>
  );
}

/* ================================================================== Utilisateurs */
type UserModalState = { mode: 'create' } | { mode: 'edit'; user: User };

function UserFormModal({
  state,
  currentUserId,
  onClose,
  onSaved,
}: {
  state: UserModalState | null;
  currentUserId: number | undefined;
  onClose: () => void;
  onSaved: (message: string) => void;
}) {
  const isEdit = state?.mode === 'edit';
  const editing = state?.mode === 'edit' ? state.user : null;
  const isSelf = Boolean(editing && currentUserId !== undefined && editing.id === currentUserId);

  const [username, setUsername] = useState('');
  const [role, setRole] = useState<RoleId>('viewer');
  const [password, setPassword] = useState('');
  const [isActive, setIsActive] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!state) return;
    setError(null);
    setPassword('');
    setSaving(false);
    if (state.mode === 'edit') {
      setUsername(state.user.username);
      setRole((state.user.role as RoleId) || 'viewer');
      setIsActive(state.user.is_active);
    } else {
      setUsername('');
      setRole('viewer');
      setIsActive(true);
    }
  }, [state]);

  const submit = async () => {
    if (!state) return;
    setError(null);
    if (state.mode === 'create') {
      const name = username.trim();
      if (!/^[A-Za-z0-9_.-]{3,32}$/.test(name)) {
        setError('Nom d’utilisateur invalide (3 à 32 caractères : lettres, chiffres, . _ -).');
        return;
      }
      if (password.length < 10) {
        setError('Le mot de passe doit contenir au moins 10 caractères.');
        return;
      }
      setSaving(true);
      try {
        await api('/users', { method: 'POST', json: { username: name, role, password } });
        onSaved(`Utilisateur « ${name} » créé avec le rôle ${ROLE_META[role]?.label ?? role}.`);
        onClose();
      } catch (err) {
        setError(errorMessage(err));
      } finally {
        setSaving(false);
      }
      return;
    }

    const user = state.user;
    const payload: { role?: string; is_active?: boolean; password?: string } = {};
    if (role !== user.role) payload.role = role;
    if (isActive !== user.is_active) payload.is_active = isActive;
    if (password) {
      if (password.length < 10) {
        setError('Le nouveau mot de passe doit contenir au moins 10 caractères.');
        return;
      }
      payload.password = password;
    }
    if (Object.keys(payload).length === 0) {
      setError('Aucune modification à enregistrer.');
      return;
    }
    setSaving(true);
    try {
      await api(`/users/${user.id}`, { method: 'PATCH', json: payload });
      onSaved(`Utilisateur « ${user.username} » mis à jour.`);
      onClose();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal
      open={state !== null}
      onClose={saving ? () => undefined : onClose}
      title={isEdit ? `Modifier « ${editing?.username ?? ''} »` : 'Nouvel utilisateur'}
      subtitle={isEdit ? 'Rôle, activation du compte et réinitialisation du mot de passe.' : 'Créez un compte pour accéder à NOVA Server Manager.'}
      icon={isEdit ? <Pencil size={18} /> : <UserPlus size={18} />}
      footer={
        <>
          <Button variant="secondary" onClick={onClose} disabled={saving}>
            Annuler
          </Button>
          <Button variant="primary" onClick={() => void submit()} loading={saving}>
            {isEdit ? 'Enregistrer' : 'Créer le compte'}
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        {error && (
          <Alert tone="danger" title="Action impossible">
            {error}
          </Alert>
        )}
        {isEdit && editing ? (
          <div>
            <p className="label">Nom d’utilisateur</p>
            <p className="font-mono text-sm text-text">{editing.username}</p>
          </div>
        ) : (
          <Input
            id="user-new-username"
            label="Nom d’utilisateur"
            value={username}
            onChange={(event) => setUsername(event.target.value)}
            placeholder="ex. technicien"
            autoComplete="off"
            hint="3 à 32 caractères : lettres, chiffres, point, tiret, tiret bas."
          />
        )}

        <div>
          <label className="label" htmlFor="user-form-role">
            Rôle
          </label>
          <select
            id="user-form-role"
            className="input"
            value={role}
            onChange={(event) => {
              const value = event.target.value;
              if (value === 'admin' || value === 'operator' || value === 'viewer') setRole(value);
            }}
          >
            <option value="viewer">Lecteur — consultation uniquement</option>
            <option value="operator">Opérateur — actions, terminal, fichiers, sauvegardes</option>
            <option value="admin">Administrateur — contrôle total (comptes, audit, paramètres)</option>
          </select>
          <p className="mt-1.5 text-xs text-muted">{ROLE_META[role]?.description}</p>
        </div>

        {isEdit && (
          <div className="rounded-xl border border-border bg-surface/60 p-3.5">
            <Toggle
              checked={isActive}
              onChange={setIsActive}
              disabled={isSelf}
              label="Compte actif"
              description={
                isSelf
                  ? 'Vous ne pouvez pas désactiver votre propre compte.'
                  : 'Un compte désactivé ne peut plus se connecter et ses sessions sont révoquées immédiatement.'
              }
            />
          </div>
        )}

        <Input
          id="user-form-password"
          type="password"
          label={isEdit ? 'Nouveau mot de passe (optionnel)' : 'Mot de passe'}
          value={password}
          onChange={(event) => setPassword(event.target.value)}
          autoComplete="new-password"
          hint={
            isEdit
              ? 'Laisser vide pour conserver le mot de passe actuel. Min. 10 caractères, 3 types de caractères.'
              : 'Min. 10 caractères et 3 types de caractères (minuscules, majuscules, chiffres, symboles), sans le nom d’utilisateur.'
          }
        />
      </div>
    </Modal>
  );
}

function UsersSection() {
  const { user: currentUser } = useAuth();
  const [users, setUsers] = useState<User[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<{ tone: 'success' | 'danger'; text: string } | null>(null);
  const [modalState, setModalState] = useState<UserModalState | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<User | null>(null);
  const [deleting, setDeleting] = useState(false);

  const loadUsers = useCallback(async () => {
    setLoading(true);
    try {
      const response = await api<{ users: User[] }>('/users');
      setUsers(response.users);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadUsers();
  }, [loadUsers]);

  const confirmDelete = async () => {
    const target = deleteTarget;
    if (!target) return;
    setDeleting(true);
    setFeedback(null);
    try {
      await api(`/users/${target.id}`, { method: 'DELETE' });
      setFeedback({ tone: 'success', text: `Utilisateur « ${target.username} » supprimé.` });
      setDeleteTarget(null);
      await loadUsers();
    } catch (err) {
      setDeleteTarget(null);
      setFeedback({ tone: 'danger', text: errorMessage(err) });
    } finally {
      setDeleting(false);
    }
  };

  return (
    <div className="space-y-5">
      <Card
        title="Comptes utilisateurs"
        subtitle="Créez des comptes à privilèges limités (lecteur, opérateur, administrateur)."
        icon={<Users size={16} />}
        actions={
          <>
            <Button
              size="sm"
              variant="ghost"
              icon={<RefreshCw size={13} className={loading ? 'animate-spin' : ''} />}
              onClick={() => void loadUsers()}
              disabled={loading}
            >
              Actualiser
            </Button>
            <Button size="sm" variant="primary" icon={<UserPlus size={14} />} onClick={() => setModalState({ mode: 'create' })}>
              Ajouter un utilisateur
            </Button>
          </>
        }
        padded={false}
      >
        {feedback && (
          <div className="px-4 pt-4">
            <Alert tone={feedback.tone}>{feedback.text}</Alert>
          </div>
        )}
        {error && (
          <div className="px-4 pt-4">
            <Alert tone="danger" title="Impossible de charger les utilisateurs">
              {error}
            </Alert>
          </div>
        )}
        {loading && users.length === 0 ? (
          <div className="flex items-center justify-center gap-2 py-10 text-sm text-muted">
            <Spinner size={16} /> Chargement des utilisateurs…
          </div>
        ) : users.length === 0 ? (
          <EmptyState icon={<Users size={20} />} title="Aucun utilisateur" compact />
        ) : (
          <div className="overflow-x-auto">
            <table className="table-pro min-w-[720px]">
              <thead>
                <tr>
                  <th>Utilisateur</th>
                  <th>Rôle</th>
                  <th>Statut</th>
                  <th>Dernière connexion</th>
                  <th className="text-right">Actions</th>
                </tr>
              </thead>
              <tbody>
                {users.map((account) => {
                  const meta = ROLE_META[account.role] ?? { label: account.role, tone: 'muted' as BadgeTone };
                  const isSelf = currentUser?.id === account.id;
                  return (
                    <tr key={account.id}>
                      <td>
                        <div className="flex items-center gap-2">
                          <span className="font-mono text-xs font-semibold text-text">{account.username}</span>
                          {isSelf && <Badge tone="info">Vous</Badge>}
                        </div>
                      </td>
                      <td>
                        <Badge tone={meta.tone}>{meta.label}</Badge>
                      </td>
                      <td>
                        {account.is_active ? (
                          <Badge tone="success" dot>
                            Actif
                          </Badge>
                        ) : (
                          <Badge tone="muted" dot>
                            Désactivé
                          </Badge>
                        )}
                      </td>
                      <td className="text-xs text-muted">
                        {account.last_login_at ? formatDate(account.last_login_at) : 'Jamais connecté'}
                      </td>
                      <td>
                        <div className="flex items-center justify-end gap-1.5">
                          <Button
                            size="sm"
                            variant="secondary"
                            icon={<Pencil size={13} />}
                            onClick={() => setModalState({ mode: 'edit', user: account })}
                          >
                            Modifier
                          </Button>
                          <Button
                            size="sm"
                            variant="ghost"
                            icon={<Trash2 size={13} />}
                            disabled={isSelf}
                            title={isSelf ? 'Vous ne pouvez pas supprimer votre propre compte.' : 'Supprimer cet utilisateur'}
                            onClick={() => setDeleteTarget(account)}
                          >
                            Supprimer
                          </Button>
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </Card>

      <Alert tone="info" title="Bonnes pratiques de sécurité">
        Accordez le rôle « Lecteur » par défaut. Réservez « Administrateur » aux seules personnes qui gèrent les
        comptes et la sécurité. Chaque action administrative est enregistrée dans le journal d’audit.
      </Alert>

      <UserFormModal
        state={modalState}
        currentUserId={currentUser?.id}
        onClose={() => setModalState(null)}
        onSaved={(message) => {
          setFeedback({ tone: 'success', text: message });
          void loadUsers();
        }}
      />

      <ConfirmDialog
        open={deleteTarget !== null}
        title={deleteTarget ? `Supprimer « ${deleteTarget.username} » ?` : 'Supprimer l’utilisateur ?'}
        tone="danger"
        confirmLabel="Supprimer définitivement"
        loading={deleting}
        onCancel={() => setDeleteTarget(null)}
        onConfirm={() => void confirmDelete()}
        message={
          <span>
            Le compte <span className="font-mono text-xs text-text">{deleteTarget?.username}</span> sera supprimé et
            toutes ses sessions seront fermées. Cette action est irréversible.
          </span>
        }
      />
    </div>
  );
}

/* ================================================================== Audit */
function AuditSection() {
  const [entries, setEntries] = useState<AuditEntry[]>([]);
  const [total, setTotal] = useState(0);
  const [limit, setLimit] = useState(100);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const loadAudit = useCallback(async () => {
    setLoading(true);
    try {
      const response = await api<{ total: number; entries: AuditEntry[] }>(`/audit?limit=${limit}`);
      setEntries(response.entries);
      setTotal(response.total);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, [limit]);

  useEffect(() => {
    void loadAudit();
  }, [loadAudit]);

  return (
    <Card
      title="Journal d’audit"
      subtitle="Connexions, actions administratives, services, terminal, fichiers, sauvegardes et alimentation."
      icon={<ScrollText size={16} />}
      actions={
        <>
          <select
            aria-label="Nombre d’entrées à afficher"
            className="input input-sm w-auto"
            value={limit}
            onChange={(event) => setLimit(Number(event.target.value))}
          >
            <option value={50}>50 dernières</option>
            <option value={100}>100 dernières</option>
            <option value={200}>200 dernières</option>
            <option value={500}>500 dernières</option>
          </select>
          <Button
            size="sm"
            variant="ghost"
            icon={<RefreshCw size={13} className={loading ? 'animate-spin' : ''} />}
            onClick={() => void loadAudit()}
            disabled={loading}
          >
            Actualiser
          </Button>
        </>
      }
      padded={false}
    >
      {error && (
        <div className="px-4 pt-4">
          <Alert tone="danger" title="Impossible de charger le journal d’audit">
            {error}
          </Alert>
        </div>
      )}
      <div className="px-4 pt-3 text-[11px] text-muted">
        {total.toLocaleString('fr-FR')} entrée(s) au total · {entries.length} affichée(s)
      </div>
      {loading && entries.length === 0 ? (
        <div className="flex items-center justify-center gap-2 py-10 text-sm text-muted">
          <Spinner size={16} /> Chargement du journal d’audit…
        </div>
      ) : entries.length === 0 ? (
        <EmptyState icon={<ScrollText size={20} />} title="Aucune entrée d’audit" description="Les opérations administratives apparaîtront ici." compact />
      ) : (
        <div className="mt-2 overflow-x-auto">
          <table className="table-pro min-w-[900px]">
            <thead>
              <tr>
                <th>Date</th>
                <th>Utilisateur</th>
                <th>Action</th>
                <th>Cible</th>
                <th>Résultat</th>
                <th>IP</th>
                <th>Détail</th>
              </tr>
            </thead>
            <tbody>
              {entries.map((entry) => (
                <tr key={entry.id}>
                  <td className="whitespace-nowrap text-xs text-muted">{formatDate(entry.created_at)}</td>
                  <td className="font-mono text-xs">{entry.username || '—'}</td>
                  <td>
                    <span className="rounded-md bg-surface px-1.5 py-0.5 font-mono text-[11px] text-text">
                      {entry.action}
                    </span>
                  </td>
                  <td className="max-w-[200px]">
                    <span className="block truncate font-mono text-[11px] text-muted" title={entry.target ?? ''}>
                      {entry.target || '—'}
                    </span>
                  </td>
                  <td>
                    {entry.success ? (
                      <Badge tone="success">Succès</Badge>
                    ) : (
                      <Badge tone="danger">Échec</Badge>
                    )}
                  </td>
                  <td className="font-mono text-[11px] text-muted">{entry.ip_address || '—'}</td>
                  <td className="max-w-[280px]">
                    <span
                      className="block truncate font-mono text-[11px] text-muted"
                      title={entry.detail ?? ''}
                    >
                      {entry.detail || '—'}
                    </span>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Card>
  );
}

/* ================================================================== Sauvegardes */
function BackupsSection() {
  const backupPoints = [
    'Les archives sont stockées sur le serveur dans /var/lib/nova/backups avec des permissions restrictives (600) et une empreinte SHA-256 vérifiée à chaque restauration.',
    'Types disponibles : monde Minecraft (cohérence RCON save-off / save-all / save-on), configuration Minecraft, mods, bot Discord (sans .env, jetons ni node_modules), configuration NOVA et fichiers sélectionnés.',
    'Une copie de sécurité est créée automatiquement avant chaque restauration et avant les modifications ou suppressions importantes (dossier backups/auto).',
    'Bot Discord : la sauvegarde et la restauration passent par un helper root dédié. Le fichier .env n’est jamais lu, archivé ni écrasé.',
    'Configuration NOVA : le dossier /etc/nova est restauré ; la base SQLite reste dans l’archive et n’est pas remplacée pendant l’exécution du service.',
    'Droits : consultation pour tous les rôles ; création, restauration, téléchargement et suppression réservés aux opérateurs et administrateurs (permission backups.manage).',
  ];

  return (
    <div className="space-y-5">
      <Card
        title="Sauvegardes du serveur"
        subtitle="Créez, restaurez et téléchargez vos sauvegardes depuis la page dédiée."
        icon={<Archive size={16} />}
        actions={
          <Link to="/backups" className="btn-primary btn-sm">
            Ouvrir les sauvegardes
          </Link>
        }
      >
        <ul className="space-y-3">
          {backupPoints.map((point) => (
            <li key={point} className="flex items-start gap-2.5 text-sm leading-relaxed text-muted">
              <CheckCircle2 size={16} className="mt-0.5 shrink-0 text-success" />
              <span>{point}</span>
            </li>
          ))}
        </ul>
      </Card>

      <Alert tone="info" title="Conseil">
        Programmez des sauvegardes régulières du monde Minecraft et téléchargez-les hors du serveur. Testez une
        restauration sur un environnement de test avant d’en avoir besoin en situation réelle.
      </Alert>
    </div>
  );
}

/* ================================================================== Page */
export default function SettingsPage() {
  const { hasPerm } = useAuth();
  const { saving } = usePreferences();
  const [searchParams, setSearchParams] = useSearchParams();
  const requestedTab = searchParams.get('tab');
  const [tab, setTab] = useState(requestedTab || 'appearance');
  const t = useT();

  const tabs: TabItem[] = [
    { id: 'appearance', label: t('settings.tab.appearance'), icon: <Palette size={15} /> },
    { id: 'language', label: t('settings.tab.language'), icon: <Languages size={15} /> },
    { id: 'interface', label: t('settings.tab.interface'), icon: <SlidersHorizontal size={15} /> },
    { id: 'terminal', label: t('settings.tab.terminal'), icon: <SquareTerminal size={15} /> },
    { id: 'server', label: t('settings.tab.server'), icon: <Server size={15} /> },
    { id: 'security', label: t('settings.tab.security'), icon: <ShieldCheck size={15} /> },
  ];
  if (hasPerm('users.manage')) {
    tabs.push({ id: 'users', label: t('settings.tab.users'), icon: <Users size={15} /> });
  }
  if (hasPerm('audit.view')) {
    tabs.push({ id: 'audit', label: t('settings.tab.audit'), icon: <ScrollText size={15} /> });
  }
  tabs.push({ id: 'backups', label: t('settings.tab.backups'), icon: <Archive size={15} /> });
  tabs.push({ id: 'update', label: t('settings.tab.update'), icon: <RefreshCw size={15} /> });

  const activeTab = tabs.some((item) => item.id === tab) ? tab : 'appearance';

  // Lien direct depuis le menu utilisateur : /settings?tab=security
  useEffect(() => {
    if (requestedTab && requestedTab !== tab && tabs.some((item) => item.id === requestedTab)) {
      setTab(requestedTab);
    }
  }, [requestedTab, tab, tabs]);

  const changeTab = (next: string) => {
    setTab(next);
    const params = new URLSearchParams(searchParams);
    params.set('tab', next);
    setSearchParams(params, { replace: true });
  };

  return (
    <div>
      <PageHeader
        title={t('nav.settings')}
        subtitle="Personnalisez l’interface et le terminal, et gérez la sécurité de votre compte."
        icon={<Settings size={21} />}
        badge={
          <Badge tone={saving ? 'info' : 'muted'} dot pulse={saving}>
            {saving ? 'Enregistrement…' : 'Sauvegarde automatique'}
          </Badge>
        }
      />

      <Tabs tabs={tabs} active={activeTab} onChange={changeTab} className="mb-5" />

      <div className="animate-fade-in">
        {activeTab === 'appearance' && <AppearanceSection />}
        {activeTab === 'language' && <LanguageSection />}
        {activeTab === 'interface' && (
          <div className="space-y-5">
            <AlphaSection />
            <InterfaceSection />
          </div>
        )}
        {activeTab === 'terminal' && <TerminalSection />}
        {activeTab === 'server' && <ServerSection />}
        {activeTab === 'security' && (
          <div className="space-y-5">
            <SecuritySection />
            <AiAutonomySection />
            <AiPrivacySection />
          </div>
        )}
        {activeTab === 'users' && hasPerm('users.manage') && <UsersSection />}
        {activeTab === 'audit' && hasPerm('audit.view') && <AuditSection />}
        {activeTab === 'backups' && <BackupsSection />}
        {activeTab === 'update' && <AppUpdateSection />}
      </div>
    </div>
  );
}
