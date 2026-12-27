import { useCallback, useEffect, useState } from 'react';
import { Wrench } from 'lucide-react';
import { Alert, Badge, Button, Card, ConfirmDialog, EmptyState } from './ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import { api, ApiError } from '../services/api';

interface ManagedService {
  unit: string;
  name: string;
  active: boolean;
  failed: boolean;
  state?: string;
  managed?: boolean;
}

/**
 * Diagnostic en un clic : liste les services gérés arrêtés ou en échec et
 * propose une action sûre (démarrer ou redémarrer). Chaque action est confirmée.
 */
export default function RepairCard() {
  const t = useT();
  const { hasPerm } = useAuth();
  const canManage = hasPerm('services.manage');

  const [services, setServices] = useState<ManagedService[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);
  const [target, setTarget] = useState<{ unit: string; action: 'start' | 'restart' } | null>(null);
  const [feedback, setFeedback] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    api<{ services: ManagedService[] }>('/services/managed')
      .then((response) => setServices(response.services ?? []))
      .catch(() => setServices([]))
      .finally(() => setLoading(false));
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const broken = services.filter((service) => service.failed || !service.active);

  async function run(unit: string, action: 'start' | 'restart') {
    setBusy(unit);
    setError(null);
    setFeedback(null);
    try {
      const result = await api<{ message?: string }>(`/services/${encodeURIComponent(unit)}/action`, {
        method: 'POST',
        json: { action },
      });
      setFeedback(result.message ?? t('repair.done'));
      load();
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : t('repair.error'));
    } finally {
      setBusy(null);
      setTarget(null);
    }
  }

  return (
    <Card
      title={t('repair.title')}
      subtitle={t('repair.subtitle')}
      icon={<Wrench size={16} />}
      actions={broken.length > 0 ? <Badge tone="warning" dot>{broken.length}</Badge> : undefined}
    >
      {!canManage && <Alert tone="info">{t('repair.readonly')}</Alert>}

      {loading && <p className="mt-3 text-sm text-muted">{t('common.loading')}</p>}

      {!loading && broken.length === 0 && (
        <EmptyState compact icon={<Wrench size={18} />} title={t('repair.nothing')} description={t('repair.nothing_desc')} />
      )}

      {!loading && broken.length > 0 && (
        <ul className="mt-3 divide-y divide-border/60">
          {broken.map((service) => (
            <li key={service.unit} className="flex flex-wrap items-center justify-between gap-2 py-2.5">
              <span className="min-w-0">
                <span className="block text-sm font-medium text-text">{service.name}</span>
                <span className="block text-xs text-muted">{service.unit}</span>
              </span>
              <span className="flex items-center gap-2">
                <Badge tone={service.failed ? 'danger' : 'muted'} dot>
                  {service.failed ? t('common.failed') : t('common.inactive')}
                </Badge>
                <Button
                  size="sm"
                  variant="primary"
                  disabled={!canManage || busy === service.unit}
                  loading={busy === service.unit}
                  onClick={() =>
                    setTarget({ unit: service.unit, action: service.failed ? 'restart' : 'start' })
                  }
                >
                  {service.failed ? t('common.restart') : t('common.start')}
                </Button>
              </span>
            </li>
          ))}
        </ul>
      )}

      {feedback && <p className="mt-3 text-xs text-success">{feedback}</p>}
      {error && <p className="mt-3 text-xs text-danger">{error}</p>}

      <ConfirmDialog
        open={target !== null}
        title={target?.action === 'restart' ? t('common.restart') : t('common.start')}
        message={target ? t('repair.confirm', { unit: target.unit }) : undefined}
        confirmLabel={target?.action === 'restart' ? t('common.restart') : t('common.start')}
        loading={busy !== null}
        onCancel={() => setTarget(null)}
        onConfirm={() => {
          if (target) void run(target.unit, target.action);
        }}
      />
    </Card>
  );
}
