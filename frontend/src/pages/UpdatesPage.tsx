import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react';
import {
  CheckCircle2,
  Clock,
  Download,
  Github,
  History,
  Package,
  RefreshCw,
  Search,
  Server,
  Terminal,
  Trash2,
  X,
} from 'lucide-react';
import {
  Alert,
  Badge,
  Button,
  Card,
  ConfirmDialog,
  EmptyState,
  Input,
  PageHeader,
  Spinner,
  Tabs,
  cn,
} from '../components/ui';
import AppUpdatePanel from '../components/AppUpdatePanel';
import { useAuth } from '../hooks/useAuth';
import { useEvents } from '../hooks/useEvents';
import { useT } from '../hooks/useI18n';
import { api } from '../services/api';
import { errorMessage, formatDate } from '../services/format';
import type { TaskMeta } from '../services/types';

/* ------------------------------------------------------------------ Types */
interface UpdateItem {
  name: string;
  arch: string;
  package: string;
  version: string;
  repo: string;
}

interface UpdatesStatus {
  fedora_version: string;
  os: string;
  kernel: string;
  updates: UpdateItem[];
  updates_count: number;
  updates_ok: boolean;
  updates_error: string | null;
  checked_at: number;
  installed_packages: number | null;
  installed_error: string | null;
}

interface HistoryResponse {
  ok: boolean;
  lines: string[];
  error: string | null;
}

interface SearchResponse {
  ok: boolean;
  query: string;
  lines: string[];
  error: string | null;
}

type ActionKind = 'upgrade' | 'autoremove';

type UpdatesTab = 'system' | 'nova';

const UPDATES_TABS = [
  { id: 'system', label: 'Système (Fedora)', icon: <Package size={15} /> },
  { id: 'nova', label: 'NOVA et application', icon: <Github size={15} /> },
];

/* ------------------------------------------------------------------ Petits composants */
function TaskStatusBadge({ status }: { status: string }) {
  if (status === 'running') {
    return (
      <Badge tone="info" dot pulse>
        En cours
      </Badge>
    );
  }
  if (status === 'success') {
    return (
      <Badge tone="success" dot>
        Terminée
      </Badge>
    );
  }
  if (status === 'failed') {
    return (
      <Badge tone="danger" dot>
        En échec
      </Badge>
    );
  }
  return <Badge tone="muted">{status || 'Inconnu'}</Badge>;
}

function SummaryCard({
  icon,
  label,
  value,
  sub,
  badge,
  mono = false,
}: {
  icon: ReactNode;
  label: string;
  value: string;
  sub?: ReactNode;
  badge?: ReactNode;
  mono?: boolean;
}) {
  return (
    <div className="card card-hover p-4">
      <div className="flex items-start justify-between gap-2">
        <div className="flex items-center gap-2.5">
          <span className="flex h-9 w-9 items-center justify-center rounded-xl bg-primary/15 text-primary">{icon}</span>
          <span className="text-xs font-semibold uppercase tracking-wider text-muted">{label}</span>
        </div>
        {badge}
      </div>
      <p
        className={cn('mt-3.5 truncate text-2xl font-bold tracking-tight text-text', mono && 'font-mono text-xl')}
        title={value}
      >
        {value}
      </p>
      {sub && <div className="mt-1.5 break-words text-xs leading-relaxed text-muted">{sub}</div>}
    </div>
  );
}

/* ------------------------------------------------------------------ Page */
export default function UpdatesPage() {
  const t = useT();
  const { hasPerm } = useAuth();
  const { subscribe } = useEvents();
  const canManage = hasPerm('updates.manage');
  const [tab, setTab] = useState<UpdatesTab>('system');

  const [status, setStatus] = useState<UpdatesStatus | null>(null);
  const [statusLoading, setStatusLoading] = useState(true);
  const [checking, setChecking] = useState(false);
  const [statusError, setStatusError] = useState<string | null>(null);

  const [history, setHistory] = useState<HistoryResponse | null>(null);
  const [historyLoading, setHistoryLoading] = useState(true);

  const [searchQuery, setSearchQuery] = useState('');
  const [searchResult, setSearchResult] = useState<SearchResponse | null>(null);
  const [searchLoading, setSearchLoading] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);

  const [tasks, setTasks] = useState<TaskMeta[]>([]);
  const [busy, setBusy] = useState(false);
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);
  const [selectedTask, setSelectedTask] = useState<TaskMeta | null>(null);
  const [taskError, setTaskError] = useState<string | null>(null);
  const [confirmAction, setConfirmAction] = useState<ActionKind | null>(null);
  const [starting, setStarting] = useState<ActionKind | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [actionMessage, setActionMessage] = useState<string | null>(null);
  const [refreshingAll, setRefreshingAll] = useState(false);

  const outputRef = useRef<HTMLPreElement | null>(null);

  /* --- Chargements --- */
  const loadStatus = useCallback(async (refresh = false, silent = false) => {
    if (!silent) setStatusLoading(true);
    try {
      const response = await api<UpdatesStatus>(`/updates/status?refresh=${refresh ? 'true' : 'false'}`);
      setStatus(response);
      setStatusError(null);
    } catch (err) {
      setStatusError(errorMessage(err));
    } finally {
      if (!silent) setStatusLoading(false);
    }
  }, []);

  const loadHistory = useCallback(async (refresh = false, silent = false) => {
    if (!silent) setHistoryLoading(true);
    try {
      const response = await api<HistoryResponse>(`/updates/history?refresh=${refresh ? 'true' : 'false'}`);
      setHistory(response);
    } catch (err) {
      setHistory({ ok: false, lines: [], error: errorMessage(err) });
    } finally {
      if (!silent) setHistoryLoading(false);
    }
  }, []);

  const loadTasks = useCallback(async (selectId?: string) => {
    try {
      const response = await api<{ tasks: TaskMeta[]; busy: boolean }>('/updates/tasks');
      setTasks(response.tasks);
      setBusy(response.busy);
      setTaskError(null);
      setSelectedTaskId((prev) => {
        if (selectId) return selectId;
        const running = response.tasks.find((task) => task.status === 'running');
        if (running) return running.id;
        if (prev && response.tasks.some((task) => task.id === prev)) return prev;
        return response.tasks[0]?.id ?? null;
      });
    } catch (err) {
      setTaskError(errorMessage(err));
    }
  }, []);

  useEffect(() => {
    void loadStatus(false);
    void loadHistory(false);
    void loadTasks();
  }, [loadStatus, loadHistory, loadTasks]);

  /* --- Détail de la tâche sélectionnée + polling --- */
  useEffect(() => {
    if (!selectedTaskId) {
      setSelectedTask(null);
      return;
    }
    let cancelled = false;
    setSelectedTask((prev) => (prev && prev.id === selectedTaskId ? prev : null));
    api<TaskMeta>(`/updates/tasks/${selectedTaskId}`)
      .then((detail) => {
        if (!cancelled) setSelectedTask(detail);
      })
      .catch(() => {
        if (!cancelled) setTaskError('Impossible de charger le détail de la tâche (elle a peut-être expiré).');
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
        const detail = await api<TaskMeta>(`/updates/tasks/${taskId}`);
        setSelectedTask((prev) => (prev && prev.id === taskId ? detail : prev));
        if (detail.status !== 'running') {
          void loadTasks(taskId);
          void loadStatus(true, true);
          void loadHistory(true, true);
        }
      } catch {
        // tâche momentanément indisponible : le prochain cycle réessaiera
      }
    }, 1000);
    return () => window.clearInterval(timer);
  }, [selectedId, selectedStatus, loadTasks, loadStatus, loadHistory]);

  /* --- Événements temps réel (WebSocket) --- */
  useEffect(() => {
    return subscribe('task', (event) => {
      const meta = event.data as TaskMeta | undefined;
      if (!meta || !meta.id) return;
      setTasks((prev) => {
        const exists = prev.some((task) => task.id === meta.id);
        if (exists) return prev.map((task) => (task.id === meta.id ? { ...task, ...meta } : task));
        return [meta, ...prev];
      });
      setBusy(meta.status === 'running');
      setSelectedTask((prev) => (prev && prev.id === meta.id ? { ...prev, ...meta, lines: prev.lines } : prev));
      if (meta.status === 'running') {
        setSelectedTaskId((current) => current ?? meta.id);
      } else {
        setTaskError(null);
        void loadTasks(meta.id);
        void loadStatus(true, true);
        void loadHistory(true, true);
      }
    });
  }, [subscribe, loadTasks, loadStatus, loadHistory]);

  /* --- Défilement automatique de la sortie --- */
  const outputLineCount = selectedTask?.lines?.length ?? 0;
  useEffect(() => {
    const el = outputRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [outputLineCount, selectedId]);

  /* --- Actions --- */
  const checkNow = async () => {
    if (checking) return;
    setChecking(true);
    setStatusError(null);
    try {
      const response = await api<UpdatesStatus>('/updates/check', { method: 'POST' });
      setStatus(response);
    } catch (err) {
      setStatusError(errorMessage(err));
    } finally {
      setChecking(false);
    }
  };

  const refreshAll = async () => {
    setRefreshingAll(true);
    await Promise.all([loadStatus(false, true), loadHistory(false, true), loadTasks()]);
    setRefreshingAll(false);
  };

  const startAction = async (kind: ActionKind) => {
    if (starting) return;
    setStarting(kind);
    setActionError(null);
    setActionMessage(null);
    try {
      const response =
        kind === 'upgrade'
          ? await api<{ task: TaskMeta }>('/updates/upgrade', { method: 'POST' })
          : await api<{ task: TaskMeta }>('/updates/autoremove', { method: 'POST', json: { confirm: true } });
      const task = response.task;
      setConfirmAction(null);
      setSelectedTaskId(task.id);
      setSelectedTask({ ...task, lines: [] });
      setBusy(true);
      setTasks((prev) => [task, ...prev.filter((item) => item.id !== task.id)]);
      setActionMessage(
        kind === 'upgrade'
          ? 'Mise à jour lancée. Suivez sa progression dans « Opération DNF ».'
          : 'Nettoyage lancé. Suivez sa progression dans « Opération DNF ».',
      );
      void loadTasks(task.id);
    } catch (err) {
      setActionError(errorMessage(err));
    } finally {
      setStarting(null);
    }
  };

  const submitSearch = async (event: FormEvent) => {
    event.preventDefault();
    const query = searchQuery.trim();
    if (!query || searchLoading) return;
    setSearchLoading(true);
    setSearchError(null);
    setSearchResult(null);
    try {
      const response = await api<SearchResponse>(`/updates/search?q=${encodeURIComponent(query)}`);
      setSearchResult(response);
    } catch (err) {
      setSearchError(errorMessage(err));
    } finally {
      setSearchLoading(false);
    }
  };

  /* --- Données dérivées --- */
  const updates = status?.updates ?? [];
  const checkedAt = status && status.checked_at > 0 ? formatDate(status.checked_at * 1000) : '—';
  const anyRunning = busy || selectedTask?.status === 'running' || tasks.some((task) => task.status === 'running');
  const actionsDisabled = !canManage || anyRunning || starting !== null;
  const outputLines = selectedTask?.lines ?? [];

  return (
    <div className="space-y-6">
      <PageHeader
        title={t('nav.updates')}
        subtitle="Paquets Fedora, mises à jour DNF, historique et recherche."
        icon={<RefreshCw size={21} />}
        badge={
          status ? (
            !status.updates_ok ? (
              <Badge tone="danger" dot>
                Vérification en échec
              </Badge>
            ) : status.updates_count > 0 ? (
              <Badge tone="warning" dot>
                {status.updates_count} mise(s) à jour
              </Badge>
            ) : (
              <Badge tone="success" dot>
                Système à jour
              </Badge>
            )
          ) : undefined
        }
        actions={
          tab === 'system' ? (
          <>
            <Button
              variant="secondary"
              icon={<RefreshCw size={15} className={refreshingAll ? 'animate-spin' : ''} />}
              onClick={() => void refreshAll()}
              disabled={refreshingAll}
            >
              {t('common.refresh')}
            </Button>
            <Button
              variant="primary"
              icon={<RefreshCw size={15} />}
              loading={checking}
              onClick={() => void checkNow()}
              disabled={checking}
            >
              {checking ? 'Vérification…' : 'Vérifier les mises à jour'}
            </Button>
          </>
          ) : undefined
        }
      />

      <Tabs tabs={UPDATES_TABS} active={tab} onChange={(id) => setTab(id as UpdatesTab)} />

      {tab === 'nova' ? (
        <AppUpdatePanel />
      ) : (
        <>
      {statusError && (
        <Alert
          tone="danger"
          title="Impossible de récupérer l’état des mises à jour"
          action={
            <Button size="sm" variant="secondary" onClick={() => void loadStatus(false)}>
              {t('common.retry')}
            </Button>
          }
        >
          {statusError}
        </Alert>
      )}

      {!canManage && (
        <Alert tone="info">
          Votre rôle permet de consulter les mises à jour et l’historique, mais pas de lancer une installation
          (permission <span className="font-mono">updates.manage</span> requise).
        </Alert>
      )}

      {actionMessage && (
        <Alert
          tone="success"
          action={
            <button
              type="button"
              className="btn-icon h-6 w-6"
              onClick={() => setActionMessage(null)}
              aria-label="Fermer"
            >
              <X size={13} />
            </button>
          }
        >
          {actionMessage}
        </Alert>
      )}

      {actionError && !confirmAction && (
        <Alert
          tone="danger"
          title="Opération refusée"
          action={
            <button
              type="button"
              className="btn-icon h-6 w-6"
              onClick={() => setActionError(null)}
              aria-label="Fermer"
            >
              <X size={13} />
            </button>
          }
        >
          {actionError}
        </Alert>
      )}

      {/* Résumé */}
      {statusLoading && !status ? (
        <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
          {[0, 1, 2, 3].map((index) => (
            <div key={index} className="card h-32 animate-pulse p-4">
              <div className="skeleton h-8 w-32" />
              <div className="skeleton mt-5 h-7 w-24" />
              <div className="skeleton mt-3 h-3 w-full" />
            </div>
          ))}
        </div>
      ) : (
        <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
          <SummaryCard
            icon={<Server size={18} />}
            label="Version Fedora"
            value={status?.fedora_version || '—'}
            sub={status?.os || '—'}
          />
          <SummaryCard
            icon={<Package size={18} />}
            label="Version du noyau"
            value={status?.kernel || '—'}
            sub="Noyau Linux actif"
            mono
          />
          <SummaryCard
            icon={<History size={18} />}
            label="Paquets installés"
            value={
              status?.installed_packages !== null && status?.installed_packages !== undefined
                ? String(status.installed_packages)
                : '—'
            }
            sub={status?.installed_error || 'Paquets RPM installés sur le serveur'}
          />
          <SummaryCard
            icon={<Download size={18} />}
            label="Mises à jour disponibles"
            value={status ? String(status.updates_count) : '—'}
            badge={
              status ? (
                <Badge
                  tone={!status.updates_ok ? 'danger' : status.updates_count > 0 ? 'warning' : 'success'}
                  dot
                >
                  {!status.updates_ok ? 'Erreur' : status.updates_count > 0 ? 'Disponibles' : 'À jour'}
                </Badge>
              ) : undefined
            }
            sub={`Dernière vérification : ${checkedAt}`}
          />
        </div>
      )}

      {status && !status.updates_ok && status.updates_error && (
        <Alert tone="warning" title="La vérification des mises à jour a échoué">
          {status.updates_error}
        </Alert>
      )}

      {/* Mises à jour + opération DNF */}
      <div className="grid gap-4 xl:grid-cols-3">
        <Card
          title="Mises à jour disponibles"
          subtitle={
            status
              ? `${status.updates_count} paquet(s) à mettre à jour`
              : 'Chargement de la liste des paquets…'
          }
          icon={<Package size={16} />}
          padded={false}
          className="xl:col-span-2"
        >
          {statusLoading && !status ? (
            <div className="flex items-center justify-center gap-2 py-10 text-sm text-muted">
              <Spinner size={15} /> Vérification des dépôts Fedora…
            </div>
          ) : status && !status.updates_ok ? (
            <div className="p-4">
              <Alert tone="warning" title="Liste indisponible">
                {status.updates_error || 'La commande dnf check-update n’a pas abouti.'}
                <div className="mt-2">
                  <Button size="sm" variant="secondary" loading={checking} onClick={() => void checkNow()}>
                    Réessayer
                  </Button>
                </div>
              </Alert>
            </div>
          ) : updates.length === 0 ? (
            <EmptyState
              icon={<CheckCircle2 size={20} />}
              title="Aucune mise à jour disponible"
              description="Le système est à jour d’après la dernière vérification DNF."
            />
          ) : (
            <div className="max-h-[420px] overflow-auto">
              <table className="table-pro">
                <thead>
                  <tr>
                    <th>Paquet</th>
                    <th>Version disponible</th>
                    <th>Dépôt</th>
                  </tr>
                </thead>
                <tbody>
                  {updates.map((update) => (
                    <tr key={update.package}>
                      <td className="whitespace-nowrap font-mono text-xs font-medium text-text">{update.package}</td>
                      <td className="whitespace-nowrap font-mono text-xs text-muted">{update.version}</td>
                      <td>
                        <Badge tone="muted">{update.repo}</Badge>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Card>

        <Card title="Opération DNF" subtitle="Progression en direct" icon={<Terminal size={16} />}>
          {taskError && (
            <Alert tone="warning" className="mb-3">
              {taskError}
            </Alert>
          )}
          {selectedTask ? (
            <>
              <div className="flex flex-wrap items-start justify-between gap-2">
                <p className="text-sm font-semibold text-text">{selectedTask.title}</p>
                <TaskStatusBadge status={selectedTask.status} />
              </div>
              <dl className="mt-3 grid grid-cols-2 gap-x-4 gap-y-2 text-xs">
                <div>
                  <dt className="text-muted">Démarrée</dt>
                  <dd className="mt-0.5 text-text">{formatDate(selectedTask.created_at)}</dd>
                </div>
                <div>
                  <dt className="text-muted">Terminée</dt>
                  <dd className="mt-0.5 text-text">
                    {selectedTask.finished_at ? formatDate(selectedTask.finished_at) : '—'}
                  </dd>
                </div>
                <div>
                  <dt className="text-muted">Code de sortie</dt>
                  <dd className="mt-0.5 font-mono text-text">
                    {selectedTask.returncode !== null && selectedTask.returncode !== undefined
                      ? selectedTask.returncode
                      : '—'}
                  </dd>
                </div>
                <div>
                  <dt className="text-muted">Lancée par</dt>
                  <dd className="mt-0.5 text-text">{selectedTask.created_by || '—'}</dd>
                </div>
              </dl>
              {selectedTask.error && (
                <Alert tone="danger" className="mt-3" title="Échec de l’opération">
                  {selectedTask.error}
                </Alert>
              )}
              {selectedTask.status === 'running' && (
                <Alert tone="info" className="mt-3">
                  La mise à jour s’exécute en arrière-plan. Une opération en cours ne peut pas être interrompue
                  depuis NOVA.
                </Alert>
              )}
              <pre
                ref={outputRef}
                className="code-block mt-3 max-h-72 min-h-[110px] overflow-auto whitespace-pre-wrap"
                aria-live="polite"
              >
                {outputLines.length > 0
                  ? outputLines.join('\n')
                  : selectedTask.status === 'running'
                    ? 'En attente de la sortie de DNF…'
                    : 'Aucune sortie enregistrée.'}
              </pre>
            </>
          ) : (
            <EmptyState
              compact
              icon={<Terminal size={18} />}
              title="Aucune opération DNF"
              description="Lancez une mise à jour ou un nettoyage pour suivre la progression en direct."
            />
          )}

          <div className="mt-4 flex flex-col gap-2 sm:flex-row">
            <Button
              variant="primary"
              icon={<Download size={14} />}
              disabled={actionsDisabled}
              loading={starting === 'upgrade'}
              onClick={() => {
                setActionError(null);
                setConfirmAction('upgrade');
              }}
              className="flex-1"
            >
              Mettre à jour
            </Button>
            <Button
              variant="secondary"
              icon={<Trash2 size={14} />}
              disabled={actionsDisabled}
              loading={starting === 'autoremove'}
              onClick={() => {
                setActionError(null);
                setConfirmAction('autoremove');
              }}
              className="flex-1"
            >
              Nettoyage (autoremove)
            </Button>
          </div>
          <p className="mt-2 text-[11px] leading-relaxed text-muted">
            {anyRunning
              ? 'Une opération DNF est déjà en cours : attendez sa fin avant d’en lancer une autre.'
              : 'Les commandes DNF passent par le helper root contrôlé nova-dnf. Aucune opération ne peut être interrompue en cours d’exécution.'}
          </p>
        </Card>
      </div>

      {/* Historique des tâches + historique DNF */}
      <div className="grid gap-4 lg:grid-cols-2">
        <Card
          title="Historique des tâches"
          subtitle="Opérations DNF lancées depuis NOVA"
          icon={<Clock size={16} />}
          actions={
            <Button
              size="sm"
              variant="ghost"
              icon={<RefreshCw size={13} />}
              onClick={() => void loadTasks()}
            >
              Actualiser
            </Button>
          }
        >
          {tasks.length === 0 ? (
            <EmptyState
              compact
              icon={<Clock size={18} />}
              title="Aucune tâche récente"
              description="Les mises à jour et nettoyages lancés depuis NOVA apparaîtront ici."
            />
          ) : (
            <ul className="max-h-80 space-y-2 overflow-y-auto pr-1">
              {tasks.map((task) => (
                <li key={task.id}>
                  <button
                    type="button"
                    onClick={() => setSelectedTaskId(task.id)}
                    className={cn(
                      'flex w-full items-start justify-between gap-3 rounded-xl border px-3 py-2.5 text-left transition-colors',
                      selectedTaskId === task.id
                        ? 'border-primary/40 bg-primary/10'
                        : 'border-border/60 bg-surface/40 hover:border-border hover:bg-surface',
                    )}
                  >
                    <span className="min-w-0">
                      <span className="block truncate text-sm font-medium text-text">{task.title}</span>
                      <span className="mt-0.5 block text-[11px] text-muted">
                        {task.kind} · {formatDate(task.created_at)}
                        {task.created_by ? ` · ${task.created_by}` : ''}
                      </span>
                    </span>
                    <TaskStatusBadge status={task.status} />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </Card>

        <Card
          title="Historique DNF"
          subtitle="Dernières transactions de paquets"
          icon={<History size={16} />}
          actions={
            <Button
              size="sm"
              variant="ghost"
              icon={<RefreshCw size={13} className={historyLoading ? 'animate-spin' : ''} />}
              onClick={() => void loadHistory(true)}
              disabled={historyLoading}
            >
              Actualiser
            </Button>
          }
        >
          {historyLoading && !history ? (
            <div className="flex items-center justify-center gap-2 py-8 text-sm text-muted">
              <Spinner size={14} /> Chargement de l’historique DNF…
            </div>
          ) : history && !history.ok && history.error ? (
            <Alert tone="danger" title="Historique DNF indisponible">
              {history.error}
            </Alert>
          ) : (
            <pre className="code-block max-h-72 whitespace-pre-wrap">
              {history && history.lines.length > 0 ? history.lines.join('\n') : 'Aucun historique DNF.'}
            </pre>
          )}
        </Card>
      </div>

      {/* Recherche de paquets */}
      <Card
        title="Rechercher un paquet"
        subtitle="Recherche dans les dépôts Fedora (dnf search)"
        icon={<Search size={16} />}
      >
        <form onSubmit={(event) => void submitSearch(event)} className="flex flex-col gap-2 sm:flex-row">
          <Input
            id="package-search"
            value={searchQuery}
            onChange={(event) => setSearchQuery(event.target.value)}
            placeholder="Nom ou motif de paquet (ex. nginx, firefox, kernel*)"
            className="flex-1"
            aria-label="Nom ou motif de paquet"
            autoComplete="off"
            spellCheck={false}
          />
          <Button
            type="submit"
            variant="primary"
            icon={<Search size={14} />}
            loading={searchLoading}
            disabled={searchLoading || !searchQuery.trim()}
            className="shrink-0"
          >
            Rechercher
          </Button>
        </form>
        {searchError && (
          <Alert tone="danger" className="mt-3" title="Recherche refusée">
            {searchError}
          </Alert>
        )}
        {searchResult && (
          <div className="mt-3">
            <div className="mb-2 flex flex-wrap items-center gap-2 text-xs">
              <Badge tone={searchResult.ok ? 'success' : 'danger'} dot>
                {searchResult.ok ? 'Terminé' : 'Échec'}
              </Badge>
              <span className="text-muted">
                Recherche : <span className="font-mono text-text">{searchResult.query}</span>
              </span>
            </div>
            {searchResult.error && (
              <Alert tone="warning" className="mb-2">
                {searchResult.error}
              </Alert>
            )}
            <pre className="code-block max-h-64 whitespace-pre-wrap">
              {searchResult.lines.length > 0 ? searchResult.lines.join('\n') : 'Aucun paquet trouvé.'}
            </pre>
          </div>
        )}
      </Card>

      <ConfirmDialog
        open={confirmAction === 'upgrade'}
        title="Lancer la mise à jour des paquets ?"
        tone="warning"
        confirmLabel="Lancer la mise à jour"
        loading={starting === 'upgrade'}
        confirmDisabled={starting !== null && starting !== 'upgrade'}
        onCancel={() => {
          if (!starting) {
            setConfirmAction(null);
            setActionError(null);
          }
        }}
        onConfirm={() => void startAction('upgrade')}
        message={
          <>
            Cette action exécute <span className="font-mono text-text">dnf upgrade</span> sur le serveur Fedora. La
            progression s’affiche en direct. Une fois lancée, la mise à jour ne peut pas être interrompue depuis NOVA.
            Des services peuvent être redémarrés pendant l’opération.
          </>
        }
      >
        {actionError && (
          <Alert tone="danger" title="Opération refusée">
            {actionError}
          </Alert>
        )}
      </ConfirmDialog>

      <ConfirmDialog
        open={confirmAction === 'autoremove'}
        title="Supprimer les paquets inutilisés ?"
        tone="warning"
        confirmLabel="Lancer le nettoyage"
        loading={starting === 'autoremove'}
        confirmDisabled={starting !== null && starting !== 'autoremove'}
        onCancel={() => {
          if (!starting) {
            setConfirmAction(null);
            setActionError(null);
          }
        }}
        onConfirm={() => void startAction('autoremove')}
        message={
          <>
            Cette action exécute <span className="font-mono text-text">dnf autoremove</span> : les paquets installés
            comme dépendances et devenus inutiles seront supprimés. Consultez l’historique DNF avant de continuer.
            L’opération ne peut pas être interrompue une fois lancée.
          </>
        }
      >
        {actionError && (
          <Alert tone="danger" title="Opération refusée">
            {actionError}
          </Alert>
        )}
      </ConfirmDialog>
        </>
      )}
    </div>
  );
}
