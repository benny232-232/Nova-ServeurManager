import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import {
  Activity,
  ArrowDownToLine,
  ArrowUpFromLine,
  Cpu,
  HardDrive,
  Layers,
  List,
  MemoryStick,
  Network,
  OctagonX,
  RefreshCw,
  Search,
  Thermometer,
  X,
} from 'lucide-react';
import { Area, AreaChart, CartesianGrid, ResponsiveContainer, Tooltip, XAxis, YAxis } from 'recharts';
import {
  Alert,
  Badge,
  Button,
  Card,
  ConfirmDialog,
  EmptyState,
  Input,
  PageHeader,
  ProgressBar,
  Spinner,
  cn,
} from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useEvents } from '../hooks/useEvents';
import { useT } from '../hooks/useI18n';
import { usePreferences } from '../hooks/usePreferences';
import { api, buildQuery } from '../services/api';
import {
  errorMessage,
  formatBps,
  formatBytes,
  formatClock,
  formatDate,
  formatPercent,
  formatUptime,
  toneForPercent,
} from '../services/format';
import type { HistoryPoint, MetricsSnapshot } from '../services/types';

/* ------------------------------------------------------------------ Types */
interface ProcessInfo {
  pid: number;
  ppid: number | null;
  name: string;
  username: string;
  cpu: number;
  memory: number;
  memory_rss: number;
  status: string;
  created: number | null;
  cmdline: string;
  can_signal?: boolean;
}

interface ProcessResponse {
  processes: ProcessInfo[];
  total: number;
  filtered: number;
  current_uid: number;
  current_pid: number;
  sort: string;
}

type ProcessSort = 'cpu' | 'memory' | 'name' | 'pid';
type SignalType = 'TERM' | 'KILL';

function processStatusLabel(status: string): {
  label: string;
  tone: 'success' | 'info' | 'muted' | 'warning' | 'danger';
} {
  switch (status) {
    case 'running':
      return { label: 'En cours', tone: 'success' };
    case 'sleeping':
      return { label: 'En veille', tone: 'info' };
    case 'disk-sleep':
      return { label: 'Attente disque', tone: 'muted' };
    case 'stopped':
      return { label: 'Arrêté', tone: 'warning' };
    case 'zombie':
      return { label: 'Zombie', tone: 'danger' };
    case 'dead':
      return { label: 'Mort', tone: 'muted' };
    case 'idle':
      return { label: 'Inactif', tone: 'muted' };
    case 'waking':
      return { label: 'Réveil', tone: 'warning' };
    default:
      return { label: status || 'Inconnu', tone: 'muted' };
  }
}

/* ------------------------------------------------------------------ Petits composants */
function DetailRow({ label, value, mono = true }: { label: string; value: ReactNode; mono?: boolean }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <dt className="text-muted">{label}</dt>
      <dd className={cn('text-text', mono && 'font-mono')}>{value}</dd>
    </div>
  );
}

interface HistoryTooltipEntry {
  value?: number | string;
  dataKey?: string | number;
  name?: string;
  color?: string;
}

function HistoryTooltip({
  active,
  payload,
  label,
}: {
  active?: boolean;
  payload?: HistoryTooltipEntry[];
  label?: string | number;
}) {
  if (!active || !payload || !payload.length) return null;
  const labels: Record<string, string> = { cpu: 'CPU', ram: 'RAM' };
  return (
    <div className="rounded-xl border border-border bg-card/95 px-3 py-2 text-xs shadow-pop backdrop-blur">
      <p className="mb-1 font-medium text-muted">{typeof label === 'string' ? formatDate(label) : ''}</p>
      {payload.map((entry) => {
        const key = String(entry.dataKey ?? '');
        const numeric = typeof entry.value === 'number' ? entry.value : Number(entry.value);
        return (
          <div key={key} className="flex items-center justify-between gap-5 py-0.5">
            <span className="flex items-center gap-1.5 text-muted">
              <span className="h-2 w-2 rounded-full" style={{ background: entry.color }} />
              {labels[key] ?? entry.name ?? key}
            </span>
            <span className="font-mono font-semibold text-text">
              {Number.isFinite(numeric) ? `${numeric.toFixed(1)} %` : '—'}
            </span>
          </div>
        );
      })}
    </div>
  );
}

function ResourceHistoryChart({ points }: { points: HistoryPoint[] }) {
  const cpuColor = 'rgb(var(--c-primary))';
  const ramColor = 'rgb(var(--c-secondary))';
  return (
    <Card title="CPU & RAM — dernière heure" icon={<Activity size={16} />} padded={false} className="h-full overflow-hidden">
      <div className="px-3 pb-3 pt-4">
        {points.length < 2 ? (
          <EmptyState
            compact
            icon={<Activity size={18} />}
            title="Historique en cours de collecte"
            description="Les courbes se remplissent automatiquement toutes les quelques secondes."
          />
        ) : (
          <div className="h-[240px] w-full">
            <ResponsiveContainer width="100%" height="100%">
              <AreaChart data={points} margin={{ top: 6, right: 12, left: 0, bottom: 0 }}>
                <defs>
                  <linearGradient id="mon-grad-cpu" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="5%" stopColor={cpuColor} stopOpacity={0.38} />
                    <stop offset="95%" stopColor={cpuColor} stopOpacity={0.02} />
                  </linearGradient>
                  <linearGradient id="mon-grad-ram" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="5%" stopColor={ramColor} stopOpacity={0.3} />
                    <stop offset="95%" stopColor={ramColor} stopOpacity={0.02} />
                  </linearGradient>
                </defs>
                <CartesianGrid strokeDasharray="3 3" stroke="rgb(var(--c-border) / 0.7)" vertical={false} />
                <XAxis
                  dataKey="ts"
                  tickFormatter={(value: string) => formatClock(value)}
                  tick={{ fontSize: 10, fill: 'rgb(var(--c-muted))' }}
                  axisLine={false}
                  tickLine={false}
                  minTickGap={48}
                />
                <YAxis
                  domain={[0, 100]}
                  ticks={[0, 25, 50, 75, 100]}
                  tickFormatter={(value: number) => `${value}%`}
                  tick={{ fontSize: 10, fill: 'rgb(var(--c-muted))' }}
                  axisLine={false}
                  tickLine={false}
                  width={48}
                />
                <Tooltip content={<HistoryTooltip />} />
                <Area
                  type="monotone"
                  dataKey="cpu"
                  name="CPU"
                  stroke={cpuColor}
                  strokeWidth={2}
                  fill="url(#mon-grad-cpu)"
                  fillOpacity={1}
                  dot={false}
                  activeDot={{ r: 3, strokeWidth: 0 }}
                  isAnimationActive={false}
                />
                <Area
                  type="monotone"
                  dataKey="ram"
                  name="RAM"
                  stroke={ramColor}
                  strokeWidth={2}
                  fill="url(#mon-grad-ram)"
                  fillOpacity={1}
                  dot={false}
                  activeDot={{ r: 3, strokeWidth: 0 }}
                  isAnimationActive={false}
                />
              </AreaChart>
            </ResponsiveContainer>
          </div>
        )}
        <div className="mt-2 flex flex-wrap items-center gap-4 px-1">
          <span className="flex items-center gap-1.5 text-[11px] text-muted">
            <span className="h-2 w-2 rounded-full" style={{ background: cpuColor }} /> CPU
          </span>
          <span className="flex items-center gap-1.5 text-[11px] text-muted">
            <span className="h-2 w-2 rounded-full" style={{ background: ramColor }} /> RAM
          </span>
        </div>
      </div>
    </Card>
  );
}

/* ------------------------------------------------------------------ Page */
export default function MonitoringPage() {
  const t = useT();
  const { metrics: liveMetrics, connected } = useEvents();
  const { prefs } = usePreferences();
  const { hasPerm } = useAuth();
  const canManage = hasPerm('process.manage');

  const [fallbackMetrics, setFallbackMetrics] = useState<MetricsSnapshot | null>(null);
  const [history, setHistory] = useState<HistoryPoint[]>([]);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [metricsError, setMetricsError] = useState<string | null>(null);
  const [connectionsCount, setConnectionsCount] = useState<number | null>(null);

  const metrics = liveMetrics ?? fallbackMetrics;

  const loadConnectionsCount = useCallback(async () => {
    try {
      const response = await api<{ total: number }>('/network/connections');
      setConnectionsCount(response.total);
    } catch {
      // le compteur reste sur sa dernière valeur connue
    }
  }, []);

  const loadMetrics = useCallback(async (silent = false) => {
    if (!silent) setLoading(true);
    try {
      const response = await api<MetricsSnapshot>('/monitoring/latest');
      setFallbackMetrics(response);
      setMetricsError(null);
    } catch (err) {
      setMetricsError(errorMessage(err));
    } finally {
      if (!silent) setLoading(false);
    }
  }, []);

  const loadHistory = useCallback(async () => {
    try {
      const response = await api<{ points: HistoryPoint[] }>('/monitoring/history?hours=1');
      setHistory(response.points);
    } catch {
      // l'historique se remplit avec le flux temps réel
    }
  }, []);

  /* --- Processus --- */
  const [processes, setProcesses] = useState<ProcessInfo[]>([]);
  const [processMeta, setProcessMeta] = useState<{
    total: number;
    filtered: number;
    current_uid: number;
    current_pid: number;
  } | null>(null);
  const [processesLoading, setProcessesLoading] = useState(true);
  const [processesError, setProcessesError] = useState<string | null>(null);
  const [searchInput, setSearchInput] = useState('');
  const [debouncedSearch, setDebouncedSearch] = useState('');
  const [sort, setSort] = useState<ProcessSort>('cpu');
  const processReqRef = useRef(0);

  const loadProcesses = useCallback(
    async (silent = false) => {
      const requestId = ++processReqRef.current;
      if (!silent) setProcessesLoading(true);
      try {
        const query = buildQuery({ search: debouncedSearch.trim() || undefined, sort, limit: 200 });
        const response = await api<ProcessResponse>(`/monitoring/processes${query}`);
        if (requestId !== processReqRef.current) return;
        setProcesses(response.processes);
        setProcessMeta({
          total: response.total,
          filtered: response.filtered,
          current_uid: response.current_uid,
          current_pid: response.current_pid,
        });
        setProcessesError(null);
      } catch (err) {
        if (requestId !== processReqRef.current) return;
        setProcessesError(errorMessage(err));
      } finally {
        if (requestId === processReqRef.current) setProcessesLoading(false);
      }
    },
    [debouncedSearch, sort],
  );

  useEffect(() => {
    const timer = window.setTimeout(() => setDebouncedSearch(searchInput), 300);
    return () => window.clearTimeout(timer);
  }, [searchInput]);

  useEffect(() => {
    void loadMetrics();
    void loadHistory();
    void loadConnectionsCount();
  }, [loadMetrics, loadHistory, loadConnectionsCount]);

  useEffect(() => {
    void loadProcesses();
  }, [loadProcesses]);

  useEffect(() => {
    const interval = window.setInterval(() => {
      void loadMetrics(true);
      void loadConnectionsCount();
    }, Math.max(5, prefs.auto_refresh_seconds) * 1000);
    return () => window.clearInterval(interval);
  }, [loadMetrics, loadConnectionsCount, prefs.auto_refresh_seconds]);

  useEffect(() => {
    const interval = window.setInterval(
      () => void loadProcesses(true),
      Math.max(8, prefs.auto_refresh_seconds * 2) * 1000,
    );
    return () => window.clearInterval(interval);
  }, [loadProcesses, prefs.auto_refresh_seconds]);

  useEffect(() => {
    if (!liveMetrics) return;
    const point: HistoryPoint = {
      ts: liveMetrics.ts,
      cpu: liveMetrics.cpu.percent,
      ram: liveMetrics.ram.percent,
      disk: liveMetrics.disk.percent,
      net_in: liveMetrics.network.in_bps,
      net_out: liveMetrics.network.out_bps,
      temperature: liveMetrics.cpu.temperature,
      load1: liveMetrics.cpu.load[0] ?? 0,
    };
    setHistory((prev) => {
      if (prev.length && prev[prev.length - 1].ts === point.ts) return prev;
      return [...prev, point].slice(-720);
    });
  }, [liveMetrics]);

  const refreshAll = async () => {
    setRefreshing(true);
    await Promise.all([loadMetrics(true), loadHistory(), loadProcesses(true), loadConnectionsCount()]);
    setRefreshing(false);
  };

  /* --- Arrêt de processus --- */
  const [signalTarget, setSignalTarget] = useState<ProcessInfo | null>(null);
  const [signalType, setSignalType] = useState<SignalType>('TERM');
  const [signaling, setSignaling] = useState(false);
  const [signalError, setSignalError] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<{ tone: 'success' | 'danger'; text: string } | null>(null);

  const openSignal = (proc: ProcessInfo) => {
    setSignalTarget(proc);
    setSignalType('TERM');
    setSignalError(null);
  };

  const closeSignal = () => {
    if (signaling) return;
    setSignalTarget(null);
    setSignalError(null);
  };

  const sendSignal = async () => {
    if (!signalTarget) return;
    setSignaling(true);
    setSignalError(null);
    try {
      const response = await api<{ ok: boolean; message: string }>(
        `/monitoring/processes/${signalTarget.pid}/signal`,
        { method: 'POST', json: { signal: signalType, confirm: true } },
      );
      setFeedback({ tone: 'success', text: response.message });
      setSignalTarget(null);
      window.setTimeout(() => void loadProcesses(true), 700);
    } catch (err) {
      setSignalError(errorMessage(err));
    } finally {
      setSignaling(false);
    }
  };

  /* --- Données dérivées --- */
  const partitions = metrics?.disk.partitions ?? [];
  const upInterfaces = useMemo(
    () => (metrics?.network.interfaces ?? []).filter((iface) => iface.is_up && iface.name !== 'lo'),
    [metrics],
  );
  const primaryIps = useMemo(() => {
    const ips: string[] = [];
    for (const iface of metrics?.network.interfaces ?? []) {
      for (const ip of iface.ipv4) {
        if (!ip.startsWith('127.') && !ips.includes(ip)) ips.push(ip);
      }
    }
    return ips;
  }, [metrics]);

  return (
    <div className="space-y-6">
      <PageHeader
        title={t('nav.monitoring')}
        subtitle="CPU, mémoire, disque, réseau et processus du serveur en temps réel."
        icon={<Activity size={21} />}
        badge={
          connected && liveMetrics ? (
            <Badge tone="success" dot pulse>
              Temps réel
            </Badge>
          ) : undefined
        }
        actions={
          <Button
            variant="secondary"
            icon={<RefreshCw size={15} className={refreshing ? 'animate-spin' : ''} />}
            onClick={() => void refreshAll()}
            disabled={refreshing}
          >
            {t('common.refresh')}
          </Button>
        }
      />

      {metricsError && !metrics && (
        <Alert tone="danger" title="Impossible de charger les métriques">
          {metricsError}
          <div className="mt-2">
            <Button size="sm" variant="secondary" onClick={() => void loadMetrics()}>
              {t('common.retry')}
            </Button>
          </div>
        </Alert>
      )}

      {loading && !metrics && (
        <div className="grid gap-4 xl:grid-cols-3">
          {[0, 1, 2].map((index) => (
            <div key={index} className="card h-64 animate-pulse p-4">
              <div className="skeleton h-8 w-36" />
              <div className="skeleton mt-5 h-9 w-28" />
              <div className="skeleton mt-4 h-2 w-full" />
              <div className="skeleton mt-6 h-24 w-full" />
            </div>
          ))}
        </div>
      )}

      {metrics && (
        <>
          {/* CPU / RAM / Disque */}
          <div className="grid gap-4 xl:grid-cols-3">
            <Card title="Processeur" subtitle={metrics.cpu.model || 'Processeur'} icon={<Cpu size={16} />}>
              <div className="flex flex-wrap items-end justify-between gap-3">
                <p className="text-3xl font-bold tracking-tight text-text">
                  {formatPercent(metrics.cpu.percent, 1)}
                </p>
                <div className="flex flex-wrap justify-end gap-1.5">
                  {metrics.cpu.temperature !== null && metrics.cpu.temperature !== undefined && (
                    <Badge
                      tone={
                        metrics.cpu.temperature >= 85
                          ? 'danger'
                          : metrics.cpu.temperature >= 70
                            ? 'warning'
                            : 'muted'
                      }
                    >
                      <Thermometer size={11} />
                      {metrics.cpu.temperature.toFixed(1)} °C
                    </Badge>
                  )}
                  <Badge tone="muted">{metrics.cpu.count} cœurs logiques</Badge>
                </div>
              </div>
              <ProgressBar
                value={metrics.cpu.percent}
                tone={toneForPercent(metrics.cpu.percent)}
                className="mt-3"
              />
              <div className="mt-4 flex flex-wrap items-center justify-between gap-2 text-xs text-muted">
                <span>Charge système (1 / 5 / 15 min)</span>
                <span className="font-mono text-text">
                  {metrics.cpu.load.map((value) => value.toFixed(2)).join(' · ')}
                </span>
              </div>
              <div className="divider" />
              <p className="section-title mb-2.5">Utilisation par cœur</p>
              {metrics.cpu.per_core.length === 0 ? (
                <p className="text-xs text-muted">Données par cœur indisponibles.</p>
              ) : (
                <div className="grid max-h-56 grid-cols-2 gap-x-4 gap-y-2.5 overflow-y-auto pr-1 sm:grid-cols-3 xl:grid-cols-2">
                  {metrics.cpu.per_core.map((value, index) => (
                    <div key={index}>
                      <div className="mb-1 flex items-center justify-between text-[11px]">
                        <span className="text-muted">Cœur {index}</span>
                        <span className="font-mono text-text">{value.toFixed(0)} %</span>
                      </div>
                      <ProgressBar value={value} tone={toneForPercent(value)} height="h-1.5" />
                    </div>
                  ))}
                </div>
              )}
            </Card>

            <Card title="Mémoire" subtitle="RAM et espace d'échange (swap)" icon={<MemoryStick size={16} />}>
              <p className="text-3xl font-bold tracking-tight text-text">
                {formatPercent(metrics.ram.percent, 1)}
              </p>
              <ProgressBar
                value={metrics.ram.percent}
                tone={toneForPercent(metrics.ram.percent)}
                className="mt-3"
              />
              <dl className="mt-4 space-y-2 text-xs">
                <DetailRow label="Utilisée" value={formatBytes(metrics.ram.used)} />
                <DetailRow label="Disponible" value={formatBytes(metrics.ram.available)} />
                <DetailRow label="Totale" value={formatBytes(metrics.ram.total)} />
              </dl>
              <div className="divider" />
              <div className="flex items-center justify-between gap-2 text-xs">
                <span className="section-title">Swap</span>
                <span className="font-mono text-text">
                  {metrics.ram.swap_total > 0 ? formatPercent(metrics.ram.swap_percent, 1) : 'Non configuré'}
                </span>
              </div>
              {metrics.ram.swap_total > 0 && (
                <>
                  <ProgressBar
                    value={metrics.ram.swap_percent}
                    tone={toneForPercent(metrics.ram.swap_percent)}
                    className="mt-2"
                    height="h-1.5"
                  />
                  <dl className="mt-3 space-y-2 text-xs">
                    <DetailRow label="Utilisée" value={formatBytes(metrics.ram.swap_used)} />
                    <DetailRow label="Totale" value={formatBytes(metrics.ram.swap_total)} />
                  </dl>
                </>
              )}
            </Card>

            <Card title="Disque" subtitle="Système de fichiers principal (/)" icon={<HardDrive size={16} />}>
              <p className="text-3xl font-bold tracking-tight text-text">
                {formatPercent(metrics.disk.percent, 1)}
              </p>
              <ProgressBar
                value={metrics.disk.percent}
                tone={toneForPercent(metrics.disk.percent)}
                className="mt-3"
              />
              <dl className="mt-4 space-y-2 text-xs">
                <DetailRow label="Capacité" value={formatBytes(metrics.disk.total)} />
                <DetailRow label="Utilisé" value={formatBytes(metrics.disk.used)} />
                <DetailRow label="Espace disponible" value={formatBytes(metrics.disk.free)} />
                <DetailRow label="Partitions" value={String(partitions.length)} />
                <DetailRow label="Uptime du serveur" value={formatUptime(metrics.uptime_seconds)} />
              </dl>
            </Card>
          </div>

          {/* Historique + réseau */}
          <div className="grid gap-4 lg:grid-cols-3">
            <div className="lg:col-span-2">
              <ResourceHistoryChart points={history} />
            </div>
            <Card title="Réseau" subtitle="Débits temps réel et interfaces actives" icon={<Network size={16} />}>
              <div className="grid grid-cols-2 gap-3">
                <div className="rounded-xl border border-border bg-surface/60 p-3">
                  <p className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-muted">
                    <ArrowDownToLine size={13} className="text-success" /> Entrant
                  </p>
                  <p className="mt-1.5 truncate font-mono text-sm font-semibold text-text">
                    {formatBps(metrics.network.in_bps)}
                  </p>
                </div>
                <div className="rounded-xl border border-border bg-surface/60 p-3">
                  <p className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-muted">
                    <ArrowUpFromLine size={13} className="text-warning" /> Sortant
                  </p>
                  <p className="mt-1.5 truncate font-mono text-sm font-semibold text-text">
                    {formatBps(metrics.network.out_bps)}
                  </p>
                </div>
              </div>
              <dl className="mt-4 space-y-2 text-xs">
                <DetailRow label="Total reçu" value={formatBytes(metrics.network.total_in)} />
                <DetailRow label="Total envoyé" value={formatBytes(metrics.network.total_out)} />
                <DetailRow
                  label="Connexions actives"
                  value={connectionsCount !== null ? String(connectionsCount) : '—'}
                />
              </dl>
              <div className="divider" />
              <p className="section-title mb-2">Adresses & interfaces actives</p>
              <div className="mb-2 flex flex-wrap gap-1.5">
                {primaryIps.length > 0 ? (
                  primaryIps.map((ip) => (
                    <Badge key={ip} tone="info" className="font-mono">
                      {ip}
                    </Badge>
                  ))
                ) : (
                  <span className="text-xs text-muted">Aucune adresse IPv4 active.</span>
                )}
              </div>
              {upInterfaces.length === 0 ? (
                <p className="text-xs text-muted">Aucune interface active.</p>
              ) : (
                <ul className="max-h-36 space-y-1.5 overflow-y-auto text-xs">
                  {upInterfaces.map((iface) => (
                    <li
                      key={iface.name}
                      className="flex items-center justify-between gap-2 rounded-lg bg-surface/50 px-2.5 py-1.5"
                    >
                      <span className="font-mono text-text">{iface.name}</span>
                      <span className="truncate font-mono text-[11px] text-muted">
                        {iface.ipv4.filter((ip) => !ip.startsWith('127.')).join(', ') || '—'}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
              <p className="mt-3 text-[11px] text-muted">
                Connexions actives, ports en écoute et outils : page Réseau.
              </p>
            </Card>
          </div>

          {/* Partitions */}
          <Card title="Partitions et systèmes de fichiers" icon={<Layers size={16} />} padded={false}>
            {partitions.length === 0 ? (
              <EmptyState compact icon={<HardDrive size={18} />} title="Aucune partition détectée" />
            ) : (
              <div className="overflow-x-auto">
                <table className="table-pro">
                  <thead>
                    <tr>
                      <th>Périphérique</th>
                      <th>Point de montage</th>
                      <th>Type</th>
                      <th className="text-right">Taille</th>
                      <th className="text-right">Utilisé</th>
                      <th className="text-right">Libre</th>
                      <th className="min-w-[170px]">Utilisation</th>
                    </tr>
                  </thead>
                  <tbody>
                    {partitions.map((part) => (
                      <tr key={`${part.device}-${part.mountpoint}`}>
                        <td className="whitespace-nowrap font-mono text-xs text-text">{part.device || '—'}</td>
                        <td className="whitespace-nowrap font-mono text-xs text-text">{part.mountpoint}</td>
                        <td>
                          <Badge tone="muted">{part.fstype || '—'}</Badge>
                        </td>
                        <td className="whitespace-nowrap text-right font-mono text-xs">{formatBytes(part.total)}</td>
                        <td className="whitespace-nowrap text-right font-mono text-xs">{formatBytes(part.used)}</td>
                        <td className="whitespace-nowrap text-right font-mono text-xs">{formatBytes(part.free)}</td>
                        <td>
                          {part.percent !== null && part.percent !== undefined ? (
                            <div className="flex items-center gap-2">
                              <ProgressBar
                                value={part.percent}
                                tone={toneForPercent(part.percent)}
                                height="h-1.5"
                                className="min-w-[80px]"
                              />
                              <span className="w-14 shrink-0 text-right font-mono text-xs text-text">
                                {formatPercent(part.percent, 1)}
                              </span>
                            </div>
                          ) : (
                            <span className="text-xs text-muted">—</span>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
        </>
      )}

      {/* Processus */}
      <Card
        title="Processus"
        icon={<List size={16} />}
        subtitle={
          processMeta
            ? `${processMeta.filtered} affiché(s) sur ${processMeta.total} processus`
            : 'Liste des processus du serveur'
        }
        padded={false}
        actions={
          <Button
            size="sm"
            variant="ghost"
            icon={<RefreshCw size={13} className={processesLoading ? 'animate-spin' : ''} />}
            onClick={() => void loadProcesses()}
            disabled={processesLoading}
          >
            Actualiser
          </Button>
        }
      >
        <div className="space-y-3 border-b border-border/70 p-4">
          <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
            <Input
              id="process-search"
              icon={<Search size={15} />}
              placeholder="Rechercher par nom, PID, utilisateur ou commande…"
              value={searchInput}
              onChange={(event) => setSearchInput(event.target.value)}
              className="flex-1"
              aria-label="Rechercher un processus"
            />
            <select
              className="input w-full sm:w-56"
              value={sort}
              onChange={(event) => setSort(event.target.value as ProcessSort)}
              aria-label="Trier les processus"
            >
              <option value="cpu">Tri : CPU décroissant</option>
              <option value="memory">Tri : mémoire décroissante</option>
              <option value="name">Tri : nom</option>
              <option value="pid">Tri : PID</option>
            </select>
          </div>
          {!canManage && (
            <Alert tone="info">Votre rôle permet de consulter les processus, mais pas de les arrêter.</Alert>
          )}
          <p className="text-xs leading-relaxed text-muted">
            Par sécurité, NOVA ne peut arrêter que les processus de son propre compte de service
            {processMeta ? ` (uid ${processMeta.current_uid})` : ''}. Les processus système et ceux de NOVA sont
            protégés.
          </p>
          {feedback && (
            <Alert
              tone={feedback.tone}
              action={
                <button
                  type="button"
                  className="btn-icon h-6 w-6"
                  onClick={() => setFeedback(null)}
                  aria-label="Fermer"
                >
                  <X size={13} />
                </button>
              }
            >
              {feedback.text}
            </Alert>
          )}
          {processesError && (
            <Alert
              tone="danger"
              title="Impossible de charger les processus"
              action={
                <Button size="sm" variant="secondary" onClick={() => void loadProcesses()}>
                  Réessayer
                </Button>
              }
            >
              {processesError}
            </Alert>
          )}
        </div>
        <div className="overflow-x-auto">
          <table className="table-pro">
            <thead>
              <tr>
                <th>PID</th>
                <th>Nom / commande</th>
                <th>Utilisateur</th>
                <th className="text-right">CPU</th>
                <th className="text-right">RAM</th>
                <th>État</th>
                <th className="text-right">Action</th>
              </tr>
            </thead>
            <tbody>
              {processesLoading && processes.length === 0 ? (
                <tr>
                  <td colSpan={7} className="py-8 text-center text-sm text-muted">
                    <span className="inline-flex items-center gap-2">
                      <Spinner size={14} /> Chargement des processus…
                    </span>
                  </td>
                </tr>
              ) : processes.length === 0 ? (
                <tr>
                  <td colSpan={7} className="py-8 text-center text-sm text-muted">
                    {debouncedSearch
                      ? 'Aucun processus ne correspond à la recherche.'
                      : 'Aucun processus trouvé.'}
                  </td>
                </tr>
              ) : (
                processes.map((proc) => {
                  const state = processStatusLabel(proc.status);
                  const allowed = canManage && proc.can_signal === true;
                  const reason = !canManage
                    ? 'Permission process.manage requise.'
                    : 'Processus protégé ou appartenant à un autre utilisateur.';
                  return (
                    <tr key={proc.pid}>
                      <td className="font-mono text-xs text-muted">{proc.pid}</td>
                      <td className="max-w-[320px]">
                        <p className="truncate text-sm font-medium text-text" title={proc.name}>
                          {proc.name || '—'}
                        </p>
                        <p className="truncate font-mono text-[11px] text-muted" title={proc.cmdline}>
                          {proc.cmdline || '—'}
                        </p>
                      </td>
                      <td className="whitespace-nowrap font-mono text-xs">{proc.username || '—'}</td>
                      <td className="whitespace-nowrap text-right font-mono text-xs">{proc.cpu.toFixed(1)} %</td>
                      <td className="whitespace-nowrap text-right font-mono text-xs">
                        <span title={formatBytes(proc.memory_rss)}>{proc.memory.toFixed(1)} %</span>
                      </td>
                      <td>
                        <Badge tone={state.tone}>{state.label}</Badge>
                      </td>
                      <td className="text-right">
                        <Button
                          size="sm"
                          variant="outline"
                          icon={<OctagonX size={13} />}
                          disabled={!allowed}
                          title={allowed ? `Arrêter le processus ${proc.pid}` : reason}
                          onClick={() => openSignal(proc)}
                        >
                          Arrêter
                        </Button>
                      </td>
                    </tr>
                  );
                })
              )}
            </tbody>
          </table>
        </div>
      </Card>

      <ConfirmDialog
        open={signalTarget !== null}
        title="Arrêter un processus"
        tone={signalType === 'KILL' ? 'danger' : 'warning'}
        confirmLabel={signalType === 'KILL' ? "Forcer l'arrêt (SIGKILL)" : "Demander l'arrêt (SIGTERM)"}
        loading={signaling}
        onCancel={closeSignal}
        onConfirm={() => void sendSignal()}
        message={
          signalTarget ? (
            <span>
              Le processus{' '}
              <span className="font-mono text-text">{signalTarget.name || 'sans nom'}</span> (PID{' '}
              <span className="font-mono text-text">{signalTarget.pid}</span>, utilisateur{' '}
              <span className="font-mono text-text">{signalTarget.username || '—'}</span>) va recevoir un signal
              d'arrêt.
            </span>
          ) : undefined
        }
      >
        <div className="space-y-2">
          <label
            className={cn(
              'flex cursor-pointer items-start gap-3 rounded-xl border p-3 transition-colors',
              signalType === 'TERM' ? 'border-primary/50 bg-primary/10' : 'border-border bg-surface/50',
            )}
          >
            <input
              type="radio"
              name="process-signal"
              className="mt-1 accent-primary"
              checked={signalType === 'TERM'}
              onChange={() => setSignalType('TERM')}
              disabled={signaling}
            />
            <span>
              <span className="block text-sm font-medium text-text">Arrêt demandé — SIGTERM (recommandé)</span>
              <span className="mt-0.5 block text-xs text-muted">
                Demande au processus de se terminer proprement et d'enregistrer ses données.
              </span>
            </span>
          </label>
          <label
            className={cn(
              'flex cursor-pointer items-start gap-3 rounded-xl border p-3 transition-colors',
              signalType === 'KILL' ? 'border-danger/50 bg-danger/10' : 'border-border bg-surface/50',
            )}
          >
            <input
              type="radio"
              name="process-signal"
              className="mt-1 accent-danger"
              checked={signalType === 'KILL'}
              onChange={() => setSignalType('KILL')}
              disabled={signaling}
            />
            <span>
              <span className="block text-sm font-medium text-text">Arrêt forcé — SIGKILL</span>
              <span className="mt-0.5 block text-xs text-muted">
                Tue immédiatement le processus. Aucune sauvegarde n'est possible : risque de perte de données.
              </span>
            </span>
          </label>
          {signalType === 'KILL' && (
            <Alert tone="danger">Utilisez SIGKILL uniquement si le processus ne répond pas à SIGTERM.</Alert>
          )}
          {signalError && (
            <Alert tone="danger" title="Échec de l'envoi du signal">
              {signalError}
            </Alert>
          )}
        </div>
      </ConfirmDialog>
    </div>
  );
}
