import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Activity,
  ArrowDownToLine,
  CheckCircle2,
  ClipboardCopy,
  Cpu,
  HardDrive,
  MemoryStick,
  Network,
  RefreshCw,
  ShieldCheck,
  Stethoscope,
  Wrench,
} from 'lucide-react';
import { Alert, Badge, Button, Card, EmptyState, PageHeader, ProgressBar, Spinner, cn } from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import MaintenanceCard from '../components/MaintenanceCard';
import RepairCard from '../components/RepairCard';
import { api } from '../services/api';
import { errorMessage, formatBytes, formatDate, formatUptime, toneForPercent } from '../services/format';

/* ------------------------------------------------------------------ Types (miroir de /api/diagnostic/report) */
interface HealthRecommendation {
  score: number;
  level: 'excellent' | 'bon' | 'moyen' | 'critique';
  recommendations: string[];
}

interface DiagnosticReport {
  generated_at: string;
  version: string;
  hostname: string | null;
  os: string | null;
  kernel: string | null;
  architecture: string | null;
  uptime_seconds: number | null;
  cpu: {
    model: string | null;
    cores_physical: number | null;
    cores_logical: number | null;
    temperature: number | null;
  };
  memory: {
    total: number | null;
    used: number | null;
    available: number | null;
    percent: number | null;
    swap_total: number | null;
    swap_used: number | null;
  };
  disk: {
    total: number | null;
    used: number | null;
    free: number | null;
    percent: number | null;
  };
  services: Array<{
    name: string | null;
    unit: string | null;
    active: boolean;
    failed: boolean;
    state: string;
    managed: boolean;
    uptime_seconds: number | null;
  }>;
  network: {
    ipv4: string[] | null;
    gateway: string | null;
    dns: string[] | null;
    interfaces_up: string[] | null;
    listening_ports: unknown;
    firewall: { available: boolean; running: boolean; state: string | null };
  };
  app_update: { is_git_repo?: boolean; branch?: string | null; behind_count?: number | null } | null;
  metrics: unknown;
  health: HealthRecommendation;
}

const LEVEL_LABEL: Record<HealthRecommendation['level'], string> = {
  excellent: 'Excellent',
  bon: 'Bon',
  moyen: 'Moyen',
  critique: 'Critique',
};

const LEVEL_TONE: Record<HealthRecommendation['level'], string> = {
  excellent: 'text-success',
  bon: 'text-primary',
  moyen: 'text-warning',
  critique: 'text-danger',
};

/* ------------------------------------------------------------------ Rapport texte (copie / téléchargement) */
function reportToMarkdown(report: DiagnosticReport): string {
  const lines: string[] = [];
  lines.push('# Rapport de diagnostic NOVA');
  lines.push('');
  lines.push(`Généré le ${formatDate(report.generated_at)}`);
  lines.push(`Version NOVA : ${report.version}`);
  lines.push(`Serveur : ${report.hostname ?? '—'}`);
  lines.push(`Système : ${report.os ?? '—'} (${report.kernel ?? 'noyau inconnu'})`);
  lines.push(`Démarrage : ${formatUptime(report.uptime_seconds)}`);
  lines.push('');
  lines.push(`## Santé : ${report.health.score}/100 — ${LEVEL_LABEL[report.health.level]}`);
  lines.push('');
  for (const reco of report.health.recommendations) lines.push(`- ${reco}`);
  lines.push('');
  lines.push('## Ressources');
  lines.push('');
  lines.push(
    `- Mémoire : ${formatBytes(report.memory.used)} / ${formatBytes(report.memory.total)} (${report.memory.percent ?? '—'} %)`,
  );
  lines.push(
    `- Disque : ${formatBytes(report.disk.used)} / ${formatBytes(report.disk.total)} (${report.disk.percent ?? '—'} %)`,
  );
  lines.push(`- CPU : ${report.cpu.model ?? '—'} (${report.cpu.cores_logical ?? '—'} cœurs logiques)`);
  lines.push('');
  lines.push('## Services');
  lines.push('');
  for (const svc of report.services) {
    lines.push(`- ${svc.name ?? svc.unit ?? '—'} : ${svc.state}${svc.failed ? ' (en échec)' : ''}`);
  }
  if (report.services.length === 0) lines.push('- Aucun service remonté.');
  lines.push('');
  lines.push('## Réseau');
  lines.push('');
  lines.push(`- Adresses IPv4 : ${(report.network.ipv4 ?? []).join(', ') || '—'}`);
  lines.push(`- Passerelle : ${report.network.gateway ?? '—'}`);
  lines.push(`- DNS : ${(report.network.dns ?? []).join(', ') || '—'}`);
  lines.push(
    `- Pare-feu : ${report.network.firewall.available ? (report.network.firewall.running ? 'actif' : 'inactif') : 'indisponible'}`,
  );
  lines.push('');
  return lines.join('\n');
}

/* ------------------------------------------------------------------ Petits blocs */
function MetricRow({
  icon,
  label,
  value,
  percent,
  hint,
}: {
  icon: React.ReactNode;
  label: string;
  value: string;
  percent?: number | null;
  hint?: string;
}) {
  return (
    <div className="rounded-xl border border-border/60 bg-surface/40 p-3">
      <div className="flex items-center justify-between gap-2">
        <span className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-muted">
          {icon}
          {label}
        </span>
        <span className="font-mono text-xs text-text">{percent !== null && percent !== undefined ? `${percent} %` : ''}</span>
      </div>
      <p className="mt-2 text-sm font-semibold text-text">{value}</p>
      {percent !== null && percent !== undefined && (
        <ProgressBar value={percent} tone={toneForPercent(percent)} className="mt-2" height="h-1.5" />
      )}
      {hint && <p className="mt-1.5 text-[11px] text-muted">{hint}</p>}
    </div>
  );
}

/* ------------------------------------------------------------------ Page */
export default function DiagnosticPage() {
  const t = useT();
  const { hasPerm } = useAuth();
  const canView = hasPerm('metrics.view');

  const [report, setReport] = useState<DiagnosticReport | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const response = await api<DiagnosticReport>('/diagnostic/report');
      setReport(response);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (canView) void load();
    else setLoading(false);
  }, [canView, load]);

  const markdown = useMemo(() => (report ? reportToMarkdown(report) : ''), [report]);

  const copyReport = async () => {
    if (!markdown) return;
    try {
      await navigator.clipboard.writeText(markdown);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  };

  const downloadReport = () => {
    if (!markdown) return;
    const blob = new Blob([markdown], { type: 'text/markdown;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = `nova-diagnostic-${new Date().toISOString().slice(0, 19).replace(/[:T]/g, '-')}.md`;
    link.click();
    URL.revokeObjectURL(url);
  };

  if (!canView) {
    return (
      <div>
        <PageHeader title={t('nav.diagnostic')} subtitle="Rapport de santé du serveur." icon={<Stethoscope size={21} />} />
        <Alert tone="warning" title="Accès refusé">
          Votre rôle ne permet pas de lire le diagnostic (permission <span className="font-mono">metrics.view</span>).
        </Alert>
      </div>
    );
  }

  const failedServices = report?.services.filter((svc) => svc.failed) ?? [];

  return (
    <div className="space-y-6">
      <PageHeader
        title={t('nav.diagnostic')}
        subtitle="Un rapport unique : santé, ressources, services, réseau et version. Copiez-le ou téléchargez-le en Markdown pour un forum ou un ticket."
        icon={<Stethoscope size={21} />}
        badge={
          report ? (
            <Badge tone={report.health.level === 'critique' ? 'danger' : report.health.level === 'moyen' ? 'warning' : 'success'} dot>
              {report.health.score}/100 · {LEVEL_LABEL[report.health.level]}
            </Badge>
          ) : undefined
        }
        actions={
          <>
            <Button variant="secondary" icon={<RefreshCw size={15} className={loading ? 'animate-spin' : ''} />} onClick={() => void load()} disabled={loading}>
              {t('common.refresh')}
            </Button>
            <Button variant="secondary" icon={<ClipboardCopy size={15} />} onClick={() => void copyReport()} disabled={!report}>
              {copied ? 'Copié' : 'Copier le rapport'}
            </Button>
            <Button variant="primary" icon={<ArrowDownToLine size={15} />} onClick={downloadReport} disabled={!report}>
              Télécharger
            </Button>
          </>
        }
      />

      {error && (
        <Alert
          tone="danger"
          title="Impossible de récupérer le diagnostic"
          action={
            <Button size="sm" variant="secondary" onClick={() => void load()}>
              {t('common.retry')}
            </Button>
          }
        >
          {error}
        </Alert>
      )}

      {loading && !report ? (
        <div className="flex items-center justify-center gap-2 py-16 text-sm text-muted">
          <Spinner size={18} className="text-primary" /> Collecte du diagnostic…
        </div>
      ) : report ? (
        <>
          {/* Santé + recommandations */}
          <div className="grid gap-4 lg:grid-cols-3">
            <Card title="Santé du serveur" subtitle={`Généré le ${formatDate(report.generated_at)}`} icon={<ShieldCheck size={16} />}>
              <div className="flex items-end gap-3">
                <span className={cn('text-5xl font-bold tracking-tight', LEVEL_TONE[report.health.level])}>{report.health.score}</span>
                <span className="pb-1 text-sm text-muted">/ 100 · {LEVEL_LABEL[report.health.level]}</span>
              </div>
              <ProgressBar
                value={report.health.score}
                tone={report.health.level === 'critique' ? 'danger' : report.health.level === 'moyen' ? 'warning' : 'success'}
                className="mt-3"
              />
              <dl className="mt-4 space-y-1.5 text-xs">
                <div className="flex justify-between gap-2">
                  <dt className="text-muted">Version NOVA</dt>
                  <dd className="font-mono text-text">{report.version}</dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-muted">Serveur</dt>
                  <dd className="truncate text-text">{report.hostname ?? '—'}</dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-muted">Système</dt>
                  <dd className="truncate text-text">{report.os ?? '—'}</dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-muted">Noyau</dt>
                  <dd className="truncate font-mono text-text">{report.kernel ?? '—'}</dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-muted">Démarré depuis</dt>
                  <dd className="text-text">{formatUptime(report.uptime_seconds)}</dd>
                </div>
              </dl>
            </Card>

            <Card title="Recommandations" subtitle="Ce que NOVA conseille de faire" icon={<Wrench size={16} />} className="lg:col-span-2">
              {report.health.recommendations.length === 0 ? (
                <EmptyState compact icon={<CheckCircle2 size={18} />} title="Rien à signaler" description="Aucun problème détecté." />
              ) : (
                <ul className="space-y-2">
                  {report.health.recommendations.map((reco, index) => (
                    <li key={index} className="flex items-start gap-2.5 rounded-xl border border-border/60 bg-surface/40 px-3 py-2.5 text-sm">
                      <span
                        className={cn(
                          'mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-[10px] font-bold',
                          report.health.level === 'critique' || report.health.level === 'moyen'
                            ? 'bg-warning/15 text-warning'
                            : 'bg-success/15 text-success',
                        )}
                      >
                        {index + 1}
                      </span>
                      <span className="text-text">{reco}</span>
                    </li>
                  ))}
                </ul>
              )}
              {failedServices.length > 0 && (
                <Alert tone="danger" className="mt-3" title={`${failedServices.length} service(s) en échec`}>
                  {failedServices.map((svc) => svc.name ?? svc.unit ?? '—').join(', ')}
                </Alert>
              )}
            </Card>
          </div>

          {/* Ressources */}
          <div className="grid gap-4 md:grid-cols-3">
            <MetricRow
              icon={<MemoryStick size={13} />}
              label="Mémoire"
              value={`${formatBytes(report.memory.used)} / ${formatBytes(report.memory.total)}`}
              percent={report.memory.percent}
              hint={`Disponible : ${formatBytes(report.memory.available)}`}
            />
            <MetricRow
              icon={<HardDrive size={13} />}
              label="Disque"
              value={`${formatBytes(report.disk.used)} / ${formatBytes(report.disk.total)}`}
              percent={report.disk.percent}
              hint={`Libre : ${formatBytes(report.disk.free)}`}
            />
            <MetricRow
              icon={<Cpu size={13} />}
              label="Processeur"
              value={report.cpu.model ?? '—'}
              percent={null}
              hint={`${report.cpu.cores_physical ?? '—'} cœurs physiques · ${report.cpu.cores_logical ?? '—'} logiques${
                report.cpu.temperature ? ` · ${report.cpu.temperature} °C` : ''
              }`}
            />
          </div>

          {/* Services + réseau */}
          <div className="grid gap-4 lg:grid-cols-2">
            <Card
              title="Services gérés"
              subtitle={`${report.services.length} service(s) suivi(s)`}
              icon={<Activity size={16} />}
              padded={false}
            >
              {report.services.length === 0 ? (
                <div className="p-4">
                  <EmptyState compact icon={<Activity size={18} />} title="Aucun service remonté" description="Le diagnostic n’a pas pu lister les services." />
                </div>
              ) : (
                <div className="max-h-80 overflow-auto">
                  <table className="table-pro">
                    <thead>
                      <tr>
                        <th>Service</th>
                        <th>État</th>
                        <th>Depuis</th>
                      </tr>
                    </thead>
                    <tbody>
                      {report.services.map((svc, index) => (
                        <tr key={`${svc.unit ?? svc.name ?? 'svc'}-${index}`}>
                          <td className="max-w-[220px] truncate text-xs font-medium text-text" title={svc.name ?? svc.unit ?? ''}>
                            {svc.name ?? svc.unit ?? '—'}
                          </td>
                          <td>
                            <Badge tone={svc.failed ? 'danger' : svc.active ? 'success' : 'muted'} dot>
                              {svc.failed ? 'Échec' : svc.active ? 'Actif' : svc.state}
                            </Badge>
                          </td>
                          <td className="whitespace-nowrap text-xs text-muted">{svc.uptime_seconds ? formatUptime(svc.uptime_seconds) : '—'}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </Card>

            <Card title="Réseau" subtitle="Adresses, passerelle, DNS et pare-feu" icon={<Network size={16} />}>
              <dl className="space-y-2 text-sm">
                <div className="flex justify-between gap-3">
                  <dt className="text-muted">Adresses IPv4</dt>
                  <dd className="text-right font-mono text-xs text-text">{(report.network.ipv4 ?? []).join(', ') || '—'}</dd>
                </div>
                <div className="flex justify-between gap-3">
                  <dt className="text-muted">Passerelle</dt>
                  <dd className="font-mono text-xs text-text">{report.network.gateway ?? '—'}</dd>
                </div>
                <div className="flex justify-between gap-3">
                  <dt className="text-muted">DNS</dt>
                  <dd className="text-right font-mono text-xs text-text">{(report.network.dns ?? []).join(', ') || '—'}</dd>
                </div>
                <div className="flex justify-between gap-3">
                  <dt className="text-muted">Interfaces actives</dt>
                  <dd className="text-right font-mono text-xs text-text">{(report.network.interfaces_up ?? []).join(', ') || '—'}</dd>
                </div>
                <div className="flex items-center justify-between gap-3">
                  <dt className="text-muted">Pare-feu</dt>
                  <dd>
                    <Badge tone={!report.network.firewall.available ? 'muted' : report.network.firewall.running ? 'success' : 'warning'} dot>
                      {!report.network.firewall.available ? 'Indisponible' : report.network.firewall.running ? 'Actif' : 'Inactif'}
                    </Badge>
                  </dd>
                </div>
                {report.app_update && (
                  <div className="flex items-center justify-between gap-3">
                    <dt className="text-muted">Mise à jour NOVA</dt>
                    <dd>
                      {report.app_update.behind_count && report.app_update.behind_count > 0 ? (
                        <Badge tone="warning" dot>
                          {report.app_update.behind_count} en attente
                        </Badge>
                      ) : (
                        <Badge tone="success" dot>
                          À jour
                        </Badge>
                      )}
                    </dd>
                  </div>
                )}
              </dl>
            </Card>
          </div>

          <RepairCard />

          <MaintenanceCard />

          {/* Aperçu du rapport */}
          <Card title="Aperçu du rapport" subtitle="Texte prêt à copier ou à télécharger" icon={<ClipboardCopy size={16} />}>
            <pre className="code-block max-h-72 overflow-auto whitespace-pre-wrap text-[11.5px]">{markdown}</pre>
          </Card>
        </>
      ) : null}
    </div>
  );
}
