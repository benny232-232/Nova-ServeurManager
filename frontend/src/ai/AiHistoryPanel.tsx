import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Activity,
  AlertTriangle,
  Eye,
  FileText,
  GitBranch,
  GitCommit,
  History,
  RefreshCw,
  RotateCcw,
} from 'lucide-react';
import { Alert, Badge, Button, Card, ConfirmDialog, EmptyState, Input, Modal, Spinner, Tabs, cn } from '../components/ui';
import {
  aiApi,
  type AiGitCommit,
  type AiGitDiff,
  type AiProjectHistory,
  type AiRevision,
} from '../services/ai';
import { errorMessage, formatBytes, formatDate } from '../services/format';
import { formatDuration, formatMetric, formatPercentMetric } from './shared';

interface AiHistoryPanelProps {
  projectId: string;
  canUse: boolean;
  onOpenFile?: (path: string) => void;
  onRestored?: () => void;
}

type HistoryTab = 'revisions' | 'events' | 'git';

function DiffView({ diff }: { diff: string }) {
  const lines = diff.replace(/\r\n/g, '\n').split('\n');
  return (
    <pre className="max-h-[58vh] overflow-auto rounded-xl border border-border/70 bg-[rgb(var(--c-input))] p-3 font-mono text-[11px] leading-relaxed">
      {lines.map((line, index) => {
        let tone = 'text-muted';
        let background = '';
        if (line.startsWith('+++') || line.startsWith('---')) {
          tone = 'text-muted';
          background = 'bg-border/30';
        } else if (line.startsWith('@@')) {
          tone = 'text-primary';
          background = 'bg-primary/10';
        } else if (line.startsWith('diff --git') || line.startsWith('index ') || line.startsWith('new file') || line.startsWith('deleted file')) {
          tone = 'text-secondary';
        } else if (line.startsWith('+')) {
          tone = 'text-success';
          background = 'bg-success/10';
        } else if (line.startsWith('-')) {
          tone = 'text-danger';
          background = 'bg-danger/10';
        }
        return (
          <span key={index} className={cn('block whitespace-pre-wrap break-words px-1', tone, background)}>
            {line || ' '}
          </span>
        );
      })}
    </pre>
  );
}

function eventTone(type: string): 'success' | 'warning' | 'danger' | 'info' | 'muted' | 'primary' {
  if (type.includes('error') || type.includes('failed') || type.includes('stopped')) return 'danger';
  if (type.startsWith('training')) return 'info';
  if (type.startsWith('model')) return 'success';
  if (type.startsWith('dataset')) return 'warning';
  if (type.startsWith('git')) return 'primary';
  return 'muted';
}

export function AiHistoryPanel({ projectId, canUse, onOpenFile, onRestored }: AiHistoryPanelProps) {
  const [tab, setTab] = useState<HistoryTab>('revisions');
  const [history, setHistory] = useState<AiProjectHistory | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [refreshKey, setRefreshKey] = useState(0);
  const [pathFilter, setPathFilter] = useState('');

  // Diff de révisions
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffTitle, setDiffTitle] = useState('');
  const [diffContent, setDiffContent] = useState('');
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffError, setDiffError] = useState<string | null>(null);

  // Aperçu d'une révision
  const [viewing, setViewing] = useState<AiRevision | null>(null);
  const [viewLoading, setViewLoading] = useState(false);
  const [viewError, setViewError] = useState<string | null>(null);
  const [viewContent, setViewContent] = useState('');

  // Restauration
  const [restoreTarget, setRestoreTarget] = useState<AiRevision | null>(null);
  const [restoring, setRestoring] = useState(false);

  // Git
  const [commitMessage, setCommitMessage] = useState('');
  const [committing, setCommitting] = useState(false);
  const [gitActionError, setGitActionError] = useState<string | null>(null);

  const refresh = useCallback(() => {
    setRefreshKey((value) => value + 1);
  }, []);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    aiApi
      .projectHistory(projectId, 100)
      .then((response) => {
        if (cancelled) return;
        setHistory(response);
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

  useEffect(() => {
    setHistory(null);
    setNotice(null);
    setError(null);
    setPathFilter('');
    setCommitMessage('');
    setGitActionError(null);
    setTab('revisions');
  }, [projectId]);

  const revisions = useMemo(() => {
    const all = history?.revisions ?? [];
    const query = pathFilter.trim().toLowerCase();
    return query ? all.filter((revision) => revision.path.toLowerCase().includes(query)) : all;
  }, [history, pathFilter]);

  const openDiff = async (revision: AiRevision) => {
    setDiffOpen(true);
    setDiffTitle(`Différences : révision ${revision.id} → version actuelle de ${revision.path}`);
    setDiffContent('');
    setDiffError(null);
    setDiffLoading(true);
    try {
      const response = await aiApi.fileDiff(projectId, revision.id, 'current');
      setDiffContent(response.diff || '(aucune différence : la version actuelle est identique à cette révision)');
    } catch (err) {
      setDiffError(errorMessage(err));
    } finally {
      setDiffLoading(false);
    }
  };

  const openRevision = async (revision: AiRevision) => {
    setViewing(revision);
    setViewContent('');
    setViewError(null);
    setViewLoading(true);
    try {
      const full = await aiApi.getRevision(projectId, revision.id);
      setViewContent(full.content ?? '');
    } catch (err) {
      setViewError(errorMessage(err));
    } finally {
      setViewLoading(false);
    }
  };

  const confirmRestore = async () => {
    if (!restoreTarget || restoring) return;
    setRestoring(true);
    setNotice(null);
    setError(null);
    try {
      const restored = await aiApi.restoreRevision(projectId, restoreTarget.id);
      setNotice(`Révision ${restoreTarget.id} restaurée dans ${restored.path} (nouvelle révision ${restored.revision} créée, l'historique est conservé).`);
      setRestoreTarget(null);
      refresh();
      onRestored?.();
    } catch (err) {
      setError(errorMessage(err));
      setRestoreTarget(null);
    } finally {
      setRestoring(false);
    }
  };

  const openGitDiff = async () => {
    setDiffOpen(true);
    setDiffTitle('Modifications Git non validées (git diff)');
    setDiffContent('');
    setDiffError(null);
    setDiffLoading(true);
    try {
      const response: AiGitDiff = await aiApi.gitDiff(projectId);
      const text = [response.stat ? `# Résumé\n${response.stat}` : '', response.patch ? `# Patch\n${response.patch}` : ''].filter(Boolean).join('\n\n');
      setDiffContent(text || '(aucune modification non validée)');
    } catch (err) {
      setDiffError(errorMessage(err));
    } finally {
      setDiffLoading(false);
    }
  };

  const submitCommit = async () => {
    const message = commitMessage.trim();
    if (!message || committing) return;
    setCommitting(true);
    setGitActionError(null);
    setNotice(null);
    try {
      const commit = await aiApi.gitCommit(projectId, message);
      setCommitMessage('');
      setNotice(`Commit Git créé : ${commit.short} — ${commit.subject}`);
      refresh();
    } catch (err) {
      setGitActionError(errorMessage(err));
    } finally {
      setCommitting(false);
    }
  };

  const git = history?.git.status;
  const gitLog: AiGitCommit[] = history?.git.log ?? [];
  const events = history?.events ?? [];

  return (
    <div className="space-y-3">
      {error && <Alert tone="danger" title="Historique">{error}</Alert>}
      {notice && <Alert tone="success">{notice}</Alert>}

      <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
        {[
          { label: 'Révisions de fichiers', value: history?.revisions.length ?? 0, icon: <History size={14} /> },
          { label: 'Événements du projet', value: events.length, icon: <Activity size={14} /> },
          { label: 'Entraînements', value: history?.runs.length ?? 0, icon: <Activity size={14} /> },
          { label: 'Modèles enregistrés', value: history?.models.length ?? 0, icon: <GitBranch size={14} /> },
        ].map((tile) => (
          <div key={tile.label} className="flex items-center gap-2.5 rounded-xl border border-border/70 bg-surface/50 px-3 py-2.5">
            <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-primary/15 text-primary">{tile.icon}</span>
            <div className="min-w-0">
              <p className="font-mono text-lg font-semibold leading-tight text-text">{tile.value}</p>
              <p className="truncate text-[10.5px] text-muted">{tile.label}</p>
            </div>
          </div>
        ))}
      </div>

      <Tabs
        tabs={[
          { id: 'revisions', label: 'Révisions & versions', icon: <FileText size={13} />, count: history?.revisions.length },
          { id: 'events', label: 'Activité du projet', icon: <Activity size={13} />, count: events.length },
          { id: 'git', label: 'Git', icon: <GitBranch size={13} /> },
        ]}
        active={tab}
        onChange={(id) => setTab(id as HistoryTab)}
      />

      {loading && !history ? (
        <Card><div className="flex items-center gap-2 py-4 text-xs text-muted"><Spinner size={14} /> Chargement de l'historique…</div></Card>
      ) : null}

      {/* ------------------------------------------------------------ Révisions */}
      {tab === 'revisions' && history && (
        <Card
          title="Historique des modifications de fichiers"
          icon={<History size={15} />}
          subtitle="Chaque sauvegarde crée une révision (contenu complet + horodatage + auteur). Restaurer crée une nouvelle révision : rien n'est perdu."
          actions={
            <>
              <input className="input input-sm w-44" placeholder="Filtrer par fichier…" value={pathFilter} onChange={(event) => setPathFilter(event.target.value)} aria-label="Filtrer les révisions par fichier" />
              <Button size="sm" variant="ghost" icon={<RefreshCw size={13} />} onClick={refresh} title="Actualiser" aria-label="Actualiser" />
            </>
          }
          padded={false}
        >
          {revisions.length === 0 ? (
            <EmptyState compact icon={<History size={18} />} title="Aucune révision" description="Les révisions apparaissent dès que vous enregistrez un fichier dans l'éditeur (Ctrl+S) ou que vous créez un projet." />
          ) : (
            <div className="max-h-[480px] overflow-auto">
              <table className="table-pro text-xs">
                <thead>
                  <tr>
                    <th>Date</th>
                    <th>Fichier</th>
                    <th>Auteur</th>
                    <th>Message</th>
                    <th>Taille</th>
                    <th className="text-right">Actions</th>
                  </tr>
                </thead>
                <tbody>
                  {revisions.map((revision) => (
                    <tr key={revision.id}>
                      <td className="whitespace-nowrap text-[11px] text-muted">{formatDate(revision.created_at)}</td>
                      <td>
                        <button type="button" className="max-w-[220px] truncate text-left font-mono text-[11.5px] font-medium text-primary hover:underline" title={revision.path} onClick={() => onOpenFile ? onOpenFile(revision.path) : void openRevision(revision)}>
                          {revision.path}
                        </button>
                        <p className="mt-0.5 text-[9.5px] text-muted">rév. {revision.id}</p>
                      </td>
                      <td className="text-[11px]">{revision.author || '—'}</td>
                      <td className="max-w-[220px] text-[11px] text-muted">{revision.message || '—'}</td>
                      <td className="whitespace-nowrap font-mono text-[11px] text-muted">{formatBytes(revision.size)}</td>
                      <td className="text-right">
                        <div className="flex flex-wrap items-center justify-end gap-1">
                          <Button size="sm" variant="ghost" icon={<Eye size={12} />} onClick={() => void openRevision(revision)} className="px-2 py-1 text-[11px]">Voir</Button>
                          <Button size="sm" variant="ghost" onClick={() => void openDiff(revision)} className="px-2 py-1 text-[11px]">Diff vs actuel</Button>
                          {canUse && (
                            <Button size="sm" variant="secondary" icon={<RotateCcw size={12} />} onClick={() => setRestoreTarget(revision)} className="px-2 py-1 text-[11px]">Restaurer</Button>
                          )}
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Card>
      )}

      {tab === 'revisions' && history && (
        <Card title="Versions des modèles et entraînements" icon={<GitBranch size={15} />} subtitle="Paramètres d'entraînement, résultats et dates des expériences">
          <div className="grid gap-3 lg:grid-cols-2">
            <div>
              <p className="mb-1.5 text-xs font-semibold text-text">Entraînements ({history.runs.length})</p>
              {history.runs.length === 0 ? (
                <p className="text-[11.5px] text-muted">Aucun entraînement enregistré.</p>
              ) : (
                <div className="max-h-[230px] overflow-auto rounded-xl border border-border/70">
                  <table className="table-pro text-[11px]">
                    <thead>
                      <tr><th>Date</th><th>Dataset / config</th><th>Résultat</th></tr>
                    </thead>
                    <tbody>
                      {history.runs.map((run) => (
                        <tr key={run.id}>
                          <td className="whitespace-nowrap text-muted">{formatDate(run.created_at)}</td>
                          <td>
                            <p className="font-medium text-text">{run.dataset_name} · {run.task === 'regression' ? 'régression' : 'classification'}</p>
                            <p className="font-mono text-[10px] text-muted">
                              cible {run.config.target} · {run.sizes.join('→') || '—'} · {run.total_epochs} époques · lr {run.config.lr} · {run.hidden_activation} · {run.config.optimizer} · seed {run.config.seed}
                            </p>
                            <p className="text-[10px] text-muted">état : {run.status} · {formatDuration(run.duration_seconds)}</p>
                          </td>
                          <td className="font-mono text-[10.5px]">
                            {run.task === 'regression' ? (
                              <>MSE {formatMetric(run.metrics.test_mse, 4)} · R² {formatMetric(run.metrics.test_r2, 3)}</>
                            ) : (
                              <>acc. {formatPercentMetric(run.metrics.test_accuracy)} · loss {formatMetric(run.metrics.test_loss, 4)}</>
                            )}
                            {run.error && <p className="mt-0.5 text-danger">{run.error}</p>}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </div>
            <div>
              <p className="mb-1.5 text-xs font-semibold text-text">Versions de modèles ({history.models.length})</p>
              {history.models.length === 0 ? (
                <p className="text-[11.5px] text-muted">Aucun modèle enregistré.</p>
              ) : (
                <div className="max-h-[230px] overflow-auto rounded-xl border border-border/70">
                  <table className="table-pro text-[11px]">
                    <thead>
                      <tr><th>Date</th><th>Modèle</th><th>Performances</th></tr>
                    </thead>
                    <tbody>
                      {history.models.map((model) => (
                        <tr key={model.id}>
                          <td className="whitespace-nowrap text-muted">{formatDate(model.created_at)}</td>
                          <td>
                            <p className="font-medium text-text">{model.name} <span className="text-primary">v{model.version_number}</span></p>
                            <p className="font-mono text-[10px] text-muted">{model.architecture_label} · {model.params_count} paramètres</p>
                          </td>
                          <td className="font-mono text-[10.5px]">
                            {model.task === 'regression' ? <>R² {formatMetric(model.metrics.test_r2, 3)} · MSE {formatMetric(model.metrics.test_mse, 4)}</> : <>acc. {formatPercentMetric(model.metrics.test_accuracy)}</>}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </div>
          </div>
        </Card>
      )}

      {/* ------------------------------------------------------------ Événements */}
      {tab === 'events' && history && (
        <Card
          title="Activité du projet"
          icon={<Activity size={15} />}
          subtitle="Journal logs/ai-events.jsonl : fichiers, datasets, entraînements, modèles, Git — dates, résultats et erreurs"
          actions={<Button size="sm" variant="ghost" icon={<RefreshCw size={13} />} onClick={refresh} title="Actualiser" aria-label="Actualiser" />}
          padded={false}
        >
          {events.length === 0 ? (
            <EmptyState compact icon={<Activity size={18} />} title="Aucun événement" description="Les actions sur le projet sont enregistrées ici." />
          ) : (
            <div className="max-h-[520px] overflow-auto divide-y divide-border/60">
              {events.map((event, index) => (
                <div key={`${event.ts}-${index}`} className="flex items-start gap-3 px-4 py-2.5">
                  <span className="mt-0.5 w-[120px] shrink-0 text-[10.5px] leading-tight text-muted">{formatDate(event.ts)}</span>
                  <Badge tone={eventTone(event.type)} className="shrink-0 font-mono text-[9.5px]">{event.type}</Badge>
                  <div className="min-w-0 flex-1">
                    <p className="text-xs font-medium text-text">{event.title}</p>
                    {event.detail && <p className="mt-0.5 break-words text-[11px] text-muted">{event.detail}</p>}
                  </div>
                  {event.username && <span className="shrink-0 text-[10.5px] text-muted">{event.username}</span>}
                </div>
              ))}
            </div>
          )}
        </Card>
      )}

      {/* ------------------------------------------------------------ Git */}
      {tab === 'git' && history && (
        <div className="space-y-3">
          {!git || git.available === false ? (
            <Alert tone="info" title="Git indisponible">
              {git?.error || "Git n'est pas installé sur le serveur ou n'est pas accessible. L'historique interne des révisions reste disponible dans l'onglet « Révisions & versions »."}
            </Alert>
          ) : !git.initialized ? (
            <Alert tone="warning" title="Dépôt Git non initialisé">
              {git.error || "Ce projet n'a pas de dépôt Git. Créez un nouveau projet avec l'option Git activée pour versionner son code source, ou initialisez Git manuellement depuis le terminal du projet."}
            </Alert>
          ) : (
            <>
              <Card
                title={
                  <span className="flex flex-wrap items-center gap-2">
                    Dépôt Git <Badge tone={git.clean ? 'success' : 'warning'} dot>{git.clean ? 'propre' : `${git.changes?.length ?? 0} modification(s)`}</Badge>
                  </span>
                }
                icon={<GitBranch size={15} />}
                subtitle={
                  <>
                    Branche <span className="font-mono text-text">{git.branch || '—'}</span>
                    {git.last_commit ? (
                      <> · dernier commit <span className="font-mono text-text">{git.last_commit.hash.slice(0, 7)}</span> « {git.last_commit.subject} » ({formatDate(git.last_commit.date)})</>
                    ) : (
                      ' · aucun commit pour le moment'
                    )}
                  </>
                }
                actions={
                  <Button size="sm" variant="secondary" icon={<FileText size={13} />} onClick={() => void openGitDiff()} disabled={git.clean && !git.last_commit}>
                    Voir git diff
                  </Button>
                }
              >
                <div className="space-y-3">
                  {gitActionError && <Alert tone="danger" title="Git">{gitActionError}</Alert>}
                  {!canUse && <Alert tone="warning">La création de commit nécessite la permission <code className="font-mono">ai.use</code>.</Alert>}
                  {git.changes && git.changes.length > 0 ? (
                    <div>
                      <p className="mb-1.5 text-xs font-semibold text-text">Modifications en attente</p>
                      <div className="max-h-[200px] overflow-auto rounded-xl border border-border/70">
                        <table className="table-pro text-[11px]">
                          <thead><tr><th>Statut</th><th>Fichier</th></tr></thead>
                          <tbody>
                            {git.changes.map((change) => (
                              <tr key={`${change.status}-${change.path}`}>
                                <td className="w-14 font-mono font-semibold text-warning">{change.status}</td>
                                <td className="font-mono text-text">{change.path}</td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                    </div>
                  ) : (
                    <p className="text-[11.5px] text-muted">Aucune modification non validée : le dépôt est à jour avec le dernier commit.</p>
                  )}
                  <div className="flex flex-wrap items-end gap-2">
                    <Input
                      className="min-w-[220px] flex-1"
                      label="Message de commit"
                      id="ai-git-message"
                      value={commitMessage}
                      onChange={(event) => setCommitMessage(event.target.value)}
                      placeholder="ex. Ajout du neurone XOR et de son entraînement"
                      maxLength={200}
                      disabled={!canUse || committing}
                    />
                    <Button variant="primary" icon={<GitCommit size={14} />} loading={committing} disabled={!canUse || !commitMessage.trim() || Boolean(git.clean)} onClick={() => void submitCommit()} title={git.clean ? 'Rien à valider : le dépôt est propre' : 'Enregistrer un commit Git'}>
                      Créer le commit
                    </Button>
                  </div>
                  <p className="text-[10.5px] leading-relaxed text-muted">
                    Les commits sont locaux (aucun envoi vers un serveur distant). Les dossiers <span className="font-mono">logs/</span>, <span className="font-mono">.history/</span>, <span className="font-mono">.venv/</span>, <span className="font-mono">__pycache__/</span> et <span className="font-mono">.ruff_cache/</span> sont exclus par <span className="font-mono">.git/info/exclude</span>.
                  </p>
                </div>
              </Card>

              <Card title="Journal des commits" icon={<GitCommit size={15} />} subtitle="Historique Git local du projet" actions={<Button size="sm" variant="ghost" icon={<RefreshCw size={13} />} onClick={refresh} title="Actualiser" aria-label="Actualiser" />} padded={false}>
                {gitLog.length === 0 ? (
                  <EmptyState compact icon={<GitCommit size={18} />} title="Aucun commit" description="Créez votre premier commit après avoir enregistré vos fichiers." />
                ) : (
                  <div className="max-h-[320px] overflow-auto divide-y divide-border/60">
                    {gitLog.map((commit) => (
                      <div key={commit.hash} className="flex flex-wrap items-center gap-x-3 gap-y-1 px-4 py-2.5 text-xs">
                        <span className="rounded-md bg-input px-1.5 py-0.5 font-mono text-[10.5px] text-primary">{commit.short}</span>
                        <span className="min-w-0 flex-1 font-medium text-text">{commit.subject}</span>
                        <span className="text-[10.5px] text-muted">{commit.author}</span>
                        <span className="shrink-0 text-[10.5px] text-muted">{formatDate(commit.date)}</span>
                      </div>
                    ))}
                  </div>
                )}
              </Card>
            </>
          )}
          {(!git || !git.initialized || git.available === false) && (
            <Alert tone="info" title="À propos de Git">
              Git est optionnel dans NOVA AI Studio : il sert à versionner les fichiers du projet (code, datasets, configurations JSON) en plus de l'historique interne des révisions. Il ne remplace pas les versions de modèles, gérées séparément dans la bibliothèque.
            </Alert>
          )}
        </div>
      )}

      {/* ------------------------------------------------------------ Modale diff */}
      <Modal
        open={diffOpen}
        onClose={() => setDiffOpen(false)}
        title="Comparaison de versions"
        subtitle={diffTitle}
        icon={<FileText size={17} />}
        size="xl"
        footer={<Button variant="secondary" onClick={() => setDiffOpen(false)}>Fermer</Button>}
      >
        {diffLoading ? (
          <div className="flex items-center gap-2 py-6 text-xs text-muted"><Spinner size={14} /> Calcul des différences…</div>
        ) : diffError ? (
          <Alert tone="danger" title="Diff impossible">{diffError}</Alert>
        ) : (
          <DiffView diff={diffContent} />
        )}
      </Modal>

      {/* ------------------------------------------------------------ Modale aperçu révision */}
      <Modal
        open={Boolean(viewing)}
        onClose={() => setViewing(null)}
        title={viewing ? `Révision de ${viewing.path}` : 'Révision'}
        subtitle={viewing ? `${formatDate(viewing.created_at)} · ${viewing.author || 'auteur inconnu'} · ${viewing.message || 'sans message'} · ${formatBytes(viewing.size)}` : undefined}
        icon={<Eye size={17} />}
        size="xl"
        footer={
          <>
            {viewing && canUse && (
              <Button variant="secondary" icon={<RotateCcw size={13} />} onClick={() => { setRestoreTarget(viewing); setViewing(null); }}>
                Restaurer cette révision
              </Button>
            )}
            <Button variant="primary" onClick={() => setViewing(null)}>Fermer</Button>
          </>
        }
      >
        {viewLoading ? (
          <div className="flex items-center gap-2 py-6 text-xs text-muted"><Spinner size={14} /> Chargement…</div>
        ) : viewError ? (
          <Alert tone="danger">{viewError}</Alert>
        ) : (
          <>
            <p className="mb-2 text-[11px] text-muted">Révision <span className="font-mono">{viewing?.id}</span> — lecture seule. Le fichier actuel n'est pas modifié.</p>
            <pre className="max-h-[58vh] overflow-auto rounded-xl border border-border/70 bg-[rgb(var(--c-input))] p-3 font-mono text-[11.5px] leading-relaxed text-text">{viewContent || '(fichier vide)'}</pre>
          </>
        )}
      </Modal>

      <ConfirmDialog
        open={Boolean(restoreTarget)}
        title="Restaurer cette révision ?"
        message={
          restoreTarget
            ? `Le contenu de ${restoreTarget.path} tel qu'enregistré le ${formatDate(restoreTarget.created_at)} va remplacer la version actuelle. Une nouvelle révision est créée : la version actuelle reste consultable dans l'historique.`
            : ''
        }
        confirmLabel="Restaurer"
        tone="warning"
        loading={restoring}
        onConfirm={() => void confirmRestore()}
        onCancel={() => setRestoreTarget(null)}
      >
        {restoreTarget && (
          <div className="flex items-start gap-2 rounded-lg border border-warning/30 bg-warning/10 px-2.5 py-2 text-[11px] text-text">
            <AlertTriangle size={13} className="mt-0.5 shrink-0 text-warning" />
            <span>Si le fichier est ouvert dans l'éditeur avec des modifications non enregistrées, rechargez-le après la restauration.</span>
          </div>
        )}
      </ConfirmDialog>
    </div>
  );
}
