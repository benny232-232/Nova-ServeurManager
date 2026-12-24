import { api, buildQuery, downloadBlob } from './api';

/* ============================================================================
   Types — miroir des réponses de l'API /api/ai (NOVA AI Studio)
   ============================================================================ */
export interface AiStatus {
  enabled: boolean;
  python: { executable: string; version: string; numpy: string | null; ruff: string | null; host_has_numpy: boolean };
  git_available: boolean;
  default_project_id: string | null;
  projects_count: number;
  permissions: { view: boolean; use: boolean };
  role: string;
  limits: {
    max_concurrent_jobs: number;
    max_memory_mb: number;
    max_file_kb: number;
    max_upload_mb: number;
    max_dataset_rows: number;
    max_epochs: number;
    max_threads: number;
    job_timeout_seconds: number;
  };
}

export interface AiProject {
  id: string;
  name: string;
  slug: string;
  description: string;
  created_at: string | null;
  updated_at: string | null;
  created_by: string | null;
  archived: boolean;
  default: boolean;
  template: string;
  git: boolean;
  datasets_count: number;
  models_count: number;
  runs_count: number;
  python_files: number;
  size_bytes: number;
}

export interface AiProjectTemplate {
  id: string;
  name: string;
  description: string;
}

export interface AiEventItem {
  ts: string;
  type: string;
  title: string;
  detail: string;
  username: string | null;
  data: Record<string, unknown>;
}

export interface AiTreeNode {
  name: string;
  path: string;
  type: 'file' | 'dir';
  size?: number;
  modified_at?: string | null;
  editable?: boolean;
  language?: string;
  protected?: boolean;
  children?: AiTreeNode[];
}

export interface AiFileContent {
  path: string;
  content: string;
  size: number;
  modified_at: string;
  language: string;
  editable: boolean;
  sha1: string;
}

export interface AiDiagnostic {
  source: string;
  code: string;
  severity: 'error' | 'warning' | 'info' | string;
  message: string;
  line: number;
  column: number;
  end_line: number;
  end_column: number;
  fixable: boolean;
}

export interface AiDiagnosticsResponse {
  path: string;
  diagnostics: AiDiagnostic[];
  ok: boolean;
  ruff?: boolean;
}

export interface AiRevision {
  id: string;
  path: string;
  created_at: string | null;
  author: string | null;
  message: string;
  size: number;
  sha1: string;
  content?: string;
}

export interface AiRevisionDiff {
  path: string;
  from: string;
  to: string;
  diff: string;
}

export interface AiDatasetColumnStat {
  name: string;
  type: 'number' | 'string';
  missing: number;
  unique: number;
  samples: Array<string | number>;
  min?: number;
  max?: number;
  mean?: number;
  mixed?: boolean;
}

export interface AiDatasetIssue {
  level: 'error' | 'warning' | string;
  column?: string;
  message: string;
}

export interface AiDatasetSplit {
  train: number;
  val: number;
  test: number;
  seed: number;
}

export interface AiDatasetSummary {
  id: string;
  name: string;
  description: string;
  created_at: string | null;
  updated_at: string | null;
  source: string;
  row_count: number;
  column_count: number;
  columns: AiDatasetColumnStat[];
  numeric_features: string[];
  target_candidates: string[];
  duplicates: number;
  missing_total: number;
  split: AiDatasetSplit;
  split_counts: { train: number; val: number; test: number };
  issues: AiDatasetIssue[];
  valid: boolean;
  size_bytes: number;
}

export interface AiDatasetRow {
  index: number;
  values: Array<string | number | null>;
}

export interface AiDatasetRowsPage {
  dataset: AiDatasetSummary;
  split: string;
  offset: number;
  limit: number;
  total: number;
  rows: AiDatasetRow[];
}

export interface AiTerminalJob {
  id: string;
  project_id: string;
  kind: string;
  command: string;
  status: 'pending' | 'running' | 'exited' | 'stopped' | 'error' | 'timeout' | string;
  pid: number | null;
  exit_code: number | null;
  error: string | null;
  created_at: string;
  started_at: string | null;
  finished_at: string | null;
  duration_seconds: number;
  output_length: number;
  truncated: boolean;
  venv_used: boolean;
  python_used: string | null;
  username: string | null;
  output?: string;
}

export interface AiTerminalInfo {
  jobs: AiTerminalJob[];
  venv: { exists: boolean; python: string | null };
  default_python: string;
}

export type AiJobWsEvent = {
  type: 'ai.job' | 'pong';
  data?: {
    job_id: string;
    project_id: string;
    event: 'snapshot' | 'started' | 'output' | 'stopping' | 'finished';
    job?: AiTerminalJob;
    output?: string;
    stream?: 'stdout' | 'stderr';
    data?: string;
    error?: string | null;
  };
};

export interface AiTrainingConfig {
  dataset: string;
  target: string;
  features?: string[];
  task: 'classification' | 'regression';
  hidden_layers: number[];
  activation: 'relu' | 'tanh' | 'sigmoid';
  optimizer: 'adam' | 'sgd';
  lr: number;
  epochs: number;
  batch_size: number;
  seed: number;
  normalize: boolean;
}

export interface AiHistoryPoint {
  epoch: number;
  loss: number | null;
  accuracy: number | null;
  val_loss: number | null;
  val_accuracy: number | null;
  lr?: number;
  elapsed?: number;
}

export interface AiRun {
  id: string;
  project_id: string;
  created_by: string | null;
  created_at: string;
  status: 'pending' | 'running' | 'paused' | 'stopping' | 'completed' | 'stopped' | 'error' | 'interrupted' | string;
  epoch: number;
  total_epochs: number;
  config: AiTrainingConfig;
  task: string;
  dataset_name: string;
  sizes: number[];
  classes: string[] | null;
  hidden_activation: string;
  output_activation: string;
  features: string[];
  skipped_rows: number;
  warnings: string[];
  split_counts: { train: number; val: number; test: number };
  metrics: Record<string, number | string | null | unknown>;
  error: string | null;
  started_at: string | null;
  finished_at: string | null;
  duration_seconds: number;
  best_val_loss: number | null;
  best_epoch: number | null;
  sample_input: number[] | null;
  sample_target: string | number | null;
  normalization?: { enabled: boolean; mean: number[]; std: number[] };
  has_weights: boolean;
  latest: AiHistoryPoint | null;
  history: AiHistoryPoint[];
}

export interface AiNetworkNeuron {
  index: number;
  label: string;
  value: number;
  bias: number;
  activation: string;
}

export interface AiNetworkLayer {
  index: number;
  kind: 'input' | 'hidden' | 'output';
  size: number;
  neurons: AiNetworkNeuron[];
}

export interface AiNetworkConnection {
  layer: number;
  from: number;
  to: number;
  from_index: number;
  to_index: number;
  weight: number;
  contribution: number;
}

export interface AiNetworkSnapshot {
  run_id?: string;
  model_id?: string;
  epoch?: number | null;
  total_epochs?: number | null;
  status?: string;
  task?: string;
  sizes?: number[];
  target?: string | number | null;
  best_val_loss?: number | null;
  layers: AiNetworkLayer[];
  connections: AiNetworkConnection[];
  outputs: number[];
  input_values: number[];
  truncated: boolean;
  max_neurons: number;
  labels?: string[] | null;
  feature_names?: string[] | null;
  sample_is_normalized?: boolean;
}

export interface AiModelMetrics {
  test_loss?: number | null;
  test_accuracy?: number | null;
  val_loss?: number | null;
  val_accuracy?: number | null;
  test_mse?: number | null;
  test_mae?: number | null;
  test_r2?: number | null;
  epochs_completed?: number | null;
  duration_seconds?: number | null;
}

export interface AiModelArchitecture {
  type: string;
  sizes: number[];
  input_size: number;
  hidden_layers: number[];
  output_size: number;
  activation: string;
  output_activation: string;
}

export interface AiModelSummary {
  id: string;
  name: string;
  version_number: number;
  version: string;
  created_at: string | null;
  created_by: string | null;
  task: string;
  target: string | null;
  architecture: AiModelArchitecture;
  architecture_label: string;
  params_count: number;
  size_bytes: number;
  metrics: AiModelMetrics;
  notes: string;
  source_run_id: string | null;
  features: string[];
}

export interface AiLayerStats {
  layer: number;
  shape: number[];
  weight_min: number;
  weight_max: number;
  weight_mean: number;
  weight_std: number;
  weight_l2: number;
  bias_mean: number;
  bias_max_abs: number;
}

export interface AiModelDetail extends AiModelSummary {
  format?: string;
  format_version?: number;
  slug?: string;
  classes?: string[] | null;
  normalization?: { enabled: boolean; mean: number[]; std: number[] };
  training?: Record<string, unknown>;
  sample_input?: number[] | null;
  sample_target?: string | number | null;
  files?: { config: string; weights: string; weights_present: boolean };
  layer_stats?: AiLayerStats[];
}

export interface AiCompareResult {
  models: AiModelDetail[];
  best_id: string | null;
}

export interface AiEvaluationPreviewRow {
  index: number;
  inputs: Record<string, number>;
  prediction: string;
  confidence: number | null;
  expected: string | null;
  correct: boolean | null;
}

export interface AiEvaluationResult {
  model_id: string;
  model_name: string;
  dataset_id: string;
  dataset_name: string;
  task: string;
  split: string;
  rows_total: number;
  rows_skipped: number;
  can_score: boolean;
  metrics: Record<string, number | string | null>;
  preview: AiEvaluationPreviewRow[];
  note: string | null;
}

export interface AiGitStatus {
  available: boolean;
  initialized?: boolean;
  branch?: string | null;
  clean?: boolean;
  changes?: Array<{ status: string; path: string }>;
  last_commit?: { hash: string; date: string; subject: string } | null;
  error?: string;
}

export interface AiGitCommit {
  hash: string;
  short: string;
  author: string;
  date: string;
  subject: string;
}

export interface AiGitDiff {
  available?: boolean;
  stat?: string;
  patch?: string;
}

export interface AiProjectHistory {
  revisions: AiRevision[];
  events: AiEventItem[];
  runs: AiRun[];
  models: AiModelSummary[];
  git: { status: AiGitStatus; log: AiGitCommit[] };
}

export interface AiAssistantIssue {
  severity: string;
  line?: number;
  message: string;
  suggestion: string;
}

export interface AiAssistantAnalysis {
  filename: string;
  lines: number;
  non_empty_lines: number;
  syntax_ok: boolean;
  syntax_error: { line: number; column: number; message: string } | null;
  functions: Array<{ name: string; line: number; length: number; args: string[]; has_docstring: boolean; is_async: boolean }>;
  classes: Array<{ name: string; line: number; length: number; has_docstring: boolean }>;
  imports: Array<{ module: string; alias: string | null; line: number }>;
  issues: AiAssistantIssue[];
  counts: { error: number; warning: number; info: number };
}

export interface AiAssistantResponse {
  mode: string;
  answer: string;
  suggestions: string[];
  applied: boolean;
  disclaimer: string;
  error?: { type: string; message: string; line: number | null; file: string | null; code_line: string | null };
  analysis?: AiAssistantAnalysis;
}

export interface AiResources {
  hostname: string;
  platform: string;
  cpu: { percent: number; per_core: number[]; cores_logical: number; cores_physical: number; load_average: number[] };
  memory: { total: number; available: number; used: number; percent: number; swap_total: number; swap_used: number };
  gpu: { available: boolean; devices: Array<{ name: string; memory_total_mb: number; memory_used_mb: number; memory_percent: number; utilization_percent: number }>; reason: string | null };
  storage: { ai_dir: string; ai_used_bytes: number; ai_total_bytes: number; disk: { path: string; total: number; used: number; free: number; percent: number } };
  process: { pid: number; rss_bytes: number; cpu_percent: number; threads: number; nice: number };
  tasks: { active_scripts: AiTerminalJob[]; active_trainings: Array<{ id: string; project_id: string; status: string; epoch: number; total_epochs: number }>; active_total: number; running_jobs: string[] };
  limits: Record<string, number>;
  recommendations: string[];
}

/* ============================================================================
   Client API
   ============================================================================ */
const P = (projectId: string) => `/ai/projects/${encodeURIComponent(projectId)}`;

function upload<T>(path: string, file: File, fields?: Record<string, string | undefined | null>): Promise<T> {
  const form = new FormData();
  form.append('file', file);
  if (fields) {
    for (const [key, value] of Object.entries(fields)) {
      if (value !== undefined && value !== null && value !== '') form.append(key, value);
    }
  }
  return api<T>(path, { method: 'POST', body: form });
}

export const aiApi = {
  // --- état / ressources
  status: () => api<AiStatus>('/ai/status'),
  resources: () => api<AiResources>('/ai/resources'),

  // --- projets
  listProjects: () => api<{ projects: AiProject[]; templates: AiProjectTemplate[] }>('/ai/projects'),
  getProject: (pid: string) => api<AiProject>(P(pid)),
  createProject: (payload: { name: string; description?: string; template?: string }) => api<AiProject>('/ai/projects', { method: 'POST', json: payload }),
  updateProject: (pid: string, payload: { name?: string; description?: string }) => api<AiProject>(P(pid), { method: 'PATCH', json: payload }),
  deleteProject: (pid: string) => api<{ ok: boolean }>(P(pid), { method: 'DELETE' }),
  duplicateProject: (pid: string) => api<AiProject>(`${P(pid)}/duplicate`, { method: 'POST' }),
  archiveProject: (pid: string, archived: boolean) => api<AiProject>(`${P(pid)}/archive`, { method: 'POST', json: { archived } }),
  exportProject: (pid: string) => downloadBlob(`${P(pid)}/export`, `${pid}.novaproject.zip`),
  importProject: (file: File) => upload<AiProject>('/ai/projects/import', file),
  events: (pid: string, limit = 150) => api<{ events: AiEventItem[] }>(`${P(pid)}/events${buildQuery({ limit })}`),

  // --- fichiers
  tree: (pid: string) => api<{ tree: AiTreeNode[] }>(`${P(pid)}/files`),
  readFile: (pid: string, path: string) => api<AiFileContent>(`${P(pid)}/files/content${buildQuery({ path })}`),
  writeFile: (pid: string, path: string, content: string, message?: string) =>
    api<{ path: string; size: number; modified_at: string; revision: string; sha1: string }>(`${P(pid)}/files/content`, {
      method: 'PUT',
      json: { path, content, message },
    }),
  createEntry: (pid: string, path: string, kind: 'file' | 'dir', content = '') =>
    api<{ path: string; type: string }>(`${P(pid)}/files`, { method: 'POST', json: { path, kind, content } }),
  renameEntry: (pid: string, path: string, newName: string) =>
    api<{ from: string; to: string }>(`${P(pid)}/files/rename`, { method: 'POST', json: { path, new_name: newName } }),
  duplicateEntry: (pid: string, path: string) => api<{ from: string; to: string }>(`${P(pid)}/files/duplicate`, { method: 'POST', json: { path } }),
  deleteEntry: (pid: string, path: string) => api<{ ok: boolean }>(`${P(pid)}/files${buildQuery({ path })}`, { method: 'DELETE' }),
  diagnostics: (pid: string, path: string, code?: string) =>
    api<AiDiagnosticsResponse>(`${P(pid)}/files/diagnostics`, { method: 'POST', json: { path, code } }),
  formatCode: (pid: string, path: string, code: string) =>
    api<{ path: string; content: string; changed: boolean }>(`${P(pid)}/files/format`, { method: 'POST', json: { path, code } }),
  fileHistory: (pid: string, path?: string, limit = 60) =>
    api<{ revisions: AiRevision[] }>(`${P(pid)}/files/history${buildQuery({ path, limit })}`),
  getRevision: (pid: string, revisionId: string) => api<AiRevision>(`${P(pid)}/files/revision/${encodeURIComponent(revisionId)}`),
  restoreRevision: (pid: string, revisionId: string) =>
    api<{ path: string; size: number; revision: string }>(`${P(pid)}/files/revision/${encodeURIComponent(revisionId)}/restore`, { method: 'POST' }),
  fileDiff: (pid: string, from: string, to = 'current') => api<AiRevisionDiff>(`${P(pid)}/files/diff${buildQuery({ from, to })}`),

  // --- datasets
  listDatasets: (pid: string) => api<{ datasets: AiDatasetSummary[] }>(`${P(pid)}/datasets`),
  getDataset: (pid: string, did: string) => api<AiDatasetSummary>(`${P(pid)}/datasets/${encodeURIComponent(did)}`),
  importDataset: (pid: string, file: File, name?: string, description?: string) =>
    upload<AiDatasetSummary>(`${P(pid)}/datasets/import`, file, { name, description }),
  createDataset: (pid: string, payload: { name: string; description?: string; columns: string[]; rows: Array<Array<string | number>>; split?: Partial<AiDatasetSplit> }) =>
    api<AiDatasetSummary>(`${P(pid)}/datasets`, { method: 'POST', json: payload }),
  updateDataset: (pid: string, did: string, payload: { name?: string; description?: string; split?: Partial<AiDatasetSplit>; columns?: Array<{ name: string; type?: string }> }) =>
    api<AiDatasetSummary>(`${P(pid)}/datasets/${encodeURIComponent(did)}`, { method: 'PATCH', json: payload }),
  deleteDataset: (pid: string, did: string) => api<{ ok: boolean }>(`${P(pid)}/datasets/${encodeURIComponent(did)}`, { method: 'DELETE' }),
  datasetRows: (pid: string, did: string, params: { split?: string; offset?: number; limit?: number } = {}) =>
    api<AiDatasetRowsPage>(`${P(pid)}/datasets/${encodeURIComponent(did)}/rows${buildQuery(params)}`),
  addDatasetRows: (pid: string, did: string, values?: Array<string | number | null>, rows?: Array<Array<string | number | null>>) =>
    api<AiDatasetSummary>(`${P(pid)}/datasets/${encodeURIComponent(did)}/rows`, { method: 'POST', json: values ? { values } : { rows } }),
  updateDatasetRow: (pid: string, did: string, index: number, values: Array<string | number | null>) =>
    api<AiDatasetSummary>(`${P(pid)}/datasets/${encodeURIComponent(did)}/rows/${index}`, { method: 'PATCH', json: { values } }),
  deleteDatasetRow: (pid: string, did: string, index: number) =>
    api<AiDatasetSummary>(`${P(pid)}/datasets/${encodeURIComponent(did)}/rows/${index}`, { method: 'DELETE' }),

  // --- entraînement
  listRuns: (pid: string, limit = 30) => api<{ runs: AiRun[]; active_count: number }>(`${P(pid)}/training${buildQuery({ limit })}`),
  startTraining: (pid: string, config: Partial<AiTrainingConfig>) => api<AiRun>(`${P(pid)}/training`, { method: 'POST', json: config }),
  getRun: (pid: string, runId: string) => api<AiRun>(`${P(pid)}/training/${encodeURIComponent(runId)}`),
  pauseRun: (pid: string, runId: string) => api<AiRun>(`${P(pid)}/training/${encodeURIComponent(runId)}/pause`, { method: 'POST' }),
  resumeRun: (pid: string, runId: string) => api<AiRun>(`${P(pid)}/training/${encodeURIComponent(runId)}/resume`, { method: 'POST' }),
  stopRun: (pid: string, runId: string) => api<AiRun>(`${P(pid)}/training/${encodeURIComponent(runId)}/stop`, { method: 'POST' }),
  resetRun: (pid: string, runId: string) => api<AiRun>(`${P(pid)}/training/${encodeURIComponent(runId)}/reset`, { method: 'POST' }),
  deleteRun: (pid: string, runId: string) => api<{ ok: boolean }>(`${P(pid)}/training/${encodeURIComponent(runId)}`, { method: 'DELETE' }),
  runNetwork: (pid: string, runId: string) => api<AiNetworkSnapshot>(`${P(pid)}/training/${encodeURIComponent(runId)}/network`),

  // --- modèles
  listModels: (pid: string) => api<{ models: AiModelSummary[] }>(`${P(pid)}/models`),
  saveModel: (pid: string, payload: { run_id: string; name?: string; notes?: string }) =>
    api<AiModelDetail>(`${P(pid)}/models/from-run`, { method: 'POST', json: payload }),
  importModel: (pid: string, file: File) => upload<AiModelDetail>(`${P(pid)}/models/import`, file),
  getModel: (pid: string, modelId: string) => api<AiModelDetail>(`${P(pid)}/models/${encodeURIComponent(modelId)}`),
  deleteModel: (pid: string, modelId: string) => api<{ ok: boolean }>(`${P(pid)}/models/${encodeURIComponent(modelId)}`, { method: 'DELETE' }),
  duplicateModel: (pid: string, modelId: string, name?: string) =>
    api<AiModelDetail>(`${P(pid)}/models/${encodeURIComponent(modelId)}/duplicate`, { method: 'POST', json: name ? { name } : {} }),
  exportModel: (pid: string, modelId: string, fallback: string) =>
    downloadBlob(`${P(pid)}/models/${encodeURIComponent(modelId)}/export`, `${fallback}.novamodel`),
  compareModels: (pid: string, ids: string[]) => api<AiCompareResult>(`${P(pid)}/models/compare`, { method: 'POST', json: { ids } }),
  evaluateModel: (pid: string, modelId: string, datasetId: string, split: string) =>
    api<AiEvaluationResult>(`${P(pid)}/models/${encodeURIComponent(modelId)}/evaluate`, { method: 'POST', json: { dataset_id: datasetId, split } }),
  modelNetwork: (pid: string, modelId: string) => api<AiNetworkSnapshot>(`${P(pid)}/models/${encodeURIComponent(modelId)}/network`),

  // --- historique / Git
  projectHistory: (pid: string, limit = 60) => api<AiProjectHistory>(`${P(pid)}/history${buildQuery({ limit })}`),
  gitStatus: (pid: string) => api<AiGitStatus>(`${P(pid)}/git/status`),
  gitCommit: (pid: string, message: string) => api<AiGitCommit>(`${P(pid)}/git/commit`, { method: 'POST', json: { message } }),
  gitLog: (pid: string, limit = 30) => api<{ commits: AiGitCommit[] }>(`${P(pid)}/git/log${buildQuery({ limit })}`),
  gitDiff: (pid: string) => api<AiGitDiff>(`${P(pid)}/git/diff`),

  // --- terminal IA
  terminalInfo: (pid: string, limit = 20) => api<AiTerminalInfo>(`${P(pid)}/terminal${buildQuery({ limit })}`),
  runCommand: (pid: string, command: string) => api<AiTerminalJob>(`${P(pid)}/terminal/run`, { method: 'POST', json: { command } }),
  createVenv: (pid: string, packages?: string[]) => api<AiTerminalJob>(`${P(pid)}/terminal/venv`, { method: 'POST', json: packages ? { packages } : {} }),
  getJob: (pid: string, jobId: string) => api<AiTerminalJob>(`${P(pid)}/terminal/jobs/${encodeURIComponent(jobId)}`),
  stopJob: (pid: string, jobId: string) => api<AiTerminalJob>(`${P(pid)}/terminal/jobs/${encodeURIComponent(jobId)}/stop`, { method: 'POST' }),

  // --- assistant
  assistant: (
    pid: string,
    payload: { mode: string; question?: string; code?: string; error?: string; path?: string; function_name?: string },
  ) => api<AiAssistantResponse>(`${P(pid)}/assistant`, { method: 'POST', json: payload }),
};

export const AI_TERMINAL_WS = (projectId: string, jobId: string) => `/api/ws/ai/terminal/${encodeURIComponent(projectId)}/${encodeURIComponent(jobId)}`;
export const AI_TRAINING_WS = (projectId: string) => `/api/ws/ai/training/${encodeURIComponent(projectId)}`;

export function isActiveRunStatus(status: string | undefined | null): boolean {
  return status === 'pending' || status === 'running' || status === 'paused' || status === 'stopping';
}

export function isActiveJobStatus(status: string | undefined | null): boolean {
  return status === 'pending' || status === 'running';
}

export const RUN_STATUS_LABELS: Record<string, string> = {
  pending: 'En attente',
  running: 'En cours',
  paused: 'En pause',
  stopping: 'Arrêt…',
  completed: 'Terminé',
  stopped: 'Arrêté',
  error: 'Échec',
  interrupted: 'Interrompu',
};

export const JOB_STATUS_LABELS: Record<string, string> = {
  pending: 'En attente',
  running: 'En cours',
  exited: 'Terminé',
  stopped: 'Arrêté',
  error: 'Erreur',
  timeout: 'Délai dépassé',
};

export function runStatusTone(status: string): 'success' | 'warning' | 'danger' | 'muted' | 'info' {
  switch (status) {
    case 'completed':
    case 'exited':
      return 'success';
    case 'running':
      return 'info';
    case 'pending':
    case 'paused':
    case 'stopping':
      return 'warning';
    case 'error':
    case 'timeout':
      return 'danger';
    default:
      return 'muted';
  }
}
