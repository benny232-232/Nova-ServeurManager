import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
} from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  ChevronRight,
  Clock,
  Cpu,
  Download,
  FileText,
  Folder,
  FolderOpen,
  FolderPlus,
  Gamepad2,
  Home,
  Info,
  LayoutDashboard,
  Link2,
  MemoryStick,
  Pencil,
  Play,
  RefreshCw,
  RotateCw,
  ScrollText,
  Search,
  Send,
  Server,
  Square,
  SquareTerminal,
  Trash2,
  Upload,
  Users,
  X,
  XCircle,
} from 'lucide-react';
import { LogViewer } from '../components/LogViewer';
import {
  Alert,
  Badge,
  Button,
  Card,
  ConfirmDialog,
  EmptyState,
  Modal,
  PageHeader,
  ProgressBar,
  Spinner,
  StatusBadge,
  Tabs,
  cn,
} from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import { api, buildQuery, downloadBlob } from '../services/api';
import {
  errorMessage,
  formatBytes,
  formatDate,
  formatShortDate,
  formatTime,
  formatUptime,
} from '../services/format';
import type { SystemdUnit } from '../services/types';

/* ------------------------------------------------------------------ Types API */
interface KeyFile {
  name: string;
  path: string;
  exists: boolean;
}

interface RconConfig {
  configured: boolean;
  enabled: boolean;
  host: string;
  port: number;
  password_configured: boolean;
  source: string;
  reason: string | null;
}

interface PlayersInfo {
  available: boolean;
  online: number | null;
  max: number | null;
  names: string[];
  error: string | null;
}

interface MinecraftStatus {
  name: string;
  service: string;
  directory: string;
  directory_exists: boolean;
  version: { minecraft: string; neoforge: string; java: string };
  max_memory_mb: number | null;
  unit: SystemdUnit;
  status: string;
  active: boolean;
  failed: boolean;
  uptime_seconds: number | null;
  last_start: string | null;
  last_activity: string | null;
  main_pid: number | null;
  cpu: number;
  ram_used: number;
  ram_percent: number;
  process_count: number;
  players: PlayersInfo;
  rcon: RconConfig;
  files: KeyFile[];
  console_help: string[];
}

interface McEntry {
  name: string;
  path: string;
  real_path?: string;
  relative?: string;
  type: string;
  is_dir: boolean;
  is_symlink?: boolean;
  size: number;
  modified: string;
  modified_ts?: number;
  permissions?: string;
  owner?: string;
  group?: string;
}

interface McListing {
  path: string;
  parent: string | null;
  entries: McEntry[];
  total: number;
  directory?: string;
  search?: string | null;
}

interface McReadResponse {
  path: string;
  name: string;
  content: string;
  size: number;
  encoding: string;
  modified: string;
  permissions: string;
  masked: boolean;
}

type McAction = 'start' | 'stop' | 'restart';
type TabId = 'overview' | 'console' | 'files' | 'logs' | 'servers';

interface MinecraftServerInfo {
  id: string;
  label: string;
  directory: string;
  unit: string | null;
  rcon_host: string;
  rcon_port: number;
  minecraft_version: string;
  neoforge_version: string;
  java_version: string;
  created_at: string;
}

interface DetectCandidate {
  label: string;
  directory: string;
  unit: string | null;
  source: string;
}

interface ConsoleLine {
  id: number;
  kind: 'command' | 'output' | 'error' | 'info';
  text: string;
  time: string;
}

interface EditorState {
  open: boolean;
  path: string;
  name: string;
  content: string;
  original: string;
  masked: boolean;
  loading: boolean;
  saving: boolean;
  error: string | null;
  modified: string | null;
  size: number | null;
  permissions: string | null;
}

const EMPTY_EDITOR: EditorState = {
  open: false,
  path: '',
  name: '',
  content: '',
  original: '',
  masked: false,
  loading: false,
  saving: false,
  error: null,
  modified: null,
  size: null,
  permissions: null,
};

const QUICK_COMMANDS = ['list', 'say Bonjour !', 'time set day', 'weather clear', 'save-all', 'whitelist list'];

/* ------------------------------------------------------------------ Petits composants */
function InfoTile({
  icon,
  label,
  value,
  sub,
  children,
}: {
  icon: ReactNode;
  label: string;
  value: ReactNode;
  sub?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <div className="card card-hover p-4">
      <div className="flex items-center gap-2.5">
        <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-primary/15 text-primary">{icon}</span>
        <span className="text-xs font-semibold uppercase tracking-wider text-muted">{label}</span>
      </div>
      <div className="mt-3 text-2xl font-bold tracking-tight text-text">{value}</div>
      {children}
      {sub && <p className="mt-2 text-xs leading-relaxed text-muted">{sub}</p>}
    </div>
  );
}

function RconHelp({
  reason,
  onOpenFiles,
}: {
  reason?: string | null;
  onOpenFiles?: () => void;
}) {
  return (
    <div className="space-y-2.5">
      {reason && <p className="font-medium text-text">{reason}</p>}
      <p>
        Pour activer la console, modifiez le fichier{' '}
        <code className="rounded bg-surface px-1.5 py-0.5 font-mono text-[11px]">server.properties</code> :
      </p>
      <ol className="list-decimal space-y-1 pl-5 text-xs leading-relaxed text-muted">
        <li>
          <code className="font-mono text-text">enable-rcon=true</code>
        </li>
        <li>
          <code className="font-mono text-text">rcon.password=un_mot_de_passe_fort</code>
        </li>
        <li>
          <code className="font-mono text-text">rcon.port=25575</code> (port local, non exposé publiquement)
        </li>
        <li>
          Redémarrez le service <code className="font-mono text-text">celestech</code>, puis actualisez cette page.
        </li>
      </ol>
      {onOpenFiles && (
        <Button size="sm" variant="secondary" icon={<FolderOpen size={13} />} onClick={onOpenFiles}>
          Ouvrir les fichiers
        </Button>
      )}
    </div>
  );
}

/* ------------------------------------------------------------------ Page */
export default function MinecraftPage() {
  const t = useT();
  const { hasPerm } = useAuth();
  const canManage = hasPerm('apps.manage');
  const canConsole = hasPerm('minecraft.console');
  const canFilesView = hasPerm('minecraft.files.view');
  const canFilesManage = hasPerm('minecraft.files.manage');

  const [tab, setTab] = useState<TabId>('overview');
  const [servers, setServers] = useState<MinecraftServerInfo[]>([]);
  const [selectedServerId, setSelectedServerId] = useState<string>('default');
  const [detectCandidates, setDetectCandidates] = useState<DetectCandidate[]>([]);
  const [detecting, setDetecting] = useState(false);
  const [addingServer, setAddingServer] = useState(false);
  const [newServerLabel, setNewServerLabel] = useState('');
  const [newServerDir, setNewServerDir] = useState('');
  const [newServerUnit, setNewServerUnit] = useState('');
  const [serverError, setServerError] = useState<string | null>(null);
  const [status, setStatus] = useState<MinecraftStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<{ tone: 'success' | 'danger' | 'info'; text: string } | null>(null);
  const [actionLoading, setActionLoading] = useState<McAction | null>(null);
  const [confirmAction, setConfirmAction] = useState<McAction | null>(null);

  /* --- Console --- */
  const [consoleLines, setConsoleLines] = useState<ConsoleLine[]>([]);
  const [command, setCommand] = useState('');
  const [sending, setSending] = useState(false);
  const [sentHistory, setSentHistory] = useState<string[]>([]);
  const [historyPos, setHistoryPos] = useState(-1);
  const consoleRef = useRef<HTMLDivElement | null>(null);
  const commandInputRef = useRef<HTMLInputElement | null>(null);
  const lineIdRef = useRef(0);

  /* --- Fichiers --- */
  const [listing, setListing] = useState<McListing | null>(null);
  const [filesLoading, setFilesLoading] = useState(false);
  const [filesError, setFilesError] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState('');
  const [searchActive, setSearchActive] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [mkdirOpen, setMkdirOpen] = useState(false);
  const [folderName, setFolderName] = useState('');
  const [mkdirError, setMkdirError] = useState<string | null>(null);
  const [mkdirBusy, setMkdirBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<McEntry | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [editor, setEditor] = useState<EditorState>(EMPTY_EDITOR);
  const uploadInputRef = useRef<HTMLInputElement | null>(null);

  /* ---------------------------------------------------------------- Statut */
  const loadServers = useCallback(async () => {
    try {
      const response = await api<MinecraftServerInfo[]>('/minecraft/servers');
      setServers(response);
    } catch (error) {
      setServerError(errorMessage(error));
    }
  }, []);

  const loadStatus = useCallback(async (silent = false) => {
    if (silent) {
      setRefreshing(true);
    } else {
      setLoading(true);
    }
    try {
      const response = await api<MinecraftStatus>(`/minecraft/status${buildQuery({ server_id: selectedServerId === 'default' ? undefined : selectedServerId })}`);
      setStatus(response);
      setLoadError(null);
      setConsoleLines((prev) =>
        prev.length
          ? prev
          : [
              {
                id: 0,
                kind: 'info',
                text: 'Console Minecraft prête — les commandes sont envoyées via RCON, jamais dans le shell Linux.',
                time: new Date().toISOString(),
              },
            ],
      );
    } catch (error) {
      setLoadError(errorMessage(error));
    } finally {
      setLoading(false);
      setRefreshing(false);
    }
  }, [selectedServerId]);

  useEffect(() => {
    void loadServers();
    void loadStatus();
  }, [loadStatus, loadServers]);

  useEffect(() => {
    void loadStatus();
    if (tab === 'files') void loadFiles(null);
  }, [selectedServerId]);

  useEffect(() => {
    const interval = window.setInterval(() => void loadStatus(true), 10000);
    return () => window.clearInterval(interval);
  }, [loadStatus]);

  useEffect(() => {
    if (tab === 'console') {
      const el = consoleRef.current;
      if (el) el.scrollTop = el.scrollHeight;
    }
  }, [consoleLines, tab]);

  /* ---------------------------------------------------------------- Actions service */
  const performAction = async (action: McAction) => {
    setActionLoading(action);
    setFeedback(null);
    try {
      const response = await api<{ ok: boolean; message: string }>('/minecraft/action', {
        method: 'POST',
        json: { action, server_id: selectedServerId === 'default' ? undefined : selectedServerId },
      });
      setFeedback({ tone: 'success', text: response.message || `Action « ${action} » effectuée.` });
      await loadStatus(true);
    } catch (error) {
      setFeedback({ tone: 'danger', text: errorMessage(error) });
    } finally {
      setActionLoading(null);
      setConfirmAction(null);
    }
  };

  const requestAction = (action: McAction) => {
    if (action === 'start') {
      void performAction('start');
    } else {
      setConfirmAction(action);
    }
  };

  /* ---------------------------------------------------------------- Console */
  const appendConsole = (kind: ConsoleLine['kind'], text: string) => {
    lineIdRef.current += 1;
    const line: ConsoleLine = { id: lineIdRef.current, kind, text, time: new Date().toISOString() };
    setConsoleLines((prev) => [...prev.slice(-299), line]);
  };

  const sendCommand = async () => {
    const cmd = command.trim();
    if (!cmd || sending || !canConsole) return;
    setSending(true);
    setCommand('');
    setHistoryPos(-1);
    setSentHistory((prev) => [cmd, ...prev.filter((item) => item !== cmd)].slice(0, 50));
    appendConsole('command', cmd);
    try {
      const response = await api<{ ok: boolean; output: string }>('/minecraft/console', {
        method: 'POST',
        json: { command: cmd, server_id: selectedServerId === 'default' ? undefined : selectedServerId },
      });
      const output = (response.output || '').trim();
      appendConsole('output', output || '(commande exécutée, aucune réponse du serveur)');
    } catch (error) {
      appendConsole('error', errorMessage(error));
    } finally {
      setSending(false);
      commandInputRef.current?.focus();
    }
  };

  const onConsoleSubmit = (event: FormEvent) => {
    event.preventDefault();
    void sendCommand();
  };

  const onCommandKeyDown = (event: ReactKeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'ArrowUp') {
      if (!sentHistory.length) return;
      event.preventDefault();
      const next = Math.min(sentHistory.length - 1, historyPos + 1);
      setHistoryPos(next);
      setCommand(sentHistory[next] ?? '');
    } else if (event.key === 'ArrowDown') {
      if (historyPos < 0) return;
      event.preventDefault();
      const next = historyPos - 1;
      setHistoryPos(next);
      setCommand(next < 0 ? '' : (sentHistory[next] ?? ''));
    }
  };

  /* ---------------------------------------------------------------- Fichiers */
  const directory = listing?.directory || status?.directory || '';
  const currentPath = listing?.path ?? null;
  const relativePath =
    currentPath && directory && currentPath.startsWith(directory)
      ? currentPath.slice(directory.length).replace(/^\/+/, '')
      : '';
  const segments = relativePath.split('/').filter(Boolean);

  const loadFiles = useCallback(async (path: string | null) => {
    setFilesLoading(true);
    setFilesError(null);
    try {
      const response = await api<McListing>(`/minecraft/files${buildQuery({ path: path ?? undefined, server_id: selectedServerId === 'default' ? undefined : selectedServerId })}`);
      setListing(response);
    } catch (error) {
      setFilesError(errorMessage(error));
    } finally {
      setFilesLoading(false);
    }
  }, [selectedServerId]);

  useEffect(() => {
    if (tab === 'files' && canFilesView && listing === null && !filesLoading && !filesError) {
      void loadFiles(null);
    }
  }, [tab, canFilesView, listing, filesLoading, filesError, loadFiles]);

  const navigateTo = (path: string | null) => {
    setSearchQuery('');
    setSearchActive(false);
    void loadFiles(path);
  };

  const refreshFiles = () => {
    setSearchActive(false);
    setSearchQuery('');
    void loadFiles(listing?.path ?? null);
  };

  const runSearch = async () => {
    const query = searchQuery.trim();
    if (!query) {
      refreshFiles();
      return;
    }
    setFilesLoading(true);
    setFilesError(null);
    try {
      const response = await api<McListing>(
        `/minecraft/files/search${buildQuery({ q: query, path: listing?.path ?? undefined, server_id: selectedServerId === 'default' ? undefined : selectedServerId })}`,
      );
      setListing(response);
      setSearchActive(true);
    } catch (error) {
      setFilesError(errorMessage(error));
    } finally {
      setFilesLoading(false);
    }
  };

  const clearSearch = () => {
    setSearchQuery('');
    setSearchActive(false);
    void loadFiles(listing?.path ?? null);
  };

  const goToSegment = (index: number) => {
    if (!directory) return;
    const target = `${directory}/${segments.slice(0, index + 1).join('/')}`;
    navigateTo(target);
  };

  const goUp = () => {
    if (!directory || segments.length === 0) {
      navigateTo(null);
      return;
    }
    if (segments.length === 1) {
      navigateTo(null);
    } else {
      navigateTo(`${directory}/${segments.slice(0, -1).join('/')}`);
    }
  };

  const openEntry = (entry: McEntry) => {
    if (entry.is_dir) {
      navigateTo(entry.path);
    } else {
      void openEditor(entry);
    }
  };

  const openEditor = async (entry: McEntry) => {
    setEditor({
      ...EMPTY_EDITOR,
      open: true,
      path: entry.path,
      name: entry.name,
      loading: true,
    });
    try {
      const response = await api<McReadResponse>(`/minecraft/files/read${buildQuery({ path: entry.path, server_id: selectedServerId === 'default' ? undefined : selectedServerId })}`);
      setEditor({
        open: true,
        path: response.path,
        name: response.name,
        content: response.content,
        original: response.content,
        masked: Boolean(response.masked),
        loading: false,
        saving: false,
        error: null,
        modified: response.modified,
        size: response.size,
        permissions: response.permissions,
      });
    } catch (error) {
      setEditor((prev) => ({ ...prev, loading: false, error: errorMessage(error) }));
    }
  };

  const saveEditor = async () => {
    if (!canFilesManage || editor.saving) return;
    setEditor((prev) => ({ ...prev, saving: true, error: null }));
    try {
      await api('/minecraft/files/write', {
        method: 'PUT',
        json: { path: editor.path, content: editor.content, server_id: selectedServerId === 'default' ? undefined : selectedServerId },
      });
      setEditor(EMPTY_EDITOR);
      setFeedback({ tone: 'success', text: `Fichier « ${editor.name} » enregistré. Une copie de sécurité a été créée.` });
      refreshFiles();
      void loadStatus(true);
    } catch (error) {
      setEditor((prev) => ({ ...prev, saving: false, error: errorMessage(error) }));
    }
  };

  const downloadEntry = async (entry: McEntry) => {
    try {
      await downloadBlob(`/minecraft/files/download${buildQuery({ path: entry.path, server_id: selectedServerId === 'default' ? undefined : selectedServerId })}`, entry.name);
    } catch (error) {
      setFilesError(errorMessage(error));
    }
  };

  const submitMkdir = async (event: FormEvent) => {
    event.preventDefault();
    const name = folderName.trim();
    if (!name) {
      setMkdirError('Saisissez un nom de dossier.');
      return;
    }
    if (name.includes('/') || name.includes('\\') || name === '.' || name === '..') {
      setMkdirError('Nom de dossier invalide (sans séparateur ni « .. »).');
      return;
    }
    if (!listing?.path) {
      setMkdirError('Dossier courant inconnu.');
      return;
    }
    setMkdirBusy(true);
    setMkdirError(null);
    try {
      const target = `${listing.path.replace(/\/+$/, '')}/${name}`;
      await api('/minecraft/files/mkdir', { method: 'POST', json: { path: target, server_id: selectedServerId === 'default' ? undefined : selectedServerId } });
      setMkdirOpen(false);
      setFolderName('');
      setFeedback({ tone: 'success', text: `Dossier « ${name} » créé.` });
      refreshFiles();
    } catch (error) {
      setMkdirError(errorMessage(error));
    } finally {
      setMkdirBusy(false);
    }
  };

  const handleUpload = async (event: React.ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = '';
    if (!file || uploading) return;
    const targetDir = listing?.path;
    if (!targetDir) {
      setFilesError('Dossier de destination inconnu.');
      return;
    }
    setUploading(true);
    setFilesError(null);
    try {
      const form = new FormData();
      form.append('file', file);
      await api(`/minecraft/files/upload${buildQuery({ path: targetDir, server_id: selectedServerId === 'default' ? undefined : selectedServerId })}`, { method: 'POST', body: form });
      setFeedback({ tone: 'success', text: `Fichier « ${file.name} » envoyé dans ${targetDir}.` });
      refreshFiles();
      void loadStatus(true);
    } catch (error) {
      setFilesError(errorMessage(error));
    } finally {
      setUploading(false);
    }
  };

  const confirmDelete = async () => {
    if (!deleteTarget || deleting) return;
    setDeleting(true);
    setFilesError(null);
    try {
      const response = await api<{ ok: boolean; message: string }>(
        `/minecraft/files${buildQuery({ path: deleteTarget.path, server_id: selectedServerId === 'default' ? undefined : selectedServerId })}`,
        { method: 'DELETE' },
      );
      setFeedback({ tone: 'success', text: response.message || `« ${deleteTarget.name} » supprimé.` });
      setDeleteTarget(null);
      refreshFiles();
      void loadStatus(true);
    } catch (error) {
      setFilesError(errorMessage(error));
      setDeleteTarget(null);
    } finally {
      setDeleting(false);
    }
  };

  /* ---------------------------------------------------------------- Rendu */
  const active = Boolean(status?.active);
  const service = status?.service ?? 'celestech.service';

  const tabs = [
    { id: 'overview', label: "Vue d'ensemble", icon: <LayoutDashboard size={14} /> },
    { id: 'console', label: 'Console', icon: <SquareTerminal size={14} /> },
    { id: 'files', label: 'Fichiers', icon: <FolderOpen size={14} /> },
    { id: 'logs', label: 'Journaux', icon: <ScrollText size={14} /> },
    { id: 'servers', label: 'Serveurs', icon: <Server size={14} /> },
  ];

  return (
    <div className="space-y-5">
      <PageHeader
        title={`Minecraft · ${status?.name ?? 'Celestech'}`}
        subtitle={
          <span className="inline-flex flex-wrap items-center gap-x-2 gap-y-1">
            <span>Service</span>
            <code className="rounded bg-surface px-1.5 py-0.5 font-mono text-[11px] text-muted">{service}</code>
            {status?.version && (
              <span className="text-muted">
                · Minecraft {status.version.minecraft} · NeoForge {status.version.neoforge} · Java {status.version.java}
              </span>
            )}
          </span>
        }
        icon={<Gamepad2 size={21} />}
        badge={status ? <StatusBadge active={status.active} failed={status.failed} state={status.status} /> : undefined}
        actions={
          <>
            <Button
              variant="secondary"
              icon={<RefreshCw size={15} className={refreshing ? 'animate-spin' : ''} />}
              onClick={() => void loadStatus(true)}
              disabled={refreshing}
            >
              {t('common.refresh')}
            </Button>
            <Button
              variant="success"
              icon={<Play size={15} />}
              loading={actionLoading === 'start'}
              disabled={!canManage || active || actionLoading !== null}
              title={!canManage ? 'Permission apps.manage requise' : active ? 'Le serveur est déjà démarré' : 'Démarrer le serveur Minecraft'}
              onClick={() => requestAction('start')}
            >
              {t('common.start')}
            </Button>
            <Button
              variant="danger"
              icon={<Square size={14} />}
              loading={actionLoading === 'stop'}
              disabled={!canManage || !active || actionLoading !== null}
              title={!canManage ? 'Permission apps.manage requise' : !active ? 'Le serveur est déjà arrêté' : 'Arrêter le serveur Minecraft'}
              onClick={() => requestAction('stop')}
            >
              {t('common.stop')}
            </Button>
            <Button
              variant="secondary"
              icon={<RotateCw size={15} />}
              loading={actionLoading === 'restart'}
              disabled={!canManage || !active || actionLoading !== null}
              title={!canManage ? 'Permission apps.manage requise' : !active ? 'Le serveur est arrêté' : 'Redémarrer le serveur Minecraft'}
              onClick={() => requestAction('restart')}
            >
              {t('common.restart')}
            </Button>
          </>
        }
      />

      {!canManage && (
        <Alert tone="info" title="Mode lecture seule">
          Vous pouvez consulter l'état du serveur, mais la permission <code className="font-mono">apps.manage</code> est requise pour
          démarrer, arrêter ou redémarrer le service.
        </Alert>
      )}

      {feedback && (
        <Alert
          tone={feedback.tone === 'info' ? 'info' : feedback.tone}
          action={
            <button type="button" className="btn-icon h-7 w-7" onClick={() => setFeedback(null)} aria-label="Fermer">
              <X size={14} />
            </button>
          }
        >
          {feedback.text}
        </Alert>
      )}

      {loadError && (
        <Alert
          tone="danger"
          title="Impossible de charger l'état du serveur Minecraft"
          action={
            <Button size="sm" variant="secondary" onClick={() => void loadStatus()}>
              {t('common.retry')}
            </Button>
          }
        >
          {loadError}
        </Alert>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <label className="text-xs font-semibold uppercase tracking-wider text-muted">Serveur actif :</label>
        <select
          className="input w-auto"
          value={selectedServerId}
          onChange={(e) => {
            setSelectedServerId(e.target.value);
          }}
        >
          {servers.map((s) => (
            <option key={s.id} value={s.id}>
              {s.label} — {s.directory}
            </option>
          ))}
        </select>
      </div>
      <Tabs tabs={tabs} active={tab} onChange={(id) => setTab(id as TabId)} />

      {loading && !status ? (
        <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
          {[0, 1, 2, 3].map((index) => (
            <div key={index} className="card h-32 animate-pulse p-4">
              <div className="skeleton h-8 w-28" />
              <div className="skeleton mt-5 h-7 w-24" />
              <div className="skeleton mt-4 h-2 w-full" />
            </div>
          ))}
        </div>
      ) : !status ? (
        <Card>
          <EmptyState
            icon={<Server size={20} />}
            title="État indisponible"
            description="La récupération de l'état du serveur Minecraft a échoué. Utilisez le bouton Actualiser pour réessayer."
            action={
              <Button variant="secondary" icon={<RefreshCw size={14} />} onClick={() => void loadStatus()}>
                {t('common.refresh')}
              </Button>
            }
          />
        </Card>
      ) : (
        <>
          {/* ============================================================ VUE D'ENSEMBLE */}
          {tab === 'overview' && (
            <div className="space-y-5">
              {!status.directory_exists && (
                <Alert tone="danger" title="Dossier Minecraft introuvable">
                  Le dossier <code className="font-mono">{status.directory}</code> est introuvable sur le serveur. Vérifiez le service{' '}
                  <code className="font-mono">{service}</code> et la configuration de NOVA.
                </Alert>
              )}

              <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
                <InfoTile
                  icon={<Users size={18} />}
                  label={t('dashboard.connected_players')}
                  value={
                    status.players.available && status.players.online !== null ? (
                      <>
                        {status.players.online}
                        <span className="text-base font-medium text-muted"> / {status.players.max ?? '—'}</span>
                      </>
                    ) : (
                      <span className="text-xl text-muted">—</span>
                    )
                  }
                  sub={
                    status.players.available ? (
                      status.players.names.length ? (
                        <span className="break-words">Joueurs : {status.players.names.join(', ')}</span>
                      ) : (
                        'Aucun joueur connecté.'
                      )
                    ) : (
                      status.players.error || 'Informations joueurs indisponibles.'
                    )
                  }
                />
                <InfoTile
                  icon={<Cpu size={18} />}
                  label="Processeur"
                  value={`${Number(status.cpu).toFixed(1)} %`}
                  sub={`${status.process_count} processus · PID principal ${status.main_pid ?? '—'}`}
                >
                  <ProgressBar value={Math.min(100, status.cpu)} tone={status.cpu >= 85 ? 'danger' : status.cpu >= 60 ? 'warning' : 'primary'} className="mt-3" />
                </InfoTile>
                <InfoTile
                  icon={<MemoryStick size={18} />}
                  label="RAM utilisée"
                  value={formatBytes(status.ram_used)}
                  sub={
                    status.max_memory_mb
                      ? `${Number(status.ram_percent).toFixed(1)} % de la RAM système · mémoire max allouée : ${formatBytes(status.max_memory_mb * 1024 * 1024)}`
                      : `${Number(status.ram_percent).toFixed(1)} % de la RAM système`
                  }
                >
                  <ProgressBar value={Math.min(100, status.ram_percent)} tone={status.ram_percent >= 85 ? 'danger' : status.ram_percent >= 60 ? 'warning' : 'secondary'} className="mt-3" />
                </InfoTile>
                <InfoTile
                  icon={<Clock size={18} />}
                  label={t('common.uptime')}
                  value={formatUptime(status.uptime_seconds)}
                  sub={`Dernier démarrage : ${status.last_start ? formatDate(status.last_start) : '—'}`}
                />
              </div>

              {!status.rcon.configured && (
                <Alert tone="warning" title="Console RCON non configurée">
                  <RconHelp reason={status.rcon.reason} onOpenFiles={canFilesView ? () => setTab('files') : undefined} />
                </Alert>
              )}

              <div className="grid gap-4 lg:grid-cols-2">
                <Card title="Versions et configuration" icon={<Gamepad2 size={16} />} subtitle="Logiciels et paramètres du serveur">
                  <dl className="grid gap-x-6 gap-y-3.5 sm:grid-cols-2">
                    {[
                      { label: 'Version Minecraft', value: status.version.minecraft, mono: true },
                      { label: 'Version NeoForge', value: status.version.neoforge, mono: true },
                      { label: 'Version Java', value: status.version.java },
                      { label: 'Mémoire max allouée', value: status.max_memory_mb ? formatBytes(status.max_memory_mb * 1024 * 1024) : 'Non détectée', mono: Boolean(status.max_memory_mb) },
                      { label: 'PID principal', value: status.main_pid ? String(status.main_pid) : '—', mono: true },
                      { label: 'Dernière activité', value: status.last_activity ? formatDate(status.last_activity) : '—' },
                      {
                        label: 'Console RCON',
                        value: status.rcon.configured ? `Configurée (${status.rcon.host}:${status.rcon.port})` : 'Non configurée',
                      },
                      { label: 'Dossier serveur', value: status.directory, mono: true },
                    ].map((item) => (
                      <div key={item.label} className="min-w-0">
                        <dt className="text-[11px] font-semibold uppercase tracking-wider text-muted">{item.label}</dt>
                        <dd className={cn('mt-1 break-words text-sm text-text', item.mono && 'font-mono text-[12.5px]')}>{item.value}</dd>
                      </div>
                    ))}
                  </dl>
                </Card>

                <Card
                  title="Fichiers clés"
                  icon={<FolderOpen size={16} />}
                  subtitle="Présence des dossiers et fichiers importants"
                  actions={
                    canFilesView ? (
                      <Button size="sm" variant="secondary" icon={<FolderOpen size={13} />} onClick={() => setTab('files')}>
                        Explorer
                      </Button>
                    ) : undefined
                  }
                >
                  <ul className="grid gap-2 sm:grid-cols-2">
                    {status.files.map((file) => (
                      <li
                        key={file.name}
                        className="flex items-center justify-between gap-2 rounded-xl border border-border/70 bg-surface/50 px-3 py-2"
                      >
                        <span className="flex min-w-0 items-center gap-2">
                          {file.exists ? (
                            <CheckCircle2 size={15} className="shrink-0 text-success" />
                          ) : (
                            <XCircle size={15} className="shrink-0 text-muted" />
                          )}
                          <span className={cn('truncate font-mono text-xs', file.exists ? 'text-text' : 'text-muted')}>{file.name}</span>
                        </span>
                        <Badge tone={file.exists ? 'success' : 'muted'}>{file.exists ? 'Présent' : 'Absent'}</Badge>
                      </li>
                    ))}
                  </ul>
                  <p className="mt-3 flex items-start gap-1.5 text-[11px] leading-relaxed text-muted">
                    <Info size={13} className="mt-0.5 shrink-0" />
                    Les modifications importantes (édition, envoi, suppression) créent automatiquement une copie de sécurité.
                  </p>
                </Card>
              </div>
            </div>
          )}

          {/* ============================================================ CONSOLE */}
          {tab === 'console' && (
            <div className="space-y-4">
              {!status.rcon.configured ? (
                <Alert tone="warning" title="Console indisponible : RCON n'est pas configuré">
                  <RconHelp reason={status.rcon.reason} onOpenFiles={canFilesView ? () => setTab('files') : undefined} />
                </Alert>
              ) : (
                <Alert tone="info">
                  Commandes envoyées au serveur Minecraft via RCON ({status.rcon.host}:{status.rcon.port}). Aucune commande n'est exécutée
                  dans le shell Linux.
                </Alert>
              )}

              <Card
                title="Console serveur"
                icon={<SquareTerminal size={16} />}
                subtitle="Envoyez des commandes au serveur (list, say, time set day, weather clear, save-all…)"
                padded={false}
                actions={
                  <Button
                    size="sm"
                    variant="ghost"
                    icon={<Trash2 size={13} />}
                    onClick={() => setConsoleLines([])}
                  >
                    Effacer
                  </Button>
                }
              >
                <div className="p-4">
                  <div
                    ref={consoleRef}
                    className="code-block h-[420px] overflow-y-auto whitespace-pre-wrap break-words bg-[rgb(var(--c-input))] text-[13px] leading-relaxed"
                    aria-live="polite"
                  >
                    {consoleLines.length === 0 ? (
                      <span className="text-muted">Aucune sortie pour le moment.</span>
                    ) : (
                      consoleLines.map((line) => (
                        <div key={line.id} className="py-0.5">
                          {line.kind === 'command' && (
                            <div className="flex items-start gap-2">
                              <span className="select-none text-primary">❯</span>
                              <span className="min-w-0 flex-1 font-semibold text-text">{line.text}</span>
                              <span className="shrink-0 select-none text-[10px] text-muted/60">{formatTime(line.time)}</span>
                            </div>
                          )}
                          {line.kind === 'output' && <pre className="whitespace-pre-wrap break-words font-mono text-text/90">{line.text}</pre>}
                          {line.kind === 'error' && <pre className="whitespace-pre-wrap break-words font-mono text-danger">{line.text}</pre>}
                          {line.kind === 'info' && (
                            <div className="flex items-start gap-2 text-xs text-muted">
                              <Info size={13} className="mt-0.5 shrink-0" />
                              <span>{line.text}</span>
                            </div>
                          )}
                        </div>
                      ))
                    )}
                  </div>

                  <div className="mt-3 flex flex-wrap items-center gap-1.5">
                    <span className="text-[11px] font-semibold uppercase tracking-wider text-muted">Rapide :</span>
                    {QUICK_COMMANDS.map((quick) => (
                      <button
                        key={quick}
                        type="button"
                        disabled={!canConsole}
                        onClick={() => {
                          setCommand(quick);
                          setHistoryPos(-1);
                          commandInputRef.current?.focus();
                        }}
                        className="rounded-lg border border-border bg-surface px-2 py-1 font-mono text-[11px] text-muted transition-colors hover:border-primary/40 hover:text-text disabled:cursor-not-allowed disabled:opacity-50"
                      >
                        {quick}
                      </button>
                    ))}
                  </div>

                  <form onSubmit={onConsoleSubmit} className="mt-3 flex flex-col gap-2 sm:flex-row">
                    <div className="relative flex-1">
                      <span className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 select-none font-mono text-sm text-primary">❯</span>
                      <input
                        ref={commandInputRef}
                        className="input pl-8 font-mono text-sm"
                        placeholder={canConsole ? 'Commande Minecraft (ex. list)' : 'Permission minecraft.console requise'}
                        value={command}
                        onChange={(event) => {
                          setCommand(event.target.value);
                          setHistoryPos(-1);
                        }}
                        onKeyDown={onCommandKeyDown}
                        maxLength={1000}
                        disabled={!canConsole || sending}
                        autoComplete="off"
                        spellCheck={false}
                        aria-label="Commande Minecraft"
                      />
                    </div>
                    <Button
                      type="submit"
                      variant="primary"
                      icon={<Send size={14} />}
                      loading={sending}
                      disabled={!canConsole || !command.trim() || sending}
                    >
                      Envoyer
                    </Button>
                  </form>
                  {!canConsole ? (
                    <p className="mt-2 flex items-center gap-1.5 text-xs text-warning">
                      <AlertTriangle size={13} /> Permission <code className="font-mono">minecraft.console</code> requise pour envoyer des
                      commandes.
                    </p>
                  ) : (
                    <p className="mt-2 text-[11px] text-muted">
                      Flèches ↑ / ↓ : historique de la session. Les commandes sont exécutées uniquement via RCON.
                    </p>
                  )}
                </div>
              </Card>
            </div>
          )}

          {/* ============================================================ FICHIERS */}
          {tab === 'files' && (
            <div className="space-y-4">
              {!canFilesView ? (
                <Alert tone="warning" title="Accès refusé">
                  La permission <code className="font-mono">minecraft.files.view</code> est requise pour consulter les fichiers.
                </Alert>
              ) : (
                <>
                  {!canFilesManage && (
                    <Alert tone="info" title="Lecture seule">
                      La permission <code className="font-mono">minecraft.files.manage</code> est requise pour modifier, envoyer ou supprimer
                      des fichiers.
                    </Alert>
                  )}

                  {filesError && (
                    <Alert
                      tone="danger"
                      title="Opération impossible"
                      action={
                        <button type="button" className="btn-icon h-7 w-7" onClick={() => setFilesError(null)} aria-label="Fermer">
                          <X size={14} />
                        </button>
                      }
                    >
                      {filesError}
                    </Alert>
                  )}

                  <Card padded={false}>
                    <div className="space-y-3 border-b border-border/70 p-4">
                      <div className="flex flex-wrap items-center gap-2">
                        <nav className="flex min-w-0 flex-1 flex-wrap items-center gap-1 text-sm" aria-label="Fil d'Ariane">
                          <button
                            type="button"
                            onClick={() => navigateTo(null)}
                            className="inline-flex items-center gap-1.5 rounded-lg px-2 py-1 text-muted transition-colors hover:bg-surface hover:text-text"
                            title="Racine du dossier Minecraft"
                          >
                            <Home size={14} />
                            <span className="font-medium">{status.name}</span>
                          </button>
                          {segments.map((segment, index) => (
                            <span key={`${segment}-${index}`} className="flex items-center gap-1">
                              <ChevronRight size={14} className="text-muted/60" />
                              <button
                                type="button"
                                onClick={() => goToSegment(index)}
                                className={cn(
                                  'rounded-lg px-2 py-1 transition-colors hover:bg-surface',
                                  index === segments.length - 1 ? 'font-semibold text-text' : 'text-muted hover:text-text',
                                )}
                              >
                                {segment}
                              </button>
                            </span>
                          ))}
                        </nav>
                        <div className="flex flex-wrap items-center gap-1.5">
                          <Button size="sm" variant="secondary" icon={<FolderOpen size={13} />} onClick={goUp} disabled={segments.length === 0 && !searchActive}>
                            Parent
                          </Button>
                          <Button
                            size="sm"
                            variant="secondary"
                            icon={<RefreshCw size={13} className={filesLoading ? 'animate-spin' : ''} />}
                            onClick={refreshFiles}
                            disabled={filesLoading}
                          >
                            {t('common.refresh')}
                          </Button>
                          {canFilesManage && (
                            <>
                              <Button
                                size="sm"
                                variant="secondary"
                                icon={<FolderPlus size={13} />}
                                onClick={() => {
                                  setFolderName('');
                                  setMkdirError(null);
                                  setMkdirOpen(true);
                                }}
                              >
                                Nouveau dossier
                              </Button>
                              <input ref={uploadInputRef} type="file" className="hidden" onChange={(event) => void handleUpload(event)} />
                              <Button
                                size="sm"
                                variant="primary"
                                icon={<Upload size={13} />}
                                loading={uploading}
                                onClick={() => uploadInputRef.current?.click()}
                                disabled={uploading || !listing?.path}
                              >
                                Envoyer
                              </Button>
                            </>
                          )}
                        </div>
                      </div>

                      <div className="flex flex-wrap items-center gap-2">
                        <form
                          className="flex min-w-[220px] flex-1 flex-wrap items-center gap-1.5 sm:flex-nowrap"
                          onSubmit={(event) => {
                            event.preventDefault();
                            void runSearch();
                          }}
                        >
                          <div className="relative min-w-[160px] flex-1">
                            <Search size={14} className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-muted" />
                            <input
                              className="input input-sm pl-8"
                              placeholder="Rechercher un fichier ou dossier…"
                              value={searchQuery}
                              onChange={(event) => setSearchQuery(event.target.value)}
                              maxLength={100}
                              aria-label="Rechercher dans les fichiers Minecraft"
                            />
                          </div>
                          <Button size="sm" variant="secondary" type="submit" icon={<Search size={13} />} loading={filesLoading && !searchActive}>
                            Rechercher
                          </Button>
                          {searchActive && (
                            <Button size="sm" variant="ghost" icon={<X size={13} />} onClick={clearSearch}>
                              Effacer
                            </Button>
                          )}
                        </form>
                        <span className="truncate font-mono text-[11px] text-muted" title={listing?.path}>
                          {listing?.path ?? status.directory}
                        </span>
                      </div>
                      {searchActive && listing?.search && (
                        <p className="text-xs text-muted">
                          Résultats de recherche pour « <span className="font-semibold text-text">{listing.search}</span> » ({listing.total}) —
                          recherche récursive dans le dossier courant.
                        </p>
                      )}
                    </div>

                    {filesLoading && !listing ? (
                      <div className="flex items-center justify-center gap-2 py-12 text-sm text-muted">
                        <Spinner /> {t('common.loading')}
                      </div>
                    ) : !listing ? (
                      <EmptyState
                        icon={<FolderOpen size={20} />}
                        title="Dossier non chargé"
                        description="Cliquez sur Actualiser pour charger le contenu du dossier Minecraft."
                        action={
                          <Button variant="secondary" icon={<RefreshCw size={14} />} onClick={() => void loadFiles(null)}>
                            Charger les fichiers
                          </Button>
                        }
                      />
                    ) : listing.entries.length === 0 ? (
                      <EmptyState
                        icon={<FolderOpen size={20} />}
                        title="Dossier vide"
                        description="Aucun fichier ni dossier dans cet emplacement."
                      />
                    ) : (
                      <div className={cn('overflow-x-auto transition-opacity', filesLoading && 'opacity-60')}>
                        <table className="table-pro min-w-[680px]">
                          <thead>
                            <tr>
                              <th>{t('common.name')}</th>
                              <th>{t('common.size')}</th>
                              <th>Modifié</th>
                              <th>Permissions</th>
                              <th className="text-right">{t('common.actions')}</th>
                            </tr>
                          </thead>
                          <tbody>
                            {listing.entries.map((entry) => {
                              const label = searchActive && entry.relative ? entry.relative : entry.name;
                              const Icon = entry.is_dir ? Folder : entry.is_symlink ? Link2 : FileText;
                              return (
                                <tr key={entry.path}>
                                  <td className="max-w-[320px]">
                                    <button
                                      type="button"
                                      onClick={() => openEntry(entry)}
                                      className="flex min-w-0 max-w-full items-center gap-2.5 text-left"
                                      title={entry.path}
                                    >
                                      <Icon size={17} className={cn('shrink-0', entry.is_dir ? 'text-primary' : 'text-muted')} />
                                      <span className={cn('truncate', entry.is_dir ? 'font-medium text-text' : 'text-text/90')}>{label}</span>
                                    </button>
                                  </td>
                                  <td className="whitespace-nowrap font-mono text-xs text-muted">{entry.is_dir ? '—' : formatBytes(entry.size)}</td>
                                  <td className="whitespace-nowrap text-xs text-muted" title={formatDate(entry.modified)}>
                                    {formatShortDate(entry.modified)}
                                  </td>
                                  <td className="whitespace-nowrap font-mono text-[11px] text-muted">{entry.permissions ?? '—'}</td>
                                  <td>
                                    <div className="flex items-center justify-end gap-1">
                                      {!entry.is_dir && (
                                        <>
                                          <button
                                            type="button"
                                            className="btn-icon h-8 w-8"
                                            title={canFilesManage ? 'Modifier' : 'Voir'}
                                            aria-label={canFilesManage ? `Modifier ${entry.name}` : `Voir ${entry.name}`}
                                            onClick={() => void openEditor(entry)}
                                          >
                                            <Pencil size={14} />
                                          </button>
                                          <button
                                            type="button"
                                            className="btn-icon h-8 w-8"
                                            title={t('common.download')}
                                            aria-label={`Télécharger ${entry.name}`}
                                            onClick={() => void downloadEntry(entry)}
                                          >
                                            <Download size={14} />
                                          </button>
                                        </>
                                      )}
                                      {canFilesManage && (
                                        <button
                                          type="button"
                                          className="btn-icon h-8 w-8 hover:text-danger"
                                          title={t('common.delete')}
                                          aria-label={`Supprimer ${entry.name}`}
                                          onClick={() => setDeleteTarget(entry)}
                                        >
                                          <Trash2 size={14} />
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
                </>
              )}
            </div>
          )}

          {/* ============================================================ JOURNAUX */}
          {tab === 'logs' && (
            <Card
              title="Journaux du service"
              icon={<ScrollText size={16} />}
              subtitle={`journalctl -u ${service} -f — flux en direct, secrets masqués`}
            >
              <LogViewer unit={service} heightClass="h-[520px]" />
            </Card>
          )}

          {tab === 'servers' && (
            <div className="space-y-4">
              {serverError && (
                <Alert tone="danger" title="Erreur" action={<button className="btn-icon h-7 w-7" onClick={() => setServerError(null)}><X size={14} /></button>}>
                  {serverError}
                </Alert>
              )}
              <Card title="Serveurs enregistrés" icon={<Server size={16} />} subtitle="Serveurs Minecraft gérés par NOVA (défaut = Celestech)">
                <ul className="space-y-2">
                  {servers.map((s) => (
                    <li key={s.id} className="flex items-center justify-between gap-2 rounded-xl border border-border/70 bg-surface/50 px-3 py-2">
                      <span className="min-w-0">
                        <span className="font-medium text-text">{s.label}</span>
                        <span className="ml-2 font-mono text-xs text-muted">{s.directory}</span>
                        {s.unit && <span className="ml-2 text-xs text-muted">({s.unit})</span>}
                      </span>
                      {s.id !== 'default' && (
                        <Button size="sm" variant="danger" icon={<Trash2 size={13} />} onClick={async () => {
                          try {
                            await api(`/minecraft/servers/${s.id}`, { method: 'DELETE' });
                            await loadServers();
                          } catch (e) {
                            setServerError(errorMessage(e));
                          }
                        }}>
                          Supprimer
                        </Button>
                      )}
                    </li>
                  ))}
                </ul>
              </Card>

              <Card title="Détecter des serveurs" icon={<Search size={16} />} subtitle="Recherche sur le système de fichiers et systemd">
                <Button
                  variant="secondary"
                  icon={<Search size={14} />}
                  loading={detecting}
                  onClick={async () => {
                    setDetecting(true);
                    try {
                      const res = await api<{ candidates: DetectCandidate[] }>('/minecraft/servers/detect');
                      setDetectCandidates(res.candidates || []);
                    } catch (e) {
                      setServerError(errorMessage(e));
                    } finally {
                      setDetecting(false);
                    }
                  }}
                >
                  Détecter
                </Button>
                {detectCandidates.length > 0 && (
                  <ul className="mt-3 space-y-2">
                    {detectCandidates.map((c, idx) => (
                      <li key={idx} className="flex items-center justify-between gap-2 rounded-xl border border-border/70 bg-surface/50 px-3 py-2">
                        <span className="min-w-0">
                          <span className="font-medium text-text">{c.label}</span>
                          <span className="ml-2 font-mono text-xs text-muted">{c.directory}</span>
                          {c.unit && <span className="ml-2 text-xs text-muted">({c.unit})</span>}
                          <Badge tone="muted">{c.source}</Badge>
                        </span>
                        <Button size="sm" variant="primary" onClick={async () => {
                          try {
                            await api('/minecraft/servers', {
                              method: 'POST',
                              json: { label: c.label, directory: c.directory, unit: c.unit ?? undefined },
                            });
                            await loadServers();
                          } catch (e) {
                            setServerError(errorMessage(e));
                          }
                        }}>
                          Ajouter
                        </Button>
                      </li>
                    ))}
                  </ul>
                )}
              </Card>

              <Card title="Ajouter manuellement" icon={<FolderPlus size={16} />} subtitle="Renseignez le dossier et l'unité systemd (optionnelle)">
                <form
                  className="space-y-3"
                  onSubmit={async (e) => {
                    e.preventDefault();
                    setAddingServer(true);
                    setServerError(null);
                    try {
                      await api('/minecraft/servers', {
                        method: 'POST',
                        json: {
                          label: newServerLabel.trim(),
                          directory: newServerDir.trim(),
                          unit: newServerUnit.trim() || undefined,
                        },
                      });
                      setNewServerLabel('');
                      setNewServerDir('');
                      setNewServerUnit('');
                      await loadServers();
                    } catch (err) {
                      setServerError(errorMessage(err));
                    } finally {
                      setAddingServer(false);
                    }
                  }}
                >
                  <input className="input" placeholder="Libellé" value={newServerLabel} onChange={(e) => setNewServerLabel(e.target.value)} required />
                  <input className="input font-mono text-xs" placeholder="/chemin/vers/serveur" value={newServerDir} onChange={(e) => setNewServerDir(e.target.value)} required />
                  <input className="input font-mono text-xs" placeholder="celestech.service (optionnel)" value={newServerUnit} onChange={(e) => setNewServerUnit(e.target.value)} />
                  <Button type="submit" variant="primary" loading={addingServer}>Ajouter</Button>
                </form>
              </Card>
            </div>
          )}
        </>
      )}

      {/* ============================================================ MODALES */}
      <ConfirmDialog
        open={confirmAction !== null}
        title={confirmAction === 'stop' ? 'Arrêter le serveur Minecraft ?' : 'Redémarrer le serveur Minecraft ?'}
        tone={confirmAction === 'stop' ? 'danger' : 'warning'}
        confirmLabel={confirmAction === 'stop' ? 'Arrêter' : 'Redémarrer'}
        loading={actionLoading !== null}
        onCancel={() => {
          if (actionLoading === null) setConfirmAction(null);
        }}
        onConfirm={() => {
          if (confirmAction) void performAction(confirmAction);
        }}
        message={
          confirmAction === 'stop' ? (
            <>
              Le serveur <strong className="text-text">{status?.name ?? 'Celestech'}</strong> va être arrêté. Les joueurs connectés seront
              déconnectés et le monde sera sauvegardé par le serveur avant son arrêt.
            </>
          ) : (
            <>
              Le serveur <strong className="text-text">{status?.name ?? 'Celestech'}</strong> va être redémarré. Les joueurs connectés seront
              déconnectés le temps du redémarrage.
            </>
          )
        }
      />

      <Modal
        open={mkdirOpen}
        onClose={() => {
          if (!mkdirBusy) setMkdirOpen(false);
        }}
        title="Nouveau dossier"
        subtitle={listing?.path ? `Dans ${listing.path}` : undefined}
        icon={<FolderPlus size={17} />}
        size="sm"
        footer={
          <>
            <Button variant="secondary" onClick={() => setMkdirOpen(false)} disabled={mkdirBusy}>
              {t('common.cancel')}
            </Button>
            <Button variant="primary" type="submit" form="mc-mkdir-form" loading={mkdirBusy} icon={<FolderPlus size={14} />}>
              {t('common.create')}
            </Button>
          </>
        }
      >
        <form id="mc-mkdir-form" onSubmit={(event) => void submitMkdir(event)} className="space-y-3">
          <div>
            <label className="label" htmlFor="mc-folder-name">
              Nom du dossier
            </label>
            <input
              id="mc-folder-name"
              className={cn('input', mkdirError && 'border-danger focus:border-danger')}
              value={folderName}
              onChange={(event) => {
                setFolderName(event.target.value);
                setMkdirError(null);
              }}
              placeholder="ex. plugins"
              maxLength={120}
              autoFocus
            />
            {mkdirError && <p className="mt-1.5 text-xs text-danger">{mkdirError}</p>}
          </div>
          <p className="text-xs text-muted">Le dossier sera créé dans le dossier courant, à l'intérieur du dossier Minecraft uniquement.</p>
        </form>
      </Modal>

      <Modal
        open={editor.open}
        onClose={() => {
          if (!editor.saving) setEditor(EMPTY_EDITOR);
        }}
        title={`${canFilesManage ? 'Modifier' : 'Voir'} · ${editor.name || 'fichier'}`}
        subtitle={editor.path}
        icon={<FileText size={17} />}
        size="xl"
        footer={
          <>
            <Button variant="secondary" onClick={() => setEditor(EMPTY_EDITOR)} disabled={editor.saving}>
              {canFilesManage ? t('common.cancel') : t('common.close')}
            </Button>
            {canFilesManage && (
              <Button
                variant="primary"
                icon={<CheckCircle2 size={15} />}
                loading={editor.saving}
                disabled={editor.loading || Boolean(editor.error) || editor.content === editor.original || editor.saving}
                onClick={() => void saveEditor()}
              >
                {t('common.save')}
              </Button>
            )}
          </>
        }
      >
        {editor.loading ? (
          <div className="flex items-center justify-center gap-2 py-16 text-sm text-muted">
            <Spinner /> {t('common.loading')}
          </div>
        ) : editor.error ? (
          <Alert tone="danger" title="Impossible d'ouvrir le fichier">
            {editor.error}
          </Alert>
        ) : (
          <div className="space-y-3">
            {editor.masked && (
              <Alert tone="info" title="Mot de passe RCON masqué">
                La ligne <code className="font-mono">rcon.password</code> est masquée pour votre sécurité. Laissez-la telle quelle : le mot de
                passe réel sera conservé si vous ne changez pas cette ligne.
              </Alert>
            )}
            {editor.modified && (
              <p className="text-[11px] text-muted">
                Dernière modification : {formatDate(editor.modified)}
                {editor.size !== null ? ` · ${formatBytes(editor.size)}` : ''}
                {editor.permissions ? ` · ${editor.permissions}` : ''} · Une copie de sécurité est créée avant chaque enregistrement.
              </p>
            )}
            <textarea
              className="input min-h-[55vh] resize-y font-mono text-xs leading-relaxed"
              value={editor.content}
              onChange={(event) => setEditor((prev) => ({ ...prev, content: event.target.value }))}
              readOnly={!canFilesManage}
              spellCheck={false}
              wrap="off"
              aria-label="Contenu du fichier"
            />
            {!canFilesManage && (
              <p className="flex items-center gap-1.5 text-xs text-muted">
                <Info size={13} /> Lecture seule : permission <code className="font-mono">minecraft.files.manage</code> requise.
              </p>
            )}
          </div>
        )}
      </Modal>

      <ConfirmDialog
        open={deleteTarget !== null}
        title="Supprimer cet élément ?"
        tone="danger"
        confirmLabel={t('common.delete')}
        loading={deleting}
        onCancel={() => {
          if (!deleting) setDeleteTarget(null);
        }}
        onConfirm={() => void confirmDelete()}
        message={
          deleteTarget ? (
            <>
              <code className="break-all font-mono text-xs text-text">{deleteTarget.name}</code>
              {deleteTarget.is_dir ? ' et tout son contenu' : ''} sera supprimé du serveur. Une copie de sécurité automatique est créée avant la
              suppression. Cette action est irréversible depuis l'interface.
            </>
          ) : (
            ''
          )
        }
      />
    </div>
  );
}
