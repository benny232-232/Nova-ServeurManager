import { useEffect, useRef, useState } from 'react';
import {
  Archive,
  ArchiveRestore,
  Bot,
  Copy,
  Download,
  FolderOpen,
  Plus,
  RefreshCw,
  Trash2,
  Upload,
} from 'lucide-react';
import { Alert, Badge, Button, ConfirmDialog, EmptyState, Input, Modal, Spinner, cn } from '../components/ui';
import { aiApi, type AiProject, type AiProjectTemplate } from '../services/ai';
import { errorMessage, formatBytes, formatDate } from '../services/format';

interface AiProjectsModalProps {
  open: boolean;
  onClose: () => void;
  projects: AiProject[];
  templates: AiProjectTemplate[];
  loading: boolean;
  currentProjectId: string | null;
  canUse: boolean;
  onOpenProject: (id: string) => void | Promise<void>;
  onProjectsChanged: (preferId?: string) => Promise<void> | void;
}

const FALLBACK_TEMPLATES: AiProjectTemplate[] = [
  { id: 'nova', name: 'Projet NOVA (complet)', description: 'Projet d’apprentissage complet : neurone artificiel, réseau multicouche, entraînement, datasets XOR et régression, script de test, documentation.' },
  { id: 'blank', name: 'Projet vide', description: 'Structure minimale (README, dossier data) pour partir de zéro.' },
];

export function AiProjectsModal({ open, onClose, projects, templates, loading, currentProjectId, canUse, onOpenProject, onProjectsChanged }: AiProjectsModalProps) {
  const [tab, setTab] = useState<'list' | 'create'>('list');
  const [showArchived, setShowArchived] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [actionId, setActionId] = useState<string | null>(null);

  const [createName, setCreateName] = useState('');
  const [createDescription, setCreateDescription] = useState('');
  const [templateId, setTemplateId] = useState('nova');
  const [creating, setCreating] = useState(false);
  const [createError, setCreateError] = useState<string | null>(null);

  const [importing, setImporting] = useState(false);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<AiProject | null>(null);
  const [deleting, setDeleting] = useState(false);
  const wasOpenRef = useRef(false);
  const templatesRef = useRef(templates);
  templatesRef.current = templates;

  useEffect(() => {
    if (open && !wasOpenRef.current) {
      setTab('list');
      setShowArchived(false);
      setError(null);
      setNotice(null);
      setActionId(null);
      setCreateName('');
      setCreateDescription('');
      setCreateError(null);
      setDeleteTarget(null);
      const available = templatesRef.current.length > 0 ? templatesRef.current : FALLBACK_TEMPLATES;
      setTemplateId(available.find((template) => template.id === 'nova')?.id ?? available[0]?.id ?? 'nova');
    }
    wasOpenRef.current = open;
  }, [open]);

  const templateOptions = templates.length > 0 ? templates : FALLBACK_TEMPLATES;

  const runAction = async (key: string, action: () => Promise<void>) => {
    if (actionId) return;
    setActionId(key);
    setError(null);
    setNotice(null);
    try {
      await action();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setActionId(null);
    }
  };

  const submitCreate = async () => {
    if (creating) return;
    const name = createName.trim();
    if (!name) {
      setCreateError('Donnez un nom au projet.');
      return;
    }
    setCreating(true);
    setCreateError(null);
    try {
      const created = await aiApi.createProject({ name, description: createDescription.trim(), template: templateId });
      await onProjectsChanged(created.id);
      onOpenProject(created.id);
      onClose();
    } catch (err) {
      setCreateError(errorMessage(err));
    } finally {
      setCreating(false);
    }
  };

  const onImportFile = async (file: File | null) => {
    if (fileInputRef.current) fileInputRef.current.value = '';
    if (!file || importing) return;
    setImporting(true);
    setError(null);
    setNotice(null);
    try {
      const imported = await aiApi.importProject(file);
      await onProjectsChanged(imported.id);
      onOpenProject(imported.id);
      onClose();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setImporting(false);
    }
  };

  const duplicateProject = (project: AiProject) =>
    runAction(`dup:${project.id}`, async () => {
      const created = await aiApi.duplicateProject(project.id);
      setNotice(`Projet dupliqué : « ${created.name} ». Il contient le code, les datasets, les modèles et les résultats du projet d'origine.`);
      await onProjectsChanged();
    });

  const toggleArchive = (project: AiProject) =>
    runAction(`archive:${project.id}`, async () => {
      const updated = await aiApi.archiveProject(project.id, !project.archived);
      setNotice(updated.archived ? `Projet « ${updated.name} » archivé : il reste consultable mais ne doit plus être modifié.` : `Projet « ${updated.name} » désarchivé : il est de nouveau utilisable.`);
      await onProjectsChanged(updated.id);
    });

  const exportProject = (project: AiProject) =>
    runAction(`export:${project.id}`, async () => {
      await aiApi.exportProject(project.id);
      setNotice(`Export de « ${project.name} » lancé (.novaproject.zip) : code, datasets, modèles, résultats et documentation (hors .venv, .history et logs).`);
    });

  const confirmDelete = async () => {
    if (!deleteTarget || deleting) return;
    setDeleting(true);
    setError(null);
    setNotice(null);
    try {
      const name = deleteTarget.name;
      await aiApi.deleteProject(deleteTarget.id);
      setDeleteTarget(null);
      setNotice(`Projet supprimé : « ${name} ».`);
      await onProjectsChanged();
    } catch (err) {
      setError(errorMessage(err));
      setDeleteTarget(null);
    } finally {
      setDeleting(false);
    }
  };

  const sorted = [...projects]
    .filter((project) => showArchived || !project.archived)
    .sort((a, b) => Number(b.default) - Number(a.default) || Number(a.archived) - Number(b.archived) || String(b.updated_at ?? '').localeCompare(String(a.updated_at ?? '')));
  const archivedCount = projects.filter((project) => project.archived).length;

  return (
    <>
      <Modal
        open={open}
        onClose={creating || importing ? () => undefined : onClose}
        title="Projets NOVA AI Studio"
        subtitle="Chaque projet est isolé dans NOVA_DATA_DIR/ai/projects/<id> : code, données, modèles, résultats, logs et documentation."
        icon={<FolderOpen size={17} />}
        size="xl"
        footer={
          <>
            <input
              ref={fileInputRef}
              type="file"
              id="ai-project-import-input"
              accept=".zip,.novaproject.zip,application/zip"
              className="sr-only"
              onChange={(event) => void onImportFile(event.target.files?.[0] ?? null)}
            />
            <Button variant="secondary" icon={<Upload size={14} />} loading={importing} disabled={!canUse || creating} onClick={() => fileInputRef.current?.click()} title="Importer une archive .novaproject.zip exportée depuis NOVA AI Studio">
              Importer un projet
            </Button>
            <Button variant="secondary" onClick={onClose} disabled={creating || importing}>Fermer</Button>
            {tab === 'list' ? (
              <Button variant="primary" icon={<Plus size={14} />} disabled={!canUse} onClick={() => { setTab('create'); setCreateError(null); }}>
                Nouveau projet
              </Button>
            ) : (
              <Button variant="secondary" onClick={() => setTab('list')} disabled={creating}>Retour à la liste</Button>
            )}
          </>
        }
      >
        {error && <Alert tone="danger" title="Projets" className="mb-3">{error}</Alert>}
        {notice && <Alert tone="success" className="mb-3">{notice}</Alert>}
        {!canUse && (
          <Alert tone="warning" title="Lecture seule" className="mb-3">
            Votre compte peut ouvrir et consulter les projets, mais pas les créer, les importer, les dupliquer, les archiver, les exporter ou les supprimer (permission <code className="font-mono">ai.use</code> requise).
          </Alert>
        )}

        {tab === 'list' ? (
          <div className="space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex flex-wrap items-center gap-2 text-[11px] text-muted">
                <span>{projects.length} projet(s) · {projects.filter((project) => !project.archived).length} actif(s){archivedCount > 0 ? ` · ${archivedCount} archivé(s)` : ''}</span>
                {archivedCount > 0 && (
                  <label className="flex cursor-pointer items-center gap-1.5 text-[11px] text-muted">
                    <input type="checkbox" className="h-3.5 w-3.5 accent-[rgb(var(--c-primary))]" checked={showArchived} onChange={(event) => setShowArchived(event.target.checked)} />
                    Afficher les projets archivés
                  </label>
                )}
              </div>
              <Button size="sm" variant="ghost" icon={<RefreshCw size={13} />} disabled={loading} onClick={() => void onProjectsChanged(currentProjectId ?? undefined)}>
                Actualiser
              </Button>
            </div>

            {loading && projects.length === 0 ? (
              <div className="flex items-center gap-2 py-6 text-xs text-muted"><Spinner size={14} /> Chargement des projets…</div>
            ) : sorted.length === 0 ? (
              <EmptyState
                icon={<FolderOpen size={20} />}
                title="Aucun projet"
                description={showArchived ? 'Aucun projet archivé.' : 'Créez un projet (par exemple le projet NOVA complet avec neurone, réseau et datasets d’exemple) pour commencer à développer votre IA.'}
                action={canUse ? <Button variant="primary" icon={<Plus size={14} />} onClick={() => setTab('create')}>Créer un projet</Button> : undefined}
              />
            ) : (
              <div className="grid gap-3 md:grid-cols-2">
                {sorted.map((project) => {
                  const isCurrent = project.id === currentProjectId;
                  const archived = project.archived;
                  const busy = Boolean(actionId && actionId.endsWith(`:${project.id}`));
                  return (
                    <article key={project.id} className={cn('flex flex-col rounded-2xl border p-3.5 transition-colors', isCurrent ? 'border-primary/55 bg-primary/10' : 'border-border/70 bg-surface/40 hover:border-primary/30')}>
                      <div className="flex items-start justify-between gap-2">
                        <div className="min-w-0">
                          <p className="flex flex-wrap items-center gap-1.5 text-sm font-semibold text-text">
                            <span className="truncate">{project.name}</span>
                            {project.default && <Badge tone="primary">par défaut</Badge>}
                            {isCurrent && <Badge tone="success" dot>Projet ouvert</Badge>}
                            {archived && <Badge tone="warning">Archivé</Badge>}
                          </p>
                          <p className="mt-0.5 truncate font-mono text-[10px] text-muted">ai/projects/{project.id}</p>
                        </div>
                        {project.git && <Badge tone="muted" className="shrink-0">Git</Badge>}
                      </div>

                      <p className="mt-2 line-clamp-2 min-h-[32px] text-[11.5px] leading-relaxed text-muted">{project.description || 'Aucune description.'}</p>

                      <div className="mt-2 grid grid-cols-5 gap-1 text-center">
                        {[
                          { label: 'Fichiers .py', value: project.python_files },
                          { label: 'Datasets', value: project.datasets_count },
                          { label: 'Modèles', value: project.models_count },
                          { label: 'Runs', value: project.runs_count },
                          { label: 'Taille', value: formatBytes(project.size_bytes) },
                        ].map((stat) => (
                          <div key={stat.label} className="rounded-lg border border-border/60 bg-card/60 px-1 py-1.5">
                            <p className="truncate font-mono text-[11px] font-semibold text-text">{stat.value}</p>
                            <p className="truncate text-[9px] uppercase tracking-wide text-muted">{stat.label}</p>
                          </div>
                        ))}
                      </div>

                      <p className="mt-2 text-[10.5px] text-muted">
                        créé {formatDate(project.created_at)}{project.created_by ? ` par ${project.created_by}` : ''} · modifié {formatDate(project.updated_at)}
                      </p>

                      <div className="mt-3 flex flex-wrap items-center gap-1 border-t border-border/60 pt-2.5">
                        <Button
                          size="sm"
                          variant="primary"
                          icon={<FolderOpen size={12} />}
                          disabled={Boolean(actionId) || (archived && !isCurrent) || importing || creating}
                          title={archived && !isCurrent ? 'Projet archivé : désarchivez-le pour l’ouvrir' : 'Ouvrir ce projet dans l’espace de travail'}
                          onClick={() => { void onOpenProject(project.id); onClose(); }}
                          className="px-2 py-1 text-[11px]"
                        >
                          {isCurrent ? 'Revenir au projet' : 'Ouvrir'}
                        </Button>
                        {canUse && (
                          <>
                            <Button size="sm" variant="ghost" icon={<Copy size={12} />} loading={actionId === `dup:${project.id}`} disabled={Boolean(actionId)} onClick={() => void duplicateProject(project)} className="px-2 py-1 text-[11px]">
                              Dupliquer
                            </Button>
                            <Button size="sm" variant="ghost" icon={<Download size={12} />} loading={actionId === `export:${project.id}`} disabled={Boolean(actionId)} onClick={() => void exportProject(project)} className="px-2 py-1 text-[11px]">
                              Exporter
                            </Button>
                            <Button
                              size="sm"
                              variant="ghost"
                              icon={archived ? <ArchiveRestore size={12} /> : <Archive size={12} />}
                              loading={actionId === `archive:${project.id}`}
                              disabled={Boolean(actionId) || (project.default && !archived)}
                              title={project.default && !archived ? 'Le projet par défaut ne peut pas être archivé' : archived ? 'Désarchiver ce projet' : 'Archiver ce projet'}
                              onClick={() => void toggleArchive(project)}
                              className="px-2 py-1 text-[11px]"
                            >
                              {archived ? 'Désarchiver' : 'Archiver'}
                            </Button>
                            <Button
                              size="sm"
                              variant="ghost"
                              icon={<Trash2 size={12} />}
                              disabled={Boolean(actionId) || project.default}
                              title={project.default ? 'Le projet par défaut ne peut pas être supprimé' : 'Supprimer définitivement ce projet et tous ses fichiers'}
                              onClick={() => setDeleteTarget(project)}
                              className="px-2 py-1 text-[11px] text-danger hover:text-danger"
                              aria-label={`Supprimer le projet ${project.name}`}
                            />
                          </>
                        )}
                        {busy && <Spinner size={12} className="ml-1 text-muted" />}
                      </div>
                    </article>
                  );
                })}
              </div>
            )}
            <p className="text-[10.5px] leading-relaxed text-muted">
              Exporter produit une archive <span className="font-mono">.novaproject.zip</span> réimportable sur un autre serveur NOVA (code, datasets, modèles, résultats, logs, documentation ; les environnements virtuels <span className="font-mono">.venv</span> sont recréés localement). Le projet par défaut « NOVA » ne peut être ni archivé ni supprimé.
            </p>
          </div>
        ) : (
          <div className="space-y-3">
            {createError && <Alert tone="danger" title="Création impossible">{createError}</Alert>}
            <div className="grid gap-3 sm:grid-cols-2">
              <Input label="Nom du projet" id="ai-project-create-name" value={createName} onChange={(event) => setCreateName(event.target.value)} placeholder="ex. Classificateur de fleurs" maxLength={60} autoFocus />
              <Input label="Description (optionnel)" id="ai-project-create-desc" value={createDescription} onChange={(event) => setCreateDescription(event.target.value)} placeholder="But du projet, données, remarques…" maxLength={300} />
            </div>
            <div>
              <p className="label">Modèle de départ</p>
              <div className="grid gap-2 sm:grid-cols-2">
                {templateOptions.map((template) => {
                  const active = template.id === templateId;
                  return (
                    <button
                      key={template.id}
                      type="button"
                      onClick={() => setTemplateId(template.id)}
                      aria-pressed={active}
                      className={cn('flex items-start gap-2.5 rounded-xl border px-3 py-2.5 text-left transition-colors', active ? 'border-primary/60 bg-primary/10' : 'border-border/70 bg-surface/40 hover:border-primary/35 hover:bg-card')}
                    >
                      <span className={cn('mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-lg', active ? 'bg-primary/20 text-primary' : 'bg-input text-muted')}>
                        <Bot size={14} />
                      </span>
                      <span className="min-w-0">
                        <span className="block text-xs font-semibold text-text">{template.name}</span>
                        <span className="mt-0.5 block text-[10.5px] leading-snug text-muted">{template.description}</span>
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>
            <div className="rounded-xl border border-border/70 bg-surface/40 px-3 py-2.5 text-[11px] leading-relaxed text-muted">
              Le projet est créé dans <span className="font-mono text-text">NOVA_DATA_DIR/ai/projects/</span> avec ses dossiers <span className="font-mono">data/</span>, <span className="font-mono">models/</span>, <span className="font-mono">results/</span>, <span className="font-mono">logs/</span> et <span className="font-mono">docs/</span>. Un dépôt Git local est initialisé si Git est disponible. Le projet « NOVA » par défaut contient déjà les niveaux 1 à 4 : neurone, réseau multicouche, entraînement XOR et régression.
            </div>
            <div className="flex flex-wrap items-center justify-end gap-2 border-t border-border/60 pt-3">
              <Button variant="secondary" disabled={creating} onClick={() => setTab('list')}>Annuler</Button>
              <Button variant="primary" icon={<Plus size={14} />} loading={creating} disabled={!canUse || !createName.trim()} onClick={() => void submitCreate()}>
                Créer le projet
              </Button>
            </div>
          </div>
        )}
      </Modal>

      <ConfirmDialog
        open={Boolean(deleteTarget)}
        title="Supprimer ce projet ?"
        message={
          deleteTarget
            ? `Le projet « ${deleteTarget.name} » et TOUS ses fichiers (code, datasets, modèles, résultats, historique, logs, environnement virtuel) seront supprimés définitivement. Cette action est irréversible : exportez le projet avant si vous voulez le conserver.`
            : ''
        }
        confirmLabel="Supprimer définitivement"
        tone="danger"
        loading={deleting}
        onConfirm={() => void confirmDelete()}
        onCancel={() => setDeleteTarget(null)}
      />
    </>
  );
}
