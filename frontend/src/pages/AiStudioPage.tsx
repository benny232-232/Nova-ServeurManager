import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Activity,
  Bot,
  Box,
  BrainCircuit,
  ChevronDown,
  ChevronUp,
  Code2,
  Copy,
  Cpu,
  Database,
  FileCode2,
  FilePlus2,
  FolderOpen,
  History,
  Lock,
  RefreshCw,
  Save,
  SquareTerminal,
  X,
} from 'lucide-react';
import { Alert, Badge, Button, Card, ConfirmDialog, EmptyState, PageHeader, Spinner, Tabs, cn } from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import { aiApi, type AiProject, type AiProjectTemplate, type AiStatus, type AiTreeNode } from '../services/ai';
import { errorMessage } from '../services/format';
import { AiAssistantPanel } from '../ai/AiAssistantPanel';
import { AiCodeEditor, type EditorTab } from '../ai/AiCodeEditor';
import { AiDatasetsPanel } from '../ai/AiDatasetsPanel';
import { AiExplorer } from '../ai/AiExplorer';
import { AiHistoryPanel } from '../ai/AiHistoryPanel';
import { AiModelsPanel } from '../ai/AiModelsPanel';
import { AiNetworkPanel, type NetworkSelection } from '../ai/AiNetworkPanel';
import { AiProjectsModal } from '../ai/AiProjectsModal';
import { AiResourcesPanel } from '../ai/AiResourcesPanel';
import { AiTerminal, type AiTerminalHandle } from '../ai/AiTerminal';
import { AiTrainingPanel } from '../ai/AiTrainingPanel';
import { extractPythonSymbols, monacoLanguageFor, setAiProjectSymbols } from '../ai/monaco';
import { AiPanelBoundary, PromptModal } from '../ai/shared';

type MainTab = 'editor' | 'datasets' | 'training' | 'models' | 'history' | 'assistant' | 'resources';
type RightTab = 'network' | 'training';
type PromptKind = 'create-file' | 'create-dir' | 'rename' | 'save-as';

interface PromptState {
  kind: PromptKind;
  title: string;
  label: string;
  description?: string;
  initialValue: string;
  placeholder?: string;
  confirmLabel: string;
  parentDir?: string;
  node?: AiTreeNode;
}

export default function AiStudioPage() {
  const { hasPerm, user } = useAuth();
  const t = useT();
  const canView = hasPerm('ai.view');
  const canUse = hasPerm('ai.use');

  const [status, setStatus] = useState<AiStatus | null>(null);
  const [statusLoading, setStatusLoading] = useState(true);
  const [statusError, setStatusError] = useState<string | null>(null);

  const [projects, setProjects] = useState<AiProject[]>([]);
  const [templates, setTemplates] = useState<AiProjectTemplate[]>([]);
  const [projectsLoading, setProjectsLoading] = useState(false);
  const [projectsError, setProjectsError] = useState<string | null>(null);
  const [currentProjectId, setCurrentProjectId] = useState<string | null>(null);
  const [projectsOpen, setProjectsOpen] = useState(false);

  const [mainTab, setMainTab] = useState<MainTab>('editor');
  const [rightTab, setRightTab] = useState<RightTab>('network');
  const [terminalOpen, setTerminalOpen] = useState(true);

  const [tree, setTree] = useState<AiTreeNode[]>([]);
  const [treeLoading, setTreeLoading] = useState(false);
  const [treeError, setTreeError] = useState<string | null>(null);

  const [openTabs, setOpenTabs] = useState<EditorTab[]>([]);
  const [activePath, setActivePath] = useState<string | null>(null);
  const [openingPath, setOpeningPath] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [workspaceError, setWorkspaceError] = useState<string | null>(null);
  const [editorNotice, setEditorNotice] = useState<string | null>(null);

  const [selectedRunId, setSelectedRunId] = useState<string | null>(null);
  const [networkSelection, setNetworkSelection] = useState<NetworkSelection | null>(null);

  const [prompt, setPrompt] = useState<PromptState | null>(null);
  const [promptLoading, setPromptLoading] = useState(false);
  const [promptError, setPromptError] = useState<string | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<AiTreeNode | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [closeTarget, setCloseTarget] = useState<string | null>(null);

  const currentProjectIdRef = useRef<string | null>(null);
  const openTabsRef = useRef<EditorTab[]>([]);
  const activePathRef = useRef<string | null>(null);
  const savingRef = useRef(false);
  const terminalRef = useRef<AiTerminalHandle | null>(null);

  openTabsRef.current = openTabs;

  const currentProject = useMemo(() => projects.find((project) => project.id === currentProjectId) ?? null, [projects, currentProjectId]);
  const activeTab = useMemo(() => openTabs.find((tab) => tab.path === activePath) ?? null, [openTabs, activePath]);
  const activeTabRef = useRef<EditorTab | null>(null);
  activeTabRef.current = activeTab;
  const dirty = Boolean(activeTab && activeTab.content !== activeTab.saved);
  const editorReadOnly = !canUse || Boolean(activeTab?.readOnly);

  /* ------------------------------------------------------------------ Statut du module */
  const loadStatus = useCallback(async () => {
    setStatusLoading(true);
    try {
      const response = await aiApi.status();
      setStatus(response);
      setStatusError(null);
    } catch (err) {
      setStatusError(errorMessage(err));
    } finally {
      setStatusLoading(false);
    }
  }, []);

  useEffect(() => {
    if (canView) void loadStatus();
    else setStatusLoading(false);
  }, [canView, loadStatus]);

  /* ------------------------------------------------------------------ Projets */
  const refreshProjects = useCallback(async (preferId?: string) => {
    setProjectsLoading(true);
    try {
      const response = await aiApi.listProjects();
      const projectList = Array.isArray(response.projects) ? response.projects : [];
      setProjects(projectList);
      setTemplates(Array.isArray(response.templates) ? response.templates : []);
      const exists = (id: string | null | undefined): id is string => Boolean(id && projectList.some((project) => project.id === id));
      const current = currentProjectIdRef.current;
      const nextId = exists(preferId)
        ? preferId
        : exists(current)
          ? current
          : projectList.find((project) => project.default)?.id ?? projectList.find((project) => !project.archived)?.id ?? projectList[0]?.id ?? null;
      currentProjectIdRef.current = nextId;
      setCurrentProjectId(nextId);
      setProjectsError(null);
    } catch (err) {
      setProjectsError(errorMessage(err));
    } finally {
      setProjectsLoading(false);
    }
  }, []);

  useEffect(() => {
    if (canView && status?.enabled) void refreshProjects();
  }, [canView, status?.enabled, refreshProjects]);

  /* ------------------------------------------------------------------ Arborescence */
  const loadTree = useCallback(async () => {
    const pid = currentProjectIdRef.current;
    if (!pid) {
      setTree([]);
      return;
    }
    setTreeLoading(true);
    try {
      const response = await aiApi.tree(pid);
      if (currentProjectIdRef.current !== pid) return;
      setTree(Array.isArray(response.tree) ? response.tree : []);
      setTreeError(null);
    } catch (err) {
      if (currentProjectIdRef.current !== pid) return;
      setTreeError(errorMessage(err));
    } finally {
      if (currentProjectIdRef.current === pid) setTreeLoading(false);
    }
  }, []);

  // Changement de projet : remise à zéro de l'espace de travail.
  useEffect(() => {
    if (!currentProjectId) {
      setTree([]);
      openTabsRef.current = [];
      activePathRef.current = null;
      setOpenTabs([]);
      setActivePath(null);
      return;
    }
    openTabsRef.current = [];
    activePathRef.current = null;
    setOpenTabs([]);
    setActivePath(null);
    setTree([]);
    setTreeError(null);
    setMainTab('editor');
    setRightTab('network');
    setTerminalOpen(true);
    setSelectedRunId(null);
    setNetworkSelection(null);
    setWorkspaceError(null);
    setEditorNotice(null);
    setPrompt(null);
    setPromptError(null);
    setDeleteTarget(null);
    setCloseTarget(null);
    setOpeningPath(null);
    void loadTree();
  }, [currentProjectId, loadTree]);

  // Disparition automatique du message de confirmation.
  useEffect(() => {
    if (!editorNotice) return;
    const timer = window.setTimeout(() => setEditorNotice(null), 6500);
    return () => window.clearTimeout(timer);
  }, [editorNotice]);

  /* ------------------------------------------------------------------ Onglets & fichiers */
  const openFile = useCallback(async (path: string) => {
    const pid = currentProjectIdRef.current;
    if (!pid) return;
    if (openTabsRef.current.some((tab) => tab.path === path)) {
      activePathRef.current = path;
      setActivePath(path);
      return;
    }
    setOpeningPath(path);
    try {
      const file = await aiApi.readFile(pid, path);
      if (currentProjectIdRef.current !== pid) return;
      setOpenTabs((prev) => {
        if (prev.some((tab) => tab.path === path)) return prev;
        return [
          ...prev,
          {
            path,
            content: file.content,
            saved: file.content,
            language: file.language || monacoLanguageFor(path),
            readOnly: !file.editable,
          },
        ];
      });
      activePathRef.current = path;
      setActivePath(path);
      setWorkspaceError(null);
    } catch (err) {
      setWorkspaceError(errorMessage(err));
    } finally {
      setOpeningPath((current) => (current === path ? null : current));
    }
  }, []);

  const handleEditorChange = useCallback((path: string, content: string) => {
    setOpenTabs((prev) => prev.map((tab) => (tab.path === path ? { ...tab, content } : tab)));
  }, []);

  const removeTab = useCallback((path: string) => {
    const tabs = openTabsRef.current;
    const index = tabs.findIndex((tab) => tab.path === path);
    if (index < 0) return;
    const next = tabs.filter((tab) => tab.path !== path);
    openTabsRef.current = next;
    setOpenTabs(next);
    if (activePathRef.current === path) {
      const nextActive = next.length === 0 ? null : next[Math.min(index, next.length - 1)]?.path ?? null;
      activePathRef.current = nextActive;
      setActivePath(nextActive);
    }
  }, []);

  const removeTabsUnder = useCallback((target: string) => {
    const isUnder = (path: string) => path === target || path.startsWith(`${target}/`);
    const tabs = openTabsRef.current;
    const next = tabs.filter((tab) => !isUnder(tab.path));
    if (next.length === tabs.length) return;
    openTabsRef.current = next;
    setOpenTabs(next);
    if (activePathRef.current && isUnder(activePathRef.current)) {
      const nextActive = next[0]?.path ?? null;
      activePathRef.current = nextActive;
      setActivePath(nextActive);
    }
  }, []);

  const closeTab = useCallback(
    (path: string) => {
      const tab = openTabsRef.current.find((item) => item.path === path);
      if (!tab) return;
      if (tab.content !== tab.saved) {
        setCloseTarget(path);
        return;
      }
      removeTab(path);
    },
    [removeTab],
  );

  const saveActive = useCallback(async () => {
    const pid = currentProjectIdRef.current;
    const tab = activeTabRef.current;
    if (!pid || !tab || tab.readOnly || !canUse || savingRef.current) return;
    if (tab.content === tab.saved) return;
    savingRef.current = true;
    setSaving(true);
    const targetPath = tab.path;
    const content = tab.content;
    try {
      const response = await aiApi.writeFile(pid, targetPath, content, 'Sauvegarde depuis l’éditeur');
      if (currentProjectIdRef.current !== pid) return;
      setOpenTabs((prev) => prev.map((item) => (item.path === targetPath ? { ...item, saved: content } : item)));
      setWorkspaceError(null);
      setEditorNotice(`« ${targetPath} » enregistré (révision ${response.revision}).`);
      void loadTree();
    } catch (err) {
      if (currentProjectIdRef.current === pid) setWorkspaceError(errorMessage(err));
    } finally {
      savingRef.current = false;
      setSaving(false);
    }
  }, [canUse, loadTree]);

  const applyRenamed = useCallback((from: string, to: string) => {
    setOpenTabs((prev) =>
      prev.map((tab) => {
        if (tab.path === from) return { ...tab, path: to, language: monacoLanguageFor(to) };
        if (tab.path.startsWith(`${from}/`)) {
          const newPath = `${to}${tab.path.slice(from.length)}`;
          return { ...tab, path: newPath, language: monacoLanguageFor(newPath) };
        }
        return tab;
      }),
    );
    const current = activePathRef.current;
    if (current && (current === from || current.startsWith(`${from}/`))) {
      const nextActive = current === from ? to : `${to}${current.slice(from.length)}`;
      activePathRef.current = nextActive;
      setActivePath(nextActive);
    }
  }, []);

  /* ------------------------------------------------------------------ Invites (fichiers / dossiers) */
  const openPrompt = useCallback((state: PromptState) => {
    setPromptError(null);
    setPromptLoading(false);
    setPrompt(state);
  }, []);

  const promptForCreate = useCallback(
    (kind: 'file' | 'dir', parentDir: string) => {
      openPrompt({
        kind: kind === 'file' ? 'create-file' : 'create-dir',
        title: kind === 'file' ? 'Nouveau fichier' : 'Nouveau dossier',
        label: kind === 'file' ? 'Nom du fichier' : 'Nom du dossier',
        description: parentDir ? `Emplacement : ${parentDir}/ (dans le projet).` : 'Emplacement : racine du projet.',
        initialValue: '',
        placeholder: kind === 'file' ? 'ex. script.py' : 'ex. essais',
        confirmLabel: 'Créer',
        parentDir,
      });
    },
    [openPrompt],
  );

  const handleRenameRequest = useCallback(
    (node: AiTreeNode) => {
      openPrompt({
        kind: 'rename',
        title: 'Renommer',
        label: 'Nouveau nom',
        description: `Élément : ${node.path}${node.type === 'dir' ? ' (dossier : tous les fichiers à l’intérieur sont renommés)' : ''}.`,
        initialValue: node.name,
        confirmLabel: 'Renommer',
        node,
      });
    },
    [openPrompt],
  );

  const openSaveAs = useCallback(() => {
    const tab = activeTabRef.current;
    if (!tab || !canUse) return;
    const slash = tab.path.lastIndexOf('/');
    const dir = slash >= 0 ? tab.path.slice(0, slash) : '';
    const base = slash >= 0 ? tab.path.slice(slash + 1) : tab.path;
    const dot = base.lastIndexOf('.');
    const copyName = dot > 0 ? `${base.slice(0, dot)}_copie${base.slice(dot)}` : `${base}_copie`;
    openPrompt({
      kind: 'save-as',
      title: 'Enregistrer sous',
      label: 'Chemin du nouveau fichier dans le projet',
      description: `Le contenu actuel de ${tab.path} sera enregistré dans ce fichier. Les dossiers sont séparés par « / » ; l'onglet d’origine reste ouvert sans modification.`,
      initialValue: dir ? `${dir}/${copyName}` : copyName,
      placeholder: 'ex. src/script.py',
      confirmLabel: 'Enregistrer sous',
    });
  }, [canUse, openPrompt]);

  const confirmPrompt = async (value: string) => {
    const pid = currentProjectIdRef.current;
    if (!prompt || !pid || promptLoading) return;
    setPromptLoading(true);
    setPromptError(null);
    try {
      if (prompt.kind === 'create-file') {
        const path = prompt.parentDir ? `${prompt.parentDir}/${value}` : value;
        const content = value.toLowerCase().endsWith('.py') ? '"""Nouveau script Python — NOVA AI Studio."""\n\n' : '';
        await aiApi.createEntry(pid, path, 'file', content);
        setPrompt(null);
        await loadTree();
        await openFile(path);
      } else if (prompt.kind === 'create-dir') {
        const path = prompt.parentDir ? `${prompt.parentDir}/${value}` : value;
        await aiApi.createEntry(pid, path, 'dir');
        setPrompt(null);
        await loadTree();
      } else if (prompt.kind === 'rename' && prompt.node) {
        const response = await aiApi.renameEntry(pid, prompt.node.path, value);
        applyRenamed(prompt.node.path, response.to);
        setPrompt(null);
        await loadTree();
      } else if (prompt.kind === 'save-as') {
        const tab = activeTabRef.current;
        if (!tab) {
          setPromptError('Aucun fichier actif à enregistrer.');
          return;
        }
        const content = tab.content;
        const response = await aiApi.writeFile(pid, value, content, 'Enregistrer sous');
        if (currentProjectIdRef.current === pid) {
          if (openTabsRef.current.some((item) => item.path === value)) {
            setOpenTabs((prev) => prev.map((item) => (item.path === value ? { ...item, content, saved: content, language: monacoLanguageFor(value), readOnly: false } : item)));
          } else {
            const next = [...openTabsRef.current, { path: value, content, saved: content, language: monacoLanguageFor(value), readOnly: false }];
            openTabsRef.current = next;
            setOpenTabs(next);
          }
          activePathRef.current = value;
          setActivePath(value);
          setEditorNotice(`Fichier enregistré sous « ${value} » (révision ${response.revision}).`);
        }
        setPrompt(null);
        await loadTree();
      }
    } catch (err) {
      setPromptError(errorMessage(err));
    } finally {
      setPromptLoading(false);
    }
  };

  /* ------------------------------------------------------------------ Actions explorateur */
  const handleDuplicate = useCallback(
    async (node: AiTreeNode) => {
      const pid = currentProjectIdRef.current;
      if (!pid || !canUse) return;
      setWorkspaceError(null);
      try {
        const response = await aiApi.duplicateEntry(pid, node.path);
        setEditorNotice(`Copie créée : ${response.to}.`);
        await loadTree();
        if (node.type === 'file') void openFile(response.to);
      } catch (err) {
        setWorkspaceError(errorMessage(err));
      }
    },
    [canUse, loadTree, openFile],
  );

  const confirmDeleteNode = async () => {
    const node = deleteTarget;
    const pid = currentProjectIdRef.current;
    if (!node || !pid || deleting) return;
    setDeleting(true);
    try {
      await aiApi.deleteEntry(pid, node.path);
      removeTabsUnder(node.path);
      setDeleteTarget(null);
      setEditorNotice(`Supprimé : ${node.path}.`);
      await loadTree();
    } catch (err) {
      setDeleteTarget(null);
      setWorkspaceError(errorMessage(err));
    } finally {
      setDeleting(false);
    }
  };

  const handleTerminalFinished = useCallback(() => {
    void loadTree();
  }, [loadTree]);

  /* ------------------------------------------------------------------ Histoire / restauration */
  const reloadCleanTabs = useCallback(async () => {
    const pid = currentProjectIdRef.current;
    if (!pid) return;
    const cleanPaths = openTabsRef.current.filter((tab) => tab.content === tab.saved).map((tab) => tab.path);
    for (const path of cleanPaths) {
      try {
        const file = await aiApi.readFile(pid, path);
        if (currentProjectIdRef.current !== pid) return;
        setOpenTabs((prev) => prev.map((tab) => (tab.path === path && tab.content === tab.saved ? { ...tab, content: file.content, saved: file.content, language: file.language || tab.language } : tab)));
      } catch {
        // fichier supprimé ou illisible : l'onglet reste tel quel
      }
    }
  }, []);

  const handleRestored = useCallback(() => {
    void loadTree();
    void reloadCleanTabs();
  }, [loadTree, reloadCleanTabs]);

  /* ------------------------------------------------------------------ Navigation entre panneaux */
  const handleSelectRun = useCallback((runId: string | null) => {
    setSelectedRunId(runId);
    if (runId) setNetworkSelection({ type: 'run', id: runId });
  }, []);

  const handleOpenNetwork = useCallback(
    (runId: string) => {
      setSelectedRunId(runId);
      setNetworkSelection({ type: 'run', id: runId });
      setRightTab('network');
      setMainTab('editor');
      window.scrollTo({ top: 0, behavior: 'smooth' });
    },
    [],
  );

  const handleNetworkFromModels = useCallback((selection: NetworkSelection) => {
    setNetworkSelection(selection);
    setRightTab('network');
    setMainTab('editor');
    window.scrollTo({ top: 0, behavior: 'smooth' });
  }, []);

  const handleOpenFromHistory = useCallback(
    (path: string) => {
      setMainTab('editor');
      void openFile(path);
    },
    [openFile],
  );

  const handleInsertSnippet = useCallback(
    (snippet: string) => {
      const tab = activeTabRef.current;
      if (!tab) {
        setWorkspaceError("Aucun fichier ouvert : ouvrez un fichier dans l'éditeur avant d'insérer une suggestion.");
        return;
      }
      if (!canUse || tab.readOnly) {
        setWorkspaceError("Ce fichier n'est pas modifiable avec votre compte (lecture seule ou permission ai.use absente).");
        return;
      }
      const base = tab.content.replace(/\s+$/, '');
      const nextContent = base ? `${base}\n\n${snippet}\n` : `${snippet}\n`;
      setOpenTabs((prev) => prev.map((item) => (item.path === tab.path ? { ...item, content: nextContent } : item)));
      setMainTab('editor');
      setEditorNotice("Suggestion insérée à la fin du fichier ouvert (non enregistrée). Relisez-la, adaptez-la puis enregistrez avec Ctrl+S : rien n'est appliqué automatiquement.");
    },
    [canUse],
  );

  /* ------------------------------------------------------------------ Complétion Monaco (symboles des fichiers ouverts) */
  useEffect(() => {
    const files = openTabs
      .filter((tab) => tab.path.toLowerCase().endsWith('.py'))
      .slice(0, 16)
      .map((tab) => ({ path: tab.path, content: tab.content }));
    setAiProjectSymbols(files.length > 0 ? extractPythonSymbols(files) : []);
  }, [openTabs]);

  /* ------------------------------------------------------------------ Raccourcis clavier globaux */
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
      const key = event.key.toLowerCase();
      if (key === 's') {
        event.preventDefault();
        if (event.shiftKey) openSaveAs();
        else void saveActive();
      } else if (event.key === '`') {
        event.preventDefault();
        if (mainTab === 'editor') setTerminalOpen((value) => !value);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [mainTab, openSaveAs, saveActive]);

  /* ------------------------------------------------------------------ Rendu */
  return (
    <div className="space-y-4">
      <PageHeader
        title={t('nav.ai')}
        icon={<BrainCircuit size={22} />}
        subtitle="Environnement intégré de développement d’IA : éditeur Python, datasets, entraînement NumPy, visualisation du réseau, modèles, historique et assistant local."
        badge={
          status ? (
            <Badge tone={status.enabled ? 'success' : 'warning'} dot pulse={status.enabled}>
              {status.enabled ? 'Module actif' : 'Module désactivé'}
            </Badge>
          ) : undefined
        }
        actions={
          status?.enabled && canView ? (
            <>
              <Button variant="secondary" icon={<RefreshCw size={14} />} onClick={() => { void loadStatus(); void refreshProjects(currentProjectIdRef.current ?? undefined); }} title="Actualiser l’état du module et la liste des projets">
                Actualiser
              </Button>
              <Button variant="primary" icon={<FolderOpen size={15} />} onClick={() => setProjectsOpen(true)}>
                Projets
              </Button>
            </>
          ) : undefined
        }
      />

      {!canView ? (
        <Alert tone="danger" title="Accès refusé">
          Votre compte ({user?.username ?? 'inconnu'}) n’a pas la permission <code className="font-mono">ai.view</code> requise pour ouvrir NOVA AI Studio. Demandez à un administrateur de l’ajouter à votre rôle.
        </Alert>
      ) : statusLoading && !status ? (
        <Card>
          <div className="flex items-center gap-2 py-6 text-xs text-muted"><Spinner size={15} /> Chargement de NOVA AI Studio…</div>
        </Card>
      ) : statusError && !status ? (
        <Card>
          <Alert
            tone="danger"
            title="NOVA AI Studio indisponible"
            action={<Button size="sm" variant="secondary" icon={<RefreshCw size={13} />} onClick={() => void loadStatus()}>Réessayer</Button>}
          >
            {statusError}
          </Alert>
        </Card>
      ) : !status ? null : !status.enabled ? (
        <Card>
          <Alert tone="warning" title="NOVA AI Studio est désactivé">
            Le module est désactivé dans la configuration du serveur (<code className="font-mono">NOVA_AI_ENABLED=false</code> dans le fichier <code className="font-mono">.env</code>). Activez-le puis redémarrez le service NOVA pour utiliser l’éditeur, les datasets et les entraînements.
          </Alert>
        </Card>
      ) : (
        <>
          {/* Bandeau projet + environnement */}
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-border/70 bg-surface/50 px-3.5 py-2.5">
            <div className="flex min-w-0 flex-wrap items-center gap-2">
              <span className="text-[10.5px] font-semibold uppercase tracking-wider text-muted">Projet</span>
              {currentProject ? (
                <>
                  <span className="text-sm font-semibold text-text">{currentProject.name}</span>
                  {currentProject.default && <Badge tone="primary">par défaut</Badge>}
                  {currentProject.archived && <Badge tone="warning">archivé</Badge>}
                  {currentProject.git && <Badge tone="muted">Git</Badge>}
                  <span className="hidden font-mono text-[10.5px] text-muted sm:inline">ai/projects/{currentProject.id}</span>
                </>
              ) : (
                <Spinner size={13} />
              )}
            </div>
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[10.5px] text-muted">
              <span>Python <span className="font-mono text-text">{status.python.version}</span></span>
              <span>NumPy <span className="font-mono text-text">{status.python.numpy ?? 'absent'}</span></span>
              <span>Ruff <span className="font-mono text-text">{status.python.ruff ?? 'absent'}</span></span>
              <span>Git <span className="font-mono text-text">{status.git_available ? 'disponible' : 'indisponible'}</span></span>
              {!canUse && <Badge tone="warning">lecture seule (ai.use requis)</Badge>}
            </div>
          </div>

          {projectsError && (
            <Alert tone="danger" title="Projets" action={<Button size="sm" variant="secondary" icon={<RefreshCw size={13} />} onClick={() => void refreshProjects(currentProjectIdRef.current ?? undefined)}>Réessayer</Button>}>
              {projectsError}
            </Alert>
          )}

          {projectsLoading && !currentProject ? (
            <Card>
              <div className="flex items-center gap-2 py-6 text-xs text-muted"><Spinner size={15} /> Chargement des projets…</div>
            </Card>
          ) : !currentProjectId ? (
            <Card>
              <EmptyState
                icon={<FolderOpen size={20} />}
                title="Aucun projet IA"
                description="Créez un projet pour commencer : le projet NOVA par défaut contient déjà un neurone artificiel, un réseau multicouche, un script d’entraînement et des datasets d’exemple (XOR, régression, phrases)."
                action={canUse ? <Button variant="primary" icon={<FolderOpen size={15} />} onClick={() => setProjectsOpen(true)}>Gérer les projets</Button> : undefined}
              />
            </Card>
          ) : (
            <>
              {currentProject?.archived && (
                <Alert tone="warning" title="Projet archivé">
                  Ce projet est archivé : vous pouvez consulter son code, ses datasets, ses modèles et son historique. Pour le modifier, désarchivez-le depuis « Projets » ou ouvrez un autre projet.
                </Alert>
              )}

              <Tabs
                tabs={[
                  { id: 'editor', label: 'Éditeur', icon: <Code2 size={14} /> },
                  { id: 'datasets', label: 'Données', icon: <Database size={14} /> },
                  { id: 'training', label: 'Entraînement', icon: <Activity size={14} /> },
                  { id: 'models', label: 'Modèles', icon: <Box size={14} /> },
                  { id: 'history', label: 'Historique', icon: <History size={14} /> },
                  { id: 'assistant', label: 'Assistant', icon: <Bot size={14} /> },
                  { id: 'resources', label: 'Ressources', icon: <Cpu size={14} /> },
                ]}
                active={mainTab}
                onChange={(id) => setMainTab(id as MainTab)}
              />

              {/* ------------------------------------------------------------ Espace éditeur (toujours monté pour garder le terminal et les onglets) */}
              <div className={mainTab === 'editor' ? 'space-y-3' : 'hidden'}>
                {workspaceError && (
                  <Alert
                    tone="danger"
                    title="Action impossible"
                    action={<button type="button" className="btn-icon h-7 w-7" aria-label="Fermer le message" onClick={() => setWorkspaceError(null)}><X size={14} /></button>}
                  >
                    {workspaceError}
                  </Alert>
                )}
                {editorNotice && <Alert tone="success">{editorNotice}</Alert>}

                <div className="grid gap-3 lg:grid-cols-[220px_minmax(0,1fr)] 2xl:grid-cols-[230px_minmax(0,1fr)_370px]">
                  {/* Explorateur */}
                  <Card className="h-[420px] overflow-hidden lg:h-[calc(100vh-300px)] lg:max-h-[860px] lg:min-h-[460px]" padded={false}>
                    {treeError ? (
                      <div className="p-3">
                        <Alert tone="danger" title="Arborescence" action={<Button size="sm" variant="secondary" icon={<RefreshCw size={12} />} onClick={() => void loadTree()}>Réessayer</Button>}>
                          {treeError}
                        </Alert>
                      </div>
                    ) : (
                      <AiExplorer
                        tree={tree}
                        loading={treeLoading}
                        activePath={activePath}
                        canUse={canUse}
                        onOpen={(path) => void openFile(path)}
                        onRefresh={() => void loadTree()}
                        onCreate={promptForCreate}
                        onRename={handleRenameRequest}
                        onDuplicate={(node) => void handleDuplicate(node)}
                        onDelete={(node) => setDeleteTarget(node)}
                      />
                    )}
                  </Card>

                  {/* Éditeur + terminal */}
                  <div className="flex min-w-0 flex-col gap-3">
                    <div className="flex flex-wrap items-center gap-1.5 rounded-2xl border border-border/70 bg-surface/50 px-2.5 py-2">
                      <Button size="sm" variant="primary" icon={<Save size={13} />} loading={saving} disabled={!activeTab || !dirty || editorReadOnly} onClick={() => void saveActive()} title="Enregistrer le fichier actif (Ctrl+S)">
                        Enregistrer
                      </Button>
                      <Button size="sm" variant="secondary" icon={<Copy size={13} />} disabled={!activeTab || !canUse || openingPath !== null} onClick={openSaveAs} title="Enregistrer le contenu actif dans un nouveau fichier (Ctrl+Maj+S)">
                        Enregistrer sous
                      </Button>
                      <Button size="sm" variant="ghost" icon={<FilePlus2 size={13} />} disabled={!canUse} onClick={() => promptForCreate('file', '')} title="Créer un fichier à la racine du projet">
                        Nouveau fichier
                      </Button>
                      <span className="mx-1 hidden h-5 w-px bg-border/70 sm:block" />
                      <Button size="sm" variant="ghost" icon={<SquareTerminal size={13} />} onClick={() => setTerminalOpen((value) => !value)} title="Afficher ou masquer le terminal IA (Ctrl+`)">
                        {terminalOpen ? 'Masquer le terminal' : 'Terminal'}
                      </Button>
                      <div className="ml-auto flex flex-wrap items-center gap-1.5">
                        {openingPath && <span className="flex items-center gap-1 text-[10.5px] text-muted"><Spinner size={11} /> Ouverture…</span>}
                        {activeTab && dirty && <Badge tone="warning" dot>Non enregistré</Badge>}
                        {activeTab && !dirty && <Badge tone="success" dot>Enregistré</Badge>}
                        {activeTab && editorReadOnly && <Badge tone="muted"><Lock size={10} /> Lecture seule</Badge>}
                      </div>
                    </div>

                    <Card className="overflow-hidden" padded={false}>
                      {openTabs.length > 0 && (
                        <div className="flex items-stretch overflow-x-auto border-b border-border/60 bg-surface/60" role="tablist" aria-label="Fichiers ouverts">
                          {openTabs.map((tab) => {
                            const isActive = tab.path === activePath;
                            const isDirty = tab.content !== tab.saved;
                            return (
                              <div
                                key={tab.path}
                                className={cn(
                                  'flex min-w-0 shrink-0 items-center gap-1 border-r border-border/60 py-2 pl-2.5 pr-1.5 text-xs transition-colors',
                                  isActive ? 'bg-input text-text shadow-[inset_0_2px_0_rgb(var(--c-primary))]' : 'text-muted hover:bg-card/60 hover:text-text',
                                )}
                              >
                                <button type="button" role="tab" aria-selected={isActive} className="flex min-w-0 items-center gap-1.5 text-left" title={tab.path} onClick={() => setActivePath(tab.path)}>
                                  <FileCode2 size={12} className={tab.path.endsWith('.py') ? 'shrink-0 text-sky-400' : 'shrink-0 text-muted'} />
                                  <span className="max-w-[150px] truncate">{tab.path.split('/').pop()}</span>
                                  {isDirty && <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-warning" title="Modifications non enregistrées" />}
                                  {tab.readOnly && <Lock size={10} className="shrink-0 text-muted" />}
                                </button>
                                <button
                                  type="button"
                                  className="rounded-md p-0.5 text-muted/70 transition-colors hover:bg-surface hover:text-text"
                                  aria-label={`Fermer ${tab.path}`}
                                  title="Fermer l’onglet"
                                  onClick={(event) => {
                                    event.stopPropagation();
                                    closeTab(tab.path);
                                  }}
                                >
                                  <X size={12} />
                                </button>
                              </div>
                            );
                          })}
                        </div>
                      )}
                      <div className="h-[420px] min-h-[320px] xl:h-[460px] 2xl:h-[480px]">
                        {activeTab ? (
                          <AiCodeEditor
                            projectId={currentProjectId}
                            tab={activeTab}
                            readOnly={editorReadOnly}
                            onChange={handleEditorChange}
                            onSave={() => void saveActive()}
                          />
                        ) : (
                          <div className="flex h-full items-center justify-center p-5">
                            <EmptyState
                              icon={<FileCode2 size={20} />}
                              title="Aucun fichier ouvert"
                              description="Choisissez un fichier dans l’explorateur (à gauche) ou créez un fichier Python avec « Nouveau fichier ». Le projet NOVA contient déjà main.py, neuron.py, network.py, data.py, text.py, train.py, test.py et des datasets d’exemple."
                            />
                          </div>
                        )}
                      </div>
                    </Card>

                    <Card className="overflow-hidden" padded={false}>
                      <button
                        type="button"
                        className="flex w-full items-center justify-between gap-2 px-3.5 py-2.5 text-left transition-colors hover:bg-surface/40"
                        onClick={() => setTerminalOpen((value) => !value)}
                        aria-expanded={terminalOpen}
                      >
                        <span className="flex min-w-0 items-center gap-2 text-xs font-semibold text-text">
                          <SquareTerminal size={14} className="shrink-0 text-primary" />
                          Terminal IA
                          <span className="hidden truncate text-[11px] font-normal text-muted sm:inline">— scripts Python dans l’environnement du projet (venv isolé, sans root)</span>
                        </span>
                        {terminalOpen ? <ChevronUp size={15} className="shrink-0 text-muted" /> : <ChevronDown size={15} className="shrink-0 text-muted" />}
                      </button>
                      {terminalOpen && (
                        <div className="h-[300px] min-h-[250px] overflow-hidden border-t border-border/60">
                          <AiTerminal ref={terminalRef} projectId={currentProjectId} canUse={canUse} onCommandFinished={handleTerminalFinished} />
                        </div>
                      )}
                    </Card>
                  </div>

                  {/* Panneau de résultats à droite */}
                  <div className="flex min-w-0 flex-col gap-3 lg:col-span-2 2xl:col-span-1 2xl:sticky 2xl:top-20 2xl:self-start">
                    <Card className="overflow-hidden" padded={false}>
                      <div className="flex items-center gap-1 border-b border-border/60 bg-surface/60 p-1.5">
                        <button
                          type="button"
                          onClick={() => setRightTab('network')}
                          className={cn(
                            'flex flex-1 items-center justify-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium transition-colors',
                            rightTab === 'network' ? 'bg-primary/15 text-text shadow-[inset_0_0_0_1px_rgb(var(--c-primary)/0.35)]' : 'text-muted hover:bg-card hover:text-text',
                          )}
                        >
                          <BrainCircuit size={13} /> Réseau
                        </button>
                        <button
                          type="button"
                          onClick={() => setRightTab('training')}
                          className={cn(
                            'flex flex-1 items-center justify-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium transition-colors',
                            rightTab === 'training' ? 'bg-primary/15 text-text shadow-[inset_0_0_0_1px_rgb(var(--c-primary)/0.35)]' : 'text-muted hover:bg-card hover:text-text',
                          )}
                        >
                          <Activity size={13} /> Entraînement
                        </button>
                      </div>
                      <div className="p-3">
                        {rightTab === 'network' ? (
                          <AiNetworkPanel
                            projectId={currentProjectId}
                            selection={networkSelection}
                            onSelectionChange={setNetworkSelection}
                            selectable
                            height={300}
                            compact
                          />
                        ) : (
                          <AiTrainingPanel
                            projectId={currentProjectId}
                            canUse={canUse}
                            selectedRunId={selectedRunId}
                            onSelectRun={handleSelectRun}
                            onOpenNetwork={handleOpenNetwork}
                            compact
                          />
                        )}
                      </div>
                    </Card>
                  </div>
                </div>
              </div>

              {mainTab === 'datasets' && (
                <AiPanelBoundary name="Données">
                  <AiDatasetsPanel projectId={currentProjectId} canUse={canUse} />
                </AiPanelBoundary>
              )}

              {mainTab === 'training' && (
                <AiPanelBoundary name="Entraînement">
                  <AiTrainingPanel
                    projectId={currentProjectId}
                    canUse={canUse}
                    selectedRunId={selectedRunId}
                    onSelectRun={handleSelectRun}
                    onOpenNetwork={handleOpenNetwork}
                  />
                </AiPanelBoundary>
              )}

              {mainTab === 'models' && (
                <AiPanelBoundary name="Modèles">
                  <AiModelsPanel projectId={currentProjectId} canUse={canUse} onOpenNetwork={handleNetworkFromModels} />
                </AiPanelBoundary>
              )}

              {mainTab === 'history' && (
                <AiPanelBoundary name="Historique">
                  <AiHistoryPanel projectId={currentProjectId} canUse={canUse} onOpenFile={handleOpenFromHistory} onRestored={handleRestored} />
                </AiPanelBoundary>
              )}

              {mainTab === 'assistant' && (
                <AiPanelBoundary name="Assistant">
                  <AiAssistantPanel
                    projectId={currentProjectId}
                    filePath={activeTab?.path ?? null}
                    code={activeTab?.content ?? ''}
                    onInsertCode={canUse && activeTab && !activeTab.readOnly ? handleInsertSnippet : undefined}
                  />
                </AiPanelBoundary>
              )}

              {mainTab === 'resources' && (
                <AiPanelBoundary name="Ressources">
                  <AiResourcesPanel />
                </AiPanelBoundary>
              )}
            </>
          )}

          <AiProjectsModal
            open={projectsOpen}
            onClose={() => setProjectsOpen(false)}
            projects={projects}
            templates={templates}
            loading={projectsLoading}
            currentProjectId={currentProjectId}
            canUse={canUse}
            onOpenProject={async (id) => {
              await refreshProjects(id);
              setProjectsOpen(false);
            }}
            onProjectsChanged={async (preferId) => {
              await refreshProjects(preferId);
            }}
          />
        </>
      )}

      <PromptModal
        open={Boolean(prompt)}
        title={prompt?.title ?? ''}
        description={prompt?.description}
        label={prompt?.label}
        initialValue={prompt?.initialValue ?? ''}
        placeholder={prompt?.placeholder}
        confirmLabel={prompt?.confirmLabel ?? 'Valider'}
        loading={promptLoading}
        error={promptError}
        onConfirm={(value) => void confirmPrompt(value)}
        onCancel={() => {
          if (promptLoading) return;
          setPrompt(null);
          setPromptError(null);
        }}
      />

      <ConfirmDialog
        open={Boolean(deleteTarget)}
        title={deleteTarget?.type === 'dir' ? 'Supprimer ce dossier ?' : 'Supprimer ce fichier ?'}
        message={
          deleteTarget
            ? deleteTarget.type === 'dir'
              ? `Le dossier « ${deleteTarget.path} » et tout son contenu seront supprimés définitivement. Les onglets ouverts dans ce dossier seront fermés sans enregistrement.`
              : `Le fichier « ${deleteTarget.path} » sera supprimé définitivement. Son historique de révisions reste consultable dans l’onglet Historique et permet de le restaurer.`
            : ''
        }
        confirmLabel="Supprimer"
        tone="danger"
        loading={deleting}
        onConfirm={() => void confirmDeleteNode()}
        onCancel={() => setDeleteTarget(null)}
      />

      <ConfirmDialog
        open={Boolean(closeTarget)}
        title="Fermer sans enregistrer ?"
        message={closeTarget ? `Le fichier « ${closeTarget} » contient des modifications non enregistrées. Elles seront perdues si vous fermez l’onglet maintenant.` : ''}
        confirmLabel="Fermer sans enregistrer"
        tone="warning"
        onConfirm={() => {
          if (closeTarget) removeTab(closeTarget);
          setCloseTarget(null);
        }}
        onCancel={() => setCloseTarget(null)}
      />
    </div>
  );
}
