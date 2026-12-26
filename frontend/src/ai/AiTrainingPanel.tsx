import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Activity,
  AlertTriangle,
  BarChart3,
  BrainCircuit,
  GitBranch,
  Pause,
  Play,
  RotateCcw,
  Save,
  Square,
  Trash2,
} from 'lucide-react';
import {
  CartesianGrid,
  Line,
  LineChart,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from 'recharts';
import { Alert, Badge, Button, Card, ConfirmDialog, EmptyState, Input, Modal, ProgressBar, Spinner, Toggle, cn } from '../components/ui';
import {
  RUN_STATUS_LABELS,
  aiApi,
  isActiveRunStatus,
  runStatusTone,
  type AiDatasetSummary,
  type AiRun,
  type AiTrainingConfig,
} from '../services/ai';
import { errorMessage, formatDate } from '../services/format';
import { formatDuration, formatMetric, formatPercentMetric } from './shared';

interface AiTrainingPanelProps {
  projectId: string;
  canUse: boolean;
  selectedRunId: string | null;
  onSelectRun: (runId: string | null) => void;
  onOpenNetwork?: (runId: string) => void;
  onModelsChanged?: () => void;
  compact?: boolean;
}

interface TrainingForm {
  datasetId: string;
  target: string;
  features: string[];
  task: 'classification' | 'regression';
  hidden: string;
  activation: 'relu' | 'tanh' | 'sigmoid';
  optimizer: 'adam' | 'sgd';
  lr: string;
  epochs: string;
  batchSize: string;
  seed: string;
  normalize: boolean;
}

const DEFAULT_FORM: TrainingForm = {
  datasetId: '',
  target: '',
  features: [],
  task: 'classification',
  hidden: '8',
  activation: 'relu',
  optimizer: 'adam',
  lr: '0.01',
  epochs: '200',
  batchSize: '16',
  seed: '42',
  normalize: true,
};

function parseHiddenLayers(value: string): number[] | null {
  const parts = value
    .split(/[,;\s]+/)
    .map((part) => part.trim())
    .filter(Boolean);
  if (parts.length === 0) return [];
  if (parts.length > 4) return null;
  const layers: number[] = [];
  for (const part of parts) {
    if (!/^\d+$/.test(part)) return null;
    const number = Number(part);
    if (number < 1 || number > 128) return null;
    layers.push(number);
  }
  return layers;
}

function downsample<T>(items: T[], limit: number): T[] {
  if (items.length <= limit) return items;
  const result: T[] = [];
  const step = (items.length - 1) / (limit - 1);
  for (let i = 0; i < limit; i += 1) result.push(items[Math.round(i * step)]);
  return result;
}

function MetricTile({ label, value, hint, tone = 'default' }: { label: string; value: string; hint?: string; tone?: 'default' | 'success' | 'warning' | 'danger' }) {
  const color = tone === 'success' ? 'text-success' : tone === 'warning' ? 'text-warning' : tone === 'danger' ? 'text-danger' : 'text-text';
  return (
    <div className="rounded-xl border border-border/70 bg-surface/60 px-2.5 py-2">
      <p className="text-[10px] font-semibold uppercase tracking-wider text-muted">{label}</p>
      <p className={cn('mt-0.5 font-mono text-base font-semibold', color)}>{value}</p>
      {hint && <p className="mt-0.5 truncate text-[10px] text-muted">{hint}</p>}
    </div>
  );
}

function ChartTooltip({
  active,
  payload,
  label,
  unit,
}: {
  active?: boolean;
  payload?: Array<{ value?: number | string; dataKey?: string | number; color?: string; name?: string }>;
  label?: string | number;
  unit: string;
}) {
  if (!active || !payload || !payload.length) return null;
  return (
    <div className="rounded-xl border border-border bg-card/95 px-2.5 py-2 text-[11px] shadow-pop backdrop-blur">
      <p className="mb-1 font-medium text-muted">époque {label}</p>
      {payload.map((entry) => {
        const numeric = typeof entry.value === 'number' ? entry.value : Number(entry.value);
        return (
          <div key={String(entry.dataKey)} className="flex items-center justify-between gap-4 py-0.5">
            <span className="flex items-center gap-1.5 text-muted">
              <span className="h-2 w-2 rounded-full" style={{ background: entry.color }} />
              {entry.name ?? String(entry.dataKey)}
            </span>
            <span className="font-mono font-semibold text-text">{Number.isFinite(numeric) ? numeric.toFixed(4) : '—'}{unit}</span>
          </div>
        );
      })}
    </div>
  );
}

export function AiTrainingPanel({ projectId, canUse, selectedRunId, onSelectRun, onOpenNetwork, onModelsChanged, compact = false }: AiTrainingPanelProps) {
  const [datasets, setDatasets] = useState<AiDatasetSummary[]>([]);
  const [datasetsLoading, setDatasetsLoading] = useState(true);
  const [runs, setRuns] = useState<AiRun[]>([]);
  const [run, setRun] = useState<AiRun | null>(null);
  const [runLoading, setRunLoading] = useState(false);
  const [form, setForm] = useState<TrainingForm>(DEFAULT_FORM);
  const [submitting, setSubmitting] = useState(false);
  const [action, setAction] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [saveOpen, setSaveOpen] = useState(false);
  const [saveName, setSaveName] = useState('');
  const [saveNotes, setSaveNotes] = useState('');
  const [saving, setSaving] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<AiRun | null>(null);
  const [deleting, setDeleting] = useState(false);
  const lastStatusRef = useRef<string | null>(null);

  const loadRuns = useCallback(async () => {
    try {
      const response = await aiApi.listRuns(projectId, 30);
      setRuns(Array.isArray(response.runs) ? response.runs : []);
    } catch {
      // silencieux : la liste se rafraîchit au prochain événement
    }
  }, [projectId]);

  const loadDatasets = useCallback(async () => {
    setDatasetsLoading(true);
    try {
      const response = await aiApi.listDatasets(projectId);
      setDatasets(Array.isArray(response.datasets) ? response.datasets : []);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setDatasetsLoading(false);
    }
  }, [projectId]);

  // Réinitialisation au changement de projet.
  useEffect(() => {
    setForm(DEFAULT_FORM);
    setRun(null);
    setRuns([]);
    setError(null);
    setNotice(null);
    lastStatusRef.current = null;
    void loadDatasets();
    void loadRuns();
  }, [projectId, loadDatasets, loadRuns]);

  // Sélection par défaut du premier dataset.
  useEffect(() => {
    if (datasets.length === 0) {
      setForm((prev) => ({ ...prev, datasetId: '', target: '', features: [] }));
      return;
    }
    setForm((prev) => {
      if (prev.datasetId && datasets.some((d) => d.id === prev.datasetId)) return prev;
      return { ...prev, datasetId: datasets[0].id, target: '', features: [] };
    });
  }, [datasets]);

  // Configuration automatique (cible + variables d'entrée) quand le dataset ou la tâche change.
  const currentDataset = useMemo(() => datasets.find((d) => d.id === form.datasetId) ?? null, [datasets, form.datasetId]);
  const datasetIdRef = useRef('');
  useEffect(() => {
    const ds = datasets.find((d) => d.id === form.datasetId);
    if (!ds) return;
    setForm((prev) => {
      const columns = Array.isArray(ds.columns) ? ds.columns : [];
      const numeric = Array.isArray(ds.numeric_features) ? ds.numeric_features : [];
      const candidates = columns.filter((c) => c.type === 'string' || c.unique <= 20).map((c) => c.name);
      const prevColumn = columns.find((c) => c.name === prev.target);
      const targetValid = Boolean(prevColumn && (prev.task === 'regression' ? prevColumn.type === 'number' : true));
      const target = targetValid
        ? prev.target
        : prev.task === 'regression'
          ? numeric[numeric.length - 1] ?? ''
          : candidates[candidates.length - 1] ?? ds.columns[ds.columns.length - 1]?.name ?? '';
      const kept = prev.features.filter((f) => numeric.includes(f) && f !== target);
      const features = kept.length > 0 ? kept : numeric.filter((f) => f !== target);
      return { ...prev, target, features };
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [datasets, form.datasetId]);

  const changeTask = (task: 'classification' | 'regression') => {
    setForm((prev) => {
      const ds = currentDataset;
      if (!ds) return { ...prev, task };
      const columns = Array.isArray(ds.columns) ? ds.columns : [];
      const numeric = Array.isArray(ds.numeric_features) ? ds.numeric_features : [];
      const candidates = columns.filter((c) => c.type === 'string' || c.unique <= 20).map((c) => c.name);
      const column = columns.find((c) => c.name === prev.target);
      const valid = task === 'regression' ? column?.type === 'number' : Boolean(column);
      const target = valid ? prev.target : task === 'regression' ? numeric[numeric.length - 1] ?? '' : candidates[candidates.length - 1] ?? ds.columns[ds.columns.length - 1]?.name ?? '';
      const kept = prev.features.filter((f) => numeric.includes(f) && f !== target);
      return { ...prev, task, target, features: kept.length ? kept : numeric.filter((f) => f !== target) };
    });
  };

  // Suivi de l'entraînement sélectionné (interrogation tant qu'il est actif).
  useEffect(() => {
    if (!selectedRunId) {
      setRun(null);
      lastStatusRef.current = null;
      return;
    }
    let cancelled = false;
    let timer: number | undefined;
    setRunLoading(true);
    const tick = async () => {
      try {
        const data = await aiApi.getRun(projectId, selectedRunId);
        if (cancelled) return;
        setRun(data);
        setRunLoading(false);
        const previous = lastStatusRef.current;
        lastStatusRef.current = data.status;
        if (previous && previous !== data.status && !isActiveRunStatus(data.status)) {
          void loadRuns();
        }
        if (previous === null && !isActiveRunStatus(data.status)) void loadRuns();
        if (isActiveRunStatus(data.status)) {
          timer = window.setTimeout(() => void tick(), 800);
        }
      } catch (err) {
        if (cancelled) return;
        setRunLoading(false);
        if (!isActiveRunStatus(lastStatusRef.current ?? undefined)) {
          setRun(null);
          setError(errorMessage(err));
        }
      }
    };
    void tick();
    return () => {
      cancelled = true;
      if (timer) window.clearTimeout(timer);
    };
  }, [projectId, selectedRunId, loadRuns]);

  const active = Boolean(run && isActiveRunStatus(run.status));
  const datasetRowCount = currentDataset?.row_count ?? 0;
  const validForTask = currentDataset
    ? form.task === 'regression'
      ? currentDataset.columns.some((c) => c.name === form.target && c.type === 'number')
      : currentDataset.columns.some((c) => c.name === form.target)
    : false;
  const numericOptions = currentDataset ? currentDataset.numeric_features.filter((name) => name !== form.target) : [];
  const targetOptions = currentDataset
    ? currentDataset.columns.filter((c) => (form.task === 'regression' ? c.type === 'number' : true)).map((c) => c.name)
    : [];
  const canStart = canUse && Boolean(currentDataset) && validForTask && form.features.length > 0 && !active && !submitting;

  const startTraining = async () => {
    if (!canUse) {
      setError("Votre compte n'a pas la permission de lancer un entraînement (ai.use).");
      return;
    }
    setError(null);
    setNotice(null);
    const hiddenLayers = parseHiddenLayers(form.hidden);
    if (hiddenLayers === null) {
      setError('Couches cachées invalides : 0 à 4 couches, chaque valeur entre 1 et 128 (ex. 8 ou 16,8).');
      return;
    }
    if (!form.datasetId) {
      setError('Sélectionnez un dataset.');
      return;
    }
    if (!form.target) {
      setError('Sélectionnez la colonne cible.');
      return;
    }
    if (form.features.length === 0) {
      setError("Sélectionnez au moins une variable d'entrée numérique.");
      return;
    }
    const lr = Number(form.lr);
    const epochs = Number(form.epochs);
    const batchSize = Number(form.batchSize);
    const seed = Number(form.seed);
    if (!Number.isFinite(lr) || lr <= 0 || lr > 1) {
      setError("Le taux d'apprentissage doit être compris entre 0 et 1 (ex. 0.01).");
      return;
    }
    if (!Number.isInteger(epochs) || epochs < 1) {
      setError('Le nombre d\'époques doit être un entier positif.');
      return;
    }
    if (!Number.isInteger(batchSize) || batchSize < 1) {
      setError('La taille des lots doit être un entier positif.');
      return;
    }
    if (!Number.isInteger(seed) || seed < 0) {
      setError('La graine doit être un entier positif ou nul.');
      return;
    }
    const config: AiTrainingConfig = {
      dataset: form.datasetId,
      target: form.target,
      features: form.features,
      task: form.task,
      hidden_layers: hiddenLayers,
      activation: form.activation,
      optimizer: form.optimizer,
      lr,
      epochs,
      batch_size: batchSize,
      seed,
      normalize: form.normalize,
    };
    setSubmitting(true);
    try {
      const created = await aiApi.startTraining(projectId, config);
      lastStatusRef.current = created.status;
      setRun(created);
      onSelectRun(created.id);
      await loadRuns();
      setNotice("Entraînement démarré en arrière-plan. Vous pouvez continuer à éditer du code ou lancer un script (2 tâches simultanées maximum).");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setSubmitting(false);
    }
  };

  const runAction = async (name: 'pause' | 'resume' | 'stop' | 'reset') => {
    if (!run || action) return;
    setAction(name);
    setError(null);
    setNotice(null);
    try {
      if (name === 'pause') setRun(await aiApi.pauseRun(projectId, run.id));
      else if (name === 'resume') setRun(await aiApi.resumeRun(projectId, run.id));
      else if (name === 'stop') setRun(await aiApi.stopRun(projectId, run.id));
      else {
        const next = await aiApi.resetRun(projectId, run.id);
        lastStatusRef.current = next.status;
        setRun(next);
        onSelectRun(next.id);
        setNotice('Réinitialisation : un nouvel entraînement est reparti de zéro avec la même configuration.');
      }
      await loadRuns();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setAction(null);
    }
  };

  const openSaveModal = () => {
    if (!run) return;
    setSaveName(`${run.dataset_name || 'modele'}-${run.task}`);
    setSaveNotes('');
    setSaveOpen(true);
  };

  const confirmSave = async () => {
    if (!run || saving) return;
    setSaving(true);
    setError(null);
    try {
      const saved = await aiApi.saveModel(projectId, { run_id: run.id, name: saveName.trim(), notes: saveNotes.trim() });
      setSaveOpen(false);
      setNotice(`Modèle enregistré : ${saved.name} v${saved.version_number} (${saved.params_count} paramètres). Retrouvez-le dans l'onglet Modèles.`);
      onModelsChanged?.();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setSaving(false);
    }
  };

  const confirmDelete = async () => {
    if (!deleteTarget || deleting) return;
    setDeleting(true);
    setError(null);
    try {
      await aiApi.deleteRun(projectId, deleteTarget.id);
      if (selectedRunId === deleteTarget.id) onSelectRun(null);
      setDeleteTarget(null);
      await loadRuns();
    } catch (err) {
      setError(errorMessage(err));
      setDeleteTarget(null);
    } finally {
      setDeleting(false);
    }
  };

  const chartData = useMemo(() => {
    const history = run?.history ?? [];
    return downsample(
      history.map((point) => ({
        epoch: point.epoch,
        loss: point.loss,
        val_loss: point.val_loss,
        accuracy: point.accuracy === null || point.accuracy === undefined ? null : point.accuracy * 100,
        val_accuracy: point.val_accuracy === null || point.val_accuracy === undefined ? null : point.val_accuracy * 100,
      })),
      220,
    );
  }, [run?.history]);

  const isClassification = (run?.task ?? form.task) === 'classification';
  const progress = run && run.total_epochs > 0 ? (run.epoch / run.total_epochs) * 100 : 0;
  const metrics = run?.metrics ?? {};
  const lossFirst = run?.history?.[0]?.loss ?? null;
  const lossLast = run?.history?.[run.history.length - 1]?.loss ?? null;
  const gridCols = compact ? 'grid-cols-2' : 'grid-cols-2 lg:grid-cols-3';

  return (
    <div className="space-y-3">
      {error && <Alert tone="danger" title="Entraînement">{error}</Alert>}
      {notice && <Alert tone="success">{notice}</Alert>}
      {!canUse && (
        <Alert tone="warning" title="Lecture seule">
          Votre compte peut consulter les entraînements, mais pas en lancer (permission <code className="font-mono">ai.use</code> requise).
        </Alert>
      )}

      {/* ------------------------------------------------------------ Configuration */}
      <Card title="Configuration de l'entraînement" icon={<BrainCircuit size={15} />} subtitle="Perceptron multicouche (MLP) NumPy — CPU, limites de la machine respectées">
        {datasetsLoading ? (
          <div className="flex items-center gap-2 text-xs text-muted"><Spinner size={13} /> Chargement des datasets…</div>
        ) : datasets.length === 0 ? (
          <EmptyState
            compact
            icon={<GitBranch size={18} />}
            title="Aucun dataset dans ce projet"
            description="Importez un fichier CSV, JSON ou TXT dans l'onglet Données (par exemple data/xor.csv du projet NOVA), puis revenez ici pour entraîner un réseau de neurones."
          />
        ) : (
          <div className="space-y-3">
            <div className="grid gap-3 sm:grid-cols-2">
              <div>
                <label className="label" htmlFor="ai-train-dataset">Dataset</label>
                <select
                  id="ai-train-dataset"
                  className="input input-sm"
                  value={form.datasetId}
                  disabled={active}
                  onChange={(event) => {
                    const nextId = event.target.value;
                    setForm((prev) => ({ ...prev, datasetId: nextId, target: '', features: [] }));
                  }}
                >
                  {datasets.map((ds) => (
                    <option key={ds.id} value={ds.id}>
                      {ds.name} ({ds.row_count} lignes × {ds.column_count} colonnes)
                    </option>
                  ))}
                </select>
                {currentDataset && (
                  <p className="mt-1 text-[10.5px] text-muted">
                    {currentDataset.row_count} lignes · {currentDataset.numeric_features.length} variable(s) numérique(s) · {(currentDataset.issues ?? []).length > 0 ? `${(currentDataset.issues ?? []).length} remarque(s) de qualité` : 'données valides'}
                    {(currentDataset.issues ?? []).some((issue) => issue.level === 'error') && <span className="text-danger"> · erreurs à corriger dans Données</span>}
                  </p>
                )}
              </div>
              <div>
                <label className="label" htmlFor="ai-train-task">Tâche</label>
                <select id="ai-train-task" className="input input-sm" value={form.task} disabled={active} onChange={(event) => changeTask(event.target.value as 'classification' | 'regression')}>
                  <option value="classification">Classification (catégories : sigmoïde / softmax)</option>
                  <option value="regression">Régression (valeur numérique : sortie linéaire)</option>
                </select>
              </div>
              <div>
                <label className="label" htmlFor="ai-train-target">Colonne cible (ce que le modèle apprend)</label>
                <select
                  id="ai-train-target"
                  className="input input-sm"
                  value={targetOptions.includes(form.target) ? form.target : ''}
                  disabled={active || targetOptions.length === 0}
                  onChange={(event) => {
                    const target = event.target.value;
                    setForm((prev) => ({
                      ...prev,
                      target,
                      features: prev.features.filter((f) => f !== target && numericOptions.includes(f)),
                    }));
                  }}
                >
                  {targetOptions.length === 0 && <option value="">Aucune colonne compatible</option>}
                  {targetOptions.map((name) => {
                    const column = currentDataset?.columns.find((c) => c.name === name);
                    return (
                      <option key={name} value={name}>
                        {name} ({column?.type ?? '?'}{column && column.unique <= 20 ? `, ${column.unique} valeurs` : ''})
                      </option>
                    );
                  })}
                </select>
                {form.task === 'regression' && targetOptions.length === 0 && <p className="mt-1 text-[10.5px] text-danger">La régression exige une colonne cible numérique.</p>}
              </div>
              <div>
                <label className="label" htmlFor="ai-train-hidden">Couches cachées (neurones)</label>
                <input
                  id="ai-train-hidden"
                  className="input input-sm font-mono"
                  value={form.hidden}
                  disabled={active}
                  placeholder="8 ou 16,8"
                  onChange={(event) => setForm((prev) => ({ ...prev, hidden: event.target.value }))}
                />
                <p className="mt-1 text-[10.5px] text-muted">0 à 4 couches, 1 à 128 neurones par couche (ex. 8, 16,8, 32,16,8).</p>
              </div>
            </div>

            <div>
              <span className="label">Variables d'entrée (colonnes numériques)</span>
              {numericOptions.length === 0 ? (
                <p className="rounded-lg border border-warning/30 bg-warning/10 px-2.5 py-2 text-[11px] text-muted">
                  Aucune variable numérique disponible en dehors de la cible. Ajoutez des colonnes numériques dans le dataset.
                </p>
              ) : (
                <div className="flex flex-wrap gap-1.5">
                  {numericOptions.map((name) => {
                    const checked = form.features.includes(name);
                    return (
                      <button
                        key={name}
                        type="button"
                        disabled={active}
                        onClick={() =>
                          setForm((prev) => ({
                            ...prev,
                            features: checked ? prev.features.filter((f) => f !== name) : [...prev.features, name],
                          }))
                        }
                        className={cn(
                          'rounded-lg border px-2 py-1 font-mono text-[11px] transition-colors disabled:cursor-not-allowed disabled:opacity-60',
                          checked ? 'border-primary/60 bg-primary/20 text-text' : 'border-border/70 bg-surface/60 text-muted hover:border-primary/40 hover:text-text',
                        )}
                        aria-pressed={checked}
                      >
                        {checked ? '✓ ' : '+ '}
                        {name}
                      </button>
                    );
                  })}
                </div>
              )}
            </div>

            <div className={cn('grid gap-3', gridCols)}>
              <div>
                <label className="label" htmlFor="ai-train-activation">Activation des couches cachées</label>
                <select id="ai-train-activation" className="input input-sm" value={form.activation} disabled={active} onChange={(event) => setForm((prev) => ({ ...prev, activation: event.target.value as TrainingForm['activation'] }))}>
                  <option value="relu">ReLU (recommandé)</option>
                  <option value="tanh">tanh</option>
                  <option value="sigmoid">Sigmoïde</option>
                </select>
              </div>
              <div>
                <label className="label" htmlFor="ai-train-optimizer">Optimiseur</label>
                <select id="ai-train-optimizer" className="input input-sm" value={form.optimizer} disabled={active} onChange={(event) => setForm((prev) => ({ ...prev, optimizer: event.target.value as TrainingForm['optimizer'] }))}>
                  <option value="adam">Adam (recommandé)</option>
                  <option value="sgd">SGD (descente de gradient simple)</option>
                </select>
              </div>
              <div>
                <label className="label" htmlFor="ai-train-lr">Taux d'apprentissage (lr)</label>
                <input id="ai-train-lr" className="input input-sm font-mono" type="number" step="0.001" min="0.00001" max="1" value={form.lr} disabled={active} onChange={(event) => setForm((prev) => ({ ...prev, lr: event.target.value }))} />
              </div>
              <div>
                <label className="label" htmlFor="ai-train-epochs">Époques</label>
                <input id="ai-train-epochs" className="input input-sm font-mono" type="number" step="1" min="1" value={form.epochs} disabled={active} onChange={(event) => setForm((prev) => ({ ...prev, epochs: event.target.value }))} />
              </div>
              <div>
                <label className="label" htmlFor="ai-train-batch">Taille des lots (batch)</label>
                <input id="ai-train-batch" className="input input-sm font-mono" type="number" step="1" min="1" value={form.batchSize} disabled={active} onChange={(event) => setForm((prev) => ({ ...prev, batchSize: event.target.value }))} />
              </div>
              <div>
                <label className="label" htmlFor="ai-train-seed">Graine aléatoire (seed)</label>
                <input id="ai-train-seed" className="input input-sm font-mono" type="number" step="1" min="0" value={form.seed} disabled={active} onChange={(event) => setForm((prev) => ({ ...prev, seed: event.target.value }))} />
              </div>
            </div>

            <Toggle
              checked={form.normalize}
              onChange={(value) => !active && setForm((prev) => ({ ...prev, normalize: value }))}
              label="Normaliser les entrées (moyenne 0, écart-type 1)"
              description="Calculée sur le jeu d'entraînement uniquement, puis appliquée à la validation, au test et aux modèles enregistrés."
              disabled={active}
            />

            <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-3">
              <p className="text-[11px] text-muted">
                {currentDataset
                  ? `${form.features.length} variable(s) → [${parseHiddenLayers(form.hidden)?.join(', ') ?? '?'}] → sortie ${form.task === 'classification' ? (currentDataset.columns.find((c) => c.name === form.target)?.unique === 2 ? '1 (sigmoïde)' : 'softmax') : '1 (linéaire)'}`
                  : 'Sélectionnez un dataset'}
                {datasetRowCount > 0 ? ` · ${datasetRowCount} lignes` : ''}
              </p>
              <Button variant="primary" icon={<Play size={14} />} loading={submitting} disabled={!canStart} onClick={() => void startTraining()}>
                Démarrer l'entraînement
              </Button>
            </div>
            {run && active && (
              <p className="text-[11px] text-warning">Un entraînement est en cours pour ce projet. Arrêtez-le ou attendez sa fin pour en lancer un autre (2 tâches simultanées maximum avec les scripts).</p>
            )}
          </div>
        )}
      </Card>

      {/* ------------------------------------------------------------ Entraînement sélectionné */}
      {runLoading && !run && selectedRunId && (
        <div className="card flex items-center gap-2 p-4 text-xs text-muted"><Spinner size={14} /> Chargement de l'entraînement…</div>
      )}

      {!selectedRunId && !run && (
        <Card title="Suivi de l'entraînement" icon={<Activity size={15} />}>
          <EmptyState
            compact
            icon={<BarChart3 size={18} />}
            title="Aucun entraînement sélectionné"
            description="Configurez un dataset puis démarrez un entraînement : époque, perte, exactitude, durée et graphiques s'afficheront ici en temps réel. Vous pouvez aussi rouvrir un entraînement passé ci-dessous."
          />
        </Card>
      )}

      {run && (
        <Card
          title={
            <span className="flex flex-wrap items-center gap-2">
              Entraînement <span className="font-mono text-[11px] font-normal text-muted">{run.id}</span>
              <Badge tone={runStatusTone(run.status)} dot pulse={active}>{RUN_STATUS_LABELS[run.status] ?? run.status}</Badge>
            </span>
          }
          icon={<Activity size={15} />}
          subtitle={`${run.dataset_name} · ${run.task === 'regression' ? 'régression' : 'classification'} · cible « ${run.config.target} » · ${formatDate(run.created_at)}`}
          actions={
            <div className="flex flex-wrap items-center gap-1.5">
              {canUse && run.status === 'running' && (
                <Button size="sm" variant="secondary" icon={<Pause size={13} />} loading={action === 'pause'} disabled={Boolean(action)} onClick={() => void runAction('pause')}>
                  Pause
                </Button>
              )}
              {canUse && run.status === 'paused' && (
                <Button size="sm" variant="success" icon={<Play size={13} />} loading={action === 'resume'} disabled={Boolean(action)} onClick={() => void runAction('resume')}>
                  Reprendre
                </Button>
              )}
              {canUse && active && run.status !== 'stopping' && (
                <Button size="sm" variant="danger" icon={<Square size={12} />} loading={action === 'stop'} disabled={Boolean(action)} onClick={() => void runAction('stop')}>
                  Arrêter
                </Button>
              )}
              {canUse && !active && (
                <Button size="sm" variant="secondary" icon={<RotateCcw size={13} />} loading={action === 'reset'} disabled={Boolean(action)} onClick={() => void runAction('reset')} title="Repartir de zéro avec la même configuration (nouvel entraînement)">
                  Réinitialiser
                </Button>
              )}
              {canUse && run.has_weights && !active && (
                <Button size="sm" variant="primary" icon={<Save size={13} />} onClick={openSaveModal}>
                  Enregistrer le modèle
                </Button>
              )}
              {onOpenNetwork && run.has_weights && (
                <Button size="sm" variant="ghost" icon={<BrainCircuit size={13} />} onClick={() => onOpenNetwork(run.id)}>
                  Réseau
                </Button>
              )}
            </div>
          }
        >
          <div className="space-y-3">
            <div>
              <div className="mb-1.5 flex flex-wrap items-center justify-between gap-2 text-xs">
                <span className="font-medium text-text">
                  Époque <span className="font-mono">{run.epoch}</span> / <span className="font-mono">{run.total_epochs}</span>
                </span>
                <span className="flex items-center gap-3 text-[11px] text-muted">
                  <span>Durée : <span className="font-mono text-text">{formatDuration(run.duration_seconds)}</span></span>
                  {run.best_epoch !== null && run.best_val_loss !== null && <span>Meilleure validation : époque {run.best_epoch} (loss {formatMetric(run.best_val_loss, 4)})</span>}
                </span>
              </div>
              <ProgressBar value={progress} tone={run.status === 'completed' ? 'success' : run.status === 'error' ? 'danger' : run.status === 'paused' ? 'warning' : 'primary'} height="h-2.5" />
              <p className="mt-1 text-right font-mono text-[10.5px] text-muted">{progress.toFixed(1)} %</p>
            </div>

            {run.error && <Alert tone="danger" title="Entraînement en échec">{run.error}</Alert>}
            {run.status === 'interrupted' && <Alert tone="warning" title="Entraînement interrompu">Le service NOVA a redémarré pendant cet entraînement. Relancez-le avec « Réinitialiser ».</Alert>}
            {(run.warnings ?? []).length > 0 && (
              <Alert tone="warning" title="Remarques sur les données">
                <ul className="list-disc space-y-0.5 pl-4 text-xs">
                  {(run.warnings ?? []).map((warning, index) => (
                    <li key={index}>{warning}</li>
                  ))}
                </ul>
              </Alert>
            )}

            <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
              <MetricTile label="Perte (entraînement)" value={formatMetric(run.latest?.loss, 4)} hint={lossFirst !== null && lossLast !== null ? `début ${formatMetric(lossFirst, 3)} → maintenant ${formatMetric(lossLast, 3)}` : undefined} />
              <MetricTile label="Perte (validation)" value={formatMetric(run.latest?.val_loss, 4)} hint={run.split_counts ? `${run.split_counts.train} entraînement · ${run.split_counts.val} validation · ${run.split_counts.test} test` : undefined} />
              {run.task === 'classification' ? (
                <>
                  <MetricTile label="Exactitude (entraînement)" value={formatPercentMetric(run.latest?.accuracy)} hint={run.classes ? `classes : ${run.classes.join(', ')}` : undefined} />
                  <MetricTile label="Exactitude (validation)" value={formatPercentMetric(run.latest?.val_accuracy)} hint={run.classes ? `${run.classes.length} classe(s)` : undefined} />
                </>
              ) : (
                <>
                  <MetricTile label="MSE (test, fin)" value={formatMetric(metrics.test_mse, 4)} hint={metrics.test_r2 !== undefined && metrics.test_r2 !== null ? `R² = ${formatMetric(metrics.test_r2, 3)}` : 'disponible à la fin'} />
                  <MetricTile label="MAE (test, fin)" value={formatMetric(metrics.test_mae, 4)} hint="unité d'origine de la cible" />
                </>
              )}
            </div>

            {!active && Object.keys(metrics).length > 0 && (
              <div className="grid grid-cols-2 gap-2 rounded-xl border border-border/70 bg-surface/40 p-2.5 text-[11px] sm:grid-cols-4">
                <div>
                  <p className="text-[10px] uppercase tracking-wider text-muted">Perte test</p>
                  <p className="font-mono text-text">{formatMetric(metrics.test_loss, 4)}</p>
                </div>
                {run.task === 'classification' ? (
                  <div>
                    <p className="text-[10px] uppercase tracking-wider text-muted">Exactitude test</p>
                    <p className="font-mono text-text">{formatPercentMetric(metrics.test_accuracy)}</p>
                  </div>
                ) : (
                  <div>
                    <p className="text-[10px] uppercase tracking-wider text-muted">R² (test)</p>
                    <p className="font-mono text-text">{formatMetric(metrics.test_r2, 4)}</p>
                  </div>
                )}
                <div>
                  <p className="text-[10px] uppercase tracking-wider text-muted">Paramètres</p>
                  <p className="font-mono text-text">{String(metrics.params_count ?? (run.sizes.reduce((acc, size, index) => (index === 0 ? acc : acc + run.sizes[index - 1] * size + size), 0)))}</p>
                </div>
                <div>
                  <p className="text-[10px] uppercase tracking-wider text-muted">Époques terminées</p>
                  <p className="font-mono text-text">{String(metrics.epochs_completed ?? run.epoch)} / {run.total_epochs}</p>
                </div>
              </div>
            )}

            {/* Graphiques */}
            {run.history.length > 0 && (
              <div className={cn('grid gap-3', compact ? 'grid-cols-1' : 'grid-cols-1 xl:grid-cols-2')}>
                <div className="rounded-xl border border-border/70 bg-surface/40 p-2.5">
                  <p className="mb-1 text-[11px] font-semibold text-text">Perte (loss) au fil des époques</p>
                  <div className="h-[190px] w-full">
                    <ResponsiveContainer width="100%" height="100%">
                      <LineChart data={chartData} margin={{ top: 6, right: 10, left: -8, bottom: 0 }}>
                        <CartesianGrid strokeDasharray="3 3" stroke="rgb(var(--c-border) / 0.6)" vertical={false} />
                        <XAxis dataKey="epoch" tick={{ fontSize: 10, fill: 'rgb(var(--c-muted))' }} axisLine={false} tickLine={false} minTickGap={28} />
                        <YAxis tick={{ fontSize: 10, fill: 'rgb(var(--c-muted))' }} axisLine={false} tickLine={false} width={52} tickFormatter={(value: number) => (Math.abs(value) >= 100 ? value.toExponential(1) : value.toFixed(2))} />
                        <Tooltip content={<ChartTooltip unit="" />} />
                        <Line type="monotone" dataKey="loss" name="Entraînement" stroke="rgb(var(--c-primary))" strokeWidth={2} dot={false} isAnimationActive={false} connectNulls />
                        <Line type="monotone" dataKey="val_loss" name="Validation" stroke="rgb(var(--c-warning))" strokeWidth={2} strokeDasharray="4 3" dot={false} isAnimationActive={false} connectNulls />
                      </LineChart>
                    </ResponsiveContainer>
                  </div>
                  <div className="mt-1 flex flex-wrap items-center gap-3 px-1 text-[10.5px] text-muted">
                    <span className="flex items-center gap-1.5"><span className="h-2 w-2 rounded-full bg-primary" /> Entraînement</span>
                    <span className="flex items-center gap-1.5"><span className="h-2 w-2 rounded-full bg-warning" /> Validation</span>
                    {run.history.length > chartData.length && <span className="ml-auto">affichage lissé : {chartData.length} points sur {run.history.length}</span>}
                  </div>
                </div>
                {run.task === 'classification' ? (
                  <div className="rounded-xl border border-border/70 bg-surface/40 p-2.5">
                    <p className="mb-1 text-[11px] font-semibold text-text">Exactitude (accuracy) au fil des époques</p>
                    <div className="h-[190px] w-full">
                      <ResponsiveContainer width="100%" height="100%">
                        <LineChart data={chartData} margin={{ top: 6, right: 10, left: -8, bottom: 0 }}>
                          <CartesianGrid strokeDasharray="3 3" stroke="rgb(var(--c-border) / 0.6)" vertical={false} />
                          <XAxis dataKey="epoch" tick={{ fontSize: 10, fill: 'rgb(var(--c-muted))' }} axisLine={false} tickLine={false} minTickGap={28} />
                          <YAxis domain={[0, 100]} tick={{ fontSize: 10, fill: 'rgb(var(--c-muted))' }} axisLine={false} tickLine={false} width={52} tickFormatter={(value: number) => `${value}%`} />
                          <Tooltip content={<ChartTooltip unit=" %" />} />
                          <Line type="monotone" dataKey="accuracy" name="Entraînement" stroke="rgb(var(--c-success))" strokeWidth={2} dot={false} isAnimationActive={false} connectNulls />
                          <Line type="monotone" dataKey="val_accuracy" name="Validation" stroke="rgb(var(--c-secondary))" strokeWidth={2} strokeDasharray="4 3" dot={false} isAnimationActive={false} connectNulls />
                        </LineChart>
                      </ResponsiveContainer>
                    </div>
                    <div className="mt-1 flex flex-wrap items-center gap-3 px-1 text-[10.5px] text-muted">
                      <span className="flex items-center gap-1.5"><span className="h-2 w-2 rounded-full bg-success" /> Entraînement</span>
                      <span className="flex items-center gap-1.5"><span className="h-2 w-2 rounded-full bg-secondary" /> Validation</span>
                    </div>
                  </div>
                ) : (
                  <div className="rounded-xl border border-border/70 bg-surface/40 p-3 text-[11.5px] leading-relaxed text-muted">
                    <p className="mb-1 text-[11px] font-semibold text-text">Régression : l'exactitude ne s'applique pas</p>
                    <p>
                      Pour prédire une valeur continue, on surveille la perte MSE (entraînement et validation) et, à la fin, le MSE, le MAE et le R² sur le jeu de test.
                      Le R² vaut 1 pour une prédiction parfaite et 0 pour une prédiction égale à la moyenne.
                    </p>
                    <p className="mt-2">Architecture : {run.sizes.join(' → ')} ({run.hidden_activation} → {run.output_activation}).</p>
                  </div>
                )}
              </div>
            )}
          </div>
        </Card>
      )}

      {/* ------------------------------------------------------------ Historique des entraînements */}
      <Card
        title="Entraînements du projet"
        icon={<BarChart3 size={15} />}
        subtitle="Résultats conservés dans results/runs (métadonnées JSON et poids NPZ)"
        actions={
          <Button size="sm" variant="ghost" onClick={() => void loadRuns()} title="Actualiser la liste">
            Actualiser
          </Button>
        }
        padded={false}
      >
        {runs.length === 0 ? (
          <EmptyState compact icon={<Activity size={18} />} title="Aucun entraînement" description="Les entraînements lancés depuis cet écran apparaissent ici avec leurs métriques." />
        ) : (
          <div className="max-h-[320px] overflow-auto">
            <table className="table-pro">
              <thead>
                <tr>
                  <th>Entraînement</th>
                  <th>État</th>
                  <th>Résultat</th>
                  <th className="text-right">Actions</th>
                </tr>
              </thead>
              <tbody>
                {runs.map((item) => {
                  const itemMetrics = item.metrics ?? {};
                  const selectedItem = item.id === selectedRunId;
                  const itemActive = isActiveRunStatus(item.status);
                  return (
                    <tr key={item.id} className={cn(selectedItem && 'bg-primary/10')}>
                      <td>
                        <button type="button" className="text-left" onClick={() => onSelectRun(item.id)}>
                          <p className="font-medium text-text hover:text-primary">{item.dataset_name} · {item.task === 'regression' ? 'régression' : 'classification'}</p>
                          <p className="font-mono text-[10px] text-muted">
                            {item.id} · {formatDate(item.created_at)}
                          </p>
                          <p className="text-[10px] text-muted">
                            {item.total_epochs} époques · cible « {item.config.target} » · {item.sizes.join('→')}
                          </p>
                        </button>
                      </td>
                      <td>
                        <Badge tone={runStatusTone(item.status)} dot pulse={itemActive}>{RUN_STATUS_LABELS[item.status] ?? item.status}</Badge>
                      </td>
                      <td className="font-mono text-[11px]">
                        {item.task === 'classification' ? (
                          itemMetrics.test_accuracy !== undefined && itemMetrics.test_accuracy !== null ? (
                            <>
                              <span className="text-text">{formatPercentMetric(itemMetrics.test_accuracy)}</span>
                              <span className="block text-[10px] text-muted">test · loss {formatMetric(itemMetrics.test_loss, 3)}</span>
                            </>
                          ) : (
                            <span className="text-muted">{item.epoch}/{item.total_epochs} époques</span>
                          )
                        ) : itemMetrics.test_mse !== undefined && itemMetrics.test_mse !== null ? (
                          <>
                            <span className="text-text">MSE {formatMetric(itemMetrics.test_mse, 3)}</span>
                            <span className="block text-[10px] text-muted">R² {formatMetric(itemMetrics.test_r2, 3)}</span>
                          </>
                        ) : (
                          <span className="text-muted">{item.epoch}/{item.total_epochs} époques</span>
                        )}
                      </td>
                      <td className="text-right">
                        <div className="flex items-center justify-end gap-1">
                          <Button size="sm" variant="ghost" onClick={() => onSelectRun(item.id)} className="px-2 py-1 text-[11px]">
                            Ouvrir
                          </Button>
                          {canUse && !itemActive && (
                            <button type="button" className="btn-icon h-7 w-7 text-muted hover:text-danger" title="Supprimer cet entraînement" aria-label="Supprimer" onClick={() => setDeleteTarget(item)}>
                              <Trash2 size={13} />
                            </button>
                          )}
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </Card>

      {/* ------------------------------------------------------------ Modale d'enregistrement du modèle */}
      <Modal
        open={saveOpen}
        onClose={saving ? () => undefined : () => setSaveOpen(false)}
        title="Enregistrer le modèle"
        subtitle="Les poids (NPZ) et la configuration (JSON) sont copiés dans la bibliothèque du projet."
        icon={<Save size={17} />}
        size="sm"
        footer={
          <>
            <Button variant="secondary" disabled={saving} onClick={() => setSaveOpen(false)}>Annuler</Button>
            <Button variant="primary" loading={saving} disabled={!saveName.trim()} onClick={() => void confirmSave()}>Enregistrer</Button>
          </>
        }
      >
        <div className="space-y-3">
          <Input label="Nom du modèle" id="ai-save-model-name" value={saveName} onChange={(event) => setSaveName(event.target.value)} placeholder="ex. XOR Maison" />
          <div>
            <label className="label" htmlFor="ai-save-model-notes">Notes (optionnel)</label>
            <textarea id="ai-save-model-notes" className="input min-h-[80px] text-xs" value={saveNotes} onChange={(event) => setSaveNotes(event.target.value)} placeholder="Conditions de l'expérience, remarques…" maxLength={500} />
          </div>
          <p className="text-[11px] text-muted">Une version est créée automatiquement (v1, v2, …) : les anciennes versions restent disponibles pour comparaison.</p>
        </div>
      </Modal>

      <ConfirmDialog
        open={Boolean(deleteTarget)}
        title="Supprimer cet entraînement ?"
        message={deleteTarget ? `L'entraînement ${deleteTarget.id} et ses poids seront supprimés définitivement. Les modèles déjà enregistrés ne sont pas affectés.` : ''}
        confirmLabel="Supprimer"
        tone="danger"
        loading={deleting}
        onConfirm={() => void confirmDelete()}
        onCancel={() => setDeleteTarget(null)}
      />
    </div>
  );
}
