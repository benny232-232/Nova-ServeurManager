import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { useSearchParams } from 'react-router-dom';
import {
  AlertTriangle,
  CheckCircle2,
  Cog,
  FileText,
  Play,
  Power,
  PowerOff,
  RefreshCw,
  RotateCw,
  Search,
  Square,
} from 'lucide-react';
import { LogViewer } from '../components/LogViewer';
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
  StatusBadge,
  Tabs,
  cn,
} from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import { api } from '../services/api';
import { errorMessage, formatBytes, formatDate, formatNumber, formatShortDate, formatUptime } from '../services/format';
import type { SystemdUnit } from '../services/types';

interface ServicesResponse {
  units: SystemdUnit[];
  managed_units: string[];
  count: number;
  active: number;
  failed: number;
}

type ServiceAction = 'start' | 'stop' | 'restart' | 'enable' | 'disable';
type FilterId = 'all' | 'active' | 'inactive' | 'failed' | 'managed';

const ACTION_LABELS: Record<ServiceAction, string> = {
  start: 'Démarrer',
  stop: 'Arrêter',
  restart: 'Redémarrer',
  enable: 'Activer au démarrage',
  disable: 'Désactiver au démarrage',
};

interface ActionFeedback {
  tone: 'success' | 'danger' | 'warning' | 'info';
  message: string;
}

function InfoRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="text-[11px] font-semibold uppercase tracking-wider text-muted">{label}</dt>
      <dd className="mt-1 break-words text-sm text-text">{children}</dd>
    </div>
  );
}

function unitFileTone(state: string): 'success' | 'muted' | 'info' | 'warning' {
  if (state === 'enabled') return 'success';
  if (state === 'disabled') return 'muted';
  if (state === 'static' || state === 'indirect' || state === 'generated') return 'info';
  return 'warning';
}

export default function ServicesPage() {
  const { hasPerm } = useAuth();
  const canManage = hasPerm('services.manage');
  const t = useT();
  const [searchParams, setSearchParams] = useSearchParams();

  const [units, setUnits] = useState<SystemdUnit[]>([]);
  const [counts, setCounts] = useState<{ count: number; active: number; failed: number }>({
    count: 0,
    active: 0,
    failed: 0,
  });
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [loadedOnce, setLoadedOnce] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);

  const [search, setSearch] = useState('');
  const [filter, setFilter] = useState<FilterId>('all');
  const [lastUpdated, setLastUpdated] = useState<Date | null>(null);

  const [detail, setDetail] = useState<SystemdUnit | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [actionLoading, setActionLoading] = useState<ServiceAction | null>(null);
  const [actionFeedback, setActionFeedback] = useState<ActionFeedback | null>(null);
  const [confirmAction, setConfirmAction] = useState<{ unit: SystemdUnit; action: ServiceAction } | null>(null);
  const [logsUnit, setLogsUnit] = useState<string | null>(null);

  const requestedRef = useRef<string | null>(null);

  const load = useCallback(async (silent = false) => {
    if (!silent) setLoading(true);
    try {
      const response = await api<ServicesResponse>('/services');
      setUnits(response.units);
      setCounts({ count: response.count, active: response.active, failed: response.failed });
      setLoadedOnce(true);
      setLoadError(null);
      setLastUpdated(new Date());
    } catch (err) {
      if (!silent) setLoadError(errorMessage(err));
    } finally {
      if (!silent) setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    const interval = window.setInterval(() => void load(true), 15000);
    return () => window.clearInterval(interval);
  }, [load]);

  // Garde le détail ouvert synchronisé avec la dernière liste chargée
  useEffect(() => {
    setDetail((prev) => {
      if (!prev) return prev;
      const updated = units.find((u) => u.name === prev.name);
      return updated && updated !== prev ? updated : prev;
    });
  }, [units]);

  const handleRefresh = async () => {
    setRefreshing(true);
    await load(true);
    setRefreshing(false);
  };

  const clearUnitParam = useCallback(() => {
    requestedRef.current = null;
    setSearchParams(
      (prev) => {
        const next = new URLSearchParams(prev);
        next.delete('unit');
        return next;
      },
      { replace: true },
    );
  }, [setSearchParams]);

  const openDetailByName = useCallback(
    async (name: string) => {
      setDetailLoading(true);
      try {
        const unit = await api<SystemdUnit>(`/services/${encodeURIComponent(name)}`);
        setDetail(unit);
        setActionFeedback(null);
      } catch (err) {
        setLoadError(errorMessage(err));
        clearUnitParam();
      } finally {
        setDetailLoading(false);
      }
    },
    [clearUnitParam],
  );

  // Ouverture automatique via ?unit=nova.service
  useEffect(() => {
    const unitParam = searchParams.get('unit');
    if (!unitParam) {
      requestedRef.current = null;
      return;
    }
    if (!loadedOnce || requestedRef.current === unitParam) return;
    requestedRef.current = unitParam;
    const found = units.find((u) => u.name === unitParam);
    if (found) {
      setDetail(found);
      setActionFeedback(null);
      return;
    }
    void openDetailByName(unitParam);
  }, [searchParams, loadedOnce, units, openDetailByName]);

  const openDetail = (unit: SystemdUnit) => {
    setDetail(unit);
    setActionFeedback(null);
  };

  const closeDetail = useCallback(() => {
    setDetail(null);
    setActionFeedback(null);
    clearUnitParam();
  }, [clearUnitParam]);

  const runAction = useCallback(
    async (unitName: string, action: ServiceAction) => {
      setActionFeedback(null);
      setActionLoading(action);
      try {
        const response = await api<{ ok: boolean; message: string }>(
          `/services/${encodeURIComponent(unitName)}/action`,
          { method: 'POST', json: { action } },
        );
        setActionFeedback({
          tone: 'success',
          message: response.message || `${ACTION_LABELS[action]} : action effectuée sur ${unitName}.`,
        });
        await load(true);
      } catch (err) {
        setActionFeedback({ tone: 'danger', message: errorMessage(err) });
      } finally {
        setActionLoading(null);
      }
    },
    [load],
  );

  const requestAction = (unit: SystemdUnit, action: ServiceAction) => {
    if (!canManage) return;
    if (action === 'stop' || action === 'restart') {
      setConfirmAction({ unit, action });
      return;
    }
    void runAction(unit.name, action);
  };

  const confirmPendingAction = async () => {
    const pending = confirmAction;
    if (!pending) return;
    setConfirmAction(null);
    await runAction(pending.unit.name, pending.action);
  };

  const filteredUnits = useMemo(() => {
    const needle = search.trim().toLowerCase();
    return units.filter((unit) => {
      const matchesFilter =
        filter === 'all' ||
        (filter === 'active' && unit.active) ||
        (filter === 'inactive' && !unit.active && !unit.failed) ||
        (filter === 'failed' && unit.failed) ||
        (filter === 'managed' && unit.managed);
      if (!matchesFilter) return false;
      if (!needle) return true;
      return (
        unit.name.toLowerCase().includes(needle) ||
        (unit.description || '').toLowerCase().includes(needle)
      );
    });
  }, [units, filter, search]);

  const failedUnits = useMemo(() => units.filter((u) => u.failed), [units]);
  const inactiveCount = useMemo(() => units.filter((u) => !u.active && !u.failed).length, [units]);
  const managedCount = useMemo(() => units.filter((u) => u.managed).length, [units]);

  const tabs = useMemo(
    () => [
      { id: 'all', label: 'Tous', count: counts.count || units.length },
      { id: 'active', label: 'Actifs', count: counts.active },
      { id: 'inactive', label: 'Inactifs', count: inactiveCount },
      { id: 'failed', label: 'En échec', count: counts.failed },
      { id: 'managed', label: 'Gérés', count: managedCount },
    ],
    [counts, units.length, inactiveCount, managedCount],
  );

  const detailOpen = detail !== null;

  return (
    <div>
      <PageHeader
        title={t('nav.services')}
        subtitle={`${counts.count} service(s) · ${counts.active} actif(s) · ${counts.failed} en échec${
          lastUpdated ? ` · actualisé à ${lastUpdated.toLocaleTimeString('fr-FR')}` : ''
        }`}
        icon={<Cog size={21} />}
        actions={
          <Button
            variant="secondary"
            icon={<RefreshCw size={15} className={refreshing ? 'animate-spin' : ''} />}
            onClick={() => void handleRefresh()}
            disabled={refreshing || loading}
          >
            Actualiser
          </Button>
        }
      />

      {loadError && (
        <Alert
          tone="danger"
          title="Impossible de récupérer les services"
          className="mb-4"
          action={
            <Button size="sm" variant="secondary" onClick={() => void load()}>
              Réessayer
            </Button>
          }
        >
          {loadError}
        </Alert>
      )}

      {failedUnits.length > 0 && (
        <Alert
          tone="danger"
          title={`${failedUnits.length} service(s) en échec`}
          className="mb-4"
          action={
            filter !== 'failed' ? (
              <Button size="sm" variant="secondary" onClick={() => setFilter('failed')}>
                Voir
              </Button>
            ) : undefined
          }
        >
          <span className="font-mono text-xs">
            {failedUnits
              .slice(0, 5)
              .map((u) => u.name)
              .join(', ')}
            {failedUnits.length > 5 ? ` +${failedUnits.length - 5}` : ''}
          </span>{' '}
          — consultez les détails et les journaux pour identifier la cause.
        </Alert>
      )}

      <div className="mb-4 flex flex-col gap-3 lg:flex-row lg:items-center lg:justify-between">
        <Tabs tabs={tabs} active={filter} onChange={(id) => setFilter(id as FilterId)} />
        <div className="relative w-full lg:max-w-xs">
          <Search size={15} className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-muted" />
          <Input
            aria-label="Rechercher un service"
            placeholder="Rechercher un service…"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            className="[&_input]:pl-9"
          />
        </div>
      </div>

      {detailLoading && (
        <div className="mb-4 flex items-center gap-2 text-sm text-muted">
          <Spinner size={15} /> Chargement du service…
        </div>
      )}

      <Card padded={false} className="overflow-hidden">
        {loading && !loadedOnce ? (
          <div className="flex items-center justify-center gap-2 py-16 text-sm text-muted">
            <Spinner size={18} /> Chargement des services systemd…
          </div>
        ) : filteredUnits.length === 0 ? (
          <EmptyState
            icon={<Search size={20} />}
            title="Aucun service trouvé"
            description={
              search || filter !== 'all'
                ? 'Modifiez votre recherche ou changez de filtre pour afficher d’autres services.'
                : 'Aucun service systemd n’a été retourné par le serveur.'
            }
            action={
              search || filter !== 'all' ? (
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => {
                    setSearch('');
                    setFilter('all');
                  }}
                >
                  Réinitialiser les filtres
                </Button>
              ) : undefined
            }
          />
        ) : (
          <div className="overflow-x-auto">
            <table className="table-pro min-w-[820px]">
              <thead>
                <tr>
                  <th>Service</th>
                  <th>État</th>
                  <th>Géré</th>
                  <th>PID</th>
                  <th>Uptime</th>
                  <th>Dernière modification</th>
                  <th className="text-right">Actions</th>
                </tr>
              </thead>
              <tbody>
                {filteredUnits.map((unit) => (
                  <tr
                    key={unit.name}
                    className="cursor-pointer"
                    tabIndex={0}
                    onClick={() => openDetail(unit)}
                    onKeyDown={(event) => {
                      if (event.key === 'Enter' || event.key === ' ') {
                        event.preventDefault();
                        openDetail(unit);
                      }
                    }}
                  >
                    <td>
                      <div className="flex items-center gap-2">
                        <span
                          className={cn(
                            'h-2 w-2 shrink-0 rounded-full',
                            unit.failed ? 'bg-danger' : unit.active ? 'bg-success' : 'bg-muted/50',
                          )}
                        />
                        <div className="min-w-0">
                          <p className="truncate font-mono text-xs font-semibold text-text">{unit.name}</p>
                          <p className="mt-0.5 max-w-[320px] truncate text-xs text-muted" title={unit.description}>
                            {unit.description || '—'}
                          </p>
                        </div>
                      </div>
                    </td>
                    <td>
                      <div className="flex flex-col items-start gap-1">
                        <StatusBadge active={unit.active} failed={unit.failed} state={unit.active_state} />
                        <span className="font-mono text-[10px] text-muted">
                          {unit.active_state} · {unit.sub_state}
                        </span>
                      </div>
                    </td>
                    <td>
                      {unit.managed ? (
                        <Badge tone="primary">Géré</Badge>
                      ) : (
                        <span className="text-xs text-muted" title="Unité non gérée par NOVA">
                          —
                        </span>
                      )}
                    </td>
                    <td className="font-mono text-xs text-muted">{unit.main_pid ?? '—'}</td>
                    <td className="font-mono text-xs">{formatUptime(unit.uptime_seconds)}</td>
                    <td className="text-xs text-muted" title={formatDate(unit.last_change)}>
                      {unit.last_change ? formatShortDate(unit.last_change) : '—'}
                    </td>
                    <td>
                      <div className="flex items-center justify-end gap-1.5" onClick={(event) => event.stopPropagation()}>
                        <Button size="sm" variant="secondary" onClick={() => openDetail(unit)}>
                          Détails
                        </Button>
                        <Button
                          size="sm"
                          variant="ghost"
                          icon={<FileText size={13} />}
                          onClick={() => setLogsUnit(unit.name)}
                        >
                          Journaux
                        </Button>
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>

      <div className="mt-4 flex flex-wrap items-center justify-between gap-2 text-xs text-muted">
        <span>
          {filteredUnits.length} service(s) affiché(s) sur {counts.count}. Seules les unités gérées par NOVA
          (allowlist <span className="font-mono">/etc/nova/managed-units</span>) peuvent être pilotées.
        </span>
        {!canManage && <span>Votre rôle permet la consultation et les journaux uniquement.</span>}
      </div>

      {/* Détail du service */}
      <Modal
        open={detailOpen}
        onClose={closeDetail}
        size="lg"
        icon={<Cog size={18} />}
        title={detail?.name ?? ''}
        subtitle={detail?.description || 'Service systemd'}
        footer={
          <Button variant="secondary" onClick={closeDetail}>
            Fermer
          </Button>
        }
      >
        {detail && (
          <div className="space-y-5">
            <div className="flex flex-wrap items-center gap-2">
              <StatusBadge active={detail.active} failed={detail.failed} state={detail.active_state} />
              <Badge tone={detail.managed ? 'primary' : 'muted'}>
                {detail.managed ? 'Géré par NOVA' : 'Non géré par NOVA'}
              </Badge>
              <Badge tone={unitFileTone(detail.unit_file_state)}>démarrage : {detail.unit_file_state}</Badge>
              {detail.load_state !== 'loaded' && <Badge tone="warning">load : {detail.load_state}</Badge>}
            </div>

            {actionFeedback && (
              <Alert
                tone={actionFeedback.tone}
                title={
                  actionFeedback.tone === 'success'
                    ? 'Action effectuée'
                    : actionFeedback.tone === 'danger'
                      ? 'Échec de l’action'
                      : undefined
                }
              >
                {actionFeedback.message}
              </Alert>
            )}

            {!detail.managed && (
              <Alert tone="info" title="Unité non gérée par NOVA">
                Les actions système sont désactivées pour ce service. Pour l’autoriser, ajoutez-le à{' '}
                <span className="font-mono text-xs">NOVA_MANAGED_UNITS</span> et à{' '}
                <span className="font-mono text-xs">/etc/nova/managed-units</span>, puis redémarrez NOVA.
              </Alert>
            )}
            {detail.managed && !canManage && (
              <Alert tone="warning" title="Permission insuffisante">
                Votre rôle ne permet pas de piloter les services (permission <span className="font-mono text-xs">services.manage</span>{' '}
                requise). Vous pouvez consulter les détails et les journaux.
              </Alert>
            )}

            <section>
              <h3 className="section-title mb-2.5">Actions</h3>
              <div className="flex flex-wrap gap-2">
                <Button
                  variant="success"
                  size="sm"
                  icon={<Play size={14} />}
                  loading={actionLoading === 'start'}
                  disabled={
                    !canManage || !detail.managed || actionLoading !== null || (detail.active && !detail.failed)
                  }
                  onClick={() => requestAction(detail, 'start')}
                >
                  Démarrer
                </Button>
                <Button
                  variant="danger"
                  size="sm"
                  icon={<Square size={14} />}
                  loading={actionLoading === 'stop'}
                  disabled={!canManage || !detail.managed || actionLoading !== null || (!detail.active && !detail.failed)}
                  onClick={() => requestAction(detail, 'stop')}
                >
                  Arrêter
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  icon={<RotateCw size={14} />}
                  loading={actionLoading === 'restart'}
                  disabled={!canManage || !detail.managed || actionLoading !== null}
                  onClick={() => requestAction(detail, 'restart')}
                >
                  Redémarrer
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  icon={<Power size={14} />}
                  loading={actionLoading === 'enable'}
                  disabled={
                    !canManage || !detail.managed || actionLoading !== null || detail.unit_file_state === 'enabled'
                  }
                  onClick={() => requestAction(detail, 'enable')}
                >
                  Activer au démarrage
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  icon={<PowerOff size={14} />}
                  loading={actionLoading === 'disable'}
                  disabled={
                    !canManage || !detail.managed || actionLoading !== null || detail.unit_file_state !== 'enabled'
                  }
                  onClick={() => requestAction(detail, 'disable')}
                >
                  Désactiver au démarrage
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  icon={<FileText size={14} />}
                  onClick={() => setLogsUnit(detail.name)}
                >
                  Journaux
                </Button>
              </div>
              <p className="mt-2.5 text-[11px] leading-relaxed text-muted">
                Les actions passent par le helper contrôlé <span className="font-mono">nova-ctl</span> (sudo restreint).
                Un arrêt ou un redémarrage demande une confirmation.
              </p>
            </section>

            <div className="divider !my-1" />

            <dl className="grid gap-x-6 gap-y-4 sm:grid-cols-2">
              <div className="sm:col-span-2">
                <dt className="text-[11px] font-semibold uppercase tracking-wider text-muted">Description</dt>
                <dd className="mt-1 break-words text-sm text-text">{detail.description || '—'}</dd>
              </div>
              <InfoRow label="Nom de l’unité">
                <span className="font-mono text-[13px]">{detail.name}</span>
              </InfoRow>
              <InfoRow label="États systemd">
                <span className="font-mono text-[13px]">
                  {detail.load_state} / {detail.active_state} / {detail.sub_state}
                </span>
              </InfoRow>
              <InfoRow label="PID principal">
                <span className="font-mono text-[13px]">{detail.main_pid ?? '—'}</span>
              </InfoRow>
              <InfoRow label="Temps de fonctionnement">
                <span className="font-mono text-[13px]">{formatUptime(detail.uptime_seconds)}</span>
              </InfoRow>
              <InfoRow label="Actif depuis">{detail.active_since ? formatDate(detail.active_since) : '—'}</InfoRow>
              <InfoRow label="Dernière modification">
                {detail.last_change ? formatDate(detail.last_change) : '—'}
              </InfoRow>
              <InfoRow label="Activation au démarrage">
                <Badge tone={unitFileTone(detail.unit_file_state)}>{detail.unit_file_state}</Badge>
              </InfoRow>
              <InfoRow label="Géré par NOVA">
                {detail.managed ? <Badge tone="primary">Oui</Badge> : <Badge tone="muted">Non</Badge>}
              </InfoRow>
              <InfoRow label="Mémoire">
                <span className="font-mono text-[13px]">
                  {detail.memory_current !== null && detail.memory_current !== undefined
                    ? formatBytes(detail.memory_current)
                    : '—'}
                </span>
              </InfoRow>
              <InfoRow label="Tâches">
                <span className="font-mono text-[13px]">
                  {detail.tasks_current !== null && detail.tasks_current !== undefined
                    ? formatNumber(detail.tasks_current)
                    : '—'}
                </span>
              </InfoRow>
              <div className="sm:col-span-2">
                <InfoRow label="Fichier d’unité">
                  <span className="font-mono text-xs">{detail.fragment_path || '—'}</span>
                </InfoRow>
              </div>
              <div className="sm:col-span-2">
                <InfoRow label="Répertoire de travail">
                  <span className="font-mono text-xs">{detail.working_directory || '—'}</span>
                </InfoRow>
              </div>
            </dl>
          </div>
        )}
      </Modal>

      {/* Confirmation arrêt / redémarrage */}
      <ConfirmDialog
        open={confirmAction !== null}
        title={
          confirmAction
            ? `${ACTION_LABELS[confirmAction.action]} ${confirmAction.unit.name} ?`
            : 'Confirmer l’action'
        }
        tone="danger"
        confirmLabel={confirmAction ? ACTION_LABELS[confirmAction.action] : 'Confirmer'}
        loading={actionLoading !== null}
        onCancel={() => setConfirmAction(null)}
        onConfirm={() => void confirmPendingAction()}
        message={
          confirmAction?.action === 'stop' ? (
            <span>
              Le service <span className="font-mono text-xs text-text">{confirmAction.unit.name}</span> va être arrêté
              immédiatement. Les utilisateurs ou clients connectés à ce service seront déconnectés.
            </span>
          ) : (
            <span>
              Le service <span className="font-mono text-xs text-text">{confirmAction?.unit.name}</span> va être
              redémarré immédiatement. Une courte interruption est à prévoir.
            </span>
          )
        }
      >
        {confirmAction && (
          <div className="flex items-start gap-2 rounded-xl border border-warning/30 bg-warning/10 px-3 py-2.5 text-xs text-text">
            <AlertTriangle size={15} className="mt-0.5 shrink-0 text-warning" />
            <span>
              Action journalisée et exécutée avec les privilèges limités de NOVA. Vérifiez l’état du service après
              l’opération.
            </span>
          </div>
        )}
      </ConfirmDialog>

      {/* Journaux */}
      <Modal
        open={logsUnit !== null}
        onClose={() => setLogsUnit(null)}
        size="lg"
        icon={<FileText size={18} />}
        title="Journaux du service"
        subtitle={logsUnit ?? ''}
        footer={
          <Button variant="secondary" onClick={() => setLogsUnit(null)}>
            Fermer
          </Button>
        }
      >
        {logsUnit && <LogViewer unit={logsUnit} heightClass="h-[26rem]" />}
        <p className="mt-3 flex items-center gap-1.5 text-[11px] text-muted">
          <CheckCircle2 size={12} className="text-success" /> Les mots de passe, jetons et clés sont masqués
          automatiquement dans les journaux.
        </p>
      </Modal>
    </div>
  );
}
