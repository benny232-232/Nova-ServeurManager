import { useCallback, useEffect, useMemo, useState } from 'react';
import { BrainCircuit, RefreshCw } from 'lucide-react';
import { Badge, Button, EmptyState, Spinner, cn } from '../components/ui';
import {
  RUN_STATUS_LABELS,
  aiApi,
  isActiveRunStatus,
  runStatusTone,
  type AiModelSummary,
  type AiNetworkSnapshot,
  type AiRun,
} from '../services/ai';
import { errorMessage, formatDate } from '../services/format';
import { InlineError, formatMetric } from './shared';
import { NetworkGraph } from './NetworkGraph';

export interface NetworkSelection {
  type: 'run' | 'model';
  id: string;
}

interface AiNetworkPanelProps {
  projectId: string;
  selection: NetworkSelection | null;
  onSelectionChange?: (selection: NetworkSelection | null) => void;
  selectable?: boolean;
  height?: number;
  compact?: boolean;
  className?: string;
}

export function AiNetworkPanel({ projectId, selection, onSelectionChange, selectable = false, height = 340, compact = false, className }: AiNetworkPanelProps) {
  const [snapshot, setSnapshot] = useState<AiNetworkSnapshot | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [nonce, setNonce] = useState(0);
  const [runs, setRuns] = useState<AiRun[]>([]);
  const [models, setModels] = useState<AiModelSummary[]>([]);
  const [listsLoading, setListsLoading] = useState(false);

  const selectionType = selection?.type ?? null;
  const selectionId = selection?.id ?? null;
  const selectionKey = selection ? `${selection.type}:${selection.id}` : '';

  // Listes pour le sélecteur (entraînements + modèles).
  const loadLists = useCallback(async () => {
    if (!selectable) return;
    setListsLoading(true);
    try {
      const [runsResponse, modelsResponse] = await Promise.all([aiApi.listRuns(projectId, 15), aiApi.listModels(projectId)]);
      setRuns(runsResponse.runs);
      setModels(modelsResponse.models);
    } catch {
      // silencieux : le sélecteur reste sur la sélection courante
    } finally {
      setListsLoading(false);
    }
  }, [projectId, selectable]);

  useEffect(() => {
    setRuns([]);
    setModels([]);
    void loadLists();
  }, [loadLists, nonce]);

  // Sélection par défaut : dernier entraînement, sinon dernier modèle.
  useEffect(() => {
    if (!selectable || selection || listsLoading) return;
    if (runs.length > 0) onSelectionChange?.({ type: 'run', id: runs[0].id });
    else if (models.length > 0) onSelectionChange?.({ type: 'model', id: models[0].id });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectable, selection, listsLoading, runs, models]);

  useEffect(() => {
    if (!selectionType || !selectionId) {
      setSnapshot(null);
      setError(null);
      return;
    }
    let cancelled = false;
    let timer: number | undefined;
    setLoading(true);
    setError(null);
    const tick = async () => {
      try {
        const data = selectionType === 'run' ? await aiApi.runNetwork(projectId, selectionId) : await aiApi.modelNetwork(projectId, selectionId);
        if (cancelled) return;
        setSnapshot(data);
        setLoading(false);
        if (selectionType === 'run' && isActiveRunStatus(data.status)) {
          timer = window.setTimeout(() => void tick(), 900);
        }
      } catch (err) {
        if (cancelled) return;
        setSnapshot(null);
        setLoading(false);
        setError(errorMessage(err));
      }
    };
    void tick();
    return () => {
      cancelled = true;
      if (timer) window.clearTimeout(timer);
    };
  }, [projectId, selectionType, selectionId, nonce]);

  const status = snapshot?.status ?? '';
  const live = selectionType === 'run' && isActiveRunStatus(status) && !error;
  const outputSummary = useMemo(() => {
    if (!snapshot) return '';
    if (snapshot.outputs.length === 1 && snapshot.labels && snapshot.labels.length === 2) {
      return `probabilité « ${snapshot.labels[1]} » = ${formatMetric(snapshot.outputs[0], 4)}`;
    }
    return snapshot.outputs
      .map((value, index) => `${snapshot.labels?.[index] ?? `s${index + 1}`} = ${formatMetric(value, 4)}`)
      .join(' · ');
  }, [snapshot]);

  return (
    <div className={cn('space-y-2.5', className)}>
      {selectable && (
        <div className="rounded-xl border border-border/70 bg-surface/50 p-2.5">
          <div className="grid gap-2 sm:grid-cols-2">
            <div>
              <label className="label" htmlFor="ai-net-run">Entraînement</label>
              <select
                id="ai-net-run"
                className="input input-sm"
                value={selection?.type === 'run' ? selection.id : ''}
                onChange={(event) => {
                  const value = event.target.value;
                  if (value) onSelectionChange?.({ type: 'run', id: value });
                }}
              >
                <option value="">— Choisir un entraînement —</option>
                {runs.map((run) => (
                  <option key={run.id} value={run.id}>
                    {run.dataset_name} · {RUN_STATUS_LABELS[run.status] ?? run.status} · {run.epoch}/{run.total_epochs} époques · {formatDate(run.created_at)}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label className="label" htmlFor="ai-net-model">Modèle enregistré</label>
              <select
                id="ai-net-model"
                className="input input-sm"
                value={selection?.type === 'model' ? selection.id : ''}
                onChange={(event) => {
                  const value = event.target.value;
                  if (value) onSelectionChange?.({ type: 'model', id: value });
                }}
              >
                <option value="">— Choisir un modèle —</option>
                {models.map((model) => (
                  <option key={model.id} value={model.id}>
                    {model.name} v{model.version_number} · {model.architecture_label}
                  </option>
                ))}
              </select>
            </div>
          </div>
          <div className="mt-2 flex flex-wrap items-center justify-between gap-2 text-[10.5px] text-muted">
            <span>
              {runs.length === 0 && models.length === 0
                ? 'Aucun entraînement ni modèle : lancez un entraînement pour visualiser un réseau.'
                : `${runs.length} entraînement(s) · ${models.length} modèle(s) enregistré(s)`}
            </span>
            <button type="button" className="inline-flex items-center gap-1 text-primary hover:underline disabled:opacity-50" onClick={() => void loadLists()} disabled={listsLoading}>
              {listsLoading ? <Spinner size={11} /> : <RefreshCw size={11} />} Actualiser la liste
            </button>
          </div>
        </div>
      )}

      {!selection && (
        <EmptyState
          compact
          icon={<BrainCircuit size={18} />}
          title="Aucun réseau à afficher"
          description={
            selectable
              ? "Choisissez un entraînement (en cours ou terminé) ou un modèle enregistré, ou lancez un entraînement dans l'onglet Entraînement."
              : 'Sélectionnez un entraînement ou un modèle.'
          }
        />
      )}

      {selection && error && (
        <InlineError message={error} onRetry={() => setNonce((value) => value + 1)} />
      )}

      {selection && loading && !snapshot && !error && (
        <div className="flex items-center gap-2 rounded-xl border border-border/70 bg-surface/50 px-3 py-6 text-xs text-muted">
          <Spinner size={14} /> Chargement du réseau…
        </div>
      )}

      {selection && snapshot && !error && (
        <>
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border/70 bg-surface/50 px-3 py-2">
            <div className="flex flex-wrap items-center gap-2">
              {selection.type === 'run' ? (
                <>
                  <Badge tone={runStatusTone(status)} dot pulse={live}>
                    {RUN_STATUS_LABELS[status] ?? status}
                  </Badge>
                  <span className="text-xs text-muted">
                    Époque <span className="font-mono text-text">{snapshot.epoch ?? '—'}</span> / <span className="font-mono">{snapshot.total_epochs ?? '—'}</span>
                  </span>
                  {snapshot.best_val_loss !== null && snapshot.best_val_loss !== undefined && (
                    <span className="text-[11px] text-muted">meilleure val. loss <span className="font-mono text-text">{formatMetric(snapshot.best_val_loss, 4)}</span></span>
                  )}
                </>
              ) : (
                <Badge tone="primary" dot>
                  Modèle enregistré
                </Badge>
              )}
              {live && <span className="text-[10.5px] text-info">mise à jour en direct toutes les 0,9 s</span>}
            </div>
            <div className="flex items-center gap-2">
              {selection.type === 'run' && snapshot.status === 'completed' && snapshot.task === 'classification' && (
                <span className="text-[11px] text-muted">sortie : {outputSummary}</span>
              )}
              {selection.type === 'run' && snapshot.status === 'completed' && snapshot.task === 'regression' && (
                <span className="text-[11px] text-muted">sortie : {outputSummary || formatMetric(snapshot.outputs[0], 4)}</span>
              )}
              {!live && (
                <Button size="sm" variant="ghost" icon={<RefreshCw size={12} />} onClick={() => setNonce((value) => value + 1)} disabled={loading} title="Recharger le réseau">
                  <span className="sr-only">Recharger</span>
                </Button>
              )}
            </div>
          </div>

          <NetworkGraph snapshot={snapshot} height={compact ? height : Math.max(height, 420)} />

          <div className="flex flex-wrap items-center gap-x-4 gap-y-1 px-1 text-[10.5px] text-muted">
            <span>Architecture : <span className="font-mono text-text">{snapshot.sizes?.join(' → ') ?? snapshot.layers.map((layer) => layer.size).join(' → ')}</span></span>
            {snapshot.feature_names && snapshot.feature_names.length > 0 && <span>Entrées : <span className="font-mono text-text">{snapshot.feature_names.join(', ')}</span></span>}
            {snapshot.target !== null && snapshot.target !== undefined && (
              <span>
                Attendu : <span className="font-mono text-success">{String(snapshot.target)}</span>
              </span>
            )}
            {snapshot.sample_is_normalized && <span>Échantillon normalisé</span>}
          </div>

          {selection.type === 'model' && snapshot.status && (
            <p className="px-1 text-[10.5px] text-muted">
              Poids définitifs du modèle enregistré. Pour l'évaluer sur un dataset (exactitude, MSE, R², exemples), ouvrez l'onglet Modèles.
            </p>
          )}
        </>
      )}
    </div>
  );
}
