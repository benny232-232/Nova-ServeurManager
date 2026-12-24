import {
  forwardRef,
  useEffect,
  type ButtonHTMLAttributes,
  type InputHTMLAttributes,
  type ReactNode,
} from 'react';
import { createPortal } from 'react-dom';
import {
  AlertTriangle,
  CheckCircle2,
  Info,
  Loader2,
  ShieldAlert,
  X,
  XCircle,
} from 'lucide-react';

export function cn(...classes: Array<string | false | null | undefined>): string {
  return classes.filter(Boolean).join(' ');
}

export function Spinner({ className = '', size = 16 }: { className?: string; size?: number }) {
  return <Loader2 size={size} className={cn('animate-spin', className)} aria-hidden="true" />;
}

/* ------------------------------------------------------------------ Card */
export function Card({
  children,
  className = '',
  title,
  subtitle,
  icon,
  actions,
  padded = true,
}: {
  children?: ReactNode;
  className?: string;
  title?: ReactNode;
  subtitle?: ReactNode;
  icon?: ReactNode;
  actions?: ReactNode;
  padded?: boolean;
}) {
  return (
    <section className={cn('card', className)}>
      {(title || actions) && (
        <header className="flex flex-wrap items-start justify-between gap-3 border-b border-border/70 px-4 py-3.5">
          <div className="flex min-w-0 items-start gap-3">
            {icon && (
              <span className="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-xl bg-primary/15 text-primary">
                {icon}
              </span>
            )}
            <div className="min-w-0">
              {title && <h2 className="text-sm font-semibold text-text">{title}</h2>}
              {subtitle && <p className="mt-0.5 text-xs text-muted">{subtitle}</p>}
            </div>
          </div>
          {actions && <div className="flex shrink-0 flex-wrap items-center gap-2">{actions}</div>}
        </header>
      )}
      <div className={padded ? 'p-4' : ''}>{children}</div>
    </section>
  );
}

/* ------------------------------------------------------------------ PageHeader */
export function PageHeader({
  title,
  subtitle,
  icon,
  actions,
  badge,
}: {
  title: string;
  subtitle?: ReactNode;
  icon?: ReactNode;
  actions?: ReactNode;
  badge?: ReactNode;
}) {
  return (
    <div className="mb-6 flex flex-wrap items-start justify-between gap-4">
      <div className="flex min-w-0 items-start gap-3">
        {icon && (
          <span className="flex h-11 w-11 shrink-0 items-center justify-center rounded-2xl border border-primary/25 bg-primary/10 text-primary">
            {icon}
          </span>
        )}
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2.5">
            <h1 className="text-xl font-bold tracking-tight text-text sm:text-2xl">{title}</h1>
            {badge}
          </div>
          {subtitle && <p className="mt-1 text-sm text-muted">{subtitle}</p>}
        </div>
      </div>
      {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
    </div>
  );
}

/* ------------------------------------------------------------------ Button */
type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'outline' | 'danger' | 'success' | 'warning';

export function Button({
  variant = 'secondary',
  size = 'md',
  loading = false,
  icon,
  children,
  className = '',
  type = 'button',
  disabled,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: ButtonVariant;
  size?: 'sm' | 'md' | 'lg';
  loading?: boolean;
  icon?: ReactNode;
}) {
  const variantClass = {
    primary: 'btn-primary',
    secondary: 'btn-secondary',
    ghost: 'btn-ghost',
    outline: 'btn-outline',
    danger: 'btn-danger',
    success: 'btn-success',
    warning: 'btn-warning',
  }[variant];
  const sizeClass = size === 'sm' ? 'btn-sm' : size === 'lg' ? 'btn-lg' : '';
  return (
    <button
      type={type}
      className={cn(variantClass, sizeClass, className)}
      disabled={disabled || loading}
      {...rest}
    >
      {loading ? <Spinner size={size === 'sm' ? 13 : 15} /> : icon}
      {children}
    </button>
  );
}

/* ------------------------------------------------------------------ Badge */
export type BadgeTone = 'success' | 'danger' | 'warning' | 'info' | 'muted' | 'primary';

const BADGE_CLASSES: Record<BadgeTone, string> = {
  success: 'badge-success',
  danger: 'badge-danger',
  warning: 'badge-warning',
  info: 'badge-info',
  muted: 'badge-muted',
  primary: 'badge-primary',
};

export function Badge({
  tone = 'muted',
  children,
  dot = false,
  pulse = false,
  className = '',
}: {
  tone?: BadgeTone;
  children: ReactNode;
  dot?: boolean;
  pulse?: boolean;
  className?: string;
}) {
  return (
    <span className={cn(BADGE_CLASSES[tone], className)}>
      {dot && (
        <span
          className={cn(
            'inline-block h-1.5 w-1.5 rounded-full bg-current',
            pulse && 'animate-pulse-soft',
          )}
        />
      )}
      {children}
    </span>
  );
}

export function StatusBadge({
  active,
  failed,
  state,
  className = '',
}: {
  active?: boolean;
  failed?: boolean;
  state?: string;
  className?: string;
}) {
  let tone: BadgeTone = 'muted';
  let label = 'Inconnu';
  if (failed || state === 'failed') {
    tone = 'danger';
    label = 'En échec';
  } else if (active || state === 'active') {
    tone = 'success';
    label = 'Actif';
  } else if (state === 'activating' || state === 'reloading') {
    tone = 'warning';
    label = state === 'activating' ? 'Démarrage' : 'Rechargement';
  } else if (state === 'deactivating') {
    tone = 'warning';
    label = 'Arrêt';
  } else if (state === 'inactive' || state === 'dead') {
    tone = 'muted';
    label = 'Inactif';
  }
  return (
    <Badge tone={tone} dot pulse={tone === 'success'} className={className}>
      {label}
    </Badge>
  );
}

/* ------------------------------------------------------------------ Alert */
const ALERT_STYLES = {
  info: 'border-primary/30 bg-primary/10 text-text',
  success: 'border-success/30 bg-success/10 text-text',
  warning: 'border-warning/30 bg-warning/10 text-text',
  danger: 'border-danger/30 bg-danger/10 text-text',
} as const;

const ALERT_ICONS = {
  info: Info,
  success: CheckCircle2,
  warning: AlertTriangle,
  danger: AlertTriangle,
} as const;

export function Alert({
  tone = 'info',
  title,
  children,
  className = '',
  action,
}: {
  tone?: keyof typeof ALERT_STYLES;
  title?: ReactNode;
  children?: ReactNode;
  className?: string;
  action?: ReactNode;
}) {
  const Icon = ALERT_ICONS[tone];
  const iconColor = {
    info: 'text-primary',
    success: 'text-success',
    warning: 'text-warning',
    danger: 'text-danger',
  }[tone];
  return (
    <div className={cn('flex items-start gap-3 rounded-xl border px-3.5 py-3 text-sm', ALERT_STYLES[tone], className)}>
      <Icon size={17} className={cn('mt-0.5 shrink-0', iconColor)} />
      <div className="min-w-0 flex-1">
        {title && <div className="font-semibold">{title}</div>}
        {children && <div className={cn('text-sm', title ? 'mt-0.5 opacity-90' : '')}>{children}</div>}
      </div>
      {action && <div className="shrink-0">{action}</div>}
    </div>
  );
}

/* ------------------------------------------------------------------ ProgressBar */
const PROGRESS_TONES: Record<string, string> = {
  primary: 'bg-primary',
  secondary: 'bg-secondary',
  success: 'bg-success',
  warning: 'bg-warning',
  danger: 'bg-danger',
};

export function ProgressBar({
  value,
  tone = 'primary',
  className = '',
  height = 'h-2',
}: {
  value: number;
  tone?: 'primary' | 'secondary' | 'success' | 'warning' | 'danger';
  className?: string;
  height?: string;
}) {
  const width = Math.min(100, Math.max(0, Number.isFinite(value) ? value : 0));
  return (
    <div className={cn('w-full overflow-hidden rounded-full bg-border/60', height, className)}>
      <div
        className={cn('h-full rounded-full transition-all duration-500', PROGRESS_TONES[tone] || 'bg-primary')}
        style={{ width: `${width}%` }}
      />
    </div>
  );
}

/* ------------------------------------------------------------------ Toggle */
export function Toggle({
  checked,
  onChange,
  label,
  description,
  disabled = false,
}: {
  checked: boolean;
  onChange: (value: boolean) => void;
  label?: ReactNode;
  description?: ReactNode;
  disabled?: boolean;
}) {
  return (
    <label className={cn('flex items-start justify-between gap-4', disabled ? 'cursor-not-allowed opacity-60' : 'cursor-pointer')}>
      {(label || description) && (
        <span className="min-w-0">
          {label && <span className="block text-sm font-medium text-text">{label}</span>}
          {description && <span className="mt-0.5 block text-xs text-muted">{description}</span>}
        </span>
      )}
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        disabled={disabled}
        onClick={() => onChange(!checked)}
        className={cn(
          'relative mt-0.5 inline-flex h-6 w-11 shrink-0 items-center rounded-full border transition-colors focus-visible:ring-2 focus-visible:ring-primary/60',
          checked ? 'border-primary bg-primary' : 'border-border bg-input',
        )}
      >
        <span
          className={cn(
            'inline-block h-4 w-4 rounded-full bg-white shadow transition-transform',
            checked ? 'translate-x-[22px]' : 'translate-x-[3px]',
          )}
        />
      </button>
    </label>
  );
}

/* ------------------------------------------------------------------ Inputs */
export const Input = forwardRef<
  HTMLInputElement,
  InputHTMLAttributes<HTMLInputElement> & { label?: ReactNode; error?: string | null; hint?: ReactNode; icon?: ReactNode }
>(function Input({ label, error, hint, icon, className = '', id, ...rest }, ref) {
  return (
    <div className={className}>
      {label && (
        <label className="label" htmlFor={id}>
          {label}
        </label>
      )}
      <div className="relative">
        {icon && (
          <span className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-muted">{icon}</span>
        )}
        <input ref={ref} id={id} className={cn('input', Boolean(icon) && 'pl-9', error && 'border-danger focus:border-danger focus:ring-danger/25')} {...rest} />
      </div>
      {error && <p className="mt-1.5 text-xs text-danger">{error}</p>}
      {!error && hint && <p className="mt-1.5 text-xs text-muted">{hint}</p>}
    </div>
  );
});

/* ------------------------------------------------------------------ Tabs */
export interface TabItem {
  id: string;
  label: ReactNode;
  icon?: ReactNode;
  count?: number;
}

export function Tabs({
  tabs,
  active,
  onChange,
  className = '',
}: {
  tabs: TabItem[];
  active: string;
  onChange: (id: string) => void;
  className?: string;
}) {
  return (
    <div className={cn('flex flex-wrap items-center gap-1.5 rounded-xl border border-border bg-surface/70 p-1.5', className)} role="tablist">
      {tabs.map((tab) => {
        const selected = tab.id === active;
        return (
          <button
            key={tab.id}
            type="button"
            role="tab"
            aria-selected={selected}
            onClick={() => onChange(tab.id)}
            className={cn(
              'inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors sm:text-sm',
              selected ? 'bg-primary/15 text-text shadow-[inset_0_0_0_1px_rgb(var(--c-primary)/0.35)]' : 'text-muted hover:bg-card hover:text-text',
            )}
          >
            {tab.icon}
            {tab.label}
            {typeof tab.count === 'number' && (
              <span className="ml-0.5 rounded-full bg-border/70 px-1.5 py-0.5 text-[10px] font-semibold text-muted">{tab.count}</span>
            )}
          </button>
        );
      })}
    </div>
  );
}

/* ------------------------------------------------------------------ Modal */
export function Modal({
  open,
  onClose,
  title,
  subtitle,
  children,
  footer,
  size = 'md',
  icon,
}: {
  open: boolean;
  onClose: () => void;
  title?: ReactNode;
  subtitle?: ReactNode;
  children?: ReactNode;
  footer?: ReactNode;
  size?: 'sm' | 'md' | 'lg' | 'xl';
  icon?: ReactNode;
}) {
  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    const previous = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    return () => {
      window.removeEventListener('keydown', onKey);
      document.body.style.overflow = previous;
    };
  }, [open, onClose]);

  if (!open) return null;
  const width = {
    sm: 'max-w-md',
    md: 'max-w-xl',
    lg: 'max-w-3xl',
    xl: 'max-w-5xl',
  }[size];
  return createPortal(
    <div className="fixed inset-0 z-[80] flex items-end justify-center p-3 sm:items-center sm:p-6" role="dialog" aria-modal="true">
      <div className="absolute inset-0 bg-black/65 backdrop-blur-sm" onClick={onClose} />
      <div className={cn('relative flex max-h-[92vh] w-full flex-col overflow-hidden rounded-2xl border border-border bg-card shadow-pop animate-fade-in', width)}>
        {(title || icon) && (
          <header className="flex items-start justify-between gap-4 border-b border-border/70 px-5 py-4">
            <div className="flex min-w-0 items-start gap-3">
              {icon && (
                <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-primary/15 text-primary">{icon}</span>
              )}
              <div className="min-w-0">
                {title && <h2 className="text-base font-semibold text-text">{title}</h2>}
                {subtitle && <p className="mt-0.5 text-xs text-muted">{subtitle}</p>}
              </div>
            </div>
            <button type="button" onClick={onClose} className="btn-icon" aria-label="Fermer">
              <X size={18} />
            </button>
          </header>
        )}
        <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">{children}</div>
        {footer && (
          <footer className="flex flex-wrap items-center justify-end gap-2 border-t border-border/70 bg-surface/50 px-5 py-3.5">
            {footer}
          </footer>
        )}
      </div>
    </div>,
    document.body,
  );
}

/* ------------------------------------------------------------------ ConfirmDialog */
export function ConfirmDialog({
  open,
  title,
  message,
  children,
  confirmLabel = 'Confirmer',
  cancelLabel = 'Annuler',
  tone = 'primary',
  loading = false,
  confirmDisabled = false,
  onConfirm,
  onCancel,
}: {
  open: boolean;
  title: ReactNode;
  message?: ReactNode;
  children?: ReactNode;
  confirmLabel?: string;
  cancelLabel?: string;
  tone?: 'primary' | 'danger' | 'warning' | 'success';
  loading?: boolean;
  confirmDisabled?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const icon = tone === 'danger' || tone === 'warning' ? <AlertTriangle size={18} /> : <ShieldAlert size={18} />;
  const iconWrap =
    tone === 'danger' || tone === 'warning'
      ? 'bg-warning/15 text-warning'
      : tone === 'success'
        ? 'bg-success/15 text-success'
        : 'bg-primary/15 text-primary';
  const confirmVariant = tone === 'danger' ? 'danger' : tone === 'warning' ? 'warning' : tone === 'success' ? 'success' : 'primary';
  return (
    <Modal
      open={open}
      onClose={loading ? () => undefined : onCancel}
      title={
        <span className="flex items-center gap-2">
          <span className={cn('flex h-9 w-9 items-center justify-center rounded-xl', iconWrap)}>{icon}</span>
          {title}
        </span>
      }
      size="sm"
      footer={
        <>
          <Button variant="secondary" onClick={onCancel} disabled={loading}>
            {cancelLabel}
          </Button>
          <Button variant={confirmVariant} onClick={onConfirm} loading={loading} disabled={confirmDisabled}>
            {confirmLabel}
          </Button>
        </>
      }
    >
      {message && <div className="text-sm leading-relaxed text-muted">{message}</div>}
      {children && <div className="mt-4 space-y-3">{children}</div>}
    </Modal>
  );
}

/* ------------------------------------------------------------------ EmptyState */
export function EmptyState({
  icon,
  title,
  description,
  action,
  className = '',
  compact = false,
}: {
  icon?: ReactNode;
  title: string;
  description?: ReactNode;
  action?: ReactNode;
  className?: string;
  compact?: boolean;
}) {
  return (
    <div className={cn('flex flex-col items-center justify-center text-center', compact ? 'py-6' : 'py-12', className)}>
      {icon && (
        <div className="mb-3 flex h-12 w-12 items-center justify-center rounded-2xl border border-border bg-surface text-muted">
          {icon}
        </div>
      )}
      <h3 className="text-sm font-semibold text-text">{title}</h3>
      {description && <p className="mt-1 max-w-md text-xs leading-relaxed text-muted">{description}</p>}
      {action && <div className="mt-4">{action}</div>}
    </div>
  );
}

/* ------------------------------------------------------------------ Inline icons re-export for convenience */
export { CheckCircle2, XCircle, Info, AlertTriangle };
