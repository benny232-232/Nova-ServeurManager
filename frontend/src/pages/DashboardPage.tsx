import { useCallback, useEffect, useMemo, useState, type ComponentType, type ReactNode } from 'react';
import { Link } from 'react-router-dom';
import {
  Activity,
  ArrowDownToLine,
  ArrowRight,
  ArrowUpFromLine,
  Bot,
  Clock,
  Cpu,
  Gamepad2,
  HardDrive,
  MemoryStick,
  Network,
  RadioTower,
  RefreshCw,
  Server,
  Thermometer,
} from 'lucide-react';
import {
  Area,
  AreaChart,
  CartesianGrid,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from 'recharts';
import { Alert, Badge, Button, Card, EmptyState, PageHeader, ProgressBar, Spinner, StatusBadge, cn } from '../components/ui';
import { useEvents } from '../hooks/useEvents';
import { useT } from '../hooks/useI18n';
import { usePreferences } from '../hooks/usePreferences';
import { api } from '../services/api';
import {
  errorMessage,
  formatBps,
  formatBytes,
  formatClock,
  formatDate,
  formatPercent,
  formatShortDate,
  formatUptime,
  toneForPercent,
} from '../services/format';
import type { HistoryPoint, NotificationItem, OverviewResponse, ServiceCard } from '../services/types';

/* ------------------------------------------------------------------ Chart helpers */
interface TooltipEntry {
  value?: number | string;
  dataKey?: string | number;
  name?: string;
  color?: string;
}

function ChartTooltip({
  active,
  payload,
  label,
  valueFormatter,
  seriesLabels,
}: {
  active?: boolean;
  payload?: TooltipEntry[];
  label?: string | number;
  valueFormatter?: (value: number) => string;
  seriesLabels?: Record<string, string>;
}) {
  if (!active || !payload || !payload.length) return null;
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
              {seriesLabels?.[key] ?? entry.name ?? key}
            </span>
            <span className="font-mono font-semibold text-text">
              {valueFormatter && Number.isFinite(numeric) ? valueFormatter(numeric) : String(entry.value ?? '—')}
            </span>
          </div>
        );
      })}
    </div>
  );
}

interface ChartSeries {
  key: keyof HistoryPoint;
  label: string;
  color: string;
  gradientId: string;
}

function HistoryChart({
  title,
  icon,
  points,
  series,
  valueFormatter,
  axisFormatter,
  domain,
}: {
  title: string;
  icon: ReactNode;
  points: HistoryPoint[];
  series: ChartSeries[];
  valueFormatter: (value: number) => string;
  axisFormatter: (value: number) => string;
  domain?: [number | 'auto', number | 'auto'];
}) {
  const t = useT();
  const seriesLabels = Object.fromEntries(series.map((s) => [s.key, s.label]));
  return (
    <Card title={title} icon={icon} padded={false} className="overflow-hidden">
      <div className="px-3 pb-3 pt-4">
        {points.length < 2 ? (
          <EmptyState compact icon={<Activity size={18} />} title={t('common.loading')} description={t('dashboard.no_history')} />
        ) : (
          <div className="h-[230px] w-full">
            <ResponsiveContainer width="100%" height="100%">
              <AreaChart data={points} margin={{ top: 6, right: 12, left: 0, bottom: 0 }}>
                <defs>
                  {series.map((s) => (
                    <linearGradient key={s.gradientId} id={s.gradientId} x1="0" y1="0" x2="0" y2="1">
                      <stop offset="5%" stopColor={s.color} stopOpacity={0.38} />
                      <stop offset="95%" stopColor={s.color} stopOpacity={0.02} />
                    </linearGradient>
                  ))}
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
                  domain={domain ?? [0, 'auto']}
                  tickFormatter={axisFormatter}
                  tick={{ fontSize: 10, fill: 'rgb(var(--c-muted))' }}
                  axisLine={false}
                  tickLine={false}
                  width={56}
                />
                <Tooltip
                  content={
                    <ChartTooltip valueFormatter={valueFormatter} seriesLabels={seriesLabels as Record<string, string>} />
                  }
                />
                {series.map((s) => (
                  <Area
                    key={String(s.key)}
                    type="monotone"
                    dataKey={s.key as string}
                    name={s.label}
                    stroke={s.color}
                    strokeWidth={2}
                    fill={`url(#${s.gradientId})`}
                    fillOpacity={1}
                    dot={false}
                    activeDot={{ r: 3, strokeWidth: 0 }}
                    isAnimationActive={false}
                    connectNulls
                  />
                ))}
              </AreaChart>
            </ResponsiveContainer>
          </div>
        )}
        <div className="mt-2 flex flex-wrap items-center gap-4 px-1">
          {series.map((s) => (
            <span key={String(s.key)} className="flex items-center gap-1.5 text-[11px] text-muted">
              <span className="h-2 w-2 rounded-full" style={{ background: s.color }} />
              {s.label}
            </span>
          ))}
        </div>
      </div>
    </Card>
  );
}

/* ------------------------------------------------------------------ Stat card */
function StatCard({
  icon,
  label,
  value,
  sub,
  percent,
  tone = 'primary',
  footer,
}: {
  icon: ReactNode;
  label: string;
  value: string;
  sub?: ReactNode;
  percent?: number;
  tone?: 'primary' | 'secondary' | 'success' | 'warning' | 'danger';
  footer?: ReactNode;
}) {
  const barTone = percent === undefined ? 'primary' : toneForPercent(percent);
  return (
    <div className="card card-hover p-4">
      <div className="flex items-start justify-between gap-2">
        <div className="flex items-center gap-2.5">
          <span className="flex h-9 w-9 items-center justify-center rounded-xl bg-primary/15 text-primary">{icon}</span>
          <span className="text-xs font-semibold uppercase tracking-wider text-muted">{label}</span>
        </div>
        {percent !== undefined && (
          <Badge tone={barTone === 'success' ? 'success' : barTone === 'warning' ? 'warning' : 'danger'}>
            {formatPercent(percent, 0)}
          </Badge>
        )}
      </div>
      <p className="mt-4 text-3xl font-bold tracking-tight text-text">{value}</p>
      {percent !== undefined && <ProgressBar value={percent} tone={barTone} className="mt-3" />}
      {sub && <p className="mt-2.5 text-xs text-muted">{sub}</p>}
      {footer}
    </div>
  );
}

/* ------------------------------------------------------------------ Service cards */
const SERVICE_ICONS: Record<string, ComponentType<{ size?: number | string }>> = {
  minecraft: Gamepad2,
  discord: Bot,
  playit: RadioTower,
  nova: Server,
};

const SERVICE_STYLES: Record<string, string> = {
  minecraft: 'border-success/25 bg-success/10 text-success',
  discord: 'border-primary/25 bg-primary/10 text-primary',
  playit: 'border-secondary/25 bg-secondary/10 text-secondary',
  nova: 'border-warning/25 bg-warning/10 text-warning',
};

function ServiceCardItem({ service }: { service: ServiceCard }) {
  const t = useT();
  const Icon = SERVICE_ICONS[service.key] ?? Server;
  return (
    <article className="card card-hover flex flex-col p-4">
      <div className="flex items-start justify-between gap-3">
        <span className={cn('flex h-11 w-11 items-center justify-center rounded-2xl border', SERVICE_STYLES[service.key] ?? 'border-border bg-surface text-muted')}>
          <Icon size={21} />
        </span>
        <StatusBadge active={service.active} failed={service.failed} state={service.state} />
      </div>
      <h3 className="mt-3.5 truncate text-sm font-semibold text-text">{service.name}</h3>
      <p className="mt-0.5 truncate font-mono text-[11px] text-muted">{service.unit}</p>
      <p className="mt-2 line-clamp-2 min-h-[2rem] text-xs leading-relaxed text-muted">
        {service.description || 'Service système'}
      </p>
      <dl className="mt-3 space-y-1.5 border-t border-border/60 pt-3 text-xs">
        <div className="flex items-center justify-between gap-2">
          <dt className="flex items-center gap-1.5 text-muted">
            <Clock size={12} /> {t('common.uptime')}
          </dt>
          <dd className="font-mono text-text">{formatUptime(service.uptime_seconds)}</dd>
        </div>
        <div className="flex items-center justify-between gap-2">
          <dt className="text-muted">{t('dashboard.last_activity')}</dt>
          <dd className="font-mono text-text" title={formatDate(service.last_activity)}>
            {service.last_activity ? formatShortDate(service.last_activity) : '—'}
          </dd>
        </div>
      </dl>
      <Link to={service.href} className="btn-secondary mt-4 w-full">
        {t('common.manage')} <ArrowRight size={14} />
      </Link>
    </article>
  );
}

/* ------------------------------------------------------------------ Dashboard */
export default function DashboardPage() {
  const t = useT();
  const { metrics: liveMetrics, subscribe } = useEvents();
  const { prefs } = usePreferences();
  const [overview, setOverview] = useState<OverviewResponse | null>(null);
  const [history, setHistory] = useState<HistoryPoint[]>([]);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const loadOverview = useCallback(async (silent = false) => {
    if (!silent) setLoading(true);
    try {
      const response = await api<OverviewResponse>('/system/overview');
      setOverview(response);
      setError(null);
    } catch (err) {
      if (!silent) setError(errorMessage(err));
    } finally {
      if (!silent) setLoading(false);
    }
  }, []);

  const loadHistory = useCallback(async () => {
    try {
      const response = await api<{ points: HistoryPoint[] }>('/monitoring/history?hours=1');
      setHistory(response.points);
    } catch {
      // l'historique se remplira avec le flux temps réel
    }
  }, []);

  useEffect(() => {
    void loadOverview();
    void loadHistory();
  }, [loadOverview, loadHistory]);

  useEffect(() => {
    const interval = window.setInterval(
      () => void loadOverview(true),
      Math.max(10, prefs.auto_refresh_seconds * 3) * 1000,
    );
    return () => window.clearInterval(interval);
  }, [loadOverview, prefs.auto_refresh_seconds]);

  useEffect(() => {
    return subscribe('notification', (event) => {
      const notification = event.data as NotificationItem | undefined;
      const kind = notification?.kind ?? '';
      if (/(started|stopped|failed)$/.test(kind)) void loadOverview(true);
    });
  }, [subscribe, loadOverview]);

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
    await Promise.all([loadOverview(true), loadHistory()]);
    setRefreshing(false);
  };

  const metrics = liveMetrics ?? overview?.metrics ?? null;
  const info = overview?.info ?? null;

  const infoItems = useMemo(() => {
    if (!info) return [];
    const ip = info.ip_addresses?.ipv4 || info.ip_addresses?.ipv6 || '—';
    return [
      { label: t('dashboard.hostname'), value: info.hostname, mono: true },
      { label: t('dashboard.os'), value: info.os },
      { label: t('dashboard.kernel'), value: info.kernel, mono: true },
      { label: t('dashboard.cpu_model'), value: info.cpu_model },
      { label: t('dashboard.cores'), value: `${info.cpu_cores_physical} / ${info.cpu_cores_logical}` },
      { label: t('dashboard.ram_total'), value: formatBytes(info.ram_total) },
      { label: t('dashboard.ram_available'), value: formatBytes(info.ram_available) },
      { label: t('dashboard.disk_total'), value: formatBytes(info.disk_total) },
      { label: t('dashboard.disk_available'), value: formatBytes(info.disk_available) },
      { label: t('dashboard.ip'), value: ip, mono: true },
      { label: t('dashboard.uptime'), value: formatUptime(info.uptime_seconds) },
      {
        label: t('dashboard.temperature'),
        value: info.temperature !== null && info.temperature !== undefined ? `${info.temperature.toFixed(1)} °C` : 'Non disponible',
      },
    ];
  }, [info, t]);

  const cpuColor = 'rgb(var(--c-primary))';
  const ramColor = 'rgb(var(--c-secondary))';
  const netInColor = 'rgb(var(--c-success))';
  const netOutColor = 'rgb(var(--c-warning))';
  const diskColor = 'rgb(var(--c-warning))';

  return (
    <div className="space-y-6">
      <PageHeader
        title={t('dashboard.title')}
        subtitle={
          info ? (
            <span>
              {info.hostname} · {info.os}
            </span>
          ) : (
            t('dashboard.subtitle')
          )
        }
        icon={<Activity size={21} />}
        badge={<Badge tone="success" dot pulse>{t('topbar.live')}</Badge>}
        actions={
          <Button variant="secondary" icon={<RefreshCw size={15} className={refreshing ? 'animate-spin' : ''} />} onClick={() => void refreshAll()} disabled={refreshing}>
            {t('common.refresh')}
          </Button>
        }
      />

      {error && (
        <Alert tone="danger" title="Impossible de charger les informations du serveur">
          {error}
          <div className="mt-2">
            <Button size="sm" variant="secondary" onClick={() => void loadOverview()}>
              {t('common.retry')}
            </Button>
          </div>
        </Alert>
      )}

      {loading && !overview ? (
        <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
          {[0, 1, 2, 3].map((index) => (
            <div key={index} className="card h-36 animate-pulse p-4">
              <div className="skeleton h-8 w-28" />
              <div className="skeleton mt-5 h-8 w-24" />
              <div className="skeleton mt-4 h-2 w-full" />
            </div>
          ))}
        </div>
      ) : (
        <>
          {/* Statistiques en direct */}
          <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
            <StatCard
              icon={<Cpu size={18} />}
              label={t('dashboard.cpu')}
              value={metrics ? formatPercent(metrics.cpu.percent, 0) : '—'}
              percent={metrics ? metrics.cpu.percent : undefined}
              sub={
                metrics ? (
                  <span className="flex flex-wrap items-center gap-x-3 gap-y-1">
                    <span>
                      {metrics.cpu.physical || '—'} physiques · {metrics.cpu.count} logiques
                    </span>
                    {metrics.cpu.temperature !== null && metrics.cpu.temperature !== undefined && (
                      <span className="inline-flex items-center gap-1 text-warning">
                        <Thermometer size={12} /> {metrics.cpu.temperature.toFixed(1)} °C
                      </span>
                    )}
                  </span>
                ) : (
                  '—'
                )
              }
            />
            <StatCard
              icon={<MemoryStick size={18} />}
              label={t('dashboard.ram')}
              value={metrics ? formatPercent(metrics.ram.percent, 0) : '—'}
              percent={metrics ? metrics.ram.percent : undefined}
              sub={
                metrics
                  ? `${formatBytes(metrics.ram.used)} utilisés · ${formatBytes(metrics.ram.available)} disponibles`
                  : '—'
              }
            />
            <StatCard
              icon={<HardDrive size={18} />}
              label={t('dashboard.disk')}
              value={metrics ? formatPercent(metrics.disk.percent, 0) : '—'}
              percent={metrics ? metrics.disk.percent : undefined}
              sub={metrics ? `${formatBytes(metrics.disk.used)} utilisés · ${formatBytes(metrics.disk.free)} libres` : '—'}
            />
            <div className="card card-hover p-4">
              <div className="flex items-center gap-2.5">
                <span className="flex h-9 w-9 items-center justify-center rounded-xl bg-primary/15 text-primary">
                  <Network size={18} />
                </span>
                <span className="text-xs font-semibold uppercase tracking-wider text-muted">{t('dashboard.network')}</span>
              </div>
              <div className="mt-4 space-y-2.5">
                <div className="flex items-center justify-between gap-2">
                  <span className="flex items-center gap-1.5 text-xs text-muted">
                    <ArrowDownToLine size={14} className="text-success" /> {t('dashboard.in')}
                  </span>
                  <span className="font-mono text-sm font-semibold text-text">
                    {metrics ? formatBps(metrics.network.in_bps) : '—'}
                  </span>
                </div>
                <div className="flex items-center justify-between gap-2">
                  <span className="flex items-center gap-1.5 text-xs text-muted">
                    <ArrowUpFromLine size={14} className="text-warning" /> {t('dashboard.out')}
                  </span>
                  <span className="font-mono text-sm font-semibold text-text">
                    {metrics ? formatBps(metrics.network.out_bps) : '—'}
                  </span>
                </div>
              </div>
              <p className="mt-3 text-xs text-muted">
                {metrics
                  ? `Total : ${formatBytes(metrics.network.total_in)} reçus · ${formatBytes(metrics.network.total_out)} envoyés`
                  : '—'}
              </p>
            </div>
          </div>

          {/* Graphiques historiques */}
          <div className="grid gap-4 lg:grid-cols-2">
            <HistoryChart
              title={t('dashboard.history_cpu')}
              icon={<Cpu size={16} />}
              points={history}
              series={[{ key: 'cpu', label: 'CPU', color: cpuColor, gradientId: 'grad-cpu' }]}
              valueFormatter={(value) => `${value.toFixed(1)} %`}
              axisFormatter={(value) => `${Math.round(value)}%`}
              domain={[0, 100]}
            />
            <HistoryChart
              title={t('dashboard.history_ram')}
              icon={<MemoryStick size={16} />}
              points={history}
              series={[{ key: 'ram', label: 'RAM', color: ramColor, gradientId: 'grad-ram' }]}
              valueFormatter={(value) => `${value.toFixed(1)} %`}
              axisFormatter={(value) => `${Math.round(value)}%`}
              domain={[0, 100]}
            />
            <HistoryChart
              title={t('dashboard.history_network')}
              icon={<Network size={16} />}
              points={history}
              series={[
                { key: 'net_in', label: t('dashboard.in'), color: netInColor, gradientId: 'grad-net-in' },
                { key: 'net_out', label: t('dashboard.out'), color: netOutColor, gradientId: 'grad-net-out' },
              ]}
              valueFormatter={(value) => formatBps(value)}
              axisFormatter={(value) => formatBps(value).replace(' ', '')}
            />
            <HistoryChart
              title={t('dashboard.history_storage')}
              icon={<HardDrive size={16} />}
              points={history}
              series={[{ key: 'disk', label: t('dashboard.disk'), color: diskColor, gradientId: 'grad-disk' }]}
              valueFormatter={(value) => `${value.toFixed(1)} %`}
              axisFormatter={(value) => `${Math.round(value)}%`}
              domain={[0, 100]}
            />
          </div>

          {/* Informations système */}
          <Card title={t('dashboard.system_info')} icon={<Server size={16} />} subtitle={info?.os}>
            {info ? (
              <dl className="grid gap-x-6 gap-y-4 sm:grid-cols-2 xl:grid-cols-3">
                {infoItems.map((item) => (
                  <div key={item.label} className="min-w-0">
                    <dt className="text-[11px] font-semibold uppercase tracking-wider text-muted">{item.label}</dt>
                    <dd className={cn('mt-1 break-words text-sm text-text', item.mono && 'font-mono text-[13px]')}>{item.value}</dd>
                  </div>
                ))}
              </dl>
            ) : (
              <div className="flex items-center gap-2 text-sm text-muted">
                <Spinner /> {t('common.loading')}
              </div>
            )}
          </Card>

          {/* Services */}
          <section>
            <div className="mb-3 flex items-center justify-between gap-3">
              <h2 className="section-title">{t('dashboard.services')}</h2>
              <Link to="/services" className="link inline-flex items-center gap-1 text-xs font-medium">
                {t('nav.services')} <ArrowRight size={13} />
              </Link>
            </div>
            {overview ? (
              <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
                {overview.services.map((service) => (
                  <ServiceCardItem key={service.key} service={service} />
                ))}
              </div>
            ) : (
              <div className="card p-8 text-center text-sm text-muted">{t('common.loading')}</div>
            )}
          </section>
        </>
      )}
    </div>
  );
}
