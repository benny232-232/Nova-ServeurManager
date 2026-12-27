import { useEffect, useState } from 'react';
import { Wrench } from 'lucide-react';
import { api } from '../services/api';
import { formatDate } from '../services/format';
import { useT } from '../hooks/useI18n';

export interface MaintenanceState {
  enabled: boolean;
  message: string;
  until: string | null;
  updated_at: string | null;
}

export const MAINTENANCE_EVENT = 'nova:maintenance';

export function fetchMaintenance(): Promise<MaintenanceState> {
  return api<MaintenanceState>('/maintenance');
}

/** Prévient les autres composants (bandeau, carte) qu'un changement a eu lieu. */
export function notifyMaintenanceChange(): void {
  window.dispatchEvent(new CustomEvent(MAINTENANCE_EVENT));
}

/** Bandeau affiché en haut de toutes les pages pendant une maintenance. */
export default function MaintenanceBanner() {
  const t = useT();
  const [state, setState] = useState<MaintenanceState | null>(null);

  useEffect(() => {
    let alive = true;
    const load = () => {
      fetchMaintenance()
        .then((next) => {
          if (alive) setState(next);
        })
        .catch(() => undefined);
    };
    load();
    const timer = window.setInterval(load, 60000);
    window.addEventListener(MAINTENANCE_EVENT, load);
    return () => {
      alive = false;
      window.clearInterval(timer);
      window.removeEventListener(MAINTENANCE_EVENT, load);
    };
  }, []);

  if (!state?.enabled) return null;

  return (
    <div className="sticky top-0 z-30 flex flex-wrap items-center justify-center gap-x-2 gap-y-1 border-b border-warning/40 bg-warning/15 px-4 py-2 text-center text-xs font-medium text-text">
      <Wrench size={14} className="text-warning" />
      <span>{t('maintenance.banner')}</span>
      {state.message && <span className="text-muted">— {state.message}</span>}
      {state.until && (
        <span className="text-muted">
          ({t('maintenance.until', { date: formatDate(state.until) })})
        </span>
      )}
    </div>
  );
}
