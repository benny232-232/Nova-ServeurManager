import { cn } from './ui';

export type StatusRingTone = 'ok' | 'warn' | 'danger';

const TONE_STROKE: Record<StatusRingTone, string> = {
  ok: 'rgb(var(--c-success))',
  warn: 'rgb(var(--c-warning))',
  danger: 'rgb(var(--c-danger))',
};

const TONE_LABEL: Record<StatusRingTone, string> = {
  ok: 'En ligne',
  warn: 'Attention',
  danger: 'Erreur',
};

/**
 * Anneau d'état SVG (vert / jaune / rouge). L'animation de pulsation est
 * pilotée par le CSS (.status-ring) et coupée quand data-effects vaut
 * "reduced" ou "none".
 */
export function StatusRing({
  status,
  size = 10,
  className = '',
  label,
  title,
}: {
  status: StatusRingTone;
  size?: number;
  className?: string;
  label?: string;
  title?: string;
}) {
  const text = title ?? label ?? TONE_LABEL[status];
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 12 12"
      className={cn('status-ring', `status-ring--${status}`, className)}
      role="img"
      aria-label={text}
      data-status={status}
    >
      <title>{text}</title>
      <circle cx="6" cy="6" r="4.6" fill={TONE_STROKE[status]} opacity="0.85" />
      <circle
        cx="6"
        cy="6"
        r="4.6"
        fill="none"
        stroke={TONE_STROKE[status]}
        strokeWidth="1.2"
        className="status-ring-pulse"
      />
    </svg>
  );
}
