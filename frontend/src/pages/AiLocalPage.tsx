import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import {
  AlertTriangle,
  BookOpen,
  Bot,
  BrainCircuit,
  CheckCircle2,
  Copy,
  Cpu,
  Download,
  FileText,
  HardDrive,
  Layers,
  MessageSquare,
  Play,
  Plus,
  RefreshCw,
  Send,
  Sparkles,
  Square,
  Trash2,
  Wand2,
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
  ProgressBar,
  Spinner,
  cn,
} from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import { AI_MODEL_PULL_WS, aiChatStream, aiLocalApi, wsUrl } from '../services/api';
import type {
  AiAssistantProfile,
  AiChatMessage,
  AiChatSource,
  AiConversation,
  AiHardware,
  AiKnowledgeDocument,
  AiLocalModel,
  AiLocalStatus,
  AiModelPullEvent,
} from '../services/api';
import { errorMessage, formatBytes, formatDate, timeAgo } from '../services/format';

/* ============================================================================
   Petits utilitaires d'affichage
   ============================================================================ */

function Value({ value, suffix }: { value: ReactNode | null | undefined; suffix?: string }) {
  if (value === null || value === undefined || value === '') return <span className="text-muted">—</span>;
  return (
    <span className="font-mono text-text">
      {value}
      {suffix ? <span className="ml-0.5 text-muted">{suffix}</span> : null}
    </span>
  );
}

function MetaRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-3 border-b border-border/50 py-2 last:border-0">
      <dt className="text-xs uppercase tracking-wider text-muted">{label}</dt>
      <dd className="text-right text-sm text-text">{children}</dd>
    </div>
  );
}

/* ============================================================================
   Markdown minimal, sans dépendance : le texte est rendu en nœuds React,
   aucun HTML brut n'est injecté.
   ============================================================================ */

function renderInline(text: string, keyPrefix: string): ReactNode[] {
  const nodes: ReactNode[] = [];
  const pattern = /(\*\*[^*]+\*\*|`[^`]+`|\*[^*]+\*|\[[^\]]+\]\((https?:\/\/[^\s)]+)\))/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  let index = 0;
  while ((match = pattern.exec(text)) !== null) {
    if (match.index > lastIndex) nodes.push(text.slice(lastIndex, match.index));
    const token = match[0];
    const key = `${keyPrefix}-${index++}`;
    if (token.startsWith('**')) {
      nodes.push(
        <strong key={key} className="font-semibold text-text">
          {token.slice(2, -2)}
        </strong>,
      );
    } else if (token.startsWith('`')) {
      nodes.push(
        <code key={key} className="rounded bg-surface px-1 py-0.5 font-mono text-[0.85em] text-primary">
          {token.slice(1, -1)}
        </code>,
      );
    } else if (token.startsWith('[')) {
      const label = token.slice(1, token.indexOf(']'));
      const href = match[2];
      nodes.push(
        <a key={key} href={href} target="_blank" rel="noreferrer noopener" className="text-primary underline">
          {label}
        </a>,
      );
    } else {
      nodes.push(
        <em key={key} className="italic">
          {token.slice(1, -1)}
        </em>,
      );
    }
    lastIndex = match.index + token.length;
  }
  if (lastIndex < text.length) nodes.push(text.slice(lastIndex));
  return nodes;
}

function CodeBlock({ code, language }: { code: string; language: string }) {
  const t = useT();
  const [copied, setCopied] = useState(false);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      setCopied(false);
    }
  };

  return (
    <div className="my-2 overflow-hidden rounded-xl border border-border bg-surface/80">
      <div className="flex items-center justify-between gap-2 border-b border-border/60 px-3 py-1.5">
        <span className="font-mono text-[11px] uppercase tracking-wider text-muted">{language || 'code'}</span>
        <button type="button" onClick={() => void copy()} className="btn-ghost btn-sm gap-1.5" aria-label={t('ai.local.chat.copy')}>
          {copied ? <CheckCircle2 size={13} /> : <Copy size={13} />}
          {copied ? t('ai.local.chat.copied') : t('ai.local.chat.copy')}
        </button>
      </div>
      <pre className="overflow-x-auto px-3 py-2.5 text-xs leading-relaxed">
        <code className="font-mono text-text">{code}</code>
      </pre>
    </div>
  );
}

function Markdown({ text }: { text: string }) {
  const blocks = useMemo(() => {
    const parts: Array<{ kind: 'code'; code: string; lang: string } | { kind: 'text'; text: string }> = [];
    const regex = /```([\w+-]*)\n([\s\S]*?)```/g;
    let lastIndex = 0;
    let match: RegExpExecArray | null;
    while ((match = regex.exec(text)) !== null) {
      if (match.index > lastIndex) parts.push({ kind: 'text', text: text.slice(lastIndex, match.index) });
      parts.push({ kind: 'code', code: match[2].replace(/\n$/, ''), lang: match[1] });
      lastIndex = match.index + match[0].length;
    }
    if (lastIndex < text.length) parts.push({ kind: 'text', text: text.slice(lastIndex) });
    return parts;
  }, [text]);

  return (
    <div className="space-y-2 text-sm leading-relaxed text-text">
      {blocks.map((block, blockIndex) => {
        if (block.kind === 'code') return <CodeBlock key={blockIndex} code={block.code} language={block.lang} />;
        const lines = block.text.split('\n');
        return (
          <div key={blockIndex} className="space-y-1.5">
            {lines.map((line, lineIndex) => {
              const key = `${blockIndex}-${lineIndex}`;
              if (!line.trim()) return <div key={key} className="h-1.5" />;
              const heading = /^(#{1,4})\s+(.*)$/.exec(line);
              if (heading) {
                const level = heading[1].length;
                const size = level <= 2 ? 'text-base font-semibold' : 'text-sm font-semibold';
                return (
                  <p key={key} className={cn('text-text', size)}>
                    {renderInline(heading[2], key)}
                  </p>
                );
              }
              const bullet = /^\s*[-*]\s+(.*)$/.exec(line);
              if (bullet) {
                return (
                  <div key={key} className="flex gap-2 pl-1">
                    <span className="mt-1.5 h-1 w-1 shrink-0 rounded-full bg-primary" aria-hidden="true" />
                    <p className="min-w-0 flex-1">{renderInline(bullet[1], key)}</p>
                  </div>
                );
              }
              return <p key={key}>{renderInline(line, key)}</p>;
            })}
          </div>
        );
      })}
    </div>
  );
}

/* ============================================================================
   Onglets accessibles (flèches gauche/droite)
   ============================================================================ */

interface TabDef {
  id: string;
  label: string;
  icon: ReactNode;
}

function TabBar({ tabs, active, onChange }: { tabs: TabDef[]; active: string; onChange: (id: string) => void }) {
  const refs = useRef<Array<HTMLButtonElement | null>>([]);

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const index = tabs.findIndex((tab) => tab.id === active);
    if (index === -1) return;
    let next = index;
    if (event.key === 'ArrowRight') next = (index + 1) % tabs.length;
    else if (event.key === 'ArrowLeft') next = (index - 1 + tabs.length) % tabs.length;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = tabs.length - 1;
    else return;
    event.preventDefault();
    onChange(tabs[next].id);
    refs.current[next]?.focus();
  };

  return (
    <div
      role="tablist"
      aria-label="Mon IA locale"
      onKeyDown={onKeyDown}
      className="mb-5 flex flex-wrap items-center gap-1.5 rounded-xl border border-border bg-surface/70 p-1.5"
    >
      {tabs.map((tab, index) => {
        const selected = tab.id === active;
        return (
          <button
            key={tab.id}
            ref={(element) => {
              refs.current[index] = element;
            }}
            type="button"
            role="tab"
            id={`ai-local-tab-${tab.id}`}
            aria-selected={selected}
            aria-controls={`ai-local-panel-${tab.id}`}
            tabIndex={selected ? 0 : -1}
            onClick={() => onChange(tab.id)}
            className={cn(
              'inline-flex min-h-[40px] items-center gap-1.5 rounded-lg px-3 py-2 text-xs font-medium transition-colors focus-visible:ring-2 focus-visible:ring-primary/60 sm:text-sm',
              selected ? 'bg-primary/15 text-text shadow-[inset_0_0_0_1px_rgb(var(--c-primary)/0.35)]' : 'text-muted hover:bg-card hover:text-text',
            )}
          >
            {tab.icon}
            {tab.label}
          </button>
        );
      })}
    </div>
  );
}

/* ============================================================================
   Onglet 1 : moteur et matériel
   ============================================================================ */

function EnginePanel({
  status,
  hardware,
  loading,
  error,
  canManage,
  onRefresh,
  onInstall,
  onStart,
  busy,
  actionMessage,
}: {
  status: AiLocalStatus | null;
  hardware: AiHardware | null;
  loading: boolean;
  error: string | null;
  canManage: boolean;
  onRefresh: () => void;
  onInstall: () => void;
  onStart: () => void;
  busy: string | null;
  actionMessage: { tone: 'success' | 'danger' | 'info'; text: string } | null;
}) {
  const t = useT();
  const ramTotal = hardware?.ram_total_bytes ?? null;
  const ramAvailable = hardware?.ram_available_bytes ?? null;
  const ramForAi = hardware?.ram_for_ai_bytes ?? null;
  const lowRam = ramAvailable !== null && ramTotal !== null && ramTotal > 0 ? ramAvailable / ramTotal < 0.15 : false;

  const engineTone = !status ? 'muted' : status.running ? 'success' : status.installed ? 'warning' : 'danger';
  const engineLabel = !status
    ? t('ai.local.status.unknown')
    : status.running
      ? t('ai.local.status.ready')
      : status.installed
        ? t('ai.local.status.stopped')
        : t('ai.local.status.missing');

  return (
    <div className="space-y-5">
      {error && (
        <Alert tone="danger" title={t('ai.local.error.load')}>
          {error}
        </Alert>
      )}
      {actionMessage && (
        <Alert tone={actionMessage.tone} title={actionMessage.tone === 'danger' ? t('ai.local.error.action') : undefined}>
          {actionMessage.text}
        </Alert>
      )}

      <Card
        title={t('ai.local.engine.title')}
        subtitle={t('ai.local.engine.subtitle')}
        icon={<BrainCircuit size={16} />}
        actions={
          <>
            <Button size="sm" variant="ghost" icon={<RefreshCw size={14} />} onClick={onRefresh} disabled={loading}>
              {t('common.refresh')}
            </Button>
            {canManage && status && !status.installed && (
              <Button size="sm" variant="primary" loading={busy === 'install'} onClick={onInstall}>
                {t('ai.local.engine.install')}
              </Button>
            )}
            {canManage && status && status.installed && !status.running && (
              <Button size="sm" variant="primary" loading={busy === 'start'} onClick={onStart}>
                {t('ai.local.engine.start')}
              </Button>
            )}
          </>
        }
      >
        {loading && !status ? (
          <div className="flex items-center gap-2 py-4 text-sm text-muted">
            <Spinner size={15} /> {t('common.loading')}
          </div>
        ) : (
          <div className="space-y-4">
            <div className="flex flex-wrap items-center gap-3">
              <Badge tone={engineTone} dot pulse={busy !== null}>
                {engineLabel}
              </Badge>
              <span className="font-mono text-xs text-muted">{status?.base_url ?? t('ai.local.status.unknown')}</span>
              {status?.version && <Badge tone="info">{status.version}</Badge>}
            </div>
            {status?.error && (
              <Alert tone="warning" title={t('ai.local.engine.detail')}>
                {status.error}
              </Alert>
            )}
            {status && !status.installed && (
              <p className="text-sm leading-relaxed text-muted">{t('ai.local.engine.missing_help')}</p>
            )}
            {!canManage && (
              <p className="text-xs text-muted">{t('ai.local.engine.admin_only')}</p>
            )}
            {status?.limits && (
              <div className="grid gap-x-6 gap-y-1 sm:grid-cols-2">
                <MetaRow label={t('ai.local.engine.limits.context')}>
                  <Value value={status.limits.max_context} />
                </MetaRow>
                <MetaRow label={t('ai.local.engine.limits.concurrency')}>
                  <Value value={status.limits.max_concurrency} />
                </MetaRow>
                <MetaRow label={t('ai.local.engine.limits.keep_alive')}>
                  <Value value={status.limits.keep_alive} />
                </MetaRow>
                <MetaRow label={t('ai.local.engine.limits.threads')}>
                  <Value value={status.limits.threads} />
                </MetaRow>
              </div>
            )}
          </div>
        )}
      </Card>

      <Card title={t('ai.local.hardware.title')} subtitle={t('ai.local.hardware.subtitle')} icon={<Cpu size={16} />}>
        {!hardware ? (
          <p className="py-2 text-sm text-muted">{loading ? t('common.loading') : t('ai.local.hardware.unavailable')}</p>
        ) : (
          <div className="space-y-4">
            {lowRam && (
              <Alert tone="warning" title={t('ai.local.hardware.low_ram_title')}>
                {t('ai.local.hardware.low_ram')}
              </Alert>
            )}
            {hardware.warnings.map((warning) => (
              <Alert key={warning} tone="warning">
                {warning}
              </Alert>
            ))}
            <div className="grid gap-x-6 sm:grid-cols-2">
              <MetaRow label={t('ai.local.hardware.ram_total')}>
                <Value value={ramTotal === null ? null : formatBytes(ramTotal)} />
              </MetaRow>
              <MetaRow label={t('ai.local.hardware.ram_available')}>
                <Value value={ramAvailable === null ? null : formatBytes(ramAvailable)} />
              </MetaRow>
              <MetaRow label={t('ai.local.hardware.ram_for_ai')}>
                <Value value={ramForAi === null ? null : formatBytes(ramForAi)} />
              </MetaRow>
              <MetaRow label={t('ai.local.hardware.cores')}>
                <Value
                  value={
                    hardware.cores_logical === null
                      ? null
                      : `${hardware.cores_physical ?? t('common.unknown')} / ${hardware.cores_logical}`
                  }
                />
              </MetaRow>
              <MetaRow label={t('ai.local.hardware.avx2')}>
                {hardware.avx2 === null ? <span className="text-muted">—</span> : <Badge tone={hardware.avx2 ? 'success' : 'warning'}>{hardware.avx2 ? t('common.yes') : t('common.no')}</Badge>}
              </MetaRow>
              <MetaRow label={t('ai.local.hardware.gpu')}>
                {hardware.gpu && hardware.gpu.kind !== 'none' ? (
                  <span>
                    {hardware.gpu.name ?? hardware.gpu.kind}
                    {hardware.gpu.memory_total_bytes !== null && (
                      <span className="ml-1 text-muted">({formatBytes(hardware.gpu.memory_total_bytes)})</span>
                    )}
                  </span>
                ) : (
                  <span className="text-muted">{t('ai.local.hardware.gpu_none')}</span>
                )}
              </MetaRow>
              <MetaRow label={t('ai.local.hardware.disk_free')}>
                <Value value={hardware.disk_free_bytes === null ? null : formatBytes(hardware.disk_free_bytes)} />
              </MetaRow>
              <MetaRow label={t('ai.local.hardware.minecraft')}>
                {hardware.minecraft.running === null ? (
                  <span className="text-muted">{t('common.unknown')}</span>
                ) : hardware.minecraft.running ? (
                  <Badge tone="info">{t('ai.local.hardware.minecraft_running')}</Badge>
                ) : (
                  <span className="text-muted">{t('ai.local.hardware.minecraft_idle')}</span>
                )}
              </MetaRow>
            </div>
            {hardware.suggestion.max_model_bytes !== null && (
              <p className="text-xs leading-relaxed text-muted">
                {t('ai.local.hardware.suggestion', { size: formatBytes(hardware.suggestion.max_model_bytes) })}
                {hardware.suggestion.reason ? ` ${hardware.suggestion.reason}` : ''}
              </p>
            )}
          </div>
        )}
      </Card>
    </div>
  );
}

/* ============================================================================
   Onglet 2 : modèles
   ============================================================================ */

function ModelsPanel({
  models,
  diskUsed,
  diskFree,
  loading,
  error,
  canManage,
  onRefresh,
}: {
  models: AiLocalModel[];
  diskUsed: number | null;
  diskFree: number | null;
  loading: boolean;
  error: string | null;
  canManage: boolean;
  onRefresh: () => void;
}) {
  const t = useT();
  const [name, setName] = useState('');
  const [pullName, setPullName] = useState<string | null>(null);
  const [pullEvent, setPullEvent] = useState<AiModelPullEvent | null>(null);
  const [pullError, setPullError] = useState<string | null>(null);
  const [toDelete, setToDelete] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);
  const socketRef = useRef<WebSocket | null>(null);

  useEffect(() => () => socketRef.current?.close(), []);

  const startPull = () => {
    const value = name.trim();
    if (!value || pullName) return;
    setPullError(null);
    setPullEvent(null);
    setPullName(value);
    const socket = new WebSocket(wsUrl(AI_MODEL_PULL_WS(value)));
    socketRef.current = socket;
    socket.onmessage = (event) => {
      try {
        const data = JSON.parse(String(event.data)) as AiModelPullEvent;
        if (data.type === 'pong') return;
        setPullEvent(data);
        if (data.type === 'done') {
          setPullName(null);
          socket.close();
          onRefresh();
        } else if (data.type === 'error') {
          setPullError(data.message ?? t('ai.local.models.pull_failed'));
          setPullName(null);
          socket.close();
        }
      } catch {
        setPullError(t('ai.local.models.pull_failed'));
        setPullName(null);
        socket.close();
      }
    };
    socket.onerror = () => {
      setPullError(t('ai.local.models.ws_error'));
      setPullName(null);
    };
    socket.onclose = () => {
      setPullName((current) => {
        if (current) setPullError((existing) => existing ?? t('ai.local.models.ws_closed'));
        return null;
      });
    };
  };

  const confirmDelete = async () => {
    if (!toDelete) return;
    setDeleting(true);
    try {
      await aiLocalApi.deleteModel(toDelete);
      setToDelete(null);
      onRefresh();
    } catch (issue) {
      setPullError(errorMessage(issue));
    } finally {
      setDeleting(false);
    }
  };

  const percent = pullEvent?.percent ?? null;

  return (
    <div className="space-y-5">
      {error && (
        <Alert tone="danger" title={t('ai.local.error.load')}>
          {error}
        </Alert>
      )}

      {canManage && (
        <Card title={t('ai.local.models.pull_title')} subtitle={t('ai.local.models.pull_subtitle')} icon={<Download size={16} />}>
          <div className="flex flex-col gap-2 sm:flex-row sm:items-end">
            <Input
              id="ai-local-model-name"
              label={t('ai.local.models.pull_label')}
              placeholder="llama3.2:3b"
              value={name}
              onChange={(event) => setName(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === 'Enter') startPull();
              }}
              hint={t('ai.local.models.pull_hint')}
              className="flex-1"
            />
            <Button variant="primary" onClick={startPull} loading={Boolean(pullName)} disabled={!name.trim()}>
              {t('ai.local.models.pull_action')}
            </Button>
          </div>
          {(pullName || pullEvent) && (
            <div className="mt-4 space-y-2" aria-live="polite">
              <div className="flex items-center justify-between gap-2 text-xs text-muted">
                <span className="min-w-0 truncate">
                  {pullEvent?.status ?? t('ai.local.models.pull_starting')} {pullName ? `· ${pullName}` : ''}
                </span>
                <span className="font-mono">
                  {percent !== null ? `${Math.round(percent)} %` : pullEvent?.completed ? formatBytes(pullEvent.completed) : ''}
                </span>
              </div>
              <ProgressBar value={percent ?? (pullEvent?.type === 'done' ? 100 : 0)} />
              {pullEvent?.total ? (
                <p className="text-[11px] text-muted">
                  {formatBytes(pullEvent.completed ?? 0)} / {formatBytes(pullEvent.total)}
                </p>
              ) : null}
            </div>
          )}
          {pullError && (
            <Alert tone="danger" className="mt-3">
              {pullError}
            </Alert>
          )}
        </Card>
      )}

      <Card
        title={t('ai.local.models.title')}
        subtitle={t('ai.local.models.subtitle')}
        icon={<Layers size={16} />}
        actions={
          <Button size="sm" variant="ghost" icon={<RefreshCw size={14} />} onClick={onRefresh} disabled={loading}>
            {t('common.refresh')}
          </Button>
        }
      >
        <div className="mb-3 flex flex-wrap items-center gap-3 text-xs text-muted">
          <span>
            {t('ai.local.models.disk_used')} : <span className="font-mono text-text">{diskUsed === null ? '—' : formatBytes(diskUsed)}</span>
          </span>
          <span>
            {t('ai.local.models.disk_free')} : <span className="font-mono text-text">{diskFree === null ? '—' : formatBytes(diskFree)}</span>
          </span>
        </div>
        {loading && !models.length ? (
          <div className="flex items-center gap-2 py-4 text-sm text-muted">
            <Spinner size={15} /> {t('common.loading')}
          </div>
        ) : models.length === 0 ? (
          <EmptyState icon={<Layers size={20} />} title={t('ai.local.models.empty')} description={t('ai.local.models.empty_desc')} compact />
        ) : (
          <ul className="divide-y divide-border/60">
            {models.map((model) => (
              <li key={model.name} className="flex flex-wrap items-center justify-between gap-3 py-3">
                <div className="min-w-0">
                  <p className="truncate font-mono text-sm text-text">{model.name}</p>
                  <p className="mt-0.5 text-xs text-muted">
                    {[model.parameter_size, model.quantization, model.family].filter(Boolean).join(' · ') || t('common.unknown')}
                    {model.size_bytes !== null ? ` · ${formatBytes(model.size_bytes)}` : ''}
                    {model.modified_at ? ` · ${formatDate(model.modified_at)}` : ''}
                  </p>
                </div>
                {canManage && (
                  <Button
                    size="sm"
                    variant="ghost"
                    icon={<Trash2 size={14} />}
                    onClick={() => setToDelete(model.name)}
                    aria-label={`${t('common.delete')} ${model.name}`}
                  >
                    {t('common.delete')}
                  </Button>
                )}
              </li>
            ))}
          </ul>
        )}
      </Card>

      <ConfirmDialog
        open={toDelete !== null}
        title={t('ai.local.models.delete_title', { name: toDelete ?? '' })}
        message={t('ai.local.models.delete_message')}
        tone="danger"
        confirmLabel={t('common.delete')}
        loading={deleting}
        onCancel={() => setToDelete(null)}
        onConfirm={() => void confirmDelete()}
      />
    </div>
  );
}

/* ============================================================================
   Onglet 3 : chat
   ============================================================================ */

interface ChatDraftMessage {
  role: 'user' | 'assistant';
  content: string;
  error?: string | null;
  sources?: AiChatSource[];
  streaming?: boolean;
}

function SourcesList({ sources }: { sources: AiChatSource[] }) {
  const t = useT();
  if (!sources.length) return null;
  return (
    <div className="mt-2 rounded-xl border border-border/70 bg-surface/50 px-3 py-2">
      <p className="text-[11px] font-semibold uppercase tracking-wider text-muted">{t('ai.local.chat.sources')}</p>
      <ul className="mt-1 space-y-0.5">
        {sources.map((source, index) => (
          <li key={`${source.document}-${source.chunk}-${index}`} className="flex items-baseline gap-1.5 text-xs text-muted">
            <BookOpen size={12} className="mt-0.5 shrink-0" />
            <span className="min-w-0 break-words">
              <span className="font-mono text-text">{source.document}</span> · {t('ai.local.chat.chunk', { n: source.chunk })}
              {source.score !== null ? ` · ${source.score.toFixed(3)}` : ''}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

function ChatPanel({
  models,
  canChat,
  engineReady,
}: {
  models: AiLocalModel[];
  canChat: boolean;
  engineReady: boolean;
}) {
  const t = useT();
  const [model, setModel] = useState('');
  const [systemPrompt, setSystemPrompt] = useState('');
  const [temperature, setTemperature] = useState(0.7);
  const [context, setContext] = useState(4096);
  const [useKnowledge, setUseKnowledge] = useState(true);
  const [showOptions, setShowOptions] = useState(false);
  const [conversations, setConversations] = useState<AiConversation[]>([]);
  const [conversationId, setConversationId] = useState<string | null>(null);
  const [messages, setMessages] = useState<ChatDraftMessage[]>([]);
  const [input, setInput] = useState('');
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const abortRef = useRef<AbortController | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!model && models.length) setModel(models[0].name);
  }, [models, model]);

  const loadConversations = useCallback(async () => {
    try {
      const response = await aiLocalApi.conversations();
      setConversations(response.conversations);
    } catch {
      // liste secondaire : l'erreur principale est affichée au chargement du chat
    }
  }, []);

  useEffect(() => {
    void loadConversations();
  }, [loadConversations]);

  useEffect(() => {
    if (scrollRef.current) scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
  }, [messages]);

  const openConversation = async (id: string) => {
    setError(null);
    try {
      const detail = await aiLocalApi.conversation(id);
      setConversationId(detail.id);
      setModel(detail.model || model);
      setSystemPrompt(detail.system_prompt);
      setTemperature(detail.temperature);
      setContext(detail.context);
      setMessages(
        detail.messages
          .filter((message: AiChatMessage) => message.role !== 'system')
          .map((message) => ({
            role: message.role === 'user' ? 'user' : 'assistant',
            content: message.content,
            error: message.error ?? null,
            sources: message.sources,
          })),
      );
    } catch (issue) {
      setError(errorMessage(issue));
    }
  };

  const newConversation = () => {
    setConversationId(null);
    setMessages([]);
    setError(null);
    setInput('');
  };

  const run = async (text: string, reuseLastUser = false) => {
    if (!text.trim() || sending) return;
    if (!model) {
      setError(t('ai.local.chat.no_model'));
      return;
    }
    setError(null);
    setSending(true);
    const history = reuseLastUser ? messages : [...messages, { role: 'user' as const, content: text }];
    setMessages([...history, { role: 'assistant', content: '', streaming: true }]);
    setInput('');
    const controller = new AbortController();
    abortRef.current = controller;

    try {
      await aiChatStream(
        {
          conversation_id: conversationId,
          model,
          message: text,
          system_prompt: systemPrompt.trim() || undefined,
          temperature,
          context,
          use_knowledge: useKnowledge,
        },
        (event) => {
          if (event.type === 'start') {
            setConversationId(event.conversation_id);
          } else if (event.type === 'delta') {
            setMessages((current) => {
              const next = [...current];
              const last = next[next.length - 1];
              if (last && last.role === 'assistant') next[next.length - 1] = { ...last, content: last.content + event.text };
              return next;
            });
          } else if (event.type === 'sources') {
            setMessages((current) => {
              const next = [...current];
              const last = next[next.length - 1];
              if (last && last.role === 'assistant') next[next.length - 1] = { ...last, sources: event.sources };
              return next;
            });
          } else if (event.type === 'done') {
            setMessages((current) => {
              const next = [...current];
              const last = next[next.length - 1];
              if (last && last.role === 'assistant') {
                next[next.length - 1] = {
                  ...last,
                  streaming: false,
                  content: event.message?.content ?? last.content,
                  sources: event.message?.sources ?? last.sources,
                };
              }
              return next;
            });
          } else if (event.type === 'error') {
            setMessages((current) => {
              const next = [...current];
              const last = next[next.length - 1];
              if (last && last.role === 'assistant') next[next.length - 1] = { ...last, streaming: false, error: event.message };
              return next;
            });
          }
        },
        controller.signal,
      );
    } catch (issue) {
      setMessages((current) => {
        const next = [...current];
        const last = next[next.length - 1];
        if (last && last.role === 'assistant') next[next.length - 1] = { ...last, streaming: false, error: errorMessage(issue) };
        return next;
      });
    } finally {
      setMessages((current) => current.map((message) => (message.streaming ? { ...message, streaming: false } : message)));
      setSending(false);
      abortRef.current = null;
      void loadConversations();
    }
  };

  const stop = () => {
    abortRef.current?.abort();
    abortRef.current = null;
    setSending(false);
    setMessages((current) => current.map((message) => (message.streaming ? { ...message, streaming: false } : message)));
  };

  const lastUserMessage = [...messages].reverse().find((message) => message.role === 'user');

  const deleteConversation = async (id: string) => {
    try {
      await aiLocalApi.deleteConversation(id);
      setConversations((current) => current.filter((item) => item.id !== id));
      if (conversationId === id) newConversation();
    } catch (issue) {
      setError(errorMessage(issue));
    }
  };

  return (
    <div className="space-y-4">
      {!engineReady && (
        <Alert tone="warning" title={t('ai.local.chat.engine_off')}>
          {t('ai.local.chat.engine_off_desc')}
        </Alert>
      )}
      {!canChat && <Alert tone="warning">{t('ai.local.chat.no_permission')}</Alert>}
      {error && (
        <Alert tone="danger" title={t('common.error')}>
          {error}
        </Alert>
      )}

      <div className="grid gap-4 lg:grid-cols-[240px_minmax(0,1fr)]">
        <Card
          title={t('ai.local.chat.conversations')}
          icon={<MessageSquare size={16} />}
          padded={false}
          actions={
            <Button size="sm" variant="ghost" icon={<Plus size={14} />} onClick={newConversation}>
              {t('ai.local.chat.new')}
            </Button>
          }
        >
          <ul className="max-h-64 overflow-y-auto p-2 lg:max-h-[420px]">
            {conversations.length === 0 ? (
              <li className="px-2 py-3 text-xs text-muted">{t('ai.local.chat.no_conversation')}</li>
            ) : (
              conversations.map((conversation) => (
                <li key={conversation.id} className="group flex items-center gap-1">
                  <button
                    type="button"
                    onClick={() => void openConversation(conversation.id)}
                    aria-current={conversationId === conversation.id ? 'true' : undefined}
                    className={cn(
                      'min-w-0 flex-1 rounded-lg px-2 py-1.5 text-left text-xs transition-colors focus-visible:ring-2 focus-visible:ring-primary/60',
                      conversationId === conversation.id ? 'bg-primary/15 text-text' : 'text-muted hover:bg-card hover:text-text',
                    )}
                  >
                    <span className="block truncate">{conversation.title || t('ai.local.chat.untitled')}</span>
                    <span className="block text-[10px] text-muted">{timeAgo(conversation.updated_at)}</span>
                  </button>
                  <button
                    type="button"
                    className="btn-icon h-7 w-7 opacity-60 hover:text-danger group-hover:opacity-100"
                    onClick={() => void deleteConversation(conversation.id)}
                    aria-label={t('common.delete')}
                  >
                    <Trash2 size={13} />
                  </button>
                </li>
              ))
            )}
          </ul>
        </Card>

        <Card
          title={model || t('ai.local.chat.title')}
          subtitle={t('ai.local.chat.subtitle')}
          icon={<Sparkles size={16} />}
          actions={
            <>
              <Button size="sm" variant="ghost" onClick={() => setShowOptions((value) => !value)}>
                {t('ai.local.chat.options')}
              </Button>
              {sending && (
                <Button size="sm" variant="danger" icon={<Square size={13} />} onClick={stop}>
                  {t('common.stop')}
                </Button>
              )}
            </>
          }
          padded={false}
        >
          <div className="space-y-3 p-4">
            <div className="grid gap-2 sm:grid-cols-2">
              <label className="block">
                <span className="label">{t('ai.local.chat.model')}</span>
                <select className="input" value={model} onChange={(event) => setModel(event.target.value)}>
                  <option value="">{t('ai.local.chat.choose_model')}</option>
                  {models.map((item) => (
                    <option key={item.name} value={item.name}>
                      {item.name}
                    </option>
                  ))}
                </select>
              </label>
              <label className="block">
                <span className="label">{t('ai.local.chat.knowledge')}</span>
                <select
                  className="input"
                  value={useKnowledge ? 'on' : 'off'}
                  onChange={(event) => setUseKnowledge(event.target.value === 'on')}
                >
                  <option value="on">{t('ai.local.chat.knowledge_on')}</option>
                  <option value="off">{t('ai.local.chat.knowledge_off')}</option>
                </select>
              </label>
            </div>

            {showOptions && (
              <div className="space-y-3 rounded-xl border border-border/70 bg-surface/50 p-3">
                <label className="block">
                  <span className="label">{t('ai.local.chat.system_prompt')}</span>
                  <textarea
                    className="input min-h-[72px] resize-y"
                    value={systemPrompt}
                    onChange={(event) => setSystemPrompt(event.target.value)}
                    placeholder={t('ai.local.chat.system_prompt_placeholder')}
                  />
                </label>
                <div className="grid gap-3 sm:grid-cols-2">
                  <label className="block">
                    <span className="label">
                      {t('ai.local.chat.temperature')} · <span className="font-mono">{temperature.toFixed(1)}</span>
                    </span>
                    <input
                      type="range"
                      min={0}
                      max={2}
                      step={0.1}
                      value={temperature}
                      onChange={(event) => setTemperature(Number(event.target.value))}
                      className="w-full accent-[rgb(var(--c-primary))]"
                    />
                  </label>
                  <label className="block">
                    <span className="label">{t('ai.local.chat.context')}</span>
                    <input
                      type="number"
                      className="input font-mono"
                      min={512}
                      max={131072}
                      step={512}
                      value={context}
                      onChange={(event) => setContext(Number(event.target.value) || 4096)}
                    />
                  </label>
                </div>
              </div>
            )}

            <div ref={scrollRef} className="max-h-[420px] min-h-[180px] space-y-3 overflow-y-auto rounded-xl border border-border/60 bg-surface/40 p-3" aria-live="polite">
              {messages.length === 0 ? (
                <p className="py-6 text-center text-sm text-muted">{t('ai.local.chat.empty')}</p>
              ) : (
                messages.map((message, index) => (
                  <div
                    key={index}
                    className={cn(
                      'rounded-xl border px-3 py-2',
                      message.role === 'user' ? 'border-primary/25 bg-primary/5' : 'border-border/70 bg-card/60',
                    )}
                  >
                    <p className="mb-1 text-[10px] font-semibold uppercase tracking-wider text-muted">
                      {message.role === 'user' ? t('ai.local.chat.you') : t('ai.local.chat.assistant')}
                    </p>
                    {message.error && (
                      <p className="text-sm text-danger" role="alert">
                        {message.error}
                      </p>
                    )}
                    {message.content ? (
                      <Markdown text={message.content} />
                    ) : message.streaming ? (
                      <span className="inline-flex items-center gap-2 text-xs text-muted">
                        <Spinner size={13} /> {t('ai.local.chat.thinking')}
                      </span>
                    ) : null}
                    {message.sources && message.sources.length > 0 && <SourcesList sources={message.sources} />}
                  </div>
                ))
              )}
            </div>

            <form
              onSubmit={(event) => {
                event.preventDefault();
                void run(input);
              }}
              className="flex items-end gap-2"
            >
              <label className="block min-w-0 flex-1">
                <span className="sr-only">{t('ai.local.chat.input')}</span>
                <textarea
                  className="input min-h-[44px] resize-y"
                  rows={2}
                  value={input}
                  onChange={(event) => setInput(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === 'Enter' && !event.shiftKey) {
                      event.preventDefault();
                      void run(input);
                    }
                  }}
                  placeholder={t('ai.local.chat.input_placeholder')}
                  disabled={!canChat}
                />
              </label>
              <Button type="submit" variant="primary" icon={<Send size={15} />} disabled={!canChat || sending || !input.trim()}>
                {t('ai.local.chat.send')}
              </Button>
              <Button
                variant="secondary"
                icon={<RefreshCw size={15} />}
                disabled={!canChat || sending || !lastUserMessage}
                onClick={() => {
                  if (lastUserMessage) void run(lastUserMessage.content, true);
                }}
                aria-label={t('ai.local.chat.regenerate')}
              >
                {t('ai.local.chat.regenerate')}
              </Button>
            </form>
          </div>
        </Card>
      </div>
    </div>
  );
}

/* ============================================================================
   Onglet 4 : mes IA (assistants personnalisés)
   ============================================================================ */

const EMPTY_ASSISTANT = {
  name: '',
  base_model: '',
  system_prompt: '',
  temperature: 0.7,
  top_p: 0.9,
  context: 4096,
  knowledge_ids: [] as string[],
};

function AssistantsPanel({
  models,
  documents,
  canManage,
  engineReady,
}: {
  models: AiLocalModel[];
  documents: AiKnowledgeDocument[];
  canManage: boolean;
  engineReady: boolean;
}) {
  const t = useT();
  const [assistants, setAssistants] = useState<AiAssistantProfile[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [formOpen, setFormOpen] = useState(false);
  const [form, setForm] = useState({ ...EMPTY_ASSISTANT });
  const [saving, setSaving] = useState(false);
  const [toDelete, setToDelete] = useState<AiAssistantProfile | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [modelfile, setModelfile] = useState<{ name: string; modelfile: string } | null>(null);
  const [testTarget, setTestTarget] = useState<AiAssistantProfile | null>(null);
  const [testMessage, setTestMessage] = useState('');
  const [testResult, setTestResult] = useState<string | null>(null);
  const [testing, setTesting] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const response = await aiLocalApi.assistants();
      setAssistants(response.assistants);
      setError(null);
    } catch (issue) {
      setError(errorMessage(issue));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const create = async () => {
    if (!form.name.trim() || !form.base_model) {
      setError(t('ai.local.assistants.required'));
      return;
    }
    setSaving(true);
    try {
      await aiLocalApi.createAssistant({
        name: form.name.trim(),
        base_model: form.base_model,
        system_prompt: form.system_prompt,
        temperature: form.temperature,
        top_p: form.top_p,
        context: form.context,
        knowledge_ids: form.knowledge_ids,
      });
      setFormOpen(false);
      setForm({ ...EMPTY_ASSISTANT });
      setError(null);
      await load();
    } catch (issue) {
      setError(errorMessage(issue));
    } finally {
      setSaving(false);
    }
  };

  const confirmDelete = async () => {
    if (!toDelete) return;
    setDeleting(true);
    try {
      await aiLocalApi.deleteAssistant(toDelete.id);
      setToDelete(null);
      await load();
    } catch (issue) {
      setError(errorMessage(issue));
    } finally {
      setDeleting(false);
    }
  };

  const duplicate = async (assistant: AiAssistantProfile) => {
    setBusyId(assistant.id);
    try {
      await aiLocalApi.duplicateAssistant(assistant.id);
      await load();
    } catch (issue) {
      setError(errorMessage(issue));
    } finally {
      setBusyId(null);
    }
  };

  const version = async (assistant: AiAssistantProfile) => {
    setBusyId(assistant.id);
    try {
      await aiLocalApi.assistantVersion(assistant.id);
      await load();
    } catch (issue) {
      setError(errorMessage(issue));
    } finally {
      setBusyId(null);
    }
  };

  const exportModelfile = async (assistant: AiAssistantProfile) => {
    setBusyId(assistant.id);
    try {
      const response = await aiLocalApi.assistantModelfile(assistant.id);
      setModelfile(response);
    } catch (issue) {
      setError(errorMessage(issue));
    } finally {
      setBusyId(null);
    }
  };

  const runTest = async () => {
    if (!testTarget || !testMessage.trim()) return;
    setTesting(true);
    setTestResult(null);
    try {
      const response = await aiLocalApi.testAssistant(testTarget.id, testMessage.trim());
      setTestResult(response.answer);
    } catch (issue) {
      setTestResult(errorMessage(issue));
    } finally {
      setTesting(false);
    }
  };

  return (
    <div className="space-y-5">
      {error && (
        <Alert tone="danger" title={t('common.error')}>
          {error}
        </Alert>
      )}
      {!engineReady && <Alert tone="warning">{t('ai.local.chat.engine_off_desc')}</Alert>}

      <Card
        title={t('ai.local.assistants.title')}
        subtitle={t('ai.local.assistants.subtitle')}
        icon={<Wand2 size={16} />}
        actions={
          <>
            <Button size="sm" variant="ghost" icon={<RefreshCw size={14} />} onClick={() => void load()} disabled={loading}>
              {t('common.refresh')}
            </Button>
            {canManage && (
              <Button
                size="sm"
                variant="primary"
                icon={<Plus size={14} />}
                onClick={() => {
                  setForm({ ...EMPTY_ASSISTANT, base_model: models[0]?.name ?? '' });
                  setFormOpen(true);
                }}
                disabled={!models.length}
              >
                {t('ai.local.assistants.create')}
              </Button>
            )}
          </>
        }
      >
        {loading && !assistants.length ? (
          <div className="flex items-center gap-2 py-4 text-sm text-muted">
            <Spinner size={15} /> {t('common.loading')}
          </div>
        ) : assistants.length === 0 ? (
          <EmptyState
            icon={<Bot size={20} />}
            title={t('ai.local.assistants.empty')}
            description={t('ai.local.assistants.empty_desc')}
            compact
          />
        ) : (
          <ul className="grid gap-3 md:grid-cols-2">
            {assistants.map((assistant) => (
              <li key={assistant.id} className="rounded-xl border border-border/70 bg-surface/40 p-3">
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <p className="truncate text-sm font-semibold text-text">{assistant.name}</p>
                    <p className="mt-0.5 truncate font-mono text-[11px] text-muted">{assistant.base_model}</p>
                  </div>
                  <Badge tone="muted">v{assistant.version}</Badge>
                </div>
                <p className="mt-2 line-clamp-2 text-xs leading-relaxed text-muted">
                  {assistant.system_prompt || t('ai.local.assistants.no_prompt')}
                </p>
                {assistant.last_error && <p className="mt-1 text-xs text-warning">{assistant.last_error}</p>}
                <div className="mt-3 flex flex-wrap gap-1.5">
                  <Button size="sm" variant="ghost" icon={<Play size={13} />} onClick={() => {
                    setTestTarget(assistant);
                    setTestMessage('');
                    setTestResult(null);
                  }}>
                    {t('ai.local.assistants.test')}
                  </Button>
                  <Button size="sm" variant="ghost" icon={<FileText size={13} />} loading={busyId === assistant.id} onClick={() => void exportModelfile(assistant)}>
                    {t('ai.local.assistants.modelfile')}
                  </Button>
                  {canManage && (
                    <>
                      <Button size="sm" variant="ghost" icon={<Layers size={13} />} loading={busyId === assistant.id} onClick={() => void version(assistant)}>
                        {t('ai.local.assistants.version')}
                      </Button>
                      <Button size="sm" variant="ghost" icon={<Copy size={13} />} loading={busyId === assistant.id} onClick={() => void duplicate(assistant)}>
                        {t('ai.local.assistants.duplicate')}
                      </Button>
                      <Button size="sm" variant="ghost" icon={<Trash2 size={13} />} onClick={() => setToDelete(assistant)}>
                        {t('common.delete')}
                      </Button>
                    </>
                  )}
                </div>
              </li>
            ))}
          </ul>
        )}
      </Card>

      <Modal
        open={formOpen}
        onClose={() => setFormOpen(false)}
        title={t('ai.local.assistants.create')}
        subtitle={t('ai.local.assistants.create_desc')}
        size="lg"
        footer={
          <>
            <Button variant="secondary" onClick={() => setFormOpen(false)}>
              {t('common.cancel')}
            </Button>
            <Button variant="primary" onClick={() => void create()} loading={saving}>
              {t('common.create')}
            </Button>
          </>
        }
      >
        <div className="space-y-3">
          <Input
            id="assistant-name"
            label={t('common.name')}
            value={form.name}
            onChange={(event) => setForm({ ...form, name: event.target.value })}
            maxLength={64}
          />
          <label className="block">
            <span className="label">{t('ai.local.assistants.base_model')}</span>
            <select className="input" value={form.base_model} onChange={(event) => setForm({ ...form, base_model: event.target.value })}>
              {models.map((model) => (
                <option key={model.name} value={model.name}>
                  {model.name}
                </option>
              ))}
            </select>
          </label>
          <label className="block">
            <span className="label">{t('ai.local.chat.system_prompt')}</span>
            <textarea
              className="input min-h-[96px] resize-y"
              value={form.system_prompt}
              onChange={(event) => setForm({ ...form, system_prompt: event.target.value })}
            />
          </label>
          <div className="grid gap-3 sm:grid-cols-3">
            <label className="block">
              <span className="label">{t('ai.local.chat.temperature')}</span>
              <input
                type="number"
                className="input font-mono"
                min={0}
                max={2}
                step={0.1}
                value={form.temperature}
                onChange={(event) => setForm({ ...form, temperature: Number(event.target.value) })}
              />
            </label>
            <label className="block">
              <span className="label">top_p</span>
              <input
                type="number"
                className="input font-mono"
                min={0}
                max={1}
                step={0.05}
                value={form.top_p}
                onChange={(event) => setForm({ ...form, top_p: Number(event.target.value) })}
              />
            </label>
            <label className="block">
              <span className="label">{t('ai.local.chat.context')}</span>
              <input
                type="number"
                className="input font-mono"
                min={512}
                max={131072}
                step={512}
                value={form.context}
                onChange={(event) => setForm({ ...form, context: Number(event.target.value) })}
              />
            </label>
          </div>
          <fieldset className="rounded-xl border border-border/70 p-3">
            <legend className="px-1 text-xs uppercase tracking-wider text-muted">{t('ai.local.knowledge.title')}</legend>
            {documents.length === 0 ? (
              <p className="text-xs text-muted">{t('ai.local.assistants.no_knowledge')}</p>
            ) : (
              <div className="space-y-1.5">
                {documents.map((document) => (
                  <label key={document.id} className="flex items-center gap-2 text-sm text-text">
                    <input
                      type="checkbox"
                      checked={form.knowledge_ids.includes(document.id)}
                      onChange={(event) => {
                        setForm((current) => ({
                          ...current,
                          knowledge_ids: event.target.checked
                            ? [...current.knowledge_ids, document.id]
                            : current.knowledge_ids.filter((id) => id !== document.id),
                        }));
                      }}
                    />
                    <span className="min-w-0 truncate">{document.name}</span>
                  </label>
                ))}
              </div>
            )}
          </fieldset>
        </div>
      </Modal>

      <Modal
        open={modelfile !== null}
        onClose={() => setModelfile(null)}
        title={t('ai.local.assistants.modelfile')}
        subtitle={modelfile?.name}
        size="lg"
        footer={
          <>
            <Button
              variant="secondary"
              icon={<Copy size={14} />}
              onClick={() => {
                if (modelfile) void navigator.clipboard.writeText(modelfile.modelfile).catch(() => undefined);
              }}
            >
              {t('common.copy')}
            </Button>
            <Button variant="primary" onClick={() => setModelfile(null)}>
              {t('common.close')}
            </Button>
          </>
        }
      >
        <pre className="max-h-[60vh] overflow-auto rounded-xl border border-border bg-surface/70 p-3 text-xs leading-relaxed">
          <code className="font-mono text-text">{modelfile?.modelfile}</code>
        </pre>
      </Modal>

      <Modal
        open={testTarget !== null}
        onClose={() => setTestTarget(null)}
        title={t('ai.local.assistants.test')}
        subtitle={testTarget?.name}
        footer={
          <>
            <Button variant="secondary" onClick={() => setTestTarget(null)}>
              {t('common.close')}
            </Button>
            <Button variant="primary" onClick={() => void runTest()} loading={testing} disabled={!testMessage.trim()}>
              {t('ai.local.assistants.send_test')}
            </Button>
          </>
        }
      >
        <div className="space-y-3">
          <label className="block">
            <span className="label">{t('ai.local.chat.input')}</span>
            <textarea className="input min-h-[80px] resize-y" value={testMessage} onChange={(event) => setTestMessage(event.target.value)} />
          </label>
          {testResult && (
            <div className="rounded-xl border border-border/70 bg-surface/50 p-3">
              <Markdown text={testResult} />
            </div>
          )}
        </div>
      </Modal>

      <ConfirmDialog
        open={toDelete !== null}
        title={t('ai.local.assistants.delete_title', { name: toDelete?.name ?? '' })}
        message={t('ai.local.assistants.delete_message')}
        tone="danger"
        confirmLabel={t('common.delete')}
        loading={deleting}
        onCancel={() => setToDelete(null)}
        onConfirm={() => void confirmDelete()}
      />
    </div>
  );
}

/* ============================================================================
   Onglet 5 : base de connaissances
   ============================================================================ */

function KnowledgePanel({
  documents,
  excluded,
  loading,
  error,
  canManage,
  onRefresh,
}: {
  documents: AiKnowledgeDocument[];
  excluded: string[];
  loading: boolean;
  error: string | null;
  canManage: boolean;
  onRefresh: () => void;
}) {
  const t = useT();
  const [uploading, setUploading] = useState(false);
  const [folder, setFolder] = useState('');
  const [message, setMessage] = useState<string | null>(null);
  const [toDelete, setToDelete] = useState<AiKnowledgeDocument | null>(null);
  const [deleting, setDeleting] = useState(false);
  const fileRef = useRef<HTMLInputElement | null>(null);

  const upload = async (file: File | undefined) => {
    if (!file) return;
    setUploading(true);
    setMessage(null);
    try {
      await aiLocalApi.addKnowledge(file);
      onRefresh();
      setMessage(t('ai.local.knowledge.added'));
    } catch (issue) {
      setMessage(errorMessage(issue));
    } finally {
      setUploading(false);
      if (fileRef.current) fileRef.current.value = '';
    }
  };

  const importFolder = async () => {
    if (!folder.trim()) return;
    setUploading(true);
    setMessage(null);
    try {
      const response = await aiLocalApi.addKnowledgeFolder(folder.trim());
      onRefresh();
      setMessage(
        t('ai.local.knowledge.folder_result', {
          added: response.documents.length,
          skipped: response.skipped.length,
        }),
      );
    } catch (issue) {
      setMessage(errorMessage(issue));
    } finally {
      setUploading(false);
    }
  };

  const confirmDelete = async () => {
    if (!toDelete) return;
    setDeleting(true);
    try {
      await aiLocalApi.deleteKnowledge(toDelete.id);
      setToDelete(null);
      onRefresh();
    } catch (issue) {
      setMessage(errorMessage(issue));
    } finally {
      setDeleting(false);
    }
  };

  return (
    <div className="space-y-5">
      {error && (
        <Alert tone="danger" title={t('ai.local.error.load')}>
          {error}
        </Alert>
      )}
      {message && <Alert tone="info">{message}</Alert>}

      {canManage && (
        <Card title={t('ai.local.knowledge.import')} subtitle={t('ai.local.knowledge.import_desc')} icon={<BookOpen size={16} />}>
          <div className="space-y-3">
            <div className="flex flex-wrap items-center gap-2">
              <input
                ref={fileRef}
                type="file"
                accept=".txt,.md,.markdown,text/plain"
                onChange={(event) => void upload(event.target.files?.[0])}
                className="sr-only"
                id="ai-knowledge-file"
              />
              <Button variant="primary" loading={uploading} onClick={() => fileRef.current?.click()} icon={<Download size={15} />}>
                {t('ai.local.knowledge.choose_file')}
              </Button>
              <span className="text-xs text-muted">{t('ai.local.knowledge.formats')}</span>
            </div>
            <div className="flex flex-col gap-2 sm:flex-row sm:items-end">
              <Input
                id="ai-knowledge-folder"
                label={t('ai.local.knowledge.folder')}
                hint={t('ai.local.knowledge.folder_hint')}
                value={folder}
                onChange={(event) => setFolder(event.target.value)}
                className="flex-1"
                placeholder="/var/lib/nova/notes"
              />
              <Button variant="secondary" onClick={() => void importFolder()} loading={uploading} disabled={!folder.trim()}>
                {t('ai.local.knowledge.folder_action')}
              </Button>
            </div>
          </div>
        </Card>
      )}

      <Card
        title={t('ai.local.knowledge.title')}
        subtitle={t('ai.local.knowledge.subtitle')}
        icon={<BookOpen size={16} />}
        actions={
          <Button size="sm" variant="ghost" icon={<RefreshCw size={14} />} onClick={onRefresh} disabled={loading}>
            {t('common.refresh')}
          </Button>
        }
      >
        {loading && !documents.length ? (
          <div className="flex items-center gap-2 py-4 text-sm text-muted">
            <Spinner size={15} /> {t('common.loading')}
          </div>
        ) : documents.length === 0 ? (
          <EmptyState icon={<BookOpen size={20} />} title={t('ai.local.knowledge.empty')} description={t('ai.local.knowledge.empty_desc')} compact />
        ) : (
          <ul className="divide-y divide-border/60">
            {documents.map((document) => (
              <li key={document.id} className="flex flex-wrap items-center justify-between gap-2 py-2.5">
                <div className="min-w-0">
                  <p className="truncate text-sm text-text">{document.name}</p>
                  <p className="mt-0.5 break-all text-[11px] text-muted">
                    {document.path} · {formatBytes(document.size_bytes)} · {t('ai.local.knowledge.chunks', { n: document.chunks })}
                  </p>
                  {document.skipped_reason && <p className="text-[11px] text-warning">{document.skipped_reason}</p>}
                </div>
                {canManage && (
                  <Button size="sm" variant="ghost" icon={<Trash2 size={13} />} onClick={() => setToDelete(document)}>
                    {t('common.delete')}
                  </Button>
                )}
              </li>
            ))}
          </ul>
        )}
        {excluded.length > 0 && (
          <p className="mt-3 flex items-start gap-1.5 border-t border-border/60 pt-3 text-[11px] leading-relaxed text-muted">
            <AlertTriangle size={13} className="mt-0.5 shrink-0 text-warning" />
            {t('ai.local.knowledge.excluded', { list: excluded.join(', ') })}
          </p>
        )}
      </Card>

      <ConfirmDialog
        open={toDelete !== null}
        title={t('ai.local.knowledge.delete_title', { name: toDelete?.name ?? '' })}
        message={t('ai.local.knowledge.delete_message')}
        tone="danger"
        confirmLabel={t('common.delete')}
        loading={deleting}
        onCancel={() => setToDelete(null)}
        onConfirm={() => void confirmDelete()}
      />
    </div>
  );
}

/* ============================================================================
   Page
   ============================================================================ */

export default function AiLocalPage() {
  const t = useT();
  const { hasPerm } = useAuth();
  const canChat = hasPerm('ai.chat') || hasPerm('ai.view');
  const canManage = hasPerm('ai.manage');
  const canBuild = hasPerm('ai.build');

  const [tab, setTab] = useState('engine');
  const [status, setStatus] = useState<AiLocalStatus | null>(null);
  const [hardware, setHardware] = useState<AiHardware | null>(null);
  const [models, setModels] = useState<AiLocalModel[]>([]);
  const [diskUsed, setDiskUsed] = useState<number | null>(null);
  const [diskFree, setDiskFree] = useState<number | null>(null);
  const [documents, setDocuments] = useState<AiKnowledgeDocument[]>([]);
  const [excluded, setExcluded] = useState<string[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [actionMessage, setActionMessage] = useState<{ tone: 'success' | 'danger' | 'info'; text: string } | null>(null);

  const refresh = useCallback(async () => {
    setLoading(true);
    const failures: string[] = [];
    const [statusResult, hardwareResult, modelsResult, knowledgeResult] = await Promise.allSettled([
      aiLocalApi.status(),
      aiLocalApi.hardware(),
      aiLocalApi.models(),
      aiLocalApi.knowledge(),
    ]);
    if (statusResult.status === 'fulfilled') setStatus(statusResult.value);
    else failures.push(errorMessage(statusResult.reason));
    if (hardwareResult.status === 'fulfilled') setHardware(hardwareResult.value);
    else failures.push(errorMessage(hardwareResult.reason));
    if (modelsResult.status === 'fulfilled') {
      setModels(modelsResult.value.models);
      setDiskUsed(modelsResult.value.disk_used_bytes);
      setDiskFree(modelsResult.value.disk_free_bytes);
    } else failures.push(errorMessage(modelsResult.reason));
    if (knowledgeResult.status === 'fulfilled') {
      setDocuments(knowledgeResult.value.documents);
      setExcluded(knowledgeResult.value.excluded_patterns);
    } else failures.push(errorMessage(knowledgeResult.reason));
    setError(failures.length ? failures.join(' · ') : null);
    setLoading(false);
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const runEngineAction = async (kind: 'install' | 'start') => {
    setBusy(kind);
    setActionMessage(null);
    try {
      const response = kind === 'install' ? await aiLocalApi.installEngine() : await aiLocalApi.startEngine();
      setActionMessage({ tone: response.ok ? 'success' : 'danger', text: response.detail });
      await refresh();
    } catch (issue) {
      setActionMessage({ tone: 'danger', text: errorMessage(issue) });
    } finally {
      setBusy(null);
    }
  };

  const tabs: TabDef[] = [
    { id: 'engine', label: t('ai.local.tab.engine'), icon: <Cpu size={15} /> },
    { id: 'models', label: t('ai.local.tab.models'), icon: <Layers size={15} /> },
    { id: 'chat', label: t('ai.local.tab.chat'), icon: <MessageSquare size={15} /> },
    { id: 'assistants', label: t('ai.local.tab.assistants'), icon: <Wand2 size={15} /> },
    { id: 'knowledge', label: t('ai.local.tab.knowledge'), icon: <BookOpen size={15} /> },
  ];

  const activeModel = useMemo(() => models[0]?.name ?? '', [models]);

  if (!canChat && !canManage) {
    return (
      <div>
        <PageHeader title={t('ai.local.title')} subtitle={t('ai.local.subtitle')} icon={<BrainCircuit size={21} />} />
        <Alert tone="warning" title={t('ai.local.no_permission')}>
          {t('ai.local.no_permission_desc')}
        </Alert>
      </div>
    );
  }

  return (
    <div>
      <PageHeader
        title={t('ai.local.title')}
        subtitle={t('ai.local.subtitle')}
        icon={<BrainCircuit size={21} />}
        badge={
          <Badge tone={status?.running ? 'success' : status?.installed ? 'warning' : 'muted'} dot pulse={Boolean(status?.running)}>
            {status?.running
              ? t('ai.local.status.ready')
              : status?.installed
                ? t('ai.local.status.stopped')
                : t('ai.local.status.missing')}
          </Badge>
        }
        actions={
          <Button size="sm" variant="ghost" icon={<RefreshCw size={14} />} onClick={() => void refresh()} loading={loading}>
            {t('common.refresh')}
          </Button>
        }
      />

      <TabBar tabs={tabs} active={tab} onChange={setTab} />

      <div
        role="tabpanel"
        id={`ai-local-panel-${tab}`}
        aria-labelledby={`ai-local-tab-${tab}`}
        className="animate-fade-in"
      >
        {tab === 'engine' && (
          <EnginePanel
            status={status}
            hardware={hardware}
            loading={loading}
            error={error}
            canManage={canManage}
            onRefresh={() => void refresh()}
            onInstall={() => void runEngineAction('install')}
            onStart={() => void runEngineAction('start')}
            busy={busy}
            actionMessage={actionMessage}
          />
        )}
        {tab === 'models' && (
          <ModelsPanel
            models={models}
            diskUsed={diskUsed}
            diskFree={diskFree}
            loading={loading}
            error={error}
            canManage={canManage}
            onRefresh={() => void refresh()}
          />
        )}
        {tab === 'chat' && <ChatPanel models={models} canChat={canChat} engineReady={Boolean(status?.running)} />}
        {tab === 'assistants' && (
          <AssistantsPanel
            models={models}
            documents={documents}
            canManage={canManage || canBuild}
            engineReady={Boolean(status?.running)}
          />
        )}
        {tab === 'knowledge' && (
          <KnowledgePanel
            documents={documents}
            excluded={excluded}
            loading={loading}
            error={error}
            canManage={canManage || canBuild}
            onRefresh={() => void refresh()}
          />
        )}
      </div>

      {activeModel && tab === 'chat' && (
        <p className="mt-4 flex items-center gap-1.5 text-[11px] text-muted">
          <HardDrive size={12} /> {t('ai.local.chat.local_only')}
        </p>
      )}
    </div>
  );
}
