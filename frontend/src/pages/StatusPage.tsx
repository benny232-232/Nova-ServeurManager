import { useEffect, useState } from 'react';
import { Globe, RefreshCw } from 'lucide-react';
import { Badge, Button, Card, Spinner, cn } from '../components/ui';
import { NeonLogo, NeonSignature } from '../components/NeonSignature';
import { api, ApiError } from '../services/api';
import { formatDate } from '../services/format';
import { useT } from '../hooks/useI18n';

interface PublicStatus {
  app: string;
  version: string;
  time: string;
  maintenance: { enabled: boolean; message: string; until: string | null };
  services: Array<{ key: string | null; name: string; active: boolean; failed: boolean }>;
  healthy: boolean;
}

/** Page /statut : état du serveur, lisible sans connexion. */
export default function StatusPage() {
  const t = useT();
  const [status, setStatus] = useState<PublicStatus | null>(null);
  const [error, setError] = useState(false);
  const [disabled, setDisabled] = useState(false);

  useEffect(() => {
    document.title = 'NOVA · Statut';
  }, []);

  useEffect(() => {
    let alive = true;
    const load = () => {
      api<PublicStatus>('/public/status')
        .then((next) => {
          if (!alive) return;
          setStatus(next);
          setError(false);
        })
        .catch((err) => {
          if (!alive) return;
          // Route coupée par NOVA_PUBLIC_STATUS=false (valeur par défaut).
          setDisabled(err instanceof ApiError && err.status === 404);
          setError(true);
        });
    };
    load();
    const timer = window.setInterval(load, 30000);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, []);

  const maintenance = status?.maintenance;
  const allActive = status ? status.services.every((service) => service.active) : false;

  return (
    <div className="mx-auto flex min-h-screen w-full max-w-2xl flex-col justify-center px-4 py-10">
      <div className="mb-6 flex items-center justify-between gap-4">
        <NeonLogo />
        <Button variant="ghost" size="sm" icon={<RefreshCw size={14} />} onClick={() => window.location.reload()}>
          {t('common.refresh')}
        </Button>
      </div>

      {maintenance?.enabled && (
        <div className="mb-4 rounded-xl border border-warning/40 bg-warning/15 px-4 py-2 text-sm text-text">
          <span className="font-semibold">{t('maintenance.banner')}</span>
          {maintenance.message && <span className="text-muted"> — {maintenance.message}</span>}
          {maintenance.until && (
            <span className="text-muted"> ({t('maintenance.until', { date: formatDate(maintenance.until) })})</span>
          )}
        </div>
      )}

      <Card
        title={status?.app ?? 'NOVA Server Manager'}
        subtitle={status ? t('status.subtitle', { version: status.version }) : t('common.loading')}
        icon={<Globe size={16} />}
        actions={
          status ? (
            <Badge tone={allActive ? 'success' : maintenance?.enabled ? 'warning' : 'danger'} dot pulse={allActive}>
              {allActive ? t('status.all_ok') : maintenance?.enabled ? t('status.maintenance') : t('status.degraded')}
            </Badge>
          ) : undefined
        }
      >
        {disabled && <p className="text-sm text-muted">{t('status.disabled')}</p>}
        {error && !disabled && <p className="text-sm text-danger">{t('status.error')}</p>}
        {!error && !status && (
          <p className="flex items-center gap-2 text-sm text-muted">
            <Spinner size={14} /> {t('common.loading')}
          </p>
        )}
        {status && (
          <ul className="divide-y divide-border/60">
            {status.services.map((service) => (
              <li key={service.key ?? service.name} className="flex items-center justify-between gap-3 py-2.5 text-sm">
                <span className="text-text">{service.name}</span>
                <span className="flex items-center gap-2">
                  <span
                    className={cn(
                      'inline-block h-2 w-2 rounded-full',
                      service.active ? 'bg-success' : service.failed ? 'bg-danger' : 'bg-warning',
                    )}
                  />
                  <span className="text-xs text-muted">
                    {service.active ? t('status.up') : service.failed ? t('status.failed') : t('status.down')}
                  </span>
                </span>
              </li>
            ))}
            {status.services.length === 0 && <li className="py-2.5 text-sm text-muted">{t('status.empty')}</li>}
          </ul>
        )}
        {status && (
          <p className="mt-4 text-xs text-muted">{t('status.updated', { date: formatDate(status.time) })}</p>
        )}
      </Card>

      <div className="mt-6 flex items-center justify-between gap-4 text-xs text-muted">
        <NeonSignature />
        <a className="text-primary hover:underline" href="/login">
          {t('status.open_nova')}
        </a>
      </div>
    </div>
  );
}
