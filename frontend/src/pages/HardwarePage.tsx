import { useCallback, useEffect, useState } from 'react';
import { CircuitBoard, Cpu, HardDrive, MemoryStick, Monitor, Network, RefreshCw } from 'lucide-react';
import { Badge, Button, Card, PageHeader, ProgressBar, Spinner } from '../components/ui';
import { api } from '../services/api';
import { formatBytes } from '../services/format';
import { useT } from '../hooks/useI18n';

interface HardwareCpu {
  model: string | null;
  cores: number | null;
  threads: number | null;
  frequency_mhz: number | null;
  cache_kb: number | null;
  architecture: string | null;
  temperature: number | null;
}

interface HardwareMemory {
  total_bytes: number | null;
  available_bytes: number | null;
  used_bytes: number | null;
  swap_total_bytes: number | null;
}

interface HardwareSystem {
  os: string | null;
  kernel: string | null;
  architecture: string | null;
  hostname: string | null;
  machine_vendor: string | null;
  machine_model: string | null;
  board_vendor: string | null;
  board_name: string | null;
  bios_vendor: string | null;
  bios_version: string | null;
  bios_date: string | null;
}

interface HardwareDisk {
  name: string | null;
  model: string | null;
  size_bytes: number | null;
  rotational: boolean;
}

interface HardwareGpu {
  name: string;
  memory_bytes: number | null;
  driver: string | null;
  source: string;
}

interface HardwareNetwork {
  name?: string;
  is_up?: boolean;
  mac?: string | null;
  ipv4?: string[];
}

interface HardwareInfo {
  cpu: HardwareCpu;
  memory: HardwareMemory;
  system: HardwareSystem;
  disks: HardwareDisk[];
  gpus: HardwareGpu[];
  network: HardwareNetwork[];
}

/** Page Matériel : les composants du serveur, en lecture seule. */
export default function HardwarePage() {
  const t = useT();
  const [info, setInfo] = useState<HardwareInfo | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    setLoading(true);
    api<HardwareInfo>('/hardware')
      .then((next) => {
        setInfo(next);
        setError(null);
      })
      .catch(() => setError(t('hardware.error')))
      .finally(() => setLoading(false));
  }, [t]);

  useEffect(() => {
    load();
  }, [load]);

  const row = (label: string, value: string | number | null | undefined) => (
    <div className="flex items-center justify-between gap-3 py-1.5 text-sm">
      <dt className="text-muted">{label}</dt>
      <dd className="text-right text-text">{value === null || value === undefined || value === '' ? '—' : value}</dd>
    </div>
  );

  const ramPercent =
    info?.memory.total_bytes && info.memory.used_bytes
      ? Math.round((info.memory.used_bytes / info.memory.total_bytes) * 100)
      : 0;

  return (
    <div>
      <PageHeader
        title={t('hardware.title')}
        subtitle={t('hardware.subtitle')}
        icon={<CircuitBoard size={21} />}
        actions={
          <Button variant="secondary" icon={<RefreshCw size={15} />} onClick={load} loading={loading}>
            {t('common.refresh')}
          </Button>
        }
      />

      {error && <p className="text-sm text-danger">{error}</p>}
      {!info && loading && (
        <p className="flex items-center gap-2 text-sm text-muted">
          <Spinner size={15} /> {t('common.loading')}
        </p>
      )}

      {info && (
        <div className="grid gap-4 lg:grid-cols-2">
          <Card title={t('hardware.cpu')} icon={<Cpu size={16} />}>
            <dl className="divide-y divide-border/60">
              {row(t('hardware.model'), info.cpu.model)}
              {row(t('hardware.cores'), info.cpu.cores)}
              {row(t('hardware.threads'), info.cpu.threads)}
              {row(
                t('hardware.frequency'),
                info.cpu.frequency_mhz ? `${(info.cpu.frequency_mhz / 1000).toFixed(2)} GHz` : null,
              )}
              {row(t('hardware.cache'), info.cpu.cache_kb ? `${(info.cpu.cache_kb / 1024).toFixed(1)} Mo` : null)}
              {row(t('hardware.architecture'), info.cpu.architecture)}
              {row(t('hardware.temperature'), info.cpu.temperature ? `${info.cpu.temperature.toFixed(1)} °C` : null)}
            </dl>
          </Card>

          <Card title={t('hardware.memory')} icon={<MemoryStick size={16} />}>
            <div className="mb-3">
              <div className="mb-1 flex items-center justify-between text-xs text-muted">
                <span>{t('hardware.used')}</span>
                <span>{ramPercent} %</span>
              </div>
              <ProgressBar value={ramPercent} tone={ramPercent >= 90 ? 'danger' : ramPercent >= 75 ? 'warning' : 'primary'} />
            </div>
            <dl className="divide-y divide-border/60">
              {row(t('hardware.total'), formatBytes(info.memory.total_bytes))}
              {row(t('hardware.used'), formatBytes(info.memory.used_bytes))}
              {row(t('hardware.available'), formatBytes(info.memory.available_bytes))}
              {row(t('hardware.swap'), formatBytes(info.memory.swap_total_bytes))}
            </dl>
          </Card>

          <Card title={t('hardware.board')} icon={<CircuitBoard size={16} />}>
            <dl className="divide-y divide-border/60">
              {row(t('hardware.machine'), [info.system.machine_vendor, info.system.machine_model].filter(Boolean).join(' ') || null)}
              {row(t('hardware.board_name'), [info.system.board_vendor, info.system.board_name].filter(Boolean).join(' ') || null)}
              {row(t('hardware.bios'), [info.system.bios_vendor, info.system.bios_version].filter(Boolean).join(' ') || null)}
              {row(t('hardware.bios_date'), info.system.bios_date)}
              {row(t('hardware.os'), info.system.os)}
              {row(t('hardware.kernel'), info.system.kernel)}
              {row(t('hardware.hostname'), info.system.hostname)}
            </dl>
          </Card>

          <Card title={t('hardware.disks')} icon={<HardDrive size={16} />}>
            <ul className="divide-y divide-border/60">
              {info.disks.map((disk) => (
                <li key={disk.name ?? disk.model} className="flex items-center justify-between gap-3 py-2 text-sm">
                  <span className="min-w-0">
                    <span className="block text-text">{disk.model ?? disk.name ?? '—'}</span>
                    <span className="block text-xs text-muted">{disk.name}</span>
                  </span>
                  <span className="flex items-center gap-2">
                    <Badge tone={disk.rotational ? 'muted' : 'success'}>
                      {disk.rotational ? t('hardware.hdd') : t('hardware.ssd')}
                    </Badge>
                    <span className="text-text">{formatBytes(disk.size_bytes)}</span>
                  </span>
                </li>
              ))}
              {info.disks.length === 0 && <li className="py-2 text-sm text-muted">{t('hardware.none')}</li>}
            </ul>
          </Card>

          <Card title={t('hardware.gpus')} icon={<Monitor size={16} />}>
            <ul className="divide-y divide-border/60">
              {info.gpus.map((gpu, index) => (
                <li key={`${gpu.name}-${index}`} className="py-2 text-sm">
                  <span className="block text-text">{gpu.name}</span>
                  <span className="block text-xs text-muted">
                    {gpu.memory_bytes ? formatBytes(gpu.memory_bytes) : t('hardware.unknown_memory')}
                    {gpu.driver ? ` · ${gpu.driver}` : ''}
                  </span>
                </li>
              ))}
              {info.gpus.length === 0 && <li className="py-2 text-sm text-muted">{t('hardware.none')}</li>}
            </ul>
          </Card>

          <Card title={t('hardware.network')} icon={<Network size={16} />}>
            <ul className="divide-y divide-border/60">
              {info.network.map((net, index) => (
                <li key={`${net.name ?? index}`} className="flex items-center justify-between gap-3 py-2 text-sm">
                  <span className="min-w-0">
                    <span className="block text-text">{net.name ?? '—'}</span>
                    <span className="block text-xs text-muted">
                      {[net.ipv4?.filter(Boolean).join(', '), net.mac].filter(Boolean).join(' · ') || '—'}
                    </span>
                  </span>
                  <Badge tone={net.is_up ? 'success' : 'muted'} dot>
                    {net.is_up ? 'up' : 'down'}
                  </Badge>
                </li>
              ))}
              {info.network.length === 0 && <li className="py-2 text-sm text-muted">{t('hardware.none')}</li>}
            </ul>
          </Card>
        </div>
      )}
    </div>
  );
}
