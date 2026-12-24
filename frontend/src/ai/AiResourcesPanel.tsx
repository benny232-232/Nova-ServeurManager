import { useCallback, useEffect, useState } from 'react';
import { Activity, Cpu, Gauge, HardDrive, RefreshCw, Server } from 'lucide-react';
import { Alert, Badge, Button, Card, EmptyState, ProgressBar, Spinner, cn } from '../components/ui';
import { aiApi, type AiResources } from '../services/ai';
import { errorMessage } from '../services/format';
import { formatDuration } from './shared';

function bytes(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(Number(value))) return '—';
  const units = ['o', 'Ko', 'Mo', 'Go', 'To'];
  let amount = Number(value);
  let unit = 0;
  while (amount >= 1024 && unit < units.length - 1) {
    amount /= 1024;
    unit += 1;
  }
  return `${amount.toFixed(unit === 0 ? 0 : amount >= 100 ? 0 : amount >= 10 ? 1 : 2)} ${units[unit]}`;
}

const LIMIT_LABELS: Record<string, string> = {
  max_concurrent_jobs: 'Tâches simultanées (scripts + entraînements)',
  max_memory_mb: 'Mémoire maximale par processus (Mo)',
  max_file_kb: 'Taille maximale d\'un fichier éditable (Ko)',
  max_upload_mb: 'Taille maximale d\'import (Mo)',
  max_dataset_rows: 'Lignes maximales par dataset',
  max_epochs: 'Époques maximales par entraînement',
  max_threads: 'Threads CPU maximaux (NumPy / OpenBLAS)',
  job_timeout_seconds: 'Durée maximale d\'un script (s)',
  max_neurons_per_layer: 'Neurones maximaux par couche',
  max_hidden_layers: 'Couches cachées maximales',
  max_lr: 'Taux d\'apprentissage maximal',
  max_batch_size: 'Taille de lot maximale',
  max_history_points: 'Points d\'historique conservés',
  max_script_seconds: 'Durée maximale d\'un script (s)',
  max_venv_packages: 'Paquets maximaux pour un environnement virtuel',
  job_cpu_seconds: 'Temps CPU maximal par script (s)',
  nice: 'Priorité réduite (nice)',
};

const TASK_STATUS_LABELS: Record<string, string> = {
  pending: 'En attente',
  running: 'En cours',
  paused: 'En pause',
  stopping: 'Arrêt…',
};

interface AiResourcesPanelProps {
  embedded?: boolean;
}

export function AiResourcesPanel({ embedded = false }: AiResourcesPanelProps) {
  const [data, setData] = useState<AiResources | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [updatedAt, setUpdatedAt] = useState<Date | null>(null);
  const [nonce, setNonce] = useState(0);

  const refresh = useCallback(() => setNonce((value) => value + 1), []);

  useEffect(() => {
    let cancelled = false;
    let timer: number | undefined;
    const tick = async () => {
      try {
        const response = await aiApi.resources();
        if (cancelled) return;
        setData(response);
        setError(null);
        setUpdatedAt(new Date());
      } catch (err) {
        if (!cancelled) setError(errorMessage(err));
      } finally {
        if (!cancelled) {
          setLoading(false);
          timer = window.setTimeout(() => void tick(), 2500);
        }
      }
    };
    void tick();
    return () => {
      cancelled = true;
      if (timer) window.clearTimeout(timer);
    };
  }, [nonce]);

  if (loading && !data) {
    return (
      <Card>
        <div className="flex items-center gap-2 py-6 text-xs text-muted"><Spinner size={14} /> Mesure des ressources de NOVA AI Studio…</div>
      </Card>
    );
  }

  if (!data) {
    return (
      <Card>
        <Alert tone="danger" title="Ressources indisponibles" action={<Button size="sm" variant="secondary" icon={<RefreshCw size={13} />} onClick={refresh}>Réessayer</Button>}>
          {error ?? 'Impossible de lire les ressources.'}
        </Alert>
      </Card>
    );
  }

  const memTone = data.memory.percent >= 90 ? 'danger' : data.memory.percent >= 75 ? 'warning' : 'primary';
  const cpuTone = data.cpu.percent >= 90 ? 'danger' : data.cpu.percent >= 75 ? 'warning' : 'primary';
  const diskTone = data.storage.disk.percent >= 90 ? 'danger' : data.storage.disk.percent >= 80 ? 'warning' : 'primary';
  const activeLimit = data.limits.max_concurrent_jobs ?? 2;
  const totalTasks = data.tasks.active_scripts.length + data.tasks.active_trainings.length;
  const limitEntries = Object.entries(data.limits ?? {});

  return (
    <div className="space-y-3">
      {error && (
        <Alert tone="warning" title="Mesure en échec" action={<Button size="sm" variant="secondary" icon={<RefreshCw size={13} />} onClick={refresh}>Réessayer</Button>}>
          {error} — dernières valeurs connues affichées.
        </Alert>
      )}

      {!embedded && (
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p className="text-xs text-muted">
            Serveur <span className="font-mono text-text">{data.hostname}</span> · {data.platform} · {data.cpu.cores_physical} cœurs physiques / {data.cpu.cores_logical} logiques
          </p>
          <div className="flex items-center gap-2 text-[11px] text-muted">
            {updatedAt && <span>actualisé {updatedAt.toLocaleTimeString('fr-FR')} · rafraîchissement toutes les 2,5 s</span>}
            <Button size="sm" variant="ghost" icon={<RefreshCw size={13} />} onClick={refresh}>Actualiser</Button>
          </div>
        </div>
      )}

      {/* CPU / RAM / stockage */}
      <div className="grid gap-3 lg:grid-cols-3">
        <Card title="Processeur (CPU)" icon={<Cpu size={15} />} subtitle={`${data.cpu.cores_physical} cœurs physiques · ${data.cpu.cores_logical} threads`}>
          <div className="space-y-3">
            <div>
              <div className="mb-1 flex items-end justify-between">
                <span className="font-mono text-2xl font-bold text-text">{data.cpu.percent.toFixed(1)} %</span>
                <span className="text-[11px] text-muted">charge {data.cpu.load_average.map((value) => value.toFixed(2)).join(' · ')}</span>
              </div>
              <ProgressBar value={data.cpu.percent} tone={cpuTone} height="h-2.5" />
            </div>
            <div>
              <p className="mb-1.5 text-[10px] font-semibold uppercase tracking-wider text-muted">Utilisation par cœur logique</p>
              <div className="grid grid-cols-2 gap-x-3 gap-y-1.5">
                {data.cpu.per_core.map((percent, index) => (
                  <div key={index} className="flex items-center gap-2">
                    <span className="w-9 shrink-0 font-mono text-[10px] text-muted">c{index}</span>
                    <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-border/60">
                      <div className={cn('h-full rounded-full', percent >= 90 ? 'bg-danger' : percent >= 75 ? 'bg-warning' : 'bg-primary')} style={{ width: `${Math.min(100, Math.max(0, percent))}%` }} />
                    </div>
                    <span className="w-9 shrink-0 text-right font-mono text-[10px] text-muted">{percent.toFixed(0)}%</span>
                  </div>
                ))}
              </div>
            </div>
          </div>
        </Card>

        <Card title="Mémoire (RAM)" icon={<Gauge size={15} />} subtitle={`${bytes(data.memory.used)} utilisés sur ${bytes(data.memory.total)}`}>
          <div className="space-y-3">
            <div>
              <div className="mb-1 flex items-end justify-between">
                <span className="font-mono text-2xl font-bold text-text">{data.memory.percent.toFixed(1)} %</span>
                <span className="text-[11px] text-muted">{bytes(data.memory.available)} disponibles</span>
              </div>
              <ProgressBar value={data.memory.percent} tone={memTone} height="h-2.5" />
            </div>
            <div className="grid grid-cols-2 gap-2 text-[11px]">
              <div className="rounded-xl border border-border/70 bg-surface/50 px-2.5 py-2">
                <p className="text-[10px] uppercase tracking-wider text-muted">Mémoire utilisée</p>
                <p className="font-mono text-sm font-semibold text-text">{bytes(data.memory.used)}</p>
              </div>
              <div className="rounded-xl border border-border/70 bg-surface/50 px-2.5 py-2">
                <p className="text-[10px] uppercase tracking-wider text-muted">Mémoire disponible</p>
                <p className="font-mono text-sm font-semibold text-text">{bytes(data.memory.available)}</p>
              </div>
              <div className="rounded-xl border border-border/70 bg-surface/50 px-2.5 py-2">
                <p className="text-[10px] uppercase tracking-wider text-muted">Swap utilisé</p>
                <p className="font-mono text-sm font-semibold text-text">{bytes(data.memory.swap_used)} <span className="text-[10px] font-normal text-muted">/ {bytes(data.memory.swap_total)}</span></p>
              </div>
              <div className="rounded-xl border border-border/70 bg-surface/50 px-2.5 py-2">
                <p className="text-[10px] uppercase tracking-wider text-muted">Alerte</p>
                <p className={cn('text-xs font-semibold', memTone === 'danger' ? 'text-danger' : memTone === 'warning' ? 'text-warning' : 'text-success')}>
                  {memTone === 'danger' ? 'Mémoire saturée' : memTone === 'warning' ? 'Mémoire chargée' : 'Mémoire confortable'}
                </p>
              </div>
            </div>
          </div>
        </Card>

        <Card title="Stockage" icon={<HardDrive size={15} />} subtitle={`Dossier IA : ${data.storage.ai_dir}`}>
          <div className="space-y-3">
            <div>
              <div className="mb-1 flex items-end justify-between">
                <span className="font-mono text-2xl font-bold text-text">{data.storage.disk.percent.toFixed(1)} %</span>
                <span className="text-[11px] text-muted">{bytes(data.storage.disk.free)} libres sur {bytes(data.storage.disk.total)}</span>
              </div>
              <ProgressBar value={data.storage.disk.percent} tone={diskTone} height="h-2.5" />
              <p className="mt-1 text-[10.5px] text-muted">Disque contenant les projets IA : <span className="font-mono">{data.storage.disk.path}</span> ({bytes(data.storage.disk.used)} utilisés)</p>
            </div>
            <div className="grid grid-cols-2 gap-2 text-[11px]">
              <div className="rounded-xl border border-border/70 bg-surface/50 px-2.5 py-2">
                <p className="text-[10px] uppercase tracking-wider text-muted">Projets IA (code, données, modèles)</p>
                <p className="font-mono text-sm font-semibold text-text">{bytes(data.storage.ai_used_bytes)}</p>
              </div>
              <div className="rounded-xl border border-border/70 bg-surface/50 px-2.5 py-2">
                <p className="text-[10px] uppercase tracking-wider text-muted">Total dossier IA (.venv et caches inclus)</p>
                <p className="font-mono text-sm font-semibold text-text">{bytes(data.storage.ai_total_bytes)}</p>
              </div>
            </div>
          </div>
        </Card>
      </div>

      {/* GPU + processus + tâches */}
      <div className="grid gap-3 lg:grid-cols-3">
        <Card
          title="GPU"
          icon={<Activity size={15} />}
          subtitle={data.gpu.available ? `${data.gpu.devices.length} GPU détecté(s)` : 'Aucun GPU exploitable détecté'}
          actions={<Badge tone={data.gpu.available ? 'success' : 'muted'} dot>{data.gpu.available ? 'Disponible' : 'CPU uniquement'}</Badge>}
        >
          {data.gpu.available && data.gpu.devices.length > 0 ? (
            <div className="space-y-2.5">
              {data.gpu.devices.map((device, index) => (
                <div key={index} className="rounded-xl border border-border/70 bg-surface/50 px-3 py-2.5">
                  <p className="text-xs font-semibold text-text">{device.name}</p>
                  <div className="mt-1.5 space-y-1.5">
                    <div>
                      <div className="mb-0.5 flex justify-between text-[10.5px] text-muted">
                        <span>Mémoire GPU</span>
                        <span className="font-mono text-text">{device.memory_used_mb} / {device.memory_total_mb} Mo ({device.memory_percent.toFixed(1)} %)</span>
                      </div>
                      <ProgressBar value={device.memory_percent} tone={device.memory_percent >= 90 ? 'danger' : 'primary'} height="h-1.5" />
                    </div>
                    <div>
                      <div className="mb-0.5 flex justify-between text-[10.5px] text-muted">
                        <span>Utilisation</span>
                        <span className="font-mono text-text">{device.utilization_percent.toFixed(1)} %</span>
                      </div>
                      <ProgressBar value={device.utilization_percent} tone="success" height="h-1.5" />
                    </div>
                  </div>
                </div>
              ))}
              <p className="text-[10.5px] leading-relaxed text-muted">Les GPU sont signalés pour information : les entraînements intégrés de NOVA AI Studio utilisent NumPy sur CPU (pas de CUDA requis). Le code de vos scripts peut utiliser un GPU s'il est installé dans le venv du projet.</p>
            </div>
          ) : (
            <div className="space-y-2 rounded-xl border border-border/70 bg-surface/50 px-3 py-3">
              <p className="flex items-center gap-2 text-xs font-medium text-text"><Server size={14} className="text-muted" /> Calcul sur processeur (CPU) avec NumPy</p>
              <p className="text-[11.5px] leading-relaxed text-muted">
                {data.gpu.reason || "Aucun GPU compatible CUDA n'a été détecté (nvidia-smi absent ou aucune carte). Les entraînements fonctionnent sur CPU avec des limites de threads, de mémoire et de durée pour ne pas perturber Minecraft et le reste du serveur."}
              </p>
            </div>
          )}
        </Card>

        <Card title="Processus NOVA" icon={<Server size={15} />} subtitle="Empreinte du service backend NOVA Server Manager">
          <div className="grid grid-cols-2 gap-2 text-[11px]">
            {[
              { label: 'PID', value: String(data.process.pid) },
              { label: 'Mémoire résidente (RSS)', value: bytes(data.process.rss_bytes) },
              { label: 'CPU du processus', value: `${data.process.cpu_percent.toFixed(1)} %` },
              { label: 'Threads', value: String(data.process.threads) },
              { label: 'Priorité (nice)', value: String(data.process.nice) },
              { label: 'Tâches IA actives', value: `${totalTasks} / ${activeLimit}` },
            ].map((tile) => (
              <div key={tile.label} className="rounded-xl border border-border/70 bg-surface/50 px-2.5 py-2">
                <p className="text-[10px] uppercase tracking-wider text-muted">{tile.label}</p>
                <p className="mt-0.5 truncate font-mono text-sm font-semibold text-text">{tile.value}</p>
              </div>
            ))}
          </div>
          <p className="mt-2.5 text-[10.5px] leading-relaxed text-muted">Les scripts et entraînements sont lancés avec une priorité réduite (nice) et des limites CPU / mémoire ; au-delà de {activeLimit} tâches actives, les lancements sont refusés.</p>
        </Card>

        <Card
          title="Tâches en cours"
          icon={<Activity size={15} />}
          subtitle={`${data.tasks.active_trainings.length} entraînement(s) · ${data.tasks.active_scripts.length} script(s)`}
          actions={<Badge tone={data.tasks.active_total > 0 ? 'info' : 'muted'} dot pulse={data.tasks.active_total > 0}>{data.tasks.active_total} active(s)</Badge>}
        >
          {data.tasks.active_trainings.length === 0 && data.tasks.active_scripts.length === 0 ? (
            <EmptyState compact icon={<Activity size={18} />} title="Aucune tâche IA en cours" description="Les entraînements et scripts Python actifs apparaîtront ici avec leur progression et leur durée." />
          ) : (
            <div className="max-h-[240px] space-y-2 overflow-auto pr-0.5">
              {data.tasks.active_trainings.map((training) => {
                const percent = training.total_epochs > 0 ? (training.epoch / training.total_epochs) * 100 : 0;
                return (
                  <div key={`t-${training.id}`} className="rounded-xl border border-border/70 bg-surface/50 px-2.5 py-2">
                    <div className="flex flex-wrap items-center justify-between gap-1.5">
                      <span className="text-[11.5px] font-semibold text-text">Entraînement <span className="font-mono text-[10px] font-normal text-muted">{training.id}</span></span>
                      <Badge tone={training.status === 'paused' ? 'warning' : 'info'} dot pulse={training.status === 'running'}>{TASK_STATUS_LABELS[training.status] ?? training.status}</Badge>
                    </div>
                    <p className="mt-0.5 text-[10.5px] text-muted">projet <span className="font-mono text-text">{training.project_id}</span> · époque {training.epoch}/{training.total_epochs}</p>
                    <ProgressBar value={percent} tone={training.status === 'paused' ? 'warning' : 'primary'} height="h-1.5" className="mt-1.5" />
                  </div>
                );
              })}
              {data.tasks.active_scripts.map((job) => (
                <div key={`s-${job.id}`} className="rounded-xl border border-border/70 bg-surface/50 px-2.5 py-2">
                  <div className="flex flex-wrap items-center justify-between gap-1.5">
                    <span className="truncate font-mono text-[11px] text-text" title={job.command}>{job.command}</span>
                    <Badge tone={job.status === 'running' ? 'info' : 'warning'} dot pulse={job.status === 'running'}>{TASK_STATUS_LABELS[job.status] ?? job.status}</Badge>
                  </div>
                  <p className="mt-0.5 text-[10.5px] text-muted">
                    projet <span className="font-mono text-text">{job.project_id}</span> · PID {job.pid ?? '—'} · durée {formatDuration(job.duration_seconds)}
                    {job.venv_used ? ' · venv du projet' : ' · Python du serveur'}
                  </p>
                </div>
              ))}
            </div>
          )}
        </Card>
      </div>

      {/* Limites + recommandations */}
      <div className="grid gap-3 lg:grid-cols-2">
        <Card title="Limites de ressources appliquées" icon={<Gauge size={15} />} subtitle="Réglables dans .env (NOVA_AI_*) — pensées pour un serveur avec Minecraft">
          <div className="grid gap-x-4 gap-y-1.5 sm:grid-cols-2">
            {limitEntries.map(([key, value]) => (
              <div key={key} className="flex items-center justify-between gap-3 border-b border-border/40 pb-1.5 text-[11px]">
                <span className="text-muted">{LIMIT_LABELS[key] ?? key.replace(/_/g, ' ')}</span>
                <span className="shrink-0 font-mono font-semibold text-text">{typeof value === 'number' ? value.toLocaleString('fr-FR') : String(value)}</span>
              </div>
            ))}
          </div>
          <p className="mt-2.5 text-[10.5px] leading-relaxed text-muted">
            Recommandations matérielles : sur un Intel Core i5-6200 (2 cœurs / 4 threads) avec 16 Go de RAM, gardez 1 à 2 threads NumPy et 2 tâches simultanées maximum pendant que Minecraft tourne. Les environnements virtuels et les caches de paquets occupent le SSD : surveillez l'espace libre.
          </p>
        </Card>

        <Card title="Recommandations pour cette machine" icon={<Gauge size={15} />} subtitle="Conseils calculés à partir des ressources mesurées">
          {data.recommendations.length === 0 ? (
            <p className="text-[11.5px] text-muted">Aucune recommandation particulière : les ressources sont suffisantes pour l'usage actuel.</p>
          ) : (
            <ul className="space-y-2">
              {data.recommendations.map((recommendation, index) => (
                <li key={index} className="flex items-start gap-2 rounded-xl border border-border/70 bg-surface/50 px-3 py-2 text-[11.5px] leading-relaxed text-text">
                  <span className="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-md bg-primary/15 font-mono text-[10px] font-semibold text-primary">{index + 1}</span>
                  {recommendation}
                </li>
              ))}
            </ul>
          )}
        </Card>
      </div>
    </div>
  );
}
