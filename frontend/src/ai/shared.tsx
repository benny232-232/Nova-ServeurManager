import { Component, useEffect, useState, type ErrorInfo, type ReactNode } from 'react';
import { AlertTriangle, RefreshCw } from 'lucide-react';
import { Alert, Button, Input, Modal, cn } from '../components/ui';

/* ------------------------------------------------------------------ Garde de panneau (anti-crash)
 * Un panneau qui lève une erreur à l'affichage montre un message dans sa zone
 * au lieu de faire tomber tout NOVA AI Studio (écran blanc). */
export class AiPanelBoundary extends Component<
  { name: string; children: ReactNode },
  { error: Error | null }
> {
  state: { error: Error | null } = { error: null };

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error(`[NOVA AI Studio] Panneau « ${this.props.name} » en échec :`, error, info.componentStack);
  }

  reset = () => this.setState({ error: null });

  render() {
    if (this.state.error) {
      return (
        <Alert
          tone="danger"
          title={`Panneau « ${this.props.name} » indisponible`}
          action={
            <Button size="sm" variant="secondary" icon={<RefreshCw size={13} />} onClick={this.reset}>
              Réessayer
            </Button>
          }
        >
          Une erreur empêche l’affichage de ce panneau. Le reste de NOVA AI Studio reste utilisable. Détail :
          {' '}
          <span className="font-mono text-[11px]">{this.state.error.message || String(this.state.error)}</span>
        </Alert>
      );
    }
    return this.props.children;
  }
}

/* ------------------------------------------------------------------ Markdown simple (sans HTML injecté) */
function renderInline(text: string, keyPrefix: string): ReactNode[] {
  const nodes: ReactNode[] = [];
  const pattern = /(\*\*[^*]+\*\*|`[^`]+`)/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  let index = 0;
  while ((match = pattern.exec(text)) !== null) {
    if (match.index > lastIndex) nodes.push(text.slice(lastIndex, match.index));
    const token = match[0];
    if (token.startsWith('**')) {
      nodes.push(
        <strong key={`${keyPrefix}-b${index}`} className="font-semibold text-text">
          {token.slice(2, -2)}
        </strong>,
      );
    } else {
      nodes.push(
        <code key={`${keyPrefix}-c${index}`} className="rounded bg-input px-1 py-0.5 font-mono text-[11px] text-primary">
          {token.slice(1, -1)}
        </code>,
      );
    }
    lastIndex = match.index + token.length;
    index += 1;
  }
  if (lastIndex < text.length) nodes.push(text.slice(lastIndex));
  return nodes;
}

/** Rendu Markdown minimal et sûr : titres, listes, blocs indentés (4 espaces), gras et code inline. */
export function MarkdownLite({ text, className }: { text: string; className?: string }) {
  const lines = text.replace(/\r\n/g, '\n').split('\n');
  const blocks: ReactNode[] = [];
  let i = 0;
  let key = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) {
      i += 1;
      continue;
    }
    if (line.trim() === '---') {
      blocks.push(<hr key={key++} className="my-3 border-border/70" />);
      i += 1;
      continue;
    }
    const heading = line.match(/^(#{1,4})\s+(.*)$/);
    if (heading) {
      const level = heading[1].length;
      const content = renderInline(heading[2], `h${key}`);
      if (level <= 2) blocks.push(<h3 key={key++} className="mt-1 text-sm font-bold text-text">{content}</h3>);
      else blocks.push(<h4 key={key++} className="mt-1 text-[13px] font-semibold text-primary">{content}</h4>);
      i += 1;
      continue;
    }
    if (line.startsWith('    ')) {
      const codeLines: string[] = [];
      while (i < lines.length && (lines[i].startsWith('    ') || !lines[i].trim())) {
        if (!lines[i].trim() && !(lines[i + 1] || '').startsWith('    ')) break;
        codeLines.push(lines[i].slice(4));
        i += 1;
      }
      blocks.push(
        <pre key={key++} className="code-block my-2 whitespace-pre-wrap text-[11.5px]">
          {codeLines.join('\n')}
        </pre>,
      );
      continue;
    }
    if (/^\s*[-*]\s+/.test(line)) {
      const items: string[] = [];
      while (i < lines.length && /^\s*[-*]\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\s*[-*]\s+/, ''));
        i += 1;
      }
      blocks.push(
        <ul key={key++} className="my-1.5 space-y-1 pl-4">
          {items.map((item, itemIndex) => (
            <li key={itemIndex} className="list-disc text-[12.5px] leading-relaxed text-text marker:text-primary">
              {renderInline(item, `li${key}-${itemIndex}`)}
            </li>
          ))}
        </ul>,
      );
      continue;
    }
    if (/^\s*\d+\.\s+/.test(line)) {
      const items: string[] = [];
      while (i < lines.length && /^\s*\d+\.\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\s*\d+\.\s+/, ''));
        i += 1;
      }
      blocks.push(
        <ol key={key++} className="my-1.5 space-y-1 pl-5">
          {items.map((item, itemIndex) => (
            <li key={itemIndex} className="list-decimal text-[12.5px] leading-relaxed text-text marker:text-primary">
              {renderInline(item, `ol${key}-${itemIndex}`)}
            </li>
          ))}
        </ol>,
      );
      continue;
    }
    const paragraph: string[] = [];
    while (
      i < lines.length &&
      lines[i].trim() &&
      !/^(#{1,4})\s+/.test(lines[i]) &&
      !/^\s*[-*]\s+/.test(lines[i]) &&
      !/^\s*\d+\.\s+/.test(lines[i]) &&
      !lines[i].startsWith('    ') &&
      lines[i].trim() !== '---'
    ) {
      paragraph.push(lines[i]);
      i += 1;
    }
    blocks.push(
      <p key={key++} className="text-[12.5px] leading-relaxed text-text">
        {renderInline(paragraph.join(' '), `p${key}`)}
      </p>,
    );
  }
  return <div className={cn('space-y-2', className)}>{blocks}</div>;
}

/* ------------------------------------------------------------------ Boîte de saisie (Modal) */
export function PromptModal({
  open,
  title,
  description,
  label,
  initialValue = '',
  placeholder,
  confirmLabel = 'Valider',
  loading = false,
  multiline = false,
  error = null,
  onConfirm,
  onCancel,
}: {
  open: boolean;
  title: string;
  description?: ReactNode;
  label?: string;
  initialValue?: string;
  placeholder?: string;
  confirmLabel?: string;
  loading?: boolean;
  multiline?: boolean;
  error?: string | null;
  onConfirm: (value: string) => void;
  onCancel: () => void;
}) {
  const [value, setValue] = useState(initialValue);
  useEffect(() => {
    if (open) setValue(initialValue);
  }, [open, initialValue]);

  return (
    <Modal
      open={open}
      onClose={loading ? () => undefined : onCancel}
      title={title}
      size="sm"
      footer={
        <>
          <Button variant="secondary" onClick={onCancel} disabled={loading}>
            Annuler
          </Button>
          <Button variant="primary" loading={loading} disabled={!value.trim()} onClick={() => onConfirm(value.trim())}>
            {confirmLabel}
          </Button>
        </>
      }
    >
      {description && <div className="mb-3 text-xs leading-relaxed text-muted">{description}</div>}
      {error && <div className="mb-3 rounded-lg border border-danger/30 bg-danger/10 px-2.5 py-2 text-xs text-danger">{error}</div>}
      {multiline ? (
        <div>
          {label && <label className="label">{label}</label>}
          <textarea
            className="input min-h-[140px] font-mono text-xs"
            value={value}
            placeholder={placeholder}
            onChange={(event) => setValue(event.target.value)}
            autoFocus
          />
        </div>
      ) : (
        <Input
          label={label}
          value={value}
          placeholder={placeholder}
          onChange={(event) => setValue(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === 'Enter' && value.trim() && !loading) onConfirm(value.trim());
          }}
          autoFocus
        />
      )}
    </Modal>
  );
}

/* ------------------------------------------------------------------ Alertes / utilitaires */
export function InlineError({ message, onRetry }: { message: string; onRetry?: () => void }) {
  return (
    <Alert
      tone="danger"
      title="Une erreur est survenue"
      action={
        onRetry ? (
          <Button size="sm" variant="secondary" icon={<RefreshCw size={13} />} onClick={onRetry}>
            Réessayer
          </Button>
        ) : undefined
      }
    >
      {message}
    </Alert>
  );
}

export function Notice({ children, tone = 'muted' }: { children: ReactNode; tone?: 'muted' | 'warning' }) {
  return (
    <div
      className={cn(
        'flex items-start gap-2 rounded-xl border px-3 py-2 text-[11px] leading-relaxed',
        tone === 'warning' ? 'border-warning/30 bg-warning/10 text-text' : 'border-border/70 bg-surface/60 text-muted',
      )}
    >
      {tone === 'warning' && <AlertTriangle size={13} className="mt-0.5 shrink-0 text-warning" />}
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}

export function formatDuration(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || Number.isNaN(Number(seconds))) return '—';
  const value = Number(seconds);
  if (value < 1) return `${Math.round(value * 1000)} ms`;
  if (value < 60) return `${value.toFixed(value < 10 ? 2 : 1)} s`;
  const minutes = Math.floor(value / 60);
  const rest = Math.round(value % 60);
  return `${minutes} min ${String(rest).padStart(2, '0')} s`;
}

export function formatMetric(value: unknown, digits = 4): string {
  if (value === null || value === undefined || value === '') return '—';
  const numeric = typeof value === 'number' ? value : Number(value);
  if (!Number.isFinite(numeric)) return '—';
  return numeric.toFixed(digits);
}

export function formatPercentMetric(value: unknown, digits = 1): string {
  if (value === null || value === undefined || value === '') return '—';
  const numeric = typeof value === 'number' ? value : Number(value);
  if (!Number.isFinite(numeric)) return '—';
  return `${(numeric * 100).toFixed(digits)} %`;
}

export function shortCommand(command: string, max = 48): string {
  return command.length > max ? `${command.slice(0, max - 1)}…` : command;
}
