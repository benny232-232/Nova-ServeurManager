import { useCallback, useEffect, useState } from 'react';
import { Check, RefreshCw, Volume2 } from 'lucide-react';
import { Alert, Button, Card, PageHeader, Spinner, cn } from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import { api } from '../services/api';
import { errorMessage } from '../services/format';

interface AudioDevice {
  id: string;
  card: number;
  device: number;
  name: string;
  label: string;
}

interface OutputState {
  mode: string;
  device: string;
  device_label: string;
  devices: AudioDevice[];
  available: boolean;
}

const MODE_LABELS: Record<string, string> = {
  alsa: 'ALSA (carte son du serveur)',
  pulse: 'PulseAudio / PipeWire',
  null: 'Aucune sortie (muet)',
  auto: 'Automatique',
};

export default function AudioPage() {
  const { hasPerm } = useAuth();
  const canManage = hasPerm('music.manage');
  const t = useT();

  const [state, setState] = useState<OutputState | null>(null);
  const [selected, setSelected] = useState('');
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const data = await api<OutputState>('/audio/outputs');
      setState(data);
      setSelected(data.device);
    } catch (err) {
      setState(null);
      setError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const apply = async () => {
    if (!canManage || saving || !state || selected === state.device) return;
    setSaving(true);
    setError(null);
    setNotice(null);
    try {
      const data = await api<OutputState>('/audio/outputs', { method: 'POST', json: { device: selected } });
      setState(data);
      setSelected(data.device);
      setNotice(`Sortie audio enregistrée : ${data.device_label}.`);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setSaving(false);
    }
  };

  const options = [
    { id: '', label: 'Sortie par défaut du système', hint: 'Le moteur musical laisse le serveur choisir.', unavailable: false },
    ...(state?.devices ?? []).map((device) => ({
      id: device.id,
      label: device.label,
      hint: `${device.id} · carte ${device.card}, sortie ${device.device}`,
      unavailable: false,
    })),
  ];

  return (
    <div>
      <PageHeader
        icon={<Volume2 size={22} />}
        title={t('nav.audio')}
        subtitle="Choisissez la sortie du son du serveur Fedora. La musique du module Musique passe par cette sortie."
        actions={
          <Button variant="outline" icon={<RefreshCw size={15} />} onClick={() => void load()} loading={loading}>
            Actualiser
          </Button>
        }
      />

      {error && (
        <Alert tone="danger" title="Erreur" className="mb-4">
          {error}
        </Alert>
      )}
      {notice && (
        <Alert tone="success" title="Sortie audio changée" className="mb-4">
          {notice}
        </Alert>
      )}

      <Card
        title="Sorties détectées sur le serveur"
        subtitle={state ? `Mode du moteur : ${MODE_LABELS[state.mode] ?? state.mode}` : 'Chargement des sorties…'}
        icon={<Volume2 size={16} />}
      >
        {loading && !state ? (
          <div className="flex items-center gap-2 text-sm text-muted">
            <Spinner size={16} /> Chargement des sorties audio…
          </div>
        ) : (
          <div className="flex flex-col gap-3">
            {state && !state.available && (
              <Alert tone="warning" title="Aucune sortie audio détectée">
                Le serveur ne voit aucune carte son de lecture. Branchez une sortie (jack, HDMI) ou vérifiez
                <code className="mx-1 rounded bg-surface-2 px-1">/proc/asound/cards</code>.
              </Alert>
            )}

            <ul className="flex flex-col gap-2">
              {options.map((option) => {
                const active = selected === option.id;
                const isCurrent = state?.device === option.id;
                return (
                  <li key={option.id || 'default'}>
                    <button
                      type="button"
                      onClick={() => setSelected(option.id)}
                      disabled={!canManage || saving}
                      className={cn(
                        'flex w-full items-center justify-between gap-3 rounded-xl border px-3.5 py-3 text-left transition',
                        active
                          ? 'border-primary/50 bg-primary/10 text-text'
                          : 'border-border/70 bg-surface-1 text-text hover:border-primary/30',
                        !canManage && 'cursor-default opacity-80',
                      )}
                    >
                      <span className="flex min-w-0 items-start gap-3">
                        <span
                          className={cn(
                            'mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full border',
                            active ? 'border-primary bg-primary text-white' : 'border-border text-transparent',
                          )}
                        >
                          <Check size={12} />
                        </span>
                        <span className="min-w-0">
                          <span className="block truncate text-sm font-medium">{option.label}</span>
                          <span className="block truncate text-xs text-muted">{option.hint}</span>
                        </span>
                      </span>
                      {isCurrent && <span className="shrink-0 text-xs font-semibold text-primary">Actuelle</span>}
                    </button>
                  </li>
                );
              })}
            </ul>

            <div className="flex flex-wrap items-center gap-3 pt-1">
              <Button
                variant="primary"
                onClick={() => void apply()}
                loading={saving}
                disabled={!canManage || !state || selected === state.device}
              >
                Appliquer cette sortie
              </Button>
              <span className="text-xs text-muted">
                {canManage
                  ? 'La piste en cours repart sur la nouvelle sortie.'
                  : 'Permission music.manage requise pour changer la sortie.'}
              </span>
            </div>
          </div>
        )}
      </Card>

      <p className="mt-4 text-xs text-muted">
        Les sorties viennent des cartes son du serveur. Si le serveur n’a pas d’enceinte branchée, la lecture reste
        sans son mais la file d’attente avance normalement.
      </p>
    </div>
  );
}
