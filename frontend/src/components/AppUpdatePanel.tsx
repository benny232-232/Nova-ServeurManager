import { useCallback, useEffect, useRef, useState } from 'react';
import {
  CheckCircle2,
  Clock,
  Download,
  Github,
  Laptop,
  RefreshCw,
  Terminal,
  X,
} from 'lucide-react';
import { Alert, Badge, Button, Card, EmptyState, Spinner, cn } from './ui';
import { useAuth } from '../hooks/useAuth';
import { api } from '../services/api';
import { errorMessage, formatDate } from '../services/format';
import type { TaskMeta } from '../services/types';

/* ------------------------------------------------------------------ Types */
interface AppUpdateStatus {
  ok: boolean;
  source_dir: string | null;
  is_git_repo?: boolean;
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

interface DesktopUpdateStatus {
  status: string;
  message?: string;
  percent?: number;
  version?: string;
}

function InfoRow({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div>
      <dt className="text-xs text-muted">{label}</dt>
      <dd className="mt-0.5 text-text">{children}</dd>
    </div>
  );
}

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

/* ------------------------------------------------------------------ Panneau */
export default function AppUpdatePanel() {
  const { hasPerm } = useAuth();
  const canManage = hasPerm('updates.manage');

  const desktop = window.novaDesktop;
  const [desktopStatus, setDesktopStatus] = useState<DesktopUpdateStatus | null>(null);
  const [desktopBusy, setDesktopBusy] = useState(false);
  const [desktopMessage, setDesktopMessage] = useState<{ tone: 'success' | 'info' | 'danger'; text: string } | null>(
    null,
  );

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

  /* --- État du dépôt serveur --- */
  const loadStatus = useCallback(async (silent = false) => {
    if (!silent) setLoading(true);
    try {
      const response = await api<AppUpdateStatus>('/app-update/status');
      setStatus(response);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      if (!silent) setLoading(false);
    }
  }, []);

  const loadTasks = useCallback(async (selectId?: string) => {
    try {
      const response = await api<{ tasks: TaskMeta[]; busy: boolean }>('/app-update/tasks?kind=app.update');
      setTasks(response.tasks);
      setBusy(response.busy);
      setSelectedTaskId((prev) => {
        if (selectId) return selectId;
        const running = response.tasks.find((task) => task.status === 'running');
        if (running) return running.id;
        if (prev && response.tasks.some((task) => task.id === prev)) return prev;
        return response.tasks[0]?.id ?? null;
      });
    } catch {
      // liste indisponible : on garde l'affichage actuel
    }
  }, []);

  useEffect(() => {
    void loadStatus();
    void loadTasks();
  }, [loadStatus, loadTasks]);

  /* --- Détail de la tâche + polling --- */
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
          void loadStatus(true);
        }
      } catch {
        // prochain cycle
      }
    }, 1500);
    return () => window.clearInterval(timer);
  }, [selectedId, selectedStatus, loadTasks, loadStatus]);

  const outputLines = selectedTask?.lines ?? [];
  useEffect(() => {
    const el = outputRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [outputLines.length, selectedId]);

  /* --- Mise à jour de l'application Windows --- */
  useEffect(() => {
    if (!desktop?.onUpdateStatus) return;
    return desktop.onUpdateStatus((update) => {
      setDesktopStatus(update);
      if (update.status === 'available') {
        setDesktopMessage({ tone: 'info', text: `NOVA ${update.version ?? ''} est disponible. Téléchargement en cours…` });
      } else if (update.status === 'downloaded') {
        setDesktopMessage({
          tone: 'success',
          text: `NOVA ${update.version ?? ''} est prête. Elle s'installera à la prochaine fermeture de l'application.`,
        });
      } else if (update.status === 'none') {
        setDesktopMessage({ tone: 'info', text: 'Aucune nouvelle version de l’application Windows.' });
      } else if (update.status === 'error') {
        setDesktopMessage({ tone: 'danger', text: update.message || 'Vérification impossible.' });
      }
    });
  }, [desktop]);

  const checkDesktopUpdate = async () => {
    if (!desktop || desktopBusy) return;
    setDesktopBusy(true);
    setDesktopMessage(null);
    try {
      const result = await desktop.checkForUpdates();
      setDesktopMessage({
        tone: result.ok ? 'info' : 'danger',
        text: result.message || (result.ok ? 'Recherche lancée.' : 'Aucune mise à jour disponible.'),
      });
    } catch (err) {
      setDesktopMessage({ tone: 'danger', text: errorMessage(err) });
    } finally {
      setDesktopBusy(false);
    }
  };

  /* --- Mise à jour du serveur --- */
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
      setTasks((prev) => [task, ...prev.filter((item) => item.id !== task.id)]);
      setActionMessage('Mise à jour lancée depuis GitHub. Suivez sa progression ci-dessous. NOVA va redémarrer.');
    } catch (err) {
      setActionError(errorMessage(err));
    } finally {
      setStarting(false);
    }
  };

  const behind = status?.behind;
  const canUpdate = canManage && status?.ok === true && status.is_git_repo === true && !busy && !starting;
  const desktopProcessing = desktopStatus?.status === 'downloading' || desktopStatus?.status === 'checking';

  return (
    <div className="space-y-5">
      {actionMessage && (
        <Alert
          tone="success"
          action={
            <button type="button" className="btn-icon h-6 w-6" onClick={() => setActionMessage(null)} aria-label="Fermer">
              <X size={13} />
            </button>
          }
        >
          {actionMessage}
        </Alert>
      )}
      {actionError && (
        <Alert
          tone="danger"
          title="Opération refusée"
          action={
            <button type="button" className="btn-icon h-6 w-6" onClick={() => setActionError(null)} aria-label="Fermer">
              <X size={13} />
            </button>
          }
        >
          {actionError}
        </Alert>
      )}

      {/* Serveur */}
      <Card
        title="Serveur NOVA"
        subtitle="Récupère le code depuis le dépôt GitHub, puis applique la mise à jour."
        icon={<Github size={16} />}
        actions={
          <Button
            size="sm"
            variant="ghost"
            icon={<RefreshCw size={13} className={loading ? 'animate-spin' : ''} />}
            onClick={() => void loadStatus()}
            disabled={loading}
          >
            Actualiser
          </Button>
        }
      >
        {error && (
          <Alert tone="danger" className="mb-4" title="Impossible de charger l’état du dépôt">
            {error}
          </Alert>
        )}
        {loading && !status ? (
          <div className="flex items-center gap-2 text-sm text-muted">
            <Spinner size={15} /> Chargement…
          </div>
        ) : status ? (
          <div className="space-y-4">
            <dl className="grid gap-x-6 gap-y-4 sm:grid-cols-2 xl:grid-cols-3">
              <InfoRow label="Dossier source">
                <span className="break-all font-mono text-xs">{status.source_dir || '—'}</span>
              </InfoRow>
              <InfoRow label="Dépôt git">
                {status.is_git_repo ? <Badge tone="success" dot>Dépôt git</Badge> : <Badge tone="muted" dot>Pas de dépôt git</Badge>}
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
                  {behind == null ? (
                    <Badge tone="muted" dot>Inconnu</Badge>
                  ) : behind > 0 ? (
                    <Badge tone="warning" dot>{behind} commit(s) en retard</Badge>
                  ) : (
                    <Badge tone="success" dot>À jour</Badge>
                  )}
                </InfoRow>
              )}
              {status.is_git_repo && (
                <InfoRow label="Modifications locales">
                  {status.dirty ? (
                    <Badge tone="warning" dot>Modifications non commitées</Badge>
                  ) : (
                    <Badge tone="muted" dot>Propre</Badge>
                  )}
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
                Définissez <span className="font-mono">NOVA_SOURCE_DIR</span> dans /etc/nova/nova.env (chemin du dépôt
                cloné), puis relancez l’installation.
              </Alert>
            )}
            {!canManage && (
              <Alert tone="info">
                Votre rôle permet de consulter l’état, mais pas de lancer la mise à jour (permission{' '}
                <span className="font-mono">updates.manage</span> requise).
              </Alert>
            )}
            <div>
              <Button
                variant="primary"
                icon={<Download size={14} />}
                disabled={!canUpdate}
                loading={starting}
                onClick={() => void startUpdate()}
              >
                Mettre à jour le serveur
              </Button>
              <p className="mt-2 text-[11px] leading-relaxed text-muted">
                {busy
                  ? 'Une opération est déjà en cours : attendez sa fin.'
                  : 'Exécute git pull puis update.sh sur le serveur. NOVA redémarre automatiquement à la fin.'}
              </p>
            </div>
          </div>
        ) : null}
      </Card>

      {/* Progression serveur */}
      <Card title="Progression de la mise à jour" subtitle="Sortie en direct" icon={<Terminal size={16} />}>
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
                <dd className="mt-0.5 text-text">{selectedTask.finished_at ? formatDate(selectedTask.finished_at) : '—'}</dd>
              </div>
              <div>
                <dt className="text-muted">Code de sortie</dt>
                <dd className="mt-0.5 font-mono text-text">
                  {selectedTask.returncode !== null && selectedTask.returncode !== undefined ? selectedTask.returncode : '—'}
                </dd>
              </div>
              <div>
                <dt className="text-muted">Lancée par</dt>
                <dd className="mt-0.5 text-text">{selectedTask.created_by || '—'}</dd>
              </div>
            </dl>
            {selectedTask.error && (
              <Alert tone="danger" className="mt-3" title="Échec de la mise à jour">
                {selectedTask.error}
              </Alert>
            )}
            {selectedTask.status === 'running' && (
              <Alert tone="info" className="mt-3">
                La mise à jour s’exécute en arrière-plan. NOVA va redémarrer à la fin.
              </Alert>
            )}
            <pre ref={outputRef} className="code-block mt-3 max-h-72 min-h-[110px] overflow-auto whitespace-pre-wrap" aria-live="polite">
              {outputLines.length > 0
                ? outputLines.join('\n')
                : selectedTask.status === 'running'
                  ? 'En attente de la sortie…'
                  : 'Aucune sortie enregistrée.'}
            </pre>
          </>
        ) : (
          <EmptyState
            compact
            icon={<Terminal size={18} />}
            title="Aucune opération"
            description="Lancez une mise à jour pour suivre la progression en direct."
          />
        )}
      </Card>

      {tasks.length > 0 && (
        <Card title="Historique" subtitle="Mises à jour lancées depuis NOVA" icon={<Clock size={16} />}>
          <ul className="max-h-60 space-y-2 overflow-y-auto pr-1">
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
        </Card>
      )}

      {/* Application Windows */}
      <Card
        title="Application Windows"
        subtitle="Fenêtre NOVA installée sur cet ordinateur (GitHub Releases)."
        icon={<Laptop size={16} />}
      >
        {desktop ? (
          <div className="space-y-4">
            {desktopMessage && (
              <Alert tone={desktopMessage.tone} title={desktopMessage.tone === 'danger' ? 'Opération impossible' : undefined}>
                {desktopMessage.text}
              </Alert>
            )}
            <dl className="grid gap-x-6 gap-y-4 sm:grid-cols-2 xl:grid-cols-3">
              <InfoRow label="Version installée">
                <span className="font-mono text-[13px]">{desktop.versions.app}</span>
              </InfoRow>
              <InfoRow label="Electron / Chromium">
                <span className="font-mono text-[13px]">
                  {desktop.versions.electron} / {desktop.versions.chrome}
                </span>
              </InfoRow>
              <InfoRow label="Recherche">
                {desktopProcessing ? (
                  <Badge tone="info" dot pulse>
                    {desktopStatus?.status === 'downloading' ? `Téléchargement ${desktopStatus.percent ?? 0} %` : 'Recherche…'}
                  </Badge>
                ) : desktopStatus?.status === 'downloaded' ? (
                  <Badge tone="success" dot>
                    Prête à installer
                  </Badge>
                ) : (
                  <Badge tone="muted" dot>Inactive</Badge>
                )}
              </InfoRow>
            </dl>
            <div className="flex flex-wrap items-center gap-2">
              <Button
                variant="primary"
                icon={<Download size={15} />}
                loading={desktopBusy}
                disabled={desktopBusy || desktopProcessing}
                onClick={() => void checkDesktopUpdate()}
              >
                Rechercher une mise à jour
              </Button>
              <Button variant="secondary" icon={<Github size={15} />} onClick={() => desktop.openServerSettings()}>
                Changer d’adresse du serveur
              </Button>
            </div>
            <p className="flex items-start gap-2 text-xs leading-relaxed text-muted">
              <CheckCircle2 size={14} className="mt-0.5 shrink-0" />
              La nouvelle version se télécharge en arrière-plan et s’installe à la prochaine fermeture de
              l’application.
            </p>
          </div>
        ) : (
          <Alert tone="info" title="Interface Web">
            Vous utilisez l’interface Web de NOVA. La mise à jour de l’application Windows se fait depuis
            l’application installée sur votre ordinateur.
          </Alert>
        )}
      </Card>
    </div>
  );
}
