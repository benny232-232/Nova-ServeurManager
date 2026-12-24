import { useCallback, useEffect, useMemo, useRef, useState, type MouseEvent as ReactMouseEvent } from 'react';
import {
  ArrowLeft,
  BarChart3,
  Box,
  BrainCircuit,
  Check,
  Copy,
  Download,
  Play,
  RefreshCw,
  Search,
  Trash2,
  Upload,
} from 'lucide-react';
import { Alert, Badge, Button, Card, ConfirmDialog, EmptyState, Input, Modal, Spinner, cn } from '../components/ui';
import {
  aiApi,
  type AiCompareResult,
  type AiDatasetSummary,
  type AiEvaluationResult,
  type AiModelDetail,
  type AiModelSummary,
} from '../services/ai';
import { errorMessage, formatBytes, formatDate } from '../services/format';
import { AiNetworkPanel } from './AiNetworkPanel';
import { formatDuration, formatMetric, formatPercentMetric } from './shared';

interface AiModelsPanelProps {
  projectId: string;
  canUse: boolean;
  onOpenNetwork?: (selection: { type: 'run' | 'model'; id: string }) => void;
  onChanged?: () => void;
}

function primaryPerformance(model: AiModelSummary | AiModelDetail): string {
  const metrics = model.metrics ?? {};
  if (model.task === 'classification') return metrics.test_accuracy !== null && metrics.test_accuracy !== undefined ? formatPercentMetric(metrics.test_accuracy) : '—';
  if (metrics.test_r2 !== null && metrics.test_r2 !== undefined) return `R² ${formatMetric(metrics.test_r2, 3)}`;
  if (metrics.test_mse !== null && metrics.test_mse !== undefined) return `MSE ${formatMetric(metrics.test_mse, 4)}`;
  return '—';
}

const METRIC_ROWS: Array<{ label: string; key: keyof AiModelSummary['metrics']; format: 'percent' | 'number' | 'int' | 'duration' }> = [
  { label: 'Exactitude test', key: 'test_accuracy', format: 'percent' },
  { label: 'Perte test', key: 'test_loss', format: 'number' },
  { label: 'MSE test', key: 'test_mse', format: 'number' },
  { label: 'MAE test', key: 'test_mae', format: 'number' },
  { label: 'R² test', key: 'test_r2', format: 'number' },
  { label: 'Perte validation', key: 'val_loss', format: 'number' },
  { label: 'Exactitude validation', key: 'val_accuracy', format: 'percent' },
  { label: 'Époques suivies', key: 'epochs_completed', format: 'int' },
  { label: "Durée d'entraînement", key: 'duration_seconds', format: 'duration' },
];

function formatModelMetric(value: unknown, format: 'percent' | 'number' | 'int' | 'duration'): string {
  if (format === 'percent') return formatPercentMetric(value);
  if (format === 'number') return formatMetric(value, 4);
  if (format === 'int') return value === null || value === undefined ? '—' : String(Math.round(Number(value)));
  return formatDuration(value as number | null | undefined);
}

export function AiModelsPanel({ projectId, canUse, onOpenNetwork, onChanged }: AiModelsPanelProps) {
  const [models, setModels] = useState<AiModelSummary[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [search, setSearch] = useState('');
  const [refreshKey, setRefreshKey] = useState(0);
  const [detailId, setDetailId] = useState<string | null>(null);
  const [detail, setDetail] = useState<AiModelDetail | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<string | null>(null);
  const [compareIds, setCompareIds] = useState<string[]>([]);
  const [actionId, setActionId] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const [deleteTarget, setDeleteTarget] = useState<AiModelSummary | null>(null);
  const [deleting, setDeleting] = useState(false);

  // Comparaison
  const [compareOpen, setCompareOpen] = useState(false);
  const [compareLoading, setCompareLoading] = useState(false);
  const [compareError, setCompareError] = useState<string | null>(null);
  const [compareResult, setCompareResult] = useState<AiCompareResult | null>(null);

  // Évaluation
  const [evalTarget, setEvalTarget] = useState<AiModelSummary | null>(null);
  const [evalDatasets, setEvalDatasets] = useState<AiDatasetSummary[]>([]);
  const [evalDatasetsLoading, setEvalDatasetsLoading] = useState(false);
  const [evalDatasetId, setEvalDatasetId] = useState('');
  const [evalSplit, setEvalSplit] = useState('test');
  const [evaluating, setEvaluating] = useState(false);
  const [evalError, setEvalError] = useState<string | null>(null);
  const [evalResult, setEvalResult] = useState<AiEvaluationResult | null>(null);

  const refresh = useCallback(async () => {
    setRefreshKey((value) => value + 1);
    onChanged?.();
  }, [onChanged]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    aiApi
      .listModels(projectId)
      .then((response) => {
        if (cancelled) return;
        setModels(response.models);
        setError(null);
      })
      .catch((err) => {
        if (!cancelled) setError(errorMessage(err));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [projectId, refreshKey]);

  // Réinitialisation au changement de projet.
  useEffect(() => {
    setModels([]);
    setDetailId(null);
    setDetail(null);
    setCompareIds([]);
    setNotice(null);
    setError(null);
    setSearch('');
  }, [projectId]);

  // Détail du modèle ouvert.
  useEffect(() => {
    if (!detailId) {
      setDetail(null);
      setDetailError(null);
      return;
    }
    let cancelled = false;
    setDetailLoading(true);
    setDetailError(null);
    aiApi
      .getModel(projectId, detailId)
      .then((model) => {
        if (cancelled) return;
        setDetail(model);
      })
      .catch((err) => {
        if (!cancelled) {
          setDetail(null);
          setDetailError(errorMessage(err));
        }
      })
      .finally(() => {
        if (!cancelled) setDetailLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [projectId, detailId, refreshKey]);

  // Si le modèle ouvert n'existe plus (supprimé), retour à la liste.
  useEffect(() => {
    if (detailId && !loading && models.length >= 0 && models.every((item) => item.id !== detailId) && !detailLoading && !detailError && !importing) {
      // Ne rien faire pendant le premier chargement d'un modèle fraîchement importé : le refreshKey suivant le fera.
    }
  }, [models, detailId, loading, detailLoading, detailError, importing]);

  const filtered = useMemo(() => {
    const query = search.trim().toLowerCase();
    if (!query) return models;
    return models.filter((model) => `${model.name} ${model.version} ${model.task} ${model.architecture_label} ${model.notes}`.toLowerCase().includes(query));
  }, [models, search]);

  const openDetail = (id: string) => {
    setNotice(null);
    setDetailId(id);
    setDetail(null);
  };

  const toggleCompare = (id: string) => {
    setCompareIds((prev) => {
      if (prev.includes(id)) return prev.filter((item) => item !== id);
      if (prev.length >= 4) {
        setError('Vous pouvez comparer 2 à 4 modèles maximum. Retirez-en un avant d\'en ajouter un autre.');
        return prev;
      }
      setError(null);
      return [...prev, id];
    });
  };

  const runCompare = async () => {
    if (compareIds.length < 2) return;
    setCompareOpen(true);
    setCompareLoading(true);
    setCompareError(null);
    setCompareResult(null);
    try {
      setCompareResult(await aiApi.compareModels(projectId, compareIds));
    } catch (err) {
      setCompareError(errorMessage(err));
    } finally {
      setCompareLoading(false);
    }
  };

  const duplicateModel = async (model: AiModelSummary) => {
    if (!canUse || actionId) return;
    setActionId(`dup:${model.id}`);
    setError(null);
    setNotice(null);
    try {
      const created = await aiApi.duplicateModel(projectId, model.id);
      setNotice(`Modèle dupliqué : ${created.name} v${created.version_number} (${created.id}).`);
      await refresh();
      if (detailId) setDetailId(created.id);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setActionId(null);
    }
  };

  const exportModel = async (model: AiModelSummary, event?: ReactMouseEvent) => {
    event?.stopPropagation();
    setError(null);
    setNotice(null);
    setActionId(`export:${model.id}`);
    try {
      await aiApi.exportModel(projectId, model.id, `${model.id}.novamodel`);
      setNotice(`Export de ${model.name} v${model.version_number} lancé (.novamodel : configuration JSON + poids NPZ).`);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setActionId(null);
    }
  };

  const onImportFile = async (file: File | null) => {
    if (fileInputRef.current) fileInputRef.current.value = '';
    if (!file) return;
    setImporting(true);
    setError(null);
    setNotice(null);
    try {
      const created = await aiApi.importModel(projectId, file);
      setNotice(`Modèle importé : ${created.name} v${created.version_number} (${created.params_count} paramètres). Poids vérifiés avant enregistrement.`);
      await refresh();
      openDetail(created.id);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setImporting(false);
    }
  };

  const confirmDelete = async () => {
    if (!deleteTarget || deleting) return;
    setDeleting(true);
    setError(null);
    try {
      await aiApi.deleteModel(projectId, deleteTarget.id);
      setNotice(`Modèle supprimé : ${deleteTarget.name} v${deleteTarget.version_number}.`);
      setCompareIds((prev) => prev.filter((id) => id !== deleteTarget.id));
      if (detailId === deleteTarget.id) setDetailId(null);
      setDeleteTarget(null);
      await refresh();
    } catch (err) {
      setError(errorMessage(err));
      setDeleteTarget(null);
    } finally {
      setDeleting(false);
    }
  };

  const openEvaluate = async (model: AiModelSummary) => {
    setEvalTarget(model);
    setEvalResult(null);
    setEvalError(null);
    setEvalSplit('test');
    setEvalDatasetsLoading(true);
    try {
      const response = await aiApi.listDatasets(projectId);
      setEvalDatasets(response.datasets);
      setEvalDatasetId((prev) => (prev && response.datasets.some((ds) => ds.id === prev) ? prev : response.datasets[0]?.id ?? ''));
    } catch (err) {
      setEvalError(errorMessage(err));
    } finally {
      setEvalDatasetsLoading(false);
    }
  };

  const submitEvaluate = async () => {
    if (!evalTarget || !evalDatasetId || evaluating) return;
    setEvaluating(true);
    setEvalError(null);
    try {
      setEvalResult(await aiApi.evaluateModel(projectId, evalTarget.id, evalDatasetId, evalSplit));
    } catch (err) {
      setEvalError(errorMessage(err));
    } finally {
      setEvaluating(false);
    }
  };

  /* ---------------------------------------------------------------- Détail d'un modèle */
  if (detailId) {
    return (
      <div className="space-y-3">
        {error && <Alert tone="danger" title="Modèles">{error}</Alert>}
        {notice && <Alert tone="success">{notice}</Alert>}
        <div className="flex flex-wrap items-center justify-between gap-2">
          <Button variant="secondary" size="sm" icon={<ArrowLeft size={13} />} onClick={() => { setDetailId(null); setDetail(null); setNotice(null); }}>
            Retour à la bibliothèque
          </Button>
          {detail && (
            <div className="flex flex-wrap items-center gap-1.5">
              {onOpenNetwork && (
                <Button size="sm" variant="ghost" icon={<BrainCircuit size={13} />} onClick={() => onOpenNetwork({ type: 'model', id: detail.id })}>
                  Ouvrir dans le panneau réseau
                </Button>
              )}
              <Button size="sm" variant="secondary" icon={<Play size={13} />} onClick={() => void openEvaluate(detail)}>
                Évaluer
              </Button>
              <Button size="sm" variant="secondary" icon={<Download size={13} />} loading={actionId === `export:${detail.id}`} onClick={(event) => void exportModel(detail, event)}>
                Exporter
              </Button>
              {canUse && (
                <>
                  <Button size="sm" variant="secondary" icon={<Copy size={13} />} loading={actionId === `dup:${detail.id}`} disabled={Boolean(actionId)} onClick={() => void duplicateModel(detail)}>
                    Dupliquer
                  </Button>
                  <Button size="sm" variant="danger" icon={<Trash2 size={13} />} onClick={() => setDeleteTarget(detail)}>
                    Supprimer
                  </Button>
                </>
              )}
            </div>
          )}
        </div>

        {detailLoading && !detail && (
          <Card><div className="flex items-center gap-2 py-4 text-xs text-muted"><Spinner size={14} /> Chargement du modèle…</div></Card>
        )}
        {detailError && (
          <Card>
            <Alert tone="danger" title="Modèle introuvable">{detailError}</Alert>
            <div className="mt-3"><Button variant="secondary" size="sm" icon={<RefreshCw size={13} />} onClick={() => setRefreshKey((value) => value + 1)}>Réessayer</Button></div>
          </Card>
        )}

        {detail && (
          <>
            <Card
              title={
                <span className="flex flex-wrap items-center gap-2">
                  {detail.name} <Badge tone="primary">v{detail.version_number}</Badge>
                  <Badge tone={detail.task === 'regression' ? 'info' : 'success'}>{detail.task === 'regression' ? 'Régression' : 'Classification'}</Badge>
                </span>
              }
              icon={<Box size={15} />}
              subtitle={
                <>
                  {detail.architecture_label}
                  <span className="mt-0.5 block text-[10.5px] text-muted">
                    id <span className="font-mono">{detail.id}</span> · format {detail.format ?? 'nova-model'} v{detail.format_version ?? 1} · créé {formatDate(detail.created_at)}{detail.created_by ? ` par ${detail.created_by}` : ''}
                  </span>
                </>
              }
            >
              <div className="space-y-3">
                {detail.notes && <p className="rounded-xl border border-border/70 bg-surface/50 px-3 py-2 text-xs leading-relaxed text-text">{detail.notes}</p>}
                <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-6">
                  {[
                    { label: 'Performance test', value: primaryPerformance(detail), tone: 'text-primary' },
                    { label: 'Paramètres', value: String(detail.params_count) },
                    { label: 'Taille', value: formatBytes(detail.size_bytes) },
                    { label: 'Architecture', value: detail.architecture.sizes.join('→') },
                    { label: 'Sortie', value: detail.architecture.output_activation },
                    { label: 'Entrées', value: String(detail.features.length) },
                  ].map((tile) => (
                    <div key={tile.label} className="rounded-xl border border-border/70 bg-surface/50 px-2.5 py-2">
                      <p className="text-[10px] font-semibold uppercase tracking-wider text-muted">{tile.label}</p>
                      <p className={cn('mt-0.5 truncate font-mono text-sm font-semibold text-text', tile.tone)} title={tile.value}>{tile.value}</p>
                    </div>
                  ))}
                </div>

                <div className="grid gap-3 lg:grid-cols-2">
                  <div className="rounded-xl border border-border/70 bg-surface/40 p-3 text-xs">
                    <p className="mb-2 text-xs font-semibold text-text">Configuration et entraînement</p>
                    <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-[11px]">
                      <dt className="text-muted">Cible</dt><dd className="font-mono text-text">{detail.target ?? '—'}</dd>
                      <dt className="text-muted">Variables d'entrée</dt><dd className="font-mono text-text">{detail.features.join(', ') || '—'}</dd>
                      <dt className="text-muted">Activation cachée</dt><dd className="font-mono text-text">{detail.architecture.activation} → sortie {detail.architecture.output_activation}</dd>
                      <dt className="text-muted">Classes</dt><dd className="font-mono text-text">{detail.classes && detail.classes.length > 0 ? detail.classes.join(', ') : '—'}</dd>
                      <dt className="text-muted">Normalisation</dt>
                      <dd className="font-mono text-[10.5px] text-text">
                        {detail.normalization?.enabled
                          ? `moyenne [${(detail.normalization.mean ?? []).map((v) => Number(v).toFixed(3)).join(', ')}] · écart-type [${(detail.normalization.std ?? []).map((v) => Number(v).toFixed(3)).join(', ')}]`
                          : 'désactivée'}
                      </dd>
                      <dt className="text-muted">Source</dt><dd className="font-mono text-[10.5px] text-text">{detail.source_run_id ? `entraînement ${detail.source_run_id}` : 'import'}</dd>
                      <dt className="text-muted">Fichiers</dt>
                      <dd className="font-mono text-[10.5px] text-text">{detail.files ? `${detail.files.config} + ${detail.files.weights}${detail.files.weights_present ? '' : ' (poids absents)'}` : '—'}</dd>
                      <dt className="text-muted">Métriques</dt>
                      <dd className="font-mono text-[10.5px] text-text">
                        {detail.task === 'classification'
                          ? `test acc. ${formatPercentMetric(detail.metrics.test_accuracy)} · loss ${formatMetric(detail.metrics.test_loss, 4)} · val loss ${formatMetric(detail.metrics.val_loss, 4)}`
                          : `test MSE ${formatMetric(detail.metrics.test_mse, 4)} · MAE ${formatMetric(detail.metrics.test_mae, 4)} · R² ${formatMetric(detail.metrics.test_r2, 3)}`}
                      </dd>
                    </dl>
                  </div>

                  <div className="rounded-xl border border-border/70 bg-surface/40 p-3">
                    <p className="mb-2 text-xs font-semibold text-text">Statistiques des poids par couche</p>
                    {detail.layer_stats && detail.layer_stats.length > 0 ? (
                      <div className="max-h-[210px] overflow-auto rounded-lg border border-border/60">
                        <table className="table-pro text-[11px]">
                          <thead>
                            <tr>
                              <th>Couche</th>
                              <th>Forme</th>
                              <th>Min</th>
                              <th>Max</th>
                              <th>Moy.</th>
                              <th>Éc.-type</th>
                              <th>Norme L2</th>
                              <th>Biais max</th>
                            </tr>
                          </thead>
                          <tbody>
                            {detail.layer_stats.map((layer) => (
                              <tr key={layer.layer}>
                                <td className="font-mono">{layer.layer}</td>
                                <td className="font-mono text-muted">{layer.shape.join('×')}</td>
                                <td className="font-mono">{layer.weight_min.toFixed(3)}</td>
                                <td className="font-mono">{layer.weight_max.toFixed(3)}</td>
                                <td className="font-mono">{layer.weight_mean.toFixed(3)}</td>
                                <td className="font-mono">{layer.weight_std.toFixed(3)}</td>
                                <td className="font-mono">{layer.weight_l2.toFixed(3)}</td>
                                <td className="font-mono">{layer.bias_max_abs.toFixed(3)}</td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                    ) : (
                      <p className="text-[11px] text-muted">Statistiques indisponibles.</p>
                    )}
                  </div>
                </div>

                <div>
                  <p className="mb-1.5 text-xs font-semibold text-text">Réseau de neurones du modèle</p>
                  <AiNetworkPanel projectId={projectId} selection={{ type: 'model', id: detail.id }} height={330} />
                </div>
              </div>
            </Card>
          </>
        )}

        <EvaluateModal
          target={evalTarget}
          datasets={evalDatasets}
          datasetsLoading={evalDatasetsLoading}
          datasetId={evalDatasetId}
          onDatasetId={setEvalDatasetId}
          split={evalSplit}
          onSplit={setEvalSplit}
          evaluating={evaluating}
          error={evalError}
          result={evalResult}
          onSubmit={() => void submitEvaluate()}
          onClose={() => { setEvalTarget(null); setEvalResult(null); setEvalError(null); }}
        />
        <ConfirmDialog
          open={Boolean(deleteTarget)}
          title="Supprimer ce modèle ?"
          message={deleteTarget ? `Le modèle « ${deleteTarget.name} » v${deleteTarget.version_number} et ses poids seront supprimés définitivement. Cette action est irréversible (exportez-le avant si nécessaire).` : ''}
          confirmLabel="Supprimer"
          tone="danger"
          loading={deleting}
          onConfirm={() => void confirmDelete()}
          onCancel={() => setDeleteTarget(null)}
        />
      </div>
    );
  }

  /* ---------------------------------------------------------------- Bibliothèque */
  const allEvaluationModal = evalTarget ? (
    <EvaluateModal
      target={evalTarget}
      datasets={evalDatasets}
      datasetsLoading={evalDatasetsLoading}
      datasetId={evalDatasetId}
      onDatasetId={setEvalDatasetId}
      split={evalSplit}
      onSplit={setEvalSplit}
      evaluating={evaluating}
      error={evalError}
      result={evalResult}
      onSubmit={() => void submitEvaluate()}
      onClose={() => { setEvalTarget(null); setEvalResult(null); setEvalError(null); }}
    />
  ) : null;

  return (
    <div className="space-y-3">
      {error && <Alert tone="danger" title="Modèles">{error}</Alert>}
      {notice && <Alert tone="success">{notice}</Alert>}
      {!canUse && (
        <Alert tone="warning" title="Lecture seule">
          Votre compte peut consulter, évaluer, comparer et exporter les modèles, mais pas les enregistrer, les importer, les dupliquer ou les supprimer (permission <code className="font-mono">ai.use</code> requise).
        </Alert>
      )}

      <Card
        title="Bibliothèque de modèles"
        icon={<Box size={15} />}
        subtitle="Modèles enregistrés : configuration JSON + poids NPZ (.novamodel), versions conservées"
        actions={
          <>
            <input
              ref={fileInputRef}
              type="file"
              accept=".novamodel,application/zip"
              className="sr-only"
              id="ai-model-import-input"
              onChange={(event) => void onImportFile(event.target.files?.[0] ?? null)}
            />
            <Button size="sm" variant="secondary" icon={<Upload size={13} />} loading={importing} disabled={!canUse} onClick={() => fileInputRef.current?.click()}>
              Importer
            </Button>
            <Button size="sm" variant="primary" icon={<BarChart3 size={13} />} disabled={compareIds.length < 2} onClick={() => void runCompare()} title="Sélectionnez 2 à 4 modèles puis comparez-les">
              Comparer ({compareIds.length})
            </Button>
          </>
        }
      >
        {models.length > 0 && (
          <div className="mb-3 flex flex-wrap items-center gap-2">
            <div className="relative min-w-[200px] flex-1">
              <Search size={14} className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-muted" />
              <input className="input input-sm pl-9" placeholder="Rechercher un modèle (nom, version, tâche, architecture…)" value={search} onChange={(event) => setSearch(event.target.value)} aria-label="Rechercher un modèle" />
            </div>
            {compareIds.length > 0 && (
              <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-muted">
                <span>{compareIds.length}/4 sélectionné(s) pour comparaison</span>
                <button type="button" className="text-primary hover:underline" onClick={() => setCompareIds([])}>Tout désélectionner</button>
              </div>
            )}
          </div>
        )}

        {loading && models.length === 0 ? (
          <div className="flex items-center gap-2 py-6 text-xs text-muted"><Spinner size={14} /> Chargement de la bibliothèque…</div>
        ) : models.length === 0 ? (
          <EmptyState
            icon={<Box size={20} />}
            title="Aucun modèle enregistré"
            description="Entraînez un réseau dans l'onglet Entraînement puis cliquez sur « Enregistrer le modèle » : il apparaîtra ici avec sa version, son architecture, ses paramètres et ses performances mesurées. Vous pouvez aussi importer un fichier .novamodel."
          />
        ) : filtered.length === 0 ? (
          <EmptyState compact icon={<Search size={18} />} title="Aucun résultat" description="Aucun modèle ne correspond à votre recherche." />
        ) : (
          <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
            {filtered.map((model) => {
              const checked = compareIds.includes(model.id);
              return (
                <article
                  key={model.id}
                  className={cn('flex flex-col rounded-2xl border bg-surface/40 p-3 transition-colors', checked ? 'border-primary/60 bg-primary/10' : 'border-border/70 hover:border-primary/35')}
                >
                  <div className="flex items-start justify-between gap-2">
                    <button type="button" className="min-w-0 flex-1 text-left" onClick={() => openDetail(model.id)}>
                      <p className="flex flex-wrap items-center gap-1.5 text-sm font-semibold text-text">
                        <span className="truncate">{model.name}</span>
                        <Badge tone="primary">v{model.version_number}</Badge>
                      </p>
                      <p className="mt-0.5 truncate font-mono text-[10px] text-muted">{model.id}</p>
                    </button>
                    <label className="flex shrink-0 cursor-pointer items-center gap-1.5 rounded-lg border border-border/70 bg-card/70 px-1.5 py-1 text-[10px] text-muted" title="Sélectionner pour la comparaison">
                      <input type="checkbox" className="h-3.5 w-3.5 accent-[rgb(var(--c-primary))]" checked={checked} onChange={() => toggleCompare(model.id)} aria-label={`Sélectionner ${model.name} v${model.version_number} pour la comparaison`} />
                      comparer
                    </label>
                  </div>

                  <p className="mt-2 line-clamp-2 text-[11px] text-muted" title={model.architecture_label}>{model.architecture_label}</p>

                  <div className="mt-2 grid grid-cols-3 gap-1.5">
                    <div className="rounded-lg border border-border/60 bg-card/60 px-2 py-1.5">
                      <p className="text-[9.5px] font-semibold uppercase tracking-wider text-muted">Perf. test</p>
                      <p className="mt-0.5 truncate font-mono text-xs font-semibold text-primary">{primaryPerformance(model)}</p>
                    </div>
                    <div className="rounded-lg border border-border/60 bg-card/60 px-2 py-1.5">
                      <p className="text-[9.5px] font-semibold uppercase tracking-wider text-muted">Paramètres</p>
                      <p className="mt-0.5 font-mono text-xs font-semibold text-text">{model.params_count}</p>
                    </div>
                    <div className="rounded-lg border border-border/60 bg-card/60 px-2 py-1.5">
                      <p className="text-[9.5px] font-semibold uppercase tracking-wider text-muted">Taille</p>
                      <p className="mt-0.5 font-mono text-xs font-semibold text-text">{formatBytes(model.size_bytes)}</p>
                    </div>
                  </div>

                  <p className="mt-2 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[10.5px] text-muted">
                    <span>{model.task === 'regression' ? 'Régression' : 'Classification'}</span>
                    <span>·</span>
                    <span>{formatDate(model.created_at)}</span>
                    {model.created_by && <><span>·</span><span>{model.created_by}</span></>}
                  </p>

                  <div className="mt-3 flex flex-wrap items-center gap-1 border-t border-border/60 pt-2.5">
                    <Button size="sm" variant="secondary" onClick={() => openDetail(model.id)} className="px-2 py-1 text-[11px]">Ouvrir</Button>
                    <Button size="sm" variant="ghost" icon={<Play size={11} />} onClick={() => void openEvaluate(model)} className="px-2 py-1 text-[11px]">Évaluer</Button>
                    {onOpenNetwork && (
                      <Button size="sm" variant="ghost" icon={<BrainCircuit size={11} />} onClick={() => onOpenNetwork({ type: 'model', id: model.id })} className="px-2 py-1 text-[11px]">Réseau</Button>
                    )}
                    <Button size="sm" variant="ghost" icon={<Download size={11} />} loading={actionId === `export:${model.id}`} onClick={(event) => void exportModel(model, event)} className="px-2 py-1 text-[11px]">Exporter</Button>
                    {canUse && (
                      <>
                        <Button size="sm" variant="ghost" icon={<Copy size={11} />} loading={actionId === `dup:${model.id}`} disabled={Boolean(actionId)} onClick={() => void duplicateModel(model)} className="px-2 py-1 text-[11px]">Dupliquer</Button>
                        <Button size="sm" variant="ghost" icon={<Trash2 size={11} />} onClick={() => setDeleteTarget(model)} className="px-2 py-1 text-[11px] hover:text-danger" aria-label={`Supprimer ${model.name} v${model.version_number}`} />
                      </>
                    )}
                  </div>
                </article>
              );
            })}
          </div>
        )}
        <p className="mt-3 text-[10.5px] leading-relaxed text-muted">
          Un modèle enregistré est figé : ses poids ne changent plus. Dupliquer un modèle crée une nouvelle version (v1, v2, …) avec les mêmes poids, que vous pouvez comparer ou réévaluer sur n'importe quel dataset compatible. « Exporter » produit un fichier <span className="font-mono">.novamodel</span> (zip : <span className="font-mono">model.json</span> + <span className="font-mono">weights.npz</span>) importable dans un autre projet.
        </p>
      </Card>

      {allEvaluationModal}

      {/* ------------------------------------------------------------ Modale de comparaison */}
      <Modal
        open={compareOpen}
        onClose={() => setCompareOpen(false)}
        title="Comparaison de modèles"
        subtitle={compareResult ? `${compareResult.models.length} modèle(s) comparé(s) selon leurs métriques mesurées lors de l'entraînement` : 'Chargement…'}
        icon={<BarChart3 size={17} />}
        size="xl"
        footer={<Button variant="secondary" onClick={() => setCompareOpen(false)}>Fermer</Button>}
      >
        {compareLoading && <div className="flex items-center gap-2 py-6 text-xs text-muted"><Spinner size={14} /> Comparaison en cours…</div>}
        {compareError && <Alert tone="danger" title="Comparaison impossible">{compareError}</Alert>}
        {compareResult && (
          <div className="space-y-3">
            {compareResult.best_id && (
              <Alert tone="success">
                Meilleur modèle (selon la métrique principale de sa tâche) : <span className="font-semibold">{compareResult.models.find((model) => model.id === compareResult.best_id)?.name} v{compareResult.models.find((model) => model.id === compareResult.best_id)?.version_number}</span>. Les métriques proviennent des entraînements d'origine ; utilisez « Évaluer » pour mesurer sur un dataset précis.
              </Alert>
            )}
            <div className="overflow-auto rounded-xl border border-border/70">
              <table className="table-pro text-xs">
                <thead>
                  <tr>
                    <th>Critère</th>
                    {compareResult.models.map((model) => (
                      <th key={model.id}>
                        <span className="flex flex-wrap items-center gap-1 normal-case tracking-normal">
                          <span className="text-xs font-semibold text-text">{model.name}</span>
                          <Badge tone="primary">v{model.version_number}</Badge>
                          {model.id === compareResult.best_id && <Badge tone="success">meilleur</Badge>}
                        </span>
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  <tr>
                    <td className="text-muted">Tâche</td>
                    {compareResult.models.map((model) => <td key={model.id}>{model.task === 'regression' ? 'Régression' : 'Classification'}</td>)}
                  </tr>
                  <tr>
                    <td className="text-muted">Architecture</td>
                    {compareResult.models.map((model) => <td key={model.id} className="font-mono text-[11px]">{model.architecture_label}</td>)}
                  </tr>
                  <tr>
                    <td className="text-muted">Paramètres</td>
                    {compareResult.models.map((model) => <td key={model.id} className="font-mono">{model.params_count}</td>)}
                  </tr>
                  <tr>
                    <td className="text-muted">Taille</td>
                    {compareResult.models.map((model) => <td key={model.id} className="font-mono">{formatBytes(model.size_bytes)}</td>)}
                  </tr>
                  <tr>
                    <td className="text-muted">Date de création</td>
                    {compareResult.models.map((model) => <td key={model.id}>{formatDate(model.created_at)}</td>)}
                  </tr>
                  {METRIC_ROWS.map((row) => (
                    <tr key={row.key}>
                      <td className="text-muted">{row.label}</td>
                      {compareResult.models.map((model) => (
                        <td key={model.id} className={cn('font-mono', row.key === (model.task === 'regression' ? 'test_r2' : 'test_accuracy') && model.metrics[row.key] !== null && model.metrics[row.key] !== undefined ? 'font-semibold text-primary' : '')}>
                          {formatModelMetric(model.metrics?.[row.key], row.format)}
                        </td>
                      ))}
                    </tr>
                  ))}
                  <tr>
                    <td className="text-muted">Sortie du réseau</td>
                    {compareResult.models.map((model) => <td key={model.id} className="font-mono text-[11px]">{model.architecture.activation} → {model.architecture.output_activation}</td>)}
                  </tr>
                  <tr>
                    <td className="text-muted">Notes</td>
                    {compareResult.models.map((model) => <td key={model.id} className="text-[11px]">{model.notes || '—'}</td>)}
                  </tr>
                </tbody>
              </table>
            </div>
            <p className="text-[11px] text-muted">Un tiret (—) signifie que la métrique ne s'applique pas à la tâche du modèle ou n'a pas été mesurée.</p>
          </div>
        )}
      </Modal>

      <ConfirmDialog
        open={Boolean(deleteTarget)}
        title="Supprimer ce modèle ?"
        message={deleteTarget ? `Le modèle « ${deleteTarget.name} » v${deleteTarget.version_number} et ses poids seront supprimés définitivement. Cette action est irréversible (exportez-le avant si nécessaire).` : ''}
        confirmLabel="Supprimer"
        tone="danger"
        loading={deleting}
        onConfirm={() => void confirmDelete()}
        onCancel={() => setDeleteTarget(null)}
      />
    </div>
  );
}

/* ============================================================================ Évaluation */
function EvaluateModal({
  target,
  datasets,
  datasetsLoading,
  datasetId,
  onDatasetId,
  split,
  onSplit,
  evaluating,
  error,
  result,
  onSubmit,
  onClose,
}: {
  target: AiModelSummary | null;
  datasets: AiDatasetSummary[];
  datasetsLoading: boolean;
  datasetId: string;
  onDatasetId: (value: string) => void;
  split: string;
  onSplit: (value: string) => void;
  evaluating: boolean;
  error: string | null;
  result: AiEvaluationResult | null;
  onSubmit: () => void;
  onClose: () => void;
}) {
  const metricEntries = result
    ? Object.entries(result.metrics).filter(([key]) => !['rows_evaluated', 'split'].includes(key) && key !== 'rows_skipped')
    : [];
  const selectedDataset = datasets.find((dataset) => dataset.id === datasetId) ?? null;
  const splitCounts = selectedDataset?.split_counts;
  return (
    <Modal
      open={Boolean(target)}
      onClose={evaluating ? () => undefined : onClose}
      title="Évaluer le modèle"
      subtitle={target ? `${target.name} v${target.version_number} — inférence réelle sur les lignes d'un dataset du projet (aucune modification du modèle)` : undefined}
      icon={<Play size={17} />}
      size="xl"
      footer={
        <>
          <Button variant="secondary" disabled={evaluating} onClick={onClose}>Fermer</Button>
          <Button variant="primary" icon={<Play size={13} />} loading={evaluating} disabled={!datasetId || datasetsLoading} onClick={onSubmit}>Lancer l'évaluation</Button>
        </>
      }
    >
      <div className="space-y-3">
        {error && <Alert tone="danger" title="Évaluation impossible">{error}</Alert>}
        <div className="grid gap-3 sm:grid-cols-2">
          <div>
            <label className="label" htmlFor="ai-eval-dataset">Dataset</label>
            {datasetsLoading ? (
              <div className="flex items-center gap-2 text-xs text-muted"><Spinner size={13} /> Chargement des datasets…</div>
            ) : datasets.length === 0 ? (
              <p className="rounded-lg border border-warning/30 bg-warning/10 px-2.5 py-2 text-[11px] text-muted">Aucun dataset dans ce projet. Importez-en un dans l'onglet Données.</p>
            ) : (
              <select id="ai-eval-dataset" className="input input-sm" value={datasetId} onChange={(event) => onDatasetId(event.target.value)}>
                {datasets.map((dataset) => (
                  <option key={dataset.id} value={dataset.id}>{dataset.name} ({dataset.row_count} lignes)</option>
                ))}
              </select>
            )}
            <p className="mt-1 text-[10.5px] text-muted">Le dataset doit contenir les variables d'entrée du modèle : {target?.features.join(', ')} (et la cible « {target?.target} » pour calculer les métriques).</p>
          </div>
          <div>
            <label className="label" htmlFor="ai-eval-split">Partie du dataset</label>
            <select id="ai-eval-split" className="input input-sm" value={split} onChange={(event) => onSplit(event.target.value)}>
              <option value="test">Test — {splitCounts ? `${splitCounts.test} ligne(s)` : '—'} (recommandé : lignes jamais vues à l'entraînement)</option>
              <option value="val">Validation — {splitCounts ? `${splitCounts.val} ligne(s)` : '—'}</option>
              <option value="train">Entraînement — {splitCounts ? `${splitCounts.train} ligne(s)` : '—'}</option>
              <option value="all">Toutes les lignes — {selectedDataset ? `${selectedDataset.row_count} ligne(s)` : '—'}</option>
            </select>
            {splitCounts && ((split === 'test' && splitCounts.test === 0) || (split === 'val' && splitCounts.val === 0) || (split === 'train' && splitCounts.train === 0)) && (
              <p className="mt-1 text-[10.5px] text-warning">Cette partie est vide pour ce dataset : choisissez « Toutes les lignes » ou ajustez la séparation dans l'onglet Données.</p>
            )}
          </div>
        </div>

        {result && (
          <>
            <div className="flex flex-wrap items-center gap-2 rounded-xl border border-border/70 bg-surface/50 px-3 py-2 text-[11px] text-muted">
              <span className="font-semibold text-text">{result.model_name}</span>
              <span>· dataset <span className="font-mono text-text">{result.dataset_name}</span></span>
              <span>· partie <span className="font-mono text-text">{result.split}</span></span>
              <span>· {result.rows_total} ligne(s), {result.rows_skipped} ignorée(s)</span>
              <span>· {result.task === 'regression' ? 'régression' : 'classification'}</span>
            </div>
            {result.note && <Alert tone="info">{result.note}</Alert>}
            <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
              {metricEntries.map(([key, value]) => (
                <div key={key} className="rounded-xl border border-border/70 bg-surface/50 px-2.5 py-2">
                  <p className="text-[10px] font-semibold uppercase tracking-wider text-muted">
                    {key === 'accuracy' ? 'Exactitude' : key === 'loss' ? 'Perte' : key === 'mse' ? 'MSE' : key === 'mae' ? 'MAE' : key === 'r2' ? 'R²' : key}
                  </p>
                  <p className="mt-0.5 font-mono text-base font-semibold text-primary">
                    {key === 'accuracy' ? formatPercentMetric(value) : formatMetric(value, 4)}
                  </p>
                </div>
              ))}
              {!result.can_score && <p className="col-span-full text-[11px] text-muted">Les métriques chiffrées ne peuvent pas être calculées (cible absente ou différente) ; les prédictions restent visibles ci-dessous.</p>}
            </div>
            <div>
              <p className="mb-1.5 text-xs font-semibold text-text">Aperçu des prédictions ({result.preview.length} première(s) ligne(s))</p>
              <div className="max-h-[280px] overflow-auto rounded-xl border border-border/70">
                <table className="table-pro text-[11px]">
                  <thead>
                    <tr>
                      <th>Ligne</th>
                      <th>Entrées</th>
                      <th>Prédiction</th>
                      <th>Confiance</th>
                      <th>Attendu</th>
                      <th>Résultat</th>
                    </tr>
                  </thead>
                  <tbody>
                    {result.preview.map((row) => (
                      <tr key={row.index}>
                        <td className="font-mono text-muted">{row.index + 1}</td>
                        <td className="font-mono text-[10.5px] text-text">{Object.entries(row.inputs).map(([name, value]) => `${name}=${Number.isInteger(value) ? value : Number(value).toFixed(4)}`).join(' · ')}</td>
                        <td className="font-mono font-semibold text-text">{row.prediction}</td>
                        <td className="font-mono">{row.confidence === null ? '—' : formatPercentMetric(row.confidence, 1)}</td>
                        <td className="font-mono text-muted">{row.expected ?? '—'}</td>
                        <td>
                          {row.correct === null ? (
                            <span className="text-muted">—</span>
                          ) : row.correct ? (
                            <span className="inline-flex items-center gap-1 text-success"><Check size={12} /> correct</span>
                          ) : (
                            <span className="text-danger">incorrect</span>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          </>
        )}
        {!result && !error && (
          <p className="rounded-xl border border-border/70 bg-surface/40 px-3 py-3 text-[11.5px] leading-relaxed text-muted">
            L'évaluation applique la normalisation enregistrée dans le modèle, calcule les prédictions avec les poids définitifs, puis compare à la cible : exactitude pour une classification, MSE / MAE / R² pour une régression. Aucun entraînement n'a lieu et le modèle n'est pas modifié.
          </p>
        )}
      </div>
    </Modal>
  );
}
