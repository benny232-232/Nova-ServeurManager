import { useEffect, useState } from 'react';
import { Wrench } from 'lucide-react';
import { Alert, Badge, Button, Card, Toggle } from './ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import { api, ApiError } from '../services/api';
import { fetchMaintenance, notifyMaintenanceChange, type MaintenanceState } from './MaintenanceBanner';

/**
 * Interrupteur du mode maintenance. Réservé aux porteurs de `settings.manage`.
 * Pendant la maintenance : bandeau dans l'interface et alertes en pause.
 */
export default function MaintenanceCard() {
  const t = useT();
  const { hasPerm } = useAuth();
  const canManage = hasPerm('settings.manage');

  const [state, setState] = useState<MaintenanceState | null>(null);
  const [enabled, setEnabled] = useState(false);
  const [message, setMessage] = useState('');
  const [minutes, setMinutes] = useState(60);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    let alive = true;
    const load = () => {
      fetchMaintenance()
        .then((next) => {
          if (!alive) return;
          setState(next);
          setEnabled(next.enabled);
          setMessage(next.message);
        })
        .catch(() => undefined);
    };
    load();
    return () => {
      alive = false;
    };
  }, []);

  async function save() {
    setSaving(true);
    setError(null);
    setSaved(false);
    try {
      const next = await api<MaintenanceState>('/maintenance', {
        method: 'POST',
        json: { enabled, message, minutes: enabled ? minutes : null },
      });
      setState(next);
      setEnabled(next.enabled);
      setMessage(next.message);
      setSaved(true);
      notifyMaintenanceChange();
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : t('maintenance.card.error'));
    } finally {
      setSaving(false);
    }
  }

  return (
    <Card
      title={t('maintenance.card.title')}
      subtitle={t('maintenance.card.desc')}
      icon={<Wrench size={16} />}
      actions={
        state?.enabled ? <Badge tone="warning" dot>{t('maintenance.card.active')}</Badge> : undefined
      }
    >
      <div className="space-y-4">
        {!canManage && <Alert tone="info">{t('maintenance.card.readonly')}</Alert>}

        <Toggle
          checked={enabled}
          onChange={setEnabled}
          disabled={!canManage || saving}
          label={t('maintenance.card.enable')}
          description={t('maintenance.card.enable_desc')}
        />

        <div>
          <label className="label" htmlFor="maintenance-message">
            {t('maintenance.card.message')}
          </label>
          <input
            id="maintenance-message"
            className="input"
            value={message}
            maxLength={280}
            disabled={!canManage || saving}
            onChange={(event) => setMessage(event.target.value)}
            placeholder={t('maintenance.card.message_placeholder')}
          />
        </div>

        <div>
          <label className="label" htmlFor="maintenance-minutes">
            {t('maintenance.card.minutes')}
          </label>
          <select
            id="maintenance-minutes"
            className="input"
            value={minutes}
            disabled={!canManage || saving}
            onChange={(event) => setMinutes(Number(event.target.value))}
          >
            <option value={30}>30 min</option>
            <option value={60}>1 h</option>
            <option value={120}>2 h</option>
            <option value={0}>{t('maintenance.card.no_end')}</option>
          </select>
        </div>

        {error && <p className="text-xs text-danger">{error}</p>}
        {saved && <p className="text-xs text-success">{t('maintenance.card.saved')}</p>}

        <Button variant="primary" onClick={() => void save()} loading={saving} disabled={!canManage}>
          {t('common.save')}
        </Button>
      </div>
    </Card>
  );
}
