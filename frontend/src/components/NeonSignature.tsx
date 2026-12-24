import { useEffect, useState, type CSSProperties } from 'react';

export type NeonEffects = 'full' | 'reduced' | 'none';

const THEMES_NEON = new Set(['neon', 'neon-light']);

/**
 * Lit les attributs data-theme / data-effects posés sur <html> par le fournisseur de
 * préférences. Ne dépend pas du contexte React : utilisable aussi sur la page de connexion.
 */
export function useNeonEffects(): { effects: NeonEffects; theme: string; neon: boolean; animated: boolean } {
  const [state, setState] = useState<{ effects: NeonEffects; theme: string }>(() => readRoot());

  useEffect(() => {
    if (typeof document === 'undefined') return;
    const read = () => setState(readRoot());
    read();
    const observer = new MutationObserver(read);
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme', 'data-effects'] });
    return () => observer.disconnect();
  }, []);

  const reducedMotion =
    typeof window !== 'undefined' && typeof window.matchMedia === 'function'
      ? window.matchMedia('(prefers-reduced-motion: reduce)').matches
      : false;
  return {
    effects: state.effects,
    theme: state.theme,
    neon: THEMES_NEON.has(state.theme),
    animated: state.effects === 'full' && !reducedMotion,
  };
}

function readRoot(): { effects: NeonEffects; theme: string } {
  if (typeof document === 'undefined') return { effects: 'full', theme: 'neon' };
  const raw = document.documentElement.dataset.effects;
  const effects: NeonEffects = raw === 'none' || raw === 'reduced' || raw === 'full' ? raw : 'full';
  return { effects, theme: document.documentElement.dataset.theme || 'neon' };
}

/**
 * Fine ligne 4 couleurs (rouge → jaune → vert → bleu) en haut de la fenêtre.
 * Décorative : masquée si les effets visuels sont désactivés ou réduits.
 */
export function NeonSignature() {
  const { effects, neon } = useNeonEffects();
  if (!neon || effects === 'none') return null;
  return (
    <div
      className={`nova-signature${effects === 'reduced' ? ' nova-signature--static' : ''}`}
      aria-hidden="true"
    />
  );
}

/**
 * Logo NOVA avec orbite des 4 couleurs (rouge, jaune, vert, bleu).
 * L'orbite ne tourne que si les effets visuels sont complets.
 */
export function NeonLogo({
  size = 36,
  className = '',
  showText = false,
}: {
  size?: number;
  className?: string;
  showText?: boolean;
}) {
  const { animated, effects } = useNeonEffects();
  const animate = animated && effects === 'full';
  const r = 26;
  const dots = [
    { cx: 32 + r, cy: 32, token: 'var(--c-danger)' },
    { cx: 32, cy: 32 + r, token: 'var(--c-warning)' },
    { cx: 32 - r, cy: 32, token: 'var(--c-success)' },
    { cx: 32, cy: 32 - r, token: 'var(--c-primary)' },
  ];
  const svg = (
    <svg
      width={size}
      height={size}
      viewBox="0 0 64 64"
      className={className}
      role="img"
      aria-label="NOVA"
    >
      <circle
        cx="32"
        cy="32"
        r={r}
        fill="none"
        stroke="rgb(var(--c-border))"
        strokeWidth="1"
        strokeDasharray="3 4"
        opacity="0.9"
      />
      <rect x="12" y="12" width="40" height="40" rx="11" fill="rgb(var(--c-surface))" stroke="rgb(var(--c-primary))" strokeWidth="1.6" />
      <path
        d="M23 41V23l18 18V23"
        fill="none"
        stroke="rgb(var(--c-text))"
        strokeWidth="3.4"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <circle cx="32" cy="32" r="1.8" fill="rgb(var(--c-primary))" />
      {dots.map((dot, index) => (
        <circle key={index} cx={dot.cx} cy={dot.cy} r="3.1" fill={`rgb(${dot.token})`}>
          {animate && (
            <animateTransform
              attributeName="transform"
              type="rotate"
              from={`${index * 90} 32 32`}
              to={`${index * 90 + 360} 32 32`}
              dur="14s"
              repeatCount="indefinite"
            />
          )}
        </circle>
      ))}
    </svg>
  );
  if (!showText) return svg;
  return (
    <div className={`flex items-center gap-2.5 ${className}`}>
      {svg}
      <div className="leading-none">
        <span className="text-lg font-extrabold tracking-[0.18em] text-text">NOVA</span>
        <span className="block text-[10px] font-medium uppercase tracking-[0.22em] text-muted">Server Manager</span>
      </div>
    </div>
  );
}

/** Barre de chargement en dégradé rouge → jaune → vert → bleu (classe CSS .nova-loader). */
export function NeonLoader({ className = '', style }: { className?: string; style?: CSSProperties }) {
  return <span className={`nova-loader ${className}`} style={style} aria-hidden="true" />;
}
