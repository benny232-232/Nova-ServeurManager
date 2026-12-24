import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  Database,
  FileSpreadsheet,
  Pencil,
  Plus,
  RefreshCw,
  Trash2,
  Upload,
} from 'lucide-react';
import { Alert, Badge, Button, Card, ConfirmDialog, EmptyState, Input, Modal, Spinner, Tabs, cn } from '../components/ui';
import { aiApi, type AiDatasetRowsPage, type AiDatasetSummary } from '../services/ai';
import { errorMessage, formatBytes, formatDate } from '../services/format';
import { formatPercentMetric } from './shared';

interface AiDatasetsPanelProps {
  projectId: string;
  canUse: boolean;
  onChanged?: () => void;
}

const PAGE_SIZE = 20;
type SplitView = 'all' | 'train' | 'val' | 'test';

interface SplitForm {
  train: string;
  val: string;
  test: string;
  seed: string;
}

function splitFormFrom(dataset: AiDatasetSummary): SplitForm {
  const pct = (value: number) => String(Math.round(value * 1000) / 10);
  return { train: pct(dataset.split.train), val: pct(dataset.split.val), test: pct(dataset.split.test), seed: String(dataset.split.seed) };
}

function parseSplitForm(form: SplitForm): { split?: { train: number; val: number; test: number; seed: number }; error?: string } {
  const train = Number(form.train.replace(',', '.'));
  const val = Number(form.val.replace(',', '.'));
  const test = Number(form.test.replace(',', '.'));
  const seed = Number(form.seed);
  if (![train, val, test].every((value) => Number.isFinite(value))) return { error: 'Les ratios doivent être des nombres (en %).' };
  if (train < 0 || val < 0 || test < 0) return { error: 'Les ratios ne peuvent pas être négatifs.' };
  if (train + val + test <= 0) return { error: 'La somme des ratios doit être positive.' };
  if (train < 10) return { error: "Le jeu d'entraînement doit représenter au moins 10 %." };
  if (!Number.isInteger(seed) || seed < 0) return { error: 'La graine doit être un entier positif ou nul.' };
  return { split: { train: Math.round((train / 100) * 10000) / 10000, val: Math.round((val / 100) * 10000) / 10000, test: Math.round((test / 100) * 10000) / 10000, seed } };
}

function displayCell(value: string | number | null | undefined): string {
  if (value === null || value === undefined || value === '') return '—';
  if (typeof value === 'number') return Number.isInteger(value) ? String(value) : String(Math.round(value * 1e6) / 1e6);
  return value;
}

export function AiDatasetsPanel({ projectId, canUse, onChanged }: AiDatasetsPanelProps) {
  const [datasets, setDatasets] = useState<AiDatasetSummary[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const selectedIdRef = useRef<string | null>(null);
  const [selected, setSelected] = useState<AiDatasetSummary | null>(null);
  const [splitView, setSplitView] = useState<SplitView>('all');
  const [offset, setOffset] = useState(0);
  const [page, setPage] = useState<AiDatasetRowsPage | null>(null);
  const [rowsLoading, setRowsLoading] = useState(false);
  const [rowsError, setRowsError] = useState<string | null>(null);
  const [refreshKey, setRefreshKey] = useState(0);

  // Import
  const [importOpen, setImportOpen] = useState(false);
  const [importFile, setImportFile] = useState<File | null>(null);
  const [importName, setImportName] = useState('');
  const [importDescription, setImportDescription] = useState('');
  const [importing, setImporting] = useState(false);
  const [importError, setImportError] = useState<string | null>(null);
  const [fileInputKey, setFileInputKey] = useState(0);

  // Création manuelle
  const [createOpen, setCreateOpen] = useState(false);
  const [createName, setCreateName] = useState('');
  const [createDescription, setCreateDescription] = useState('');
  const [createColumns, setCreateColumns] = useState('x1, x2, y');
  const [createRows, setCreateRows] = useState('0, 0, 0\n0, 1, 1\n1, 0, 1\n1, 1, 0');
  const [createForm, setCreateForm] = useState<SplitForm>({ train: '70', val: '15', test: '15', seed: '42' });
  const [creating, setCreating] = useState(false);
  const [createError, setCreateError] = useState<string | null>(null);

  // Métadonnées (nom, description)
  const [metaOpen, setMetaOpen] = useState(false);
  const [metaName, setMetaName] = useState('');
  const [metaDescription, setMetaDescription] = useState('');
  const [metaSaving, setMetaSaving] = useState(false);
  const [metaError, setMetaError] = useState<string | null>(null);

  // Séparation entraînement / validation / test
  const [splitForm, setSplitForm] = useState<SplitForm>({ train: '70', val: '15', test: '15', seed: '42' });
  const [splitSaving, setSplitSaving] = useState(false);
  const [splitError, setSplitError] = useState<string | null>(null);

  // Éditeur de ligne (ajout ou modification)
  const [rowEditor, setRowEditor] = useState<{ index: number | null; values: string[] } | null>(null);
  const [rowSaving, setRowSaving] = useState(false);
  const [rowError, setRowError] = useState<string | null>(null);

  const [deleteDatasetTarget, setDeleteDatasetTarget] = useState<AiDatasetSummary | null>(null);
  const [deleteRowIndex, setDeleteRowIndex] = useState<number | null>(null);
  const [deleting, setDeleting] = useState(false);

  const notifyChanged = useCallback(() => {
    onChanged?.();
  }, [onChanged]);

  const loadDatasets = useCallback(
    async (preferId?: string) => {
      setLoading(true);
      try {
        const response = await aiApi.listDatasets(projectId);
        setDatasets(response.datasets);
        const current = selectedIdRef.current;
        const nextId =
          preferId && response.datasets.some((item) => item.id === preferId)
            ? preferId
            : current && response.datasets.some((item) => item.id === current)
              ? current
              : response.datasets[0]?.id ?? null;
        if (nextId !== selectedIdRef.current) {
          selectedIdRef.current = nextId;
          setSelectedId(nextId);
          setOffset(0);
          setSplitView('all');
          setPage(null);
          if (!nextId) setSelected(null);
        }
        setError(null);
      } catch (err) {
        setError(errorMessage(err));
      } finally {
        setLoading(false);
      }
    },
    [projectId],
  );

  // Changement de projet : réinitialisation complète.
  useEffect(() => {
    selectedIdRef.current = null;
    setSelectedId(null);
    setSelected(null);
    setDatasets([]);
    setPage(null);
    setOffset(0);
    setSplitView('all');
    setNotice(null);
    setRowsError(null);
    setSplitError(null);
    void loadDatasets();
  }, [projectId, loadDatasets]);

  // Chargement de la page de lignes + résumé à jour du dataset sélectionné.
  useEffect(() => {
    if (!selectedId) {
      setPage(null);
      setRowsLoading(false);
      return;
    }
    let cancelled = false;
    setRowsLoading(true);
    aiApi
      .datasetRows(projectId, selectedId, { split: splitView, offset, limit: PAGE_SIZE })
      .then((response) => {
        if (cancelled) return;
        if (response.rows.length === 0 && offset > 0 && response.total > 0) {
          setOffset(Math.max(0, Math.floor((response.total - 1) / PAGE_SIZE) * PAGE_SIZE));
          return;
        }
        setPage(response);
        setSelected(response.dataset);
        setRowsError(null);
      })
      .catch((err) => {
        if (cancelled) return;
        setRowsError(errorMessage(err));
      })
      .finally(() => {
        if (!cancelled) setRowsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [projectId, selectedId, splitView, offset, refreshKey]);

  // Formulaire de séparation synchronisé avec le dataset sélectionné.
  useEffect(() => {
    if (selected) {
      setSplitForm(splitFormFrom(selected));
      setSplitError(null);
    }
  }, [selected?.id, selected?.split.train, selected?.split.val, selected?.split.test, selected?.split.seed]);

  const refreshAll = useCallback(
    async (preferId?: string) => {
      setRefreshKey((value) => value + 1);
      await loadDatasets(preferId);
      notifyChanged();
    },
    [loadDatasets, notifyChanged],
  );

  const selectDataset = (id: string) => {
    if (id === selectedId) return;
    selectedIdRef.current = id;
    setSelectedId(id);
    setSelected(null);
    setPage(null);
    setSplitView('all');
    setOffset(0);
    setRowsError(null);
    setSplitError(null);
    setNotice(null);
  };

  /* ---------------------------------------------------------------- Import */
  const openImport = () => {
    setImportFile(null);
    setImportName('');
    setImportDescription('');
    setImportError(null);
    setFileInputKey((value) => value + 1);
    setImportOpen(true);
  };

  const submitImport = async () => {
    if (!importFile) {
      setImportError('Choisissez un fichier CSV, JSON ou TXT à importer.');
      return;
    }
    setImporting(true);
    setImportError(null);
    try {
      const created = await aiApi.importDataset(projectId, importFile, importName.trim() || undefined, importDescription.trim() || undefined);
      setImportOpen(false);
      setNotice(`Dataset importé : ${created.name} (${created.row_count} lignes × ${created.column_count} colonnes).`);
      setSplitView('all');
      setOffset(0);
      await refreshAll(created.id);
    } catch (err) {
      setImportError(errorMessage(err));
    } finally {
      setImporting(false);
    }
  };

  /* ---------------------------------------------------------------- Création manuelle */
  const openCreate = () => {
    setCreateName('');
    setCreateDescription('');
    setCreateColumns('x1, x2, y');
    setCreateRows('0, 0, 0\n0, 1, 1\n1, 0, 1\n1, 1, 0');
    setCreateForm({ train: '70', val: '15', test: '15', seed: '42' });
    setCreateError(null);
    setCreateOpen(true);
  };

  const submitCreate = async () => {
    setCreateError(null);
    const name = createName.trim();
    if (!name) {
      setCreateError('Donnez un nom au dataset.');
      return;
    }
    const columns = createColumns
      .split(',')
      .map((column) => column.trim())
      .filter(Boolean);
    if (columns.length < 2) {
      setCreateError('Indiquez au moins deux colonnes séparées par des virgules (ex. x1, x2, y).');
      return;
    }
    if (new Set(columns.map((column) => column.toLowerCase())).size !== columns.length) {
      setCreateError('Les noms de colonnes doivent être uniques.');
      return;
    }
    const lines = createRows
      .split(/\r?\n/)
      .map((line) => line.trim())
      .filter(Boolean);
    if (lines.length === 0) {
      setCreateError('Ajoutez au moins une ligne de données.');
      return;
    }
    const rows: Array<Array<string | number>> = [];
    for (let index = 0; index < lines.length; index += 1) {
      const line = lines[index];
      const separator = line.includes(';') && !line.includes(',') ? ';' : ',';
      const tokens = line.split(separator).map((token) => token.trim());
      if (tokens.length !== columns.length) {
        setCreateError(`Ligne ${index + 1} : ${tokens.length} valeur(s) trouvée(s) pour ${columns.length} colonne(s).`);
        return;
      }
      rows.push(
        tokens.map((token) => {
          if (token === '') return '';
          if (/^[+-]?(\d+([.,]\d*)?|[.,]\d+)([eE][+-]?\d+)?$/.test(token)) {
            const numeric = Number(token.replace(',', '.'));
            if (Number.isFinite(numeric)) return numeric;
          }
          return token;
        }),
      );
    }
    const parsedSplit = parseSplitForm(createForm);
    if (parsedSplit.error) {
      setCreateError(parsedSplit.error);
      return;
    }
    setCreating(true);
    try {
      const created = await aiApi.createDataset(projectId, {
        name,
        description: createDescription.trim(),
        columns,
        rows,
        split: parsedSplit.split,
      });
      setCreateOpen(false);
      setNotice(`Dataset créé : ${created.name} (${created.row_count} lignes × ${created.column_count} colonnes).`);
      setSplitView('all');
      setOffset(0);
      await refreshAll(created.id);
    } catch (err) {
      setCreateError(errorMessage(err));
    } finally {
      setCreating(false);
    }
  };

  /* ---------------------------------------------------------------- Métadonnées */
  const openMeta = () => {
    if (!selected) return;
    setMetaName(selected.name);
    setMetaDescription(selected.description);
    setMetaError(null);
    setMetaOpen(true);
  };

  const submitMeta = async () => {
    if (!selected) return;
    if (!metaName.trim()) {
      setMetaError('Le nom ne peut pas être vide.');
      return;
    }
    setMetaSaving(true);
    setMetaError(null);
    try {
      const updated = await aiApi.updateDataset(projectId, selected.id, { name: metaName.trim(), description: metaDescription.trim() });
      setMetaOpen(false);
      setNotice(`Dataset renommé : ${updated.name}.`);
      await refreshAll(updated.id);
    } catch (err) {
      setMetaError(errorMessage(err));
    } finally {
      setMetaSaving(false);
    }
  };

  /* ---------------------------------------------------------------- Séparation */
  const applySplit = async () => {
    if (!selected) return;
    const parsed = parseSplitForm(splitForm);
    if (parsed.error || !parsed.split) {
      setSplitError(parsed.error ?? 'Répartition invalide.');
      return;
    }
    setSplitSaving(true);
    setSplitError(null);
    try {
      const updated = await aiApi.updateDataset(projectId, selected.id, { split: parsed.split });
      setSplitView('all');
      setOffset(0);
      setNotice(`Séparation mise à jour : ${updated.split_counts.train} entraînement, ${updated.split_counts.val} validation, ${updated.split_counts.test} test.`);
      await refreshAll(selected.id);
    } catch (err) {
      setSplitError(errorMessage(err));
    } finally {
      setSplitSaving(false);
    }
  };

  const resetSplit = () => {
    if (!selected) return;
    setSplitForm({ train: '70', val: '15', test: '15', seed: String(selected.split.seed) });
    setSplitError(null);
  };

  /* ---------------------------------------------------------------- Lignes */
  const openAddRow = () => {
    if (!selected) return;
    setRowEditor({ index: null, values: selected.columns.map(() => '') });
    setRowError(null);
  };

  const openEditRow = (index: number, values: Array<string | number | null>) => {
    setRowEditor({ index, values: values.map((value) => (value === null || value === undefined ? '' : String(value))) });
    setRowError(null);
  };

  const submitRow = async () => {
    if (!rowEditor || !selected) return;
    const raw = rowEditor.values.map((value) => (value.trim() === '' ? null : value.trim()));
    if (raw.some((value) => value !== null)) {
      setRowSaving(true);
      setRowError(null);
      try {
        if (rowEditor.index === null) {
          await aiApi.addDatasetRows(projectId, selected.id, raw);
          setNotice('Ligne ajoutée.');
          setRowEditor(null);
          // Aller à la dernière page pour voir la nouvelle ligne.
          const nextTotal = selected.row_count + 1;
          const lastOffset = Math.max(0, Math.floor((nextTotal - 1) / PAGE_SIZE) * PAGE_SIZE);
          if (splitView !== 'all') {
            setSplitView('all');
            setOffset(lastOffset);
          } else {
            setOffset(lastOffset);
          }
          await refreshAll(selected.id);
        } else {
          await aiApi.updateDatasetRow(projectId, selected.id, rowEditor.index, raw);
          setNotice(`Ligne ${rowEditor.index + 1} mise à jour.`);
          setRowEditor(null);
          await refreshAll(selected.id);
        }
      } catch (err) {
        setRowError(errorMessage(err));
      } finally {
        setRowSaving(false);
      }
    } else {
      setRowError('Renseignez au moins une valeur.');
    }
  };

  const confirmDeleteRow = async () => {
    if (deleteRowIndex === null || !selected || deleting) return;
    setDeleting(true);
    try {
      await aiApi.deleteDatasetRow(projectId, selected.id, deleteRowIndex);
      setDeleteRowIndex(null);
      setNotice(`Ligne ${deleteRowIndex + 1} supprimée.`);
      await refreshAll(selected.id);
    } catch (err) {
      setDeleteRowIndex(null);
      setRowsError(errorMessage(err));
    } finally {
      setDeleting(false);
    }
  };

  const confirmDeleteDataset = async () => {
    if (!deleteDatasetTarget || deleting) return;
    setDeleting(true);
    try {
      await aiApi.deleteDataset(projectId, deleteDatasetTarget.id);
      const removedName = deleteDatasetTarget.name;
      setDeleteDatasetTarget(null);
      const remaining = datasets.filter((item) => item.id !== deleteDatasetTarget.id);
      const nextId = remaining[0]?.id ?? null;
      selectedIdRef.current = nextId;
      setSelectedId(nextId);
      setSelected(null);
      setPage(null);
      setSplitView('all');
      setOffset(0);
      setNotice(`Dataset supprimé : ${removedName}.`);
      await refreshAll(nextId ?? undefined);
    } catch (err) {
      setDeleteDatasetTarget(null);
      setError(errorMessage(err));
    } finally {
      setDeleting(false);
    }
  };

  const splitTabs = useMemo(() => {
    const counts = selected?.split_counts ?? { train: 0, val: 0, test: 0 };
    return [
      { id: 'all', label: 'Toutes', count: selected?.row_count ?? 0 },
      { id: 'train', label: 'Entraînement', count: counts.train },
      { id: 'val', label: 'Validation', count: counts.val },
      { id: 'test', label: 'Test', count: counts.test },
    ];
  }, [selected]);

  const totalPages = page ? Math.max(1, Math.ceil(page.total / PAGE_SIZE)) : 1;
  const currentPage = page ? Math.floor(page.offset / PAGE_SIZE) + 1 : 1;
  const rangeStart = page && page.total > 0 ? page.offset + 1 : 0;
  const rangeEnd = page ? Math.min(page.offset + PAGE_SIZE, page.total) : 0;
  const emptySplit = selected ? selected.split_counts.train === 0 || selected.split_counts.val === 0 || selected.split_counts.test === 0 : false;

  return (
    <div className="space-y-3">
      {error && <Alert tone="danger" title="Datasets">{error}</Alert>}
      {notice && <Alert tone="success">{notice}</Alert>}
      {!canUse && (
        <Alert tone="warning" title="Lecture seule">
          Votre compte peut consulter les datasets, mais pas les importer, les créer ou les modifier (permission <code className="font-mono">ai.use</code> requise).
        </Alert>
      )}

      <div className="grid gap-3 lg:grid-cols-[270px_minmax(0,1fr)]">
        {/* ------------------------------------------------------------ Liste */}
        <Card
          title="Datasets"
          icon={<Database size={15} />}
          subtitle={`${datasets.length} dataset(s) · dossier data/ du projet`}
          padded={false}
        >
          <div className="space-y-2 p-2.5">
            <div className="flex gap-1.5">
              <Button size="sm" variant="primary" icon={<Upload size={13} />} disabled={!canUse} onClick={openImport} className="flex-1">
                Importer
              </Button>
              <Button size="sm" variant="secondary" icon={<Plus size={13} />} disabled={!canUse} onClick={openCreate} className="flex-1">
                Créer
              </Button>
              <Button size="sm" variant="ghost" icon={<RefreshCw size={13} />} onClick={() => void loadDatasets()} title="Actualiser la liste" aria-label="Actualiser la liste" className="px-2" />
            </div>
            <p className="px-1 text-[10.5px] leading-relaxed text-muted">Formats acceptés : CSV (séparé par virgules, points-virgules ou tabulations), JSON (liste d'objets ou {`{ "columns", "rows" }`}) et TXT (une valeur par colonne).</p>
            {loading && datasets.length === 0 ? (
              <div className="flex items-center gap-2 px-1 py-4 text-xs text-muted"><Spinner size={13} /> Chargement…</div>
            ) : datasets.length === 0 ? (
              <EmptyState compact icon={<FileSpreadsheet size={18} />} title="Aucun dataset" description="Importez un fichier ou créez un dataset manuellement (par exemple le XOR du projet NOVA)." />
            ) : (
              <div className="max-h-[420px] space-y-1 overflow-auto pr-0.5">
                {datasets.map((dataset) => {
                  const active = dataset.id === selectedId;
                  const errors = dataset.issues.filter((issue) => issue.level === 'error').length;
                  const warnings = dataset.issues.length - errors;
                  return (
                    <button
                      key={dataset.id}
                      type="button"
                      onClick={() => selectDataset(dataset.id)}
                      className={cn(
                        'w-full rounded-xl border px-2.5 py-2 text-left transition-colors',
                        active ? 'border-primary/50 bg-primary/10' : 'border-border/60 bg-surface/40 hover:border-primary/30 hover:bg-card',
                      )}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="truncate text-xs font-semibold text-text">{dataset.name}</span>
                        <span className="shrink-0 font-mono text-[10px] text-muted">{dataset.row_count}×{dataset.column_count}</span>
                      </div>
                      <div className="mt-1 flex flex-wrap items-center gap-1">
                        <span className="rounded-md bg-input px-1.5 py-0.5 font-mono text-[9.5px] text-muted">train {dataset.split_counts.train}</span>
                        <span className="rounded-md bg-input px-1.5 py-0.5 font-mono text-[9.5px] text-muted">val {dataset.split_counts.val}</span>
                        <span className="rounded-md bg-input px-1.5 py-0.5 font-mono text-[9.5px] text-muted">test {dataset.split_counts.test}</span>
                        {errors > 0 ? (
                          <Badge tone="danger">{errors} erreur{errors > 1 ? 's' : ''}</Badge>
                        ) : warnings > 0 ? (
                          <Badge tone="warning">{warnings} remarque{warnings > 1 ? 's' : ''}</Badge>
                        ) : (
                          <Badge tone="success">valide</Badge>
                        )}
                      </div>
                      <p className="mt-1 text-[10px] text-muted">Mis à jour {formatDate(dataset.updated_at)}</p>
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        </Card>

        {/* ------------------------------------------------------------ Détail */}
        <div className="min-w-0 space-y-3">
          {!selected && !loading && selectedId && !rowsError && (
            <Card>
              <div className="flex items-center gap-2 py-6 text-xs text-muted"><Spinner size={14} /> Chargement du dataset…</div>
            </Card>
          )}
          {!selectedId && !loading && (
            <Card>
              <EmptyState
                icon={<FileSpreadsheet size={20} />}
                title="Sélectionnez ou créez un dataset"
                description="Un dataset contient les exemples d'entraînement : des colonnes numériques (variables d'entrée) et une colonne cible (catégorie ou valeur à prédire). Il est stocké dans data/*.dataset.json."
              />
            </Card>
          )}

          {selected && (
            <>
              <Card
                title={
                  <span className="flex flex-wrap items-center gap-2">
                    {selected.name}
                    {selected.valid ? <Badge tone="success" dot>Valide</Badge> : <Badge tone="danger" dot>À corriger</Badge>}
                  </span>
                }
                icon={<FileSpreadsheet size={15} />}
                subtitle={
                  <>
                    {selected.description || 'Aucune description'}
                    <span className="mt-0.5 block text-[10.5px] text-muted">
                      id <span className="font-mono">{selected.id}</span> · source {selected.source} · {formatBytes(selected.size_bytes)} · créé {formatDate(selected.created_at)} · modifié {formatDate(selected.updated_at)}
                    </span>
                  </>
                }
                actions={
                  canUse ? (
                    <>
                      <Button size="sm" variant="secondary" icon={<Pencil size={13} />} onClick={openMeta}>Renommer</Button>
                      <Button size="sm" variant="danger" icon={<Trash2 size={13} />} onClick={() => setDeleteDatasetTarget(selected)}>Supprimer</Button>
                    </>
                  ) : undefined
                }
              >
                <div className="space-y-3">
                  <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-6">
                    {[
                      { label: 'Lignes', value: String(selected.row_count) },
                      { label: 'Colonnes', value: String(selected.column_count) },
                      { label: 'Features numériques', value: String(selected.numeric_features.length) },
                      { label: 'Valeurs manquantes', value: String(selected.missing_total), tone: selected.missing_total > 0 ? 'text-warning' : '' },
                      { label: 'Doublons', value: String(selected.duplicates), tone: selected.duplicates > 0 ? 'text-warning' : '' },
                      { label: 'Taille', value: formatBytes(selected.size_bytes) },
                    ].map((tile) => (
                      <div key={tile.label} className="rounded-xl border border-border/70 bg-surface/50 px-2.5 py-2">
                        <p className="text-[10px] font-semibold uppercase tracking-wider text-muted">{tile.label}</p>
                        <p className={cn('mt-0.5 font-mono text-sm font-semibold text-text', tile.tone)}>{tile.value}</p>
                      </div>
                    ))}
                  </div>

                  {/* Vérification des données */}
                  {selected.issues.length > 0 ? (
                    <Alert tone={selected.issues.some((issue) => issue.level === 'error') ? 'danger' : 'warning'} title={`Vérification des données : ${selected.issues.length} remarque(s)`}>
                      <ul className="max-h-[150px] space-y-1 overflow-auto text-xs">
                        {selected.issues.map((issue, index) => (
                          <li key={index} className="flex items-start gap-1.5">
                            {issue.level === 'error' ? <AlertTriangle size={12} className="mt-0.5 shrink-0 text-danger" /> : <AlertTriangle size={12} className="mt-0.5 shrink-0 text-warning" />}
                            <span>
                              {issue.column && <span className="mr-1 rounded bg-input px-1 py-0.5 font-mono text-[10px] text-text">{issue.column}</span>}
                              {issue.message}
                            </span>
                          </li>
                        ))}
                      </ul>
                    </Alert>
                  ) : (
                    <div className="flex items-center gap-2 rounded-xl border border-success/30 bg-success/10 px-3 py-2 text-xs text-text">
                      <CheckCircle2 size={14} className="text-success" /> Aucun problème détecté : valeurs manquantes, doublons et types sont cohérents.
                    </div>
                  )}

                  {/* Séparation entraînement / validation / test */}
                  <div className="rounded-xl border border-border/70 bg-surface/40 p-3">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div>
                        <p className="text-xs font-semibold text-text">Séparation entraînement / validation / test</p>
                        <p className="text-[10.5px] text-muted">La répartition est déterministe (même graine = mêmes lignes). Les ratios sont normalisés à 100 %.</p>
                      </div>
                      <div className="flex flex-wrap items-center gap-1.5 text-[10.5px]">
                        <Badge tone="info">Entraînement {selected.split_counts.train} ({formatPercentMetric(selected.split_counts.train / Math.max(1, selected.row_count), 0)})</Badge>
                        <Badge tone="warning">Validation {selected.split_counts.val} ({formatPercentMetric(selected.split_counts.val / Math.max(1, selected.row_count), 0)})</Badge>
                        <Badge tone="muted">Test {selected.split_counts.test} ({formatPercentMetric(selected.split_counts.test / Math.max(1, selected.row_count), 0)})</Badge>
                      </div>
                    </div>
                    {emptySplit && (
                      <p className="mt-2 rounded-lg border border-warning/30 bg-warning/10 px-2.5 py-1.5 text-[11px] text-text">
                        Un des jeux (entraînement, validation ou test) est vide avec cette répartition. Le dataset peut être utilisé, mais augmentez le nombre de lignes ou ajustez les ratios pour une évaluation complète.
                      </p>
                    )}
                    <div className="mt-2.5 grid grid-cols-2 gap-2 sm:grid-cols-5">
                      <div>
                        <label className="label" htmlFor="ai-split-train">Entraînement (%)</label>
                        <input id="ai-split-train" className="input input-sm font-mono" type="number" min="10" max="100" step="1" value={splitForm.train} disabled={!canUse || splitSaving} onChange={(event) => setSplitForm((prev) => ({ ...prev, train: event.target.value }))} />
                      </div>
                      <div>
                        <label className="label" htmlFor="ai-split-val">Validation (%)</label>
                        <input id="ai-split-val" className="input input-sm font-mono" type="number" min="0" max="100" step="1" value={splitForm.val} disabled={!canUse || splitSaving} onChange={(event) => setSplitForm((prev) => ({ ...prev, val: event.target.value }))} />
                      </div>
                      <div>
                        <label className="label" htmlFor="ai-split-test">Test (%)</label>
                        <input id="ai-split-test" className="input input-sm font-mono" type="number" min="0" max="100" step="1" value={splitForm.test} disabled={!canUse || splitSaving} onChange={(event) => setSplitForm((prev) => ({ ...prev, test: event.target.value }))} />
                      </div>
                      <div>
                        <label className="label" htmlFor="ai-split-seed">Graine</label>
                        <input id="ai-split-seed" className="input input-sm font-mono" type="number" min="0" step="1" value={splitForm.seed} disabled={!canUse || splitSaving} onChange={(event) => setSplitForm((prev) => ({ ...prev, seed: event.target.value }))} />
                      </div>
                      <div className="flex items-end gap-1.5">
                        <Button size="sm" variant="primary" loading={splitSaving} disabled={!canUse} onClick={() => void applySplit()} className="flex-1">Appliquer</Button>
                        <Button size="sm" variant="ghost" disabled={!canUse || splitSaving} onClick={resetSplit} title="Revenir à 70 / 15 / 15">70/15/15</Button>
                      </div>
                    </div>
                    {splitError && <p className="mt-2 text-xs text-danger">{splitError}</p>}
                  </div>

                  {/* Colonnes */}
                  <div>
                    <p className="mb-1.5 text-xs font-semibold text-text">Colonnes et caractéristiques</p>
                    <div className="max-h-[220px] overflow-auto rounded-xl border border-border/70">
                      <table className="table-pro text-xs">
                        <thead>
                          <tr>
                            <th>Colonne</th>
                            <th>Type</th>
                            <th>Manquantes</th>
                            <th>Uniques</th>
                            <th>Statistiques / échantillons</th>
                          </tr>
                        </thead>
                        <tbody>
                          {selected.columns.map((column) => (
                            <tr key={column.name}>
                              <td className="font-mono font-medium text-text">
                                {column.name}
                                {selected.target_candidates.includes(column.name) && <span className="ml-1.5 rounded bg-primary/15 px-1 py-0.5 text-[9px] font-semibold text-primary">cible possible</span>}
                              </td>
                              <td>
                                <Badge tone={column.type === 'number' ? 'info' : 'muted'}>{column.type === 'number' ? 'nombre' : 'texte'}</Badge>
                                {column.mixed && <span className="ml-1 text-[10px] text-warning">mixte</span>}
                              </td>
                              <td className={cn('font-mono', column.missing > 0 ? 'text-warning' : 'text-muted')}>{column.missing}</td>
                              <td className="font-mono text-muted">{column.unique}</td>
                              <td className="text-[11px] text-muted">
                                {column.type === 'number' && column.min !== undefined && column.max !== undefined ? (
                                  <span className="font-mono">
                                    min {displayCell(column.min)} · max {displayCell(column.max)} · moy. {column.mean !== undefined ? displayCell(Math.round(column.mean * 1e4) / 1e4) : '—'}
                                  </span>
                                ) : (
                                  <span className="line-clamp-2">{[...new Set(column.samples.map((sample) => displayCell(sample)))].slice(0, 5).join(' · ')}</span>
                                )}
                              </td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  </div>
                </div>
              </Card>

              {/* Lignes */}
              <Card
                title="Lignes du dataset"
                icon={<Database size={15} />}
                subtitle="Modification, ajout et suppression ligne par ligne — chaque opération est enregistrée dans les événements du projet"
                actions={
                  canUse ? (
                    <Button size="sm" variant="primary" icon={<Plus size={13} />} onClick={openAddRow} disabled={rowsLoading}>
                      Ajouter une ligne
                    </Button>
                  ) : undefined
                }
                padded={false}
              >
                <div className="space-y-2 p-3">
                  <Tabs
                    tabs={splitTabs}
                    active={splitView}
                    onChange={(id) => {
                      setSplitView(id as SplitView);
                      setOffset(0);
                    }}
                  />
                  {rowsError && (
                    <Alert tone="danger" title="Lignes">
                      {rowsError}
                    </Alert>
                  )}
                  {rowsLoading && !page ? (
                    <div className="flex items-center gap-2 py-6 text-xs text-muted"><Spinner size={14} /> Chargement des lignes…</div>
                  ) : page && page.rows.length === 0 ? (
                    <EmptyState compact icon={<Database size={18} />} title="Aucune ligne dans cette vue" description={splitView === 'all' ? 'Ajoutez une première ligne avec le bouton « Ajouter une ligne ».' : 'Ce jeu est vide avec la répartition actuelle. Ajustez les ratios ou ajoutez des lignes.'} />
                  ) : page ? (
                    <>
                      <div className={cn('overflow-auto rounded-xl border border-border/70 transition-opacity', rowsLoading && 'opacity-60')}>
                        <table className="table-pro text-xs">
                          <thead>
                            <tr>
                              <th className="w-12">#</th>
                              {page.dataset.columns.map((column) => (
                                <th key={column.name} className="font-mono normal-case tracking-normal">{column.name}</th>
                              ))}
                              <th className="w-20 text-right">Actions</th>
                            </tr>
                          </thead>
                          <tbody>
                            {page.rows.map((row) => (
                              <tr key={row.index}>
                                <td className="font-mono text-muted">{row.index + 1}</td>
                                {row.values.map((value, columnIndex) => (
                                  <td key={columnIndex} className={cn('font-mono', value === null || value === '' ? 'text-warning' : 'text-text')}>
                                    {value === null || value === '' ? 'manquant' : displayCell(value)}
                                  </td>
                                ))}
                                <td className="text-right">
                                  {canUse && (
                                    <div className="flex items-center justify-end gap-0.5">
                                      <button type="button" className="btn-icon h-7 w-7" title={`Modifier la ligne ${row.index + 1}`} aria-label="Modifier la ligne" onClick={() => openEditRow(row.index, row.values)}>
                                        <Pencil size={12} />
                                      </button>
                                      <button type="button" className="btn-icon h-7 w-7 hover:text-danger" title={`Supprimer la ligne ${row.index + 1}`} aria-label="Supprimer la ligne" onClick={() => setDeleteRowIndex(row.index)}>
                                        <Trash2 size={12} />
                                      </button>
                                    </div>
                                  )}
                                </td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                      <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-muted">
                        <span>
                          Lignes {rangeStart}–{rangeEnd} sur {page.total} · page {currentPage}/{totalPages}
                        </span>
                        <div className="flex items-center gap-1.5">
                          <Button size="sm" variant="secondary" icon={<ChevronLeft size={13} />} disabled={offset === 0 || rowsLoading} onClick={() => setOffset(Math.max(0, offset - PAGE_SIZE))}>
                            Précédent
                          </Button>
                          <Button size="sm" variant="secondary" disabled={offset + PAGE_SIZE >= page.total || rowsLoading} onClick={() => setOffset(offset + PAGE_SIZE)}>
                            Suivant <ChevronRight size={13} />
                          </Button>
                        </div>
                      </div>
                    </>
                  ) : null}
                </div>
              </Card>
            </>
          )}
        </div>
      </div>

      {/* ------------------------------------------------------------ Modale d'import */}
      <Modal
        open={importOpen}
        onClose={importing ? () => undefined : () => setImportOpen(false)}
        title="Importer un dataset"
        subtitle="Le fichier est converti et stocké dans data/<id>.dataset.json — il n'est pas exécuté."
        icon={<Upload size={17} />}
        size="md"
        footer={
          <>
            <Button variant="secondary" disabled={importing} onClick={() => setImportOpen(false)}>Annuler</Button>
            <Button variant="primary" loading={importing} icon={<Upload size={14} />} onClick={() => void submitImport()}>Importer</Button>
          </>
        }
      >
        <div className="space-y-3">
          {importError && <Alert tone="danger" title="Import impossible">{importError}</Alert>}
          <div>
            <label className="label" htmlFor="ai-dataset-file">Fichier (.csv, .tsv, .json, .jsonl, .txt — max 8 Mo)</label>
            <input
              key={fileInputKey}
              id="ai-dataset-file"
              type="file"
              accept=".csv,.tsv,.txt,.json,.jsonl,text/csv,application/json,text/plain"
              className="sr-only"
              onChange={(event) => {
                const file = event.target.files?.[0] ?? null;
                setImportFile(file);
                setImportError(null);
                if (file && !importName.trim()) setImportName(file.name.replace(/\.[^.]+$/, ''));
              }}
            />
            <label htmlFor="ai-dataset-file" className="flex cursor-pointer flex-col items-center justify-center gap-1.5 rounded-xl border border-dashed border-border bg-surface/50 px-4 py-5 text-center transition-colors hover:border-primary/50 hover:bg-primary/5">
              <FileSpreadsheet size={22} className="text-primary" />
              {importFile ? (
                <>
                  <span className="text-xs font-semibold text-text">{importFile.name}</span>
                  <span className="text-[11px] text-muted">{formatBytes(importFile.size)} · cliquer pour changer de fichier</span>
                </>
              ) : (
                <>
                  <span className="text-xs font-medium text-text">Cliquez pour choisir un fichier</span>
                  <span className="text-[11px] text-muted">CSV avec en-tête sur la première ligne · JSON : liste d'objets ou tableau · TXT : une valeur par colonne</span>
                </>
              )}
            </label>
          </div>
          <Input label="Nom du dataset (optionnel)" id="ai-import-name" value={importName} onChange={(event) => setImportName(event.target.value)} placeholder="Par défaut : nom du fichier" maxLength={80} />
          <div>
            <label className="label" htmlFor="ai-import-desc">Description (optionnel)</label>
            <textarea id="ai-import-desc" className="input min-h-[70px] text-xs" value={importDescription} onChange={(event) => setImportDescription(event.target.value)} placeholder="Origine, contenu, remarques…" maxLength={300} />
          </div>
          <p className="text-[11px] text-muted">Après l'import, vérifiez les types de colonnes, les valeurs manquantes et la séparation entraînement / validation / test.</p>
        </div>
      </Modal>

      {/* ------------------------------------------------------------ Modale de création */}
      <Modal
        open={createOpen}
        onClose={creating ? () => undefined : () => setCreateOpen(false)}
        title="Créer un dataset manuellement"
        subtitle="Saisissez les colonnes puis une ligne par exemple, valeurs séparées par des virgules."
        icon={<Plus size={17} />}
        size="lg"
        footer={
          <>
            <Button variant="secondary" disabled={creating} onClick={() => setCreateOpen(false)}>Annuler</Button>
            <Button variant="primary" loading={creating} icon={<Plus size={14} />} onClick={() => void submitCreate()}>Créer le dataset</Button>
          </>
        }
      >
        <div className="space-y-3">
          {createError && <Alert tone="danger" title="Création impossible">{createError}</Alert>}
          <div className="grid gap-3 sm:grid-cols-2">
            <Input label="Nom du dataset" id="ai-create-name" value={createName} onChange={(event) => setCreateName(event.target.value)} placeholder="ex. Portes logiques XOR" maxLength={80} />
            <Input label="Description (optionnel)" id="ai-create-desc" value={createDescription} onChange={(event) => setCreateDescription(event.target.value)} placeholder="ex. 4 exemples, 2 entrées, 1 sortie" maxLength={300} />
          </div>
          <Input label="Colonnes (séparées par des virgules)" id="ai-create-columns" value={createColumns} onChange={(event) => setCreateColumns(event.target.value)} placeholder="x1, x2, y" />
          <div>
            <label className="label" htmlFor="ai-create-rows">Lignes de données (une ligne par exemple)</label>
            <textarea
              id="ai-create-rows"
              className="input min-h-[150px] font-mono text-xs leading-relaxed"
              value={createRows}
              spellCheck={false}
              onChange={(event) => setCreateRows(event.target.value)}
              placeholder={'0, 0, 0\n0, 1, 1\n1, 0, 1\n1, 1, 0'}
            />
            <p className="mt-1 text-[11px] text-muted">Les nombres sont détectés automatiquement (point ou virgule décimale). Utilisez « ; » comme séparateur si vos valeurs texte contiennent des virgules. Une cellule vide devient une valeur manquante.</p>
          </div>
          <div>
            <p className="label">Séparation initiale</p>
            <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
              <div>
                <label className="mb-1 block text-[10.5px] text-muted" htmlFor="ai-create-train">Entraînement (%)</label>
                <input id="ai-create-train" className="input input-sm font-mono" type="number" min="10" max="100" value={createForm.train} onChange={(event) => setCreateForm((prev) => ({ ...prev, train: event.target.value }))} />
              </div>
              <div>
                <label className="mb-1 block text-[10.5px] text-muted" htmlFor="ai-create-val">Validation (%)</label>
                <input id="ai-create-val" className="input input-sm font-mono" type="number" min="0" max="100" value={createForm.val} onChange={(event) => setCreateForm((prev) => ({ ...prev, val: event.target.value }))} />
              </div>
              <div>
                <label className="mb-1 block text-[10.5px] text-muted" htmlFor="ai-create-test">Test (%)</label>
                <input id="ai-create-test" className="input input-sm font-mono" type="number" min="0" max="100" value={createForm.test} onChange={(event) => setCreateForm((prev) => ({ ...prev, test: event.target.value }))} />
              </div>
              <div>
                <label className="mb-1 block text-[10.5px] text-muted" htmlFor="ai-create-seed">Graine</label>
                <input id="ai-create-seed" className="input input-sm font-mono" type="number" min="0" value={createForm.seed} onChange={(event) => setCreateForm((prev) => ({ ...prev, seed: event.target.value }))} />
              </div>
            </div>
          </div>
        </div>
      </Modal>

      {/* ------------------------------------------------------------ Modale renommage */}
      <Modal
        open={metaOpen}
        onClose={metaSaving ? () => undefined : () => setMetaOpen(false)}
        title="Renommer le dataset"
        icon={<Pencil size={17} />}
        size="sm"
        footer={
          <>
            <Button variant="secondary" disabled={metaSaving} onClick={() => setMetaOpen(false)}>Annuler</Button>
            <Button variant="primary" loading={metaSaving} disabled={!metaName.trim()} onClick={() => void submitMeta()}>Enregistrer</Button>
          </>
        }
      >
        <div className="space-y-3">
          {metaError && <Alert tone="danger">{metaError}</Alert>}
          <Input label="Nom" id="ai-dataset-meta-name" value={metaName} onChange={(event) => setMetaName(event.target.value)} maxLength={80} />
          <div>
            <label className="label" htmlFor="ai-dataset-meta-desc">Description</label>
            <textarea id="ai-dataset-meta-desc" className="input min-h-[70px] text-xs" value={metaDescription} onChange={(event) => setMetaDescription(event.target.value)} maxLength={300} />
          </div>
        </div>
      </Modal>

      {/* ------------------------------------------------------------ Modale ligne */}
      <Modal
        open={Boolean(rowEditor)}
        onClose={rowSaving ? () => undefined : () => setRowEditor(null)}
        title={rowEditor?.index === null ? 'Ajouter une ligne' : `Modifier la ligne ${(rowEditor?.index ?? 0) + 1}`}
        subtitle={
          selected
            ? `Dataset « ${selected.name} » — laissez vide pour une valeur manquante. Les nombres sont convertis selon le type de la colonne.`
            : undefined
        }
        icon={<Database size={17} />}
        size="md"
        footer={
          <>
            <Button variant="secondary" disabled={rowSaving} onClick={() => setRowEditor(null)}>Annuler</Button>
            <Button variant="primary" loading={rowSaving} onClick={() => void submitRow()}>{rowEditor?.index === null ? 'Ajouter' : 'Enregistrer'}</Button>
          </>
        }
      >
        {rowEditor && selected && (
          <div className="space-y-3">
            {rowError && <Alert tone="danger">{rowError}</Alert>}
            <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
              {selected.columns.map((column, columnIndex) => (
                <div key={column.name}>
                  <label className="label" htmlFor={`ai-row-value-${columnIndex}`}>
                    {column.name} <span className="font-normal normal-case tracking-normal text-muted">({column.type === 'number' ? 'nombre' : 'texte'})</span>
                  </label>
                  <input
                    id={`ai-row-value-${columnIndex}`}
                    className="input input-sm font-mono"
                    value={rowEditor.values[columnIndex] ?? ''}
                    placeholder={column.type === 'number' ? 'ex. 0.5' : 'texte'}
                    onChange={(event) =>
                      setRowEditor((prev) => {
                        if (!prev) return prev;
                        const values = [...prev.values];
                        values[columnIndex] = event.target.value;
                        return { ...prev, values };
                      })
                    }
                  />
                </div>
              ))}
            </div>
            {selected.target_candidates.length > 0 && (
              <p className="text-[11px] text-muted">
                Colonnes cibles possibles : <span className="font-mono text-text">{selected.target_candidates.join(', ')}</span> (texte ou nombre avec peu de valeurs distinctes).
              </p>
            )}
          </div>
        )}
      </Modal>

      <ConfirmDialog
        open={Boolean(deleteDatasetTarget)}
        title="Supprimer ce dataset ?"
        message={
          deleteDatasetTarget
            ? `Le dataset « ${deleteDatasetTarget.name} » (${deleteDatasetTarget.row_count} lignes) sera supprimé définitivement. Les entraînements et modèles existants ne sont pas modifiés, mais ils ne pourront plus être réévalués sur ce dataset.`
            : ''
        }
        confirmLabel="Supprimer"
        tone="danger"
        loading={deleting}
        onConfirm={() => void confirmDeleteDataset()}
        onCancel={() => setDeleteDatasetTarget(null)}
      />

      <ConfirmDialog
        open={deleteRowIndex !== null}
        title="Supprimer cette ligne ?"
        message={deleteRowIndex !== null ? `La ligne ${deleteRowIndex + 1} sera supprimée. Les indices des lignes suivantes changent et la répartition est recalculée.` : ''}
        confirmLabel="Supprimer la ligne"
        tone="danger"
        loading={deleting}
        onConfirm={() => void confirmDeleteRow()}
        onCancel={() => setDeleteRowIndex(null)}
      />
    </div>
  );
}
