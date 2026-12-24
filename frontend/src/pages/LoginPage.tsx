import { useRef, useState, type FormEvent, type KeyboardEvent } from 'react';
import { useNavigate } from 'react-router-dom';
import {
  Activity,
  ArrowRight,
  CircleAlert,
  Eye,
  EyeOff,
  Gamepad2,
  LockKeyhole,
  Server,
  ShieldCheck,
  SquareTerminal,
  User as UserIcon,
} from 'lucide-react';
import { NeonLogo, NeonSignature, useNeonEffects } from '../components/NeonSignature';
import { Button, cn } from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import { errorMessage } from '../services/format';

const FEATURES = [
  { icon: SquareTerminal, title: 'Terminal Linux réel', text: 'Sessions bash interactives, PTY, onglets multiples.' },
  { icon: Gamepad2, title: 'Minecraft, Discord, Playit', text: 'Contrôle des services, console RCON, journaux en direct.' },
  { icon: Activity, title: 'Surveillance temps réel', text: 'CPU, RAM, disque, réseau et processus en direct.' },
  { icon: ShieldCheck, title: 'Sécurité renforcée', text: 'Argon2id, sessions protégées, actions contrôlées et auditées.' },
];

/** Quatre traits de la signature NEON (rouge, jaune, vert, bleu), décoratifs. */
function SignatureTicks() {
  const { effects } = useNeonEffects();
  const tones = ['bg-danger', 'bg-warning', 'bg-success', 'bg-primary'];
  return (
    <span className="flex items-center gap-1" aria-hidden="true">
      {tones.map((tone) => (
        <span
          key={tone}
          className={cn('h-1.5 w-8 rounded-full', tone, effects === 'none' ? 'opacity-40' : 'opacity-90')}
        />
      ))}
    </span>
  );
}

/** Ligne d'état technique, en mono majuscules espacées. */
function StatusLine({ desktop }: { desktop: boolean }) {
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1 font-mono text-[11px] uppercase tracking-[0.24em] text-muted">
      <span className="flex items-center gap-2">
        <span className="relative flex h-1.5 w-1.5" aria-hidden="true">
          <span className="absolute inline-flex h-full w-full rounded-full bg-success/40" />
          <span className="relative inline-flex h-1.5 w-1.5 rounded-full bg-success" />
        </span>
        Link ready
      </span>
      <span aria-hidden="true">/</span>
      <span>{desktop ? 'Client Windows' : 'Navigateur'}</span>
      <span aria-hidden="true">/</span>
      <span>HTTPS</span>
    </div>
  );
}

/** Équerres décoratives du panneau : quatre coins fins, sans couleur en dur. */
function PanelCorners() {
  return (
    <span aria-hidden="true" className="pointer-events-none absolute inset-0">
      <span className="absolute left-0 top-0 h-3 w-3 border-l border-t border-primary/60" />
      <span className="absolute right-0 top-0 h-3 w-3 border-r border-t border-primary/60" />
      <span className="absolute bottom-0 left-0 h-3 w-3 border-b border-l border-primary/60" />
      <span className="absolute bottom-0 right-0 h-3 w-3 border-b border-r border-primary/60" />
    </span>
  );
}

const FIELD_CLASS =
  'input login-field radius-field min-h-[44px] text-[15px] leading-6 placeholder:text-muted/70';
const LABEL_CLASS = 'mb-1.5 block text-[12px] font-semibold uppercase tracking-wider text-muted';
const HELP_CLASS = 'mt-1.5 text-[13px] leading-relaxed text-muted';
const ERROR_CLASS = 'mt-1.5 flex items-start gap-1.5 text-[13px] leading-relaxed text-danger';

type FieldErrors = { username?: string; password?: string };

export default function LoginPage() {
  const t = useT();
  const navigate = useNavigate();
  const { login } = useAuth();
  const { effects } = useNeonEffects();
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [capsLock, setCapsLock] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [fieldErrors, setFieldErrors] = useState<FieldErrors>({});
  const usernameRef = useRef<HTMLInputElement>(null);
  const passwordRef = useRef<HTMLInputElement>(null);
  const desktop = typeof window !== 'undefined' && Boolean(window.novaDesktop);
  const animated = effects === 'full';

  const validate = (): FieldErrors => {
    const next: FieldErrors = {};
    if (!username.trim()) next.username = t('login.username_required');
    if (!password) next.password = t('login.password_required');
    return next;
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (loading) return;
    setError(null);
    const errors = validate();
    setFieldErrors(errors);
    if (errors.username) {
      usernameRef.current?.focus();
      return;
    }
    if (errors.password) {
      passwordRef.current?.focus();
      return;
    }
    setLoading(true);
    try {
      await login(username.trim(), password);
      navigate('/', { replace: true });
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  };

  // Verr. Maj. : état réel du clavier, jamais une supposition.
  const trackCapsLock = (event: KeyboardEvent<HTMLInputElement>) => {
    if (typeof event.getModifierState !== 'function') return;
    setCapsLock(event.getModifierState('CapsLock'));
  };

  return (
    <div className="relative min-h-screen overflow-hidden">
      <NeonSignature />

      {/* Trame technique : grille fine + halos, purement décoratif. */}
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-0 opacity-40"
        style={{
          backgroundImage:
            'linear-gradient(rgb(var(--c-border) / 0.35) 1px, transparent 1px), linear-gradient(90deg, rgb(var(--c-border) / 0.35) 1px, transparent 1px)',
          backgroundSize: '56px 56px',
          maskImage: 'radial-gradient(ellipse at 50% 40%, black 15%, transparent 78%)',
          WebkitMaskImage: 'radial-gradient(ellipse at 50% 40%, black 15%, transparent 78%)',
        }}
      />
      <div aria-hidden="true" className="login-halo login-halo--ember" />
      <div aria-hidden="true" className="login-halo login-halo--amber" />
      <div aria-hidden="true" className="login-halo login-halo--blue" />

      <div className="relative mx-auto flex min-h-screen w-full max-w-[1400px] flex-col px-4 py-6 sm:px-8 lg:px-12">
        <header className="flex items-center justify-between gap-4">
          <div className="flex items-center gap-3">
            <NeonLogo size={40} />
            <div className="leading-none">
              <p className="text-base font-extrabold tracking-[0.24em] text-text">NOVA</p>
              <p className="mt-1 font-mono text-[11px] uppercase tracking-[0.28em] text-muted">Server Manager</p>
            </div>
          </div>
          <div className="hidden sm:block">
            <StatusLine desktop={desktop} />
          </div>
        </header>

        <main className="grid flex-1 items-center gap-8 py-8 lg:grid-cols-[1.15fr_minmax(360px,440px)] lg:gap-14 lg:py-10">
          {/* Colonne gauche : manifeste + fonctions, masquée sur mobile. */}
          <section className="hidden lg:flex lg:flex-col lg:gap-8">
            <div>
              <p className="font-mono text-[11px] uppercase tracking-[0.32em] text-primary">
                Neon interface · Fedora Server
              </p>
              <h1 className="mt-4 max-w-2xl text-[2.75rem] font-extrabold leading-[1.05] tracking-tight text-text">
                Un seul écran pour
                <br />
                piloter votre serveur.
              </h1>
              <p className="mt-4 max-w-lg text-[15px] leading-relaxed text-muted">
                Terminal, services, Minecraft, Discord, Playit, fichiers, réseau et sauvegardes.
                Depuis Windows ou un navigateur.
              </p>
            </div>

            <div className="grid max-w-2xl gap-3 sm:grid-cols-2">
              {FEATURES.map((feature) => {
                const Icon = feature.icon;
                return (
                  <div key={feature.title} className="flex items-start gap-3 border-l-2 border-border pl-3.5">
                    <span className="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-primary/25 bg-primary/10 text-primary">
                      <Icon size={15} />
                    </span>
                    <div className="min-w-0">
                      <p className="text-sm font-semibold text-text">{feature.title}</p>
                      <p className="mt-0.5 text-[13px] leading-relaxed text-muted">{feature.text}</p>
                    </div>
                  </div>
                );
              })}
            </div>

            <div className="flex max-w-2xl items-center justify-between gap-4 border-t border-border/70 pt-4">
              <span className="font-mono text-[11px] uppercase tracking-[0.28em] text-muted">
                Accès distant recommandé via Tailscale
              </span>
              <SignatureTicks />
            </div>
          </section>

          {/* Colonne droite : formulaire, panneau HUD à coins coupés. */}
          <section className="relative">
            <div className="mb-5 flex items-center justify-between gap-3 lg:hidden">
              <p className="font-mono text-[11px] uppercase tracking-[0.3em] text-primary">Neon interface</p>
              <SignatureTicks />
            </div>

            <div className="hud hud--round hud--glow-border relative px-5 py-7 sm:px-8 sm:py-9">
              <PanelCorners />
              <div className="flex items-start justify-between gap-4">
                <div>
                  <h2 className="text-2xl font-bold tracking-tight text-text">{t('login.title')}</h2>
                  <p className="mt-1.5 text-[15px] text-muted">{t('login.subtitle')}</p>
                </div>
                <span className="mt-1 font-mono text-[11px] uppercase tracking-[0.24em] text-muted">01</span>
              </div>

              <form onSubmit={submit} className="mt-6 space-y-5" noValidate>
                <div aria-live="polite" aria-atomic="true">
                  {error && (
                    <div
                      role="alert"
                      className="radius-field flex items-start gap-3 border border-danger/40 border-l-4 bg-danger/10 px-3.5 py-3 text-sm text-text"
                    >
                      <CircleAlert size={16} className="mt-0.5 shrink-0 text-danger" aria-hidden="true" />
                      <div className="min-w-0">
                        <p className="text-[14px] font-semibold">{t('login.error_title')}</p>
                        <p className="mt-0.5 text-[13px] text-muted">{error}</p>
                      </div>
                    </div>
                  )}
                </div>

                {/* Groupe 1 — Identité */}
                <fieldset
                  className={cn(
                    'radius-panel relative border border-border/80 border-l-2 border-l-danger/60 bg-surface/40 p-4',
                    'login-step login-step-1',
                    animated && 'animate-fade-in',
                  )}
                >
                  <legend className="px-1.5 font-mono text-[11px] uppercase tracking-[0.2em] text-muted">
                    {t('login.group.identity')}
                  </legend>
                  <div>
                    <label className={LABEL_CLASS} htmlFor="login-username">
                      {t('login.username')}
                    </label>
                    <div className={cn('relative', fieldErrors.username && 'login-shake')}>
                      <span className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-muted" aria-hidden="true">
                        <UserIcon size={16} />
                      </span>
                      <input
                        ref={usernameRef}
                        id="login-username"
                        className={cn(FIELD_CLASS, 'pl-9', fieldErrors.username && 'border-danger focus:border-danger')}
                        value={username}
                        onChange={(event) => {
                          setUsername(event.target.value);
                          if (fieldErrors.username) setFieldErrors((prev) => ({ ...prev, username: undefined }));
                        }}
                        autoComplete="username"
                        autoFocus
                        required
                        placeholder="admin"
                        spellCheck={false}
                        aria-invalid={fieldErrors.username ? true : undefined}
                        aria-describedby={`login-username-help${fieldErrors.username ? ' login-username-error' : ''}`}
                      />
                    </div>
                    {fieldErrors.username ? (
                      <p id="login-username-error" className={ERROR_CLASS}>
                        <CircleAlert size={14} className="mt-0.5 shrink-0" aria-hidden="true" />
                        {fieldErrors.username}
                      </p>
                    ) : (
                      <p id="login-username-help" className={HELP_CLASS}>
                        {t('login.username_help')}
                      </p>
                    )}
                  </div>
                </fieldset>

                {/* Groupe 2 — Sécurité */}
                <fieldset
                  className={cn(
                    'radius-panel relative border border-border/80 border-l-2 border-l-warning/70 bg-surface/40 p-4',
                    'login-step login-step-2',
                    animated && 'animate-fade-in',
                  )}
                >
                  <legend className="px-1.5 font-mono text-[11px] uppercase tracking-[0.2em] text-muted">
                    {t('login.group.security')}
                  </legend>
                  <div>
                    <label className={LABEL_CLASS} htmlFor="login-password">
                      {t('login.password')}
                    </label>
                    <div className={cn('relative', fieldErrors.password && 'login-shake')}>
                      <span className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-muted" aria-hidden="true">
                        <LockKeyhole size={16} />
                      </span>
                      <input
                        ref={passwordRef}
                        id="login-password"
                        type={showPassword ? 'text' : 'password'}
                        className={cn(
                          FIELD_CLASS,
                          'pl-9 pr-12',
                          capsLock && 'border-warning focus:border-warning',
                          fieldErrors.password && 'border-danger focus:border-danger',
                        )}
                        value={password}
                        onChange={(event) => {
                          setPassword(event.target.value);
                          if (fieldErrors.password) setFieldErrors((prev) => ({ ...prev, password: undefined }));
                        }}
                        onKeyDown={trackCapsLock}
                        onKeyUp={trackCapsLock}
                        onBlur={() => setCapsLock(false)}
                        autoComplete="current-password"
                        required
                        placeholder="••••••••••••"
                        aria-invalid={fieldErrors.password ? true : undefined}
                        aria-describedby={`login-password-status${fieldErrors.password ? ' login-password-error' : ''}`}
                      />
                      <button
                        type="button"
                        className="btn-icon radius-pill absolute right-1 top-1/2 h-9 w-9 -translate-y-1/2"
                        onClick={() => setShowPassword((value) => !value)}
                        aria-label={showPassword ? t('login.hide_password') : t('login.show_password')}
                        aria-pressed={showPassword}
                        title={showPassword ? t('login.hide_password') : t('login.show_password')}
                      >
                        {showPassword ? <EyeOff size={16} /> : <Eye size={16} />}
                      </button>
                    </div>
                    <div id="login-password-status" role="status" aria-live="polite">
                      {fieldErrors.password ? (
                        <p id="login-password-error" className={ERROR_CLASS}>
                          <CircleAlert size={14} className="mt-0.5 shrink-0" aria-hidden="true" />
                          {fieldErrors.password}
                        </p>
                      ) : null}
                      {capsLock ? (
                        <p className="mt-1.5 flex items-start gap-1.5 text-[13px] leading-relaxed text-warning">
                          <CircleAlert size={14} className="mt-0.5 shrink-0" aria-hidden="true" />
                          {t('login.caps_lock')}
                        </p>
                      ) : null}
                    </div>
                  </div>
                </fieldset>

                <Button
                  type="submit"
                  variant="primary"
                  size="lg"
                  loading={loading}
                  className="radius-pill login-step login-step-3 min-h-[48px] w-full text-[15px]"
                >
                  {loading ? t('login.submitting') : t('login.submit')}
                  {!loading && <ArrowRight size={16} aria-hidden="true" />}
                </Button>
              </form>

              <div className="mt-6 flex items-start gap-2 border-t border-border/70 pt-4 text-[13px] leading-relaxed text-muted">
                <ShieldCheck size={14} className="mt-0.5 shrink-0 text-success" aria-hidden="true" />
                <span>{t('login.footer')}</span>
              </div>

              {desktop && (
                <button
                  type="button"
                  className="mt-4 inline-flex min-h-[44px] items-center gap-2 text-[13px] font-medium text-primary hover:underline focus-visible:ring-2 focus-visible:ring-primary/60"
                  onClick={() => window.novaDesktop?.openServerSettings()}
                >
                  <Server size={14} aria-hidden="true" /> {t('login.change_server')}
                </button>
              )}
            </div>

            <div className="mt-4 flex sm:hidden">
              <StatusLine desktop={desktop} />
            </div>
          </section>
        </main>

        <footer className="flex flex-wrap items-center justify-between gap-3 border-t border-border/60 pt-4 font-mono text-[11px] uppercase tracking-[0.24em] text-muted">
          <span>NOVA · NEON UI</span>
          <span className="hidden sm:inline">Session chiffrée · Journalisée</span>
          <span>v1.0</span>
        </footer>
      </div>
    </div>
  );
}
