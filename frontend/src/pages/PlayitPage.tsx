import { useCallback, useEffect, useState, type ReactNode } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  Clock,
  History,
  Play,
  RadioTower,
  RefreshCw,
  RotateCw,
  ScrollText,
  Server,
  ShieldCheck,
  Square,
  SquareTerminal,
} from 'lucide-react';
import { LogViewer } from '../components/LogViewer';
import {
  Alert,
  Badge,
  Button,
  Card,
  ConfirmDialog,
  EmptyState,
  PageHeader,
  StatusBadge,
} from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import { api } from '../services/api';
import { errorMessage, formatDate, formatUptime } from '../services/format';
import type { SystemdUnit } from '../services/types';

interface PlayitStatus {
  service: string;
  unit: SystemdUnit;
  status: string;
  active: boolean;
  failed: boolean;
  uptime_seconds: number | null;
  last_start: string | null;
  last_activity: string | null;
  main_pid: number | null;
  recent_errors: string[];
  recent_logs: string[];
  secrets_policy: string;
}

type AppAction = 'start' | 'stop' | 'restart';

function InfoTile({
  icon,
  label,
  value,
  sub,
}: {
  icon: ReactNode;
  label: string;
  value: ReactNode;
  sub?: ReactNode;
}) {
  return (
    <div className="card card-hover p-4">
      <div className="flex items-center gap-2.5">
        <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-primary/15 text-primary">{icon}</span>
        <span className="text-xs font-semibold uppercase tracking-wider text-muted">{label}</span>
      </div>
      <div className="mt-3 text-2xl font-bold tracking-tight text-text">{value}</div>
      {sub && <p className="mt-2 text-xs leading-relaxed text-muted">{sub}</p>}
    </div>
  );
}

export default function PlayitPage() {
  const t = useT();
  const { hasPerm } = useAuth();
  const canManage = hasPerm('apps.manage');

  const [status, setStatus] = useState<PlayitStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<{ tone: 'success' | 'danger'; text: string } | null>(null);
  const [actionLoading, setActionLoading] = useState<AppAction | null>(null);
  const [confirmAction, setConfirmAction] = useState<AppAction | null>(null);

  const loadStatus = useCallback(async (silent = false) => {
    if (silent) setRefreshing(true);
    else setLoading(true);
    try {
      const response = await api<PlayitStatus>('/apps/playit/status');
      setStatus(response);
      setLoadError(null);
    } catch (error) {
      setLoadError(errorMessage(error));
    } finally {
      setLoading(false);
      setRefreshing(false);
    }
  }, []);

  useEffect(() => {
    void loadStatus();
  }, [loadStatus]);

  useEffect(() => {
    const interval = window.setInterval(() => void loadStatus(true), 10000);
    return () => window.clearInterval(interval);
  }, [loadStatus]);

  const performAction = async (action: AppAction) => {
    setActionLoading(action);
    setFeedback(null);
    try {
      const response = await api<{ ok: boolean; message: string }>('/apps/playit/action', {
        method: 'POST',
        json: { action },
      });
      setFeedback({ tone: 'success', text: response.message || `Action « ${action} » effectuée.` });
      await loadStatus(true);
    } catch (error) {
      setFeedback({ tone: 'danger', text: errorMessage(error) });
    } finally {
      setActionLoading(null);
      setConfirmAction(null);
    }
  };

  const requestAction = (action: AppAction) => {
    if (action === 'start') void performAction('start');
    else setConfirmAction(action);
  };

  const active = Boolean(status?.active);
  const service = status?.service ?? 'playit.service';

  return (
    <div className="space-y-5">
      <PageHeader
        title={t('nav.playit')}
        subtitle={
          <span className="inline-flex flex-wrap items-center gap-x-2 gap-y-1">
            <span>Tunnel Playit.gg</span>
            <span className="text-muted">· Service</span>
            <code className="rounded bg-surface px-1.5 py-0.5 font-mono text-[11px] text-muted">{service}</code>
          </span>
        }
        icon={<RadioTower size={21} />}
        badge={status ? <StatusBadge active={status.active} failed={status.failed} state={status.status} /> : undefined}
        actions={
          <>
            <Button
              variant="secondary"
              icon={<RefreshCw size={15} className={refreshing ? 'animate-spin' : ''} />}
              onClick={() => void loadStatus(true)}
              disabled={refreshing}
            >
              {t('common.refresh')}
            </Button>
            <Button
              variant="success"
              icon={<Play size={15} />}
              loading={actionLoading === 'start'}
              disabled={!canManage || active || actionLoading !== null}
              title={!canManage ? 'Permission apps.manage requise' : active ? 'Le service est déjà démarré' : 'Démarrer Playit'}
              onClick={() => requestAction('start')}
            >
              {t('common.start')}
            </Button>
            <Button
              variant="danger"
              icon={<Square size={14} />}
              loading={actionLoading === 'stop'}
              disabled={!canManage || !active || actionLoading !== null}
              title={!canManage ? 'Permission apps.manage requise' : !active ? 'Le service est déjà arrêté' : 'Arrêter Playit'}
              onClick={() => requestAction('stop')}
            >
              {t('common.stop')}
            </Button>
            <Button
              variant="secondary"
              icon={<RotateCw size={15} />}
              loading={actionLoading === 'restart'}
              disabled={!canManage || actionLoading !== null}
              title={!canManage ? 'Permission apps.manage requise' : 'Redémarrer Playit'}
              onClick={() => requestAction('restart')}
            >
              {t('common.restart')}
            </Button>
          </>
        }
      />

      {!canManage && (
        <Alert tone="info" title="Mode lecture seule">
          La permission <code className="font-mono">apps.manage</code> est requise pour démarrer, arrêter ou redémarrer le service Playit.
        </Alert>
      )}

      {feedback && <Alert tone={feedback.tone}>{feedback.text}</Alert>}

      {loadError && (
        <Alert
          tone="danger"
          title="Impossible de charger l'état de Playit"
          action={
            <Button size="sm" variant="secondary" onClick={() => void loadStatus()}>
              {t('common.retry')}
            </Button>
          }
        >
          {loadError}
        </Alert>
      )}

      {loading && !status ? (
        <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
          {[0, 1, 2, 3].map((index) => (
            <div key={index} className="card h-32 animate-pulse p-4">
              <div className="skeleton h-8 w-28" />
              <div className="skeleton mt-5 h-7 w-24" />
              <div className="skeleton mt-4 h-3 w-3/4" />
            </div>
          ))}
        </div>
      ) : !status ? (
        <Card>
          <EmptyState
            icon={<Server size={20} />}
            title="État indisponible"
            description="La récupération de l'état du service Playit a échoué."
            action={
              <Button variant="secondary" icon={<RefreshCw size={14} />} onClick={() => void loadStatus()}>
                {t('common.refresh')}
              </Button>
            }
          />
        </Card>
      ) : (
        <>
          <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
            <InfoTile
              icon={<RadioTower size={18} />}
              label="Statut du service"
              value={<StatusBadge active={status.active} failed={status.failed} state={status.status} />}
              sub={status.unit?.description || service}
            />
            <InfoTile
              icon={<Clock size={18} />}
              label={t('common.uptime')}
              value={formatUptime(status.uptime_seconds)}
              sub={`Dernier démarrage : ${status.last_start ? formatDate(status.last_start) : '—'}`}
            />
            <InfoTile
              icon={<Server size={18} />}
              label="PID principal"
              value={status.main_pid ? <span className="font-mono">{status.main_pid}</span> : <span className="text-xl text-muted">—</span>}
              sub={`Sous-état systemd : ${status.unit?.sub_state ?? '—'}`}
            />
            <InfoTile
              icon={<History size={18} />}
              label="Dernière activité"
              value={
                <span className="text-lg font-semibold">
                  {status.last_activity ? formatDate(status.last_activity) : '—'}
                </span>
              }
              sub={status.active ? 'Le tunnel est supervisé par systemd.' : 'Le service est actuellement inactif.'}
            />
          </div>

          <div className="grid gap-4 lg:grid-cols-[1fr_1.35fr]">
            <div className="space-y-4">
              <Card
                title="Erreurs récentes"
                icon={<AlertTriangle size={16} />}
                subtitle="Journal systemd (priorité err), identifiants masqués"
                actions={<Badge tone={status.recent_errors.length ? 'danger' : 'success'}>{status.recent_errors.length}</Badge>}
              >
                {status.recent_errors.length === 0 ? (
                  <EmptyState
                    compact
                    icon={<CheckCircle2 size={18} />}
                    title="Aucune erreur récente"
                    description="Aucune entrée de priorité « err » n'a été trouvée récemment pour Playit."
                  />
                ) : (
                  <div className="code-block max-h-56 overflow-y-auto whitespace-pre-wrap break-words text-[11.5px] leading-relaxed text-danger/90">
                    {status.recent_errors.map((line, index) => (
                      <div key={`${index}-${line.slice(0, 32)}`} className="border-b border-border/20 py-1 last:border-b-0">
                        {line}
                      </div>
                    ))}
                  </div>
                )}
              </Card>

              <Card
                title="Dernières lignes"
                icon={<ScrollText size={16} />}
                subtitle="Extrait récent du journal du service (clés privées masquées)"
              >
                {status.recent_logs.length === 0 ? (
                  <EmptyState compact icon={<ScrollText size={18} />} title="Aucun journal récent" description="Le service n'a rien écrit récemment." />
                ) : (
                  <div className="code-block max-h-56 overflow-y-auto whitespace-pre-wrap break-words text-[11.5px] leading-relaxed text-text/85">
                    {status.recent_logs.map((line, index) => (
                      <div key={`${index}-${line.slice(0, 32)}`} className="border-b border-border/20 py-1 last:border-b-0">
                        {line}
                      </div>
                    ))}
                  </div>
                )}
              </Card>
            </div>

            <Card
              title="Journaux en direct"
              icon={<SquareTerminal size={16} />}
              subtitle={`journalctl -u ${service} -f — clés et secrets masqués`}
            >
              <LogViewer unit={service} heightClass="h-[540px]" />
            </Card>
          </div>

          <Alert tone="info" title="Confidentialité des identifiants">
            <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
              <ShieldCheck size={14} className="shrink-0 text-primary" />
              <span>
                Les clés, jetons et identifiants privés Playit ne sont jamais exposés dans l'interface ni renvoyés par l'API.{' '}
                {status.secrets_policy}
              </span>
            </span>
          </Alert>
        </>
      )}

      <ConfirmDialog
        open={confirmAction !== null}
        title={confirmAction === 'stop' ? 'Arrêter Playit ?' : 'Redémarrer Playit ?'}
        tone={confirmAction === 'stop' ? 'danger' : 'warning'}
        confirmLabel={confirmAction === 'stop' ? 'Arrêter' : 'Redémarrer'}
        loading={actionLoading !== null}
        onCancel={() => {
          if (actionLoading === null) setConfirmAction(null);
        }}
        onConfirm={() => {
          if (confirmAction) void performAction(confirmAction);
        }}
        message={
          confirmAction === 'stop' ? (
            <>
              Le service <code className="font-mono text-text">{service}</code> va être arrêté : les accès distants via Playit ne seront plus
              disponibles jusqu'à son redémarrage.
            </>
          ) : (
            <>
              Le service <code className="font-mono text-text">{service}</code> va être redémarré : le tunnel Playit sera brièvement
              interrompu.
            </>
          )
        }
      />
    </div>
  );
}
