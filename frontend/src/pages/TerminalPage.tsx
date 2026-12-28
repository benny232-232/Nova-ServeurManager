import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import '@xterm/xterm/css/xterm.css';
import {
  Clock,
  Copy,
  CornerDownLeft,
  Eraser,
  History,
  Lock,
  Maximize2,
  Minimize2,
  Plus,
  RefreshCw,
  SquareTerminal,
  Terminal as TerminalIcon,
  Trash2,
  X,
} from 'lucide-react';
import {
  Alert,
  Badge,
  Button,
  ConfirmDialog,
  EmptyState,
  PageHeader,
  Spinner,
  Toggle,
  cn,
} from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import { usePreferences } from '../hooks/usePreferences';
import { ApiError, api } from '../services/api';
import { errorMessage, formatShortDate, formatTime } from '../services/format';
import {
  appendHistory,
  clearStoredHistory,
  loadHistory,
  saveHistory,
  type HistoryEntry,
} from '../terminal/history';
import {
  TerminalTab,
  type TerminalHandle,
  type TerminalStatus,
  type TerminalTabItem,
} from '../terminal/TerminalTab';

interface ShellInfo {
  path: string;
  name: string;
}

interface ShellsResponse {
  enabled: boolean;
  shells: ShellInfo[];
  default_shell: string;
  can_use: boolean;
}

interface SessionMeta {
  id: string;
  shell: string;
  cwd: string;
  cols: number;
  rows: number;
  created_at: string;
  alive: boolean;
  exit_code: number | null;
  attached_clients: number;
  busy: boolean;
}

type BannerTone = 'info' | 'success' | 'warning' | 'danger';

interface Banner {
  tone: BannerTone;
  message: string;
}

function shellBaseName(shellPath: string): string {
  const parts = (shellPath || '').split('/');
  return parts[parts.length - 1] || shellPath || 'shell';
}

function shellLabel(info: ShellsResponse | null, shellPath: string): string {
  const found = info?.shells.find((shell) => shell.path === shellPath);
  return found?.name || shellBaseName(shellPath);
}

function nextTitle(base: string, existing: Array<{ title: string }>): string {
  const used = new Set(existing.map((tab) => tab.title));
  if (!used.has(base)) return base;
  let counter = 2;
  while (used.has(`${base} ${counter}`)) counter += 1;
  return `${base} ${counter}`;
}

function pickShell(info: ShellsResponse, preferred: string): string {
  const paths = info.shells.map((shell) => shell.path);
  for (const candidate of [preferred, info.default_shell, '/bin/bash']) {
    if (candidate && paths.includes(candidate)) return candidate;
  }
  return paths[0] ?? '';
}

function statusLabel(status: TerminalStatus): string {
  switch (status) {
    case 'connected':
      return 'Connecté';
    case 'connecting':
      return 'Connexion…';
    case 'disconnected':
      return 'Connexion perdue';
    case 'exited':
      return 'Session terminée';
    case 'error':
      return 'Indisponible';
    default:
      return 'Inconnu';
  }
}

function StatusDot({ status, className = '' }: { status: TerminalStatus; className?: string }) {
  const tone =
    status === 'connected'
      ? 'bg-success animate-pulse-soft'
      : status === 'connecting'
        ? 'bg-warning animate-pulse-soft'
        : status === 'disconnected' || status === 'error'
          ? 'bg-danger'
          : 'bg-muted';
  return <span className={cn('inline-block h-2 w-2 shrink-0 rounded-full', tone, className)} aria-hidden="true" />;
}

export default function TerminalPage() {
  const { user, hasPerm } = useAuth();
  const t = useT();
  const { prefs, updatePreferences } = usePreferences();
  const canTerminalPerm = hasPerm('terminal.use');

  const [shellInfo, setShellInfo] = useState<ShellsResponse | null>(null);
  const [loadingInit, setLoadingInit] = useState(true);
  const [initError, setInitError] = useState<string | null>(null);
  const [selectedShell, setSelectedShell] = useState('');
  const [tabs, setTabs] = useState<TerminalTabItem[]>([]);
  const [activeTabId, setActiveTabId] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [banner, setBanner] = useState<Banner | null>(null);
  const [closeTarget, setCloseTarget] = useState<TerminalTabItem | null>(null);
  const [closing, setClosing] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [history, setHistory] = useState<HistoryEntry[]>(() => loadHistory());
  const [panelNotice, setPanelNotice] = useState<string | null>(null);
  const [isFullscreen, setIsFullscreen] = useState(false);

  const initRef = useRef<number | null>(null);
  const shellInfoRef = useRef<ShellsResponse | null>(null);
  const selectedShellRef = useRef('');
  const tabsRef = useRef<TerminalTabItem[]>([]);
  const activeTabIdRef = useRef<string | null>(null);
  const prefsRef = useRef(prefs);
  const historyRef = useRef(history);
  const handlesRef = useRef<Map<string, TerminalHandle>>(new Map());
  const creatingRef = useRef(false);
  const terminalAreaRef = useRef<HTMLDivElement | null>(null);
  const fullscreenRef = useRef<HTMLDivElement | null>(null);

  tabsRef.current = tabs;
  activeTabIdRef.current = activeTabId;
  selectedShellRef.current = selectedShell;
  prefsRef.current = prefs;
  historyRef.current = history;

  /* ---------------------------------------------------------------- handles */
  const registerHandle = useCallback((id: string, handle: TerminalHandle | null) => {
    if (handle) handlesRef.current.set(id, handle);
    else handlesRef.current.delete(id);
  }, []);

  const handleStatusChange = useCallback((id: string, status: TerminalStatus, exitCode?: number | null) => {
    setTabs((prev) =>
      prev.map((tab) =>
        tab.id === id ? { ...tab, status, exitCode: exitCode !== undefined ? exitCode : tab.exitCode } : tab,
      ),
    );
  }, []);

  const handleCommand = useCallback((command: string) => {
    if (!prefsRef.current.terminal.save_history) return;
    const next = appendHistory(historyRef.current, command);
    if (next === historyRef.current) return;
    historyRef.current = next;
    setHistory(next);
    saveHistory(next);
  }, []);

  /* ---------------------------------------------------------------- sessions */
  const createSession = useCallback(async (shellPath?: string): Promise<string | null> => {
    if (creatingRef.current) return null;
    creatingRef.current = true;
    setCreating(true);
    setBanner(null);
    try {
      const info = shellInfoRef.current;
      if (!info) throw new Error("Les shells du serveur n'ont pas encore été chargés.");
      const target = shellPath || selectedShellRef.current || info.default_shell || '';
      if (!target) throw new Error('Aucun shell sélectionné.');
      if (!info.shells.some((shell) => shell.path === target)) {
        throw new Error("Le shell sélectionné n'est pas disponible sur le serveur.");
      }
      const rect = terminalAreaRef.current?.getBoundingClientRect();
      const cols = rect && rect.width > 0 ? Math.max(20, Math.min(500, Math.floor((rect.width - 28) / 8.4))) : 120;
      const rows = rect && rect.height > 0 ? Math.max(5, Math.min(300, Math.floor((rect.height - 24) / 18))) : 30;
      const meta = await api<SessionMeta>('/terminal/sessions', {
        method: 'POST',
        json: { shell: target, cols, rows },
      });
      const base = shellLabel(info, meta.shell);
      setTabs((prev) => [
        ...prev,
        { id: meta.id, shell: meta.shell, title: nextTitle(base, prev), status: 'connecting', createdAt: meta.created_at },
      ]);
      setActiveTabId(meta.id);
      return meta.id;
    } catch (err) {
      setBanner({ tone: 'danger', message: errorMessage(err) });
      return null;
    } finally {
      creatingRef.current = false;
      setCreating(false);
    }
  }, []);

  const init = useCallback(async () => {
    setLoadingInit(true);
    setInitError(null);
    try {
      const info = await api<ShellsResponse>('/terminal/shells');
      shellInfoRef.current = info;
      setShellInfo(info);
      const preferred = pickShell(info, prefsRef.current.terminal.shell);
      selectedShellRef.current = preferred;
      setSelectedShell(preferred);
      if (!info.enabled || !info.can_use || info.shells.length === 0) return;
      // Réattache les sessions encore vivantes sur le serveur (persistance de session).
      const sessionsResponse = await api<{ sessions: SessionMeta[] }>('/terminal/sessions');
      const alive = (sessionsResponse.sessions || []).filter((session) => session.alive);
      if (alive.length > 0) {
        const restored: TerminalTabItem[] = [];
        for (const session of alive) {
          restored.push({
            id: session.id,
            shell: session.shell,
            title: nextTitle(shellLabel(info, session.shell), restored),
            status: 'connecting',
            createdAt: session.created_at,
          });
        }
        setTabs(restored);
        setActiveTabId(restored[0].id);
      } else {
        await createSession(preferred);
      }
    } catch (err) {
      setInitError(errorMessage(err));
    } finally {
      setLoadingInit(false);
    }
  }, [createSession]);

  useEffect(() => {
    const uid = user?.id ?? null;
    if (uid === null || initRef.current === uid) return;
    initRef.current = uid;
    void init();
  }, [user?.id, init]);

  const retryInit = () => {
    initRef.current = null;
    void init();
  };

  const performCloseTab = useCallback(async (tabId: string) => {
    const tab = tabsRef.current.find((item) => item.id === tabId);
    if (tab && tab.status !== 'exited' && tab.status !== 'error') {
      try {
        await api(`/terminal/sessions/${tabId}`, { method: 'DELETE' });
      } catch (err) {
        if (!(err instanceof ApiError && err.status === 404)) {
          setBanner({ tone: 'danger', message: errorMessage(err) });
        }
      }
    }
    handlesRef.current.delete(tabId);
    const current = tabsRef.current;
    const index = current.findIndex((item) => item.id === tabId);
    const remaining = current.filter((item) => item.id !== tabId);
    setTabs((prev) => prev.filter((item) => item.id !== tabId));
    if (activeTabIdRef.current === tabId) {
      const candidate = remaining.length > 0 ? remaining[Math.min(Math.max(index, 0), remaining.length - 1)] : null;
      setActiveTabId(candidate ? candidate.id : null);
    }
  }, []);

  const requestCloseTab = useCallback(
    (tabId: string) => {
      const tab = tabsRef.current.find((item) => item.id === tabId);
      if (!tab) return;
      if (tab.status === 'exited' || tab.status === 'error') {
        void performCloseTab(tabId);
        return;
      }
      setCloseTarget(tab);
    },
    [performCloseTab],
  );

  const confirmClose = async () => {
    if (!closeTarget || closing) return;
    setClosing(true);
    await performCloseTab(closeTarget.id);
    setClosing(false);
    setCloseTarget(null);
  };

  const relaunchTab = useCallback(
    async (tabId: string, shellPath: string) => {
      const newId = await createSession(shellPath);
      if (!newId) return;
      handlesRef.current.delete(tabId);
      setTabs((prev) => prev.filter((item) => item.id !== tabId));
      if (activeTabIdRef.current === tabId) setActiveTabId(newId);
    },
    [createSession],
  );

  /* ---------------------------------------------------------------- historique local */
  const clearHistory = () => {
    clearStoredHistory();
    historyRef.current = [];
    setHistory([]);
    setPanelNotice('Historique local effacé.');
  };

  const copyHistoryCommand = (command: string) => {
    if (!navigator.clipboard?.writeText) {
      setPanelNotice('Copie impossible : presse-papiers indisponible (HTTPS requis).');
      return;
    }
    navigator.clipboard
      .writeText(command)
      .then(() => setPanelNotice('Commande copiée dans le presse-papiers.'))
      .catch(() => setPanelNotice('Copie impossible : presse-papiers refusé.'));
  };

  const insertHistoryCommand = (command: string) => {
    const activeId = activeTabIdRef.current;
    const tab = tabsRef.current.find((item) => item.id === activeId);
    if (!activeId || !tab) {
      setPanelNotice("Aucun terminal actif : ouvrez d'abord un terminal.");
      return;
    }
    if (tab.status !== 'connected') {
      setPanelNotice("Le terminal actif n'est pas connecté. Reconnectez-le puis réessayez.");
      return;
    }
    const handle = handlesRef.current.get(activeId);
    if (!handle) {
      setPanelNotice("Le terminal actif n'est pas encore prêt.");
      return;
    }
    // Insertion sans exécution : l'utilisateur relit puis appuie sur Entrée.
    handle.sendInput(command);
    setHistoryOpen(false);
  };

  /* ---------------------------------------------------------------- plein écran */
  useEffect(() => {
    const onFullscreenChange = () => {
      setIsFullscreen(Boolean(document.fullscreenElement));
      window.setTimeout(() => {
        handlesRef.current.forEach((handle) => handle.fit());
      }, 80);
    };
    document.addEventListener('fullscreenchange', onFullscreenChange);
    return () => document.removeEventListener('fullscreenchange', onFullscreenChange);
  }, []);

  const toggleFullscreen = async () => {
    try {
      if (document.fullscreenElement) {
        await document.exitFullscreen();
      } else if (fullscreenRef.current) {
        await fullscreenRef.current.requestFullscreen();
      }
    } catch {
      setBanner({ tone: 'warning', message: "Le mode plein écran n'est pas disponible dans ce contexte." });
    }
  };

  /* ---------------------------------------------------------------- dérivés */
  const themeKey = useMemo(
    () => `${prefs.theme}:${JSON.stringify(prefs.custom_colors || {})}`,
    [prefs.theme, prefs.custom_colors],
  );

  const canUse = Boolean(canTerminalPerm && shellInfo && shellInfo.enabled && shellInfo.can_use && shellInfo.shells.length > 0);
  const readOnly = Boolean(shellInfo && (!canTerminalPerm || !shellInfo.can_use));
  const disabledOnServer = Boolean(shellInfo && canTerminalPerm && shellInfo.can_use && !shellInfo.enabled);
  const noShell = Boolean(shellInfo && canTerminalPerm && shellInfo.enabled && shellInfo.shells.length === 0);
  const activeTab = tabs.find((tab) => tab.id === activeTabId) ?? null;

  return (
    <div>
      <PageHeader
        title={t('nav.terminal')}
        subtitle="Session shell interactive sur le serveur Fedora, via un vrai PTY et un WebSocket chiffré."
        icon={<SquareTerminal size={21} />}
        badge={
          canUse ? (
            <Badge tone="info" dot pulse={creating || tabs.some((tab) => tab.status === 'connected')}>
              {tabs.length} session{tabs.length > 1 ? 's' : ''} ouverte{tabs.length > 1 ? 's' : ''}
            </Badge>
          ) : undefined
        }
        actions={
          canUse && shellInfo ? (
            <>
              <div className="flex items-center gap-1.5">
                <label htmlFor="terminal-shell-select" className="sr-only">
                  Shell
                </label>
                <select
                  id="terminal-shell-select"
                  className="input input-sm w-auto min-w-[104px]"
                  value={selectedShell}
                  onChange={(event) => {
                    setSelectedShell(event.target.value);
                    selectedShellRef.current = event.target.value;
                  }}
                  disabled={creating}
                  title="Shell utilisé pour les nouveaux terminaux"
                >
                  {shellInfo.shells.map((shell) => (
                    <option key={shell.path} value={shell.path}>
                      {shell.name}
                    </option>
                  ))}
                </select>
              </div>
              <Button
                variant="primary"
                icon={<Plus size={15} />}
                loading={creating}
                onClick={() => void createSession()}
                disabled={!selectedShell}
              >
                Nouveau terminal
              </Button>
              <Button
                variant="secondary"
                icon={<History size={15} />}
                onClick={() => {
                  setPanelNotice(null);
                  setHistoryOpen(true);
                }}
                aria-label="Ouvrir l'historique local"
                title="Historique local des commandes"
              >
                <span className="hidden sm:inline">Historique</span>
                {history.length > 0 && (
                  <span className="rounded-full bg-primary/15 px-1.5 py-0.5 text-[10px] font-semibold text-primary">
                    {history.length}
                  </span>
                )}
              </Button>
              <Button
                variant="secondary"
                icon={isFullscreen ? <Minimize2 size={15} /> : <Maximize2 size={15} />}
                onClick={() => void toggleFullscreen()}
                aria-label={isFullscreen ? 'Quitter le plein écran' : 'Plein écran'}
                title={isFullscreen ? 'Quitter le plein écran' : 'Plein écran'}
              >
                <span className="hidden lg:inline">{isFullscreen ? 'Quitter' : 'Plein écran'}</span>
              </Button>
            </>
          ) : undefined
        }
      />

      {banner && (
        <Alert
          tone={banner.tone}
          className="mb-4"
          action={
            <button type="button" className="btn-icon h-7 w-7" aria-label="Masquer le message" onClick={() => setBanner(null)}>
              <X size={14} />
            </button>
          }
        >
          {banner.message}
        </Alert>
      )}

      {loadingInit && !shellInfo ? (
        <div className="card flex min-h-[320px] flex-col items-center justify-center gap-3 p-8 text-sm text-muted">
          <Spinner size={22} className="text-primary" />
          Initialisation du terminal…
        </div>
      ) : initError && !shellInfo ? (
        <div className="card p-6">
          <Alert
            tone="danger"
            title="Impossible de charger le terminal"
            action={
              <Button size="sm" variant="secondary" icon={<RefreshCw size={13} />} onClick={retryInit}>
                Réessayer
              </Button>
            }
          >
            {initError}
          </Alert>
        </div>
      ) : readOnly ? (
        <>
          <Alert tone="warning" title="Accès en lecture seule" className="mb-4">
            Votre rôle ne permet pas d'ouvrir un terminal. Demandez à un administrateur la permission{' '}
            <span className="font-mono">terminal.use</span> (rôle opérateur ou administrateur).
          </Alert>
          <div className="card">
            <EmptyState
              icon={<Lock size={22} />}
              title="Terminal non autorisé"
              description="Le terminal Linux exécute de vraies commandes sur le serveur. Il est réservé aux utilisateurs autorisés."
            />
          </div>
        </>
      ) : disabledOnServer ? (
        <div className="card p-6">
          <Alert tone="warning" title="Terminal désactivé">
            Le terminal est désactivé dans la configuration du serveur (
            <span className="font-mono">NOVA_TERMINAL_ENABLED=false</span>).
          </Alert>
        </div>
      ) : noShell ? (
        <div className="card p-6">
          <Alert tone="warning" title="Aucun shell disponible">
            Aucun shell interactif (bash, sh, zsh, fish) n'a été trouvé sur le serveur. Installez bash ou vérifiez{' '}
            <span className="font-mono">NOVA_TERMINAL_SHELLS</span>.
          </Alert>
        </div>
      ) : (
        <div
          ref={fullscreenRef}
          className={cn(
            'card flex flex-col overflow-hidden border-border bg-[rgb(var(--c-input))]',
            isFullscreen && 'rounded-none border-0',
          )}
          style={
            isFullscreen
              ? { height: '100vh', width: '100vw', borderRadius: 0, border: 'none' }
              : { height: 'calc(100vh - 240px)', minHeight: 440 }
          }
        >
          {/* Barre d'onglets */}
          <div className="flex items-stretch justify-between gap-2 border-b border-border bg-surface/80 px-2 pt-2 backdrop-blur">
            <div className="flex min-w-0 flex-1 items-end gap-1 overflow-x-auto" role="tablist" aria-label="Sessions de terminal">
              {tabs.map((tab) => {
                const isActive = tab.id === activeTabId;
                return (
                  <div
                    key={tab.id}
                    role="tab"
                    aria-selected={isActive}
                    className={cn(
                      'group flex shrink-0 items-center gap-0.5 rounded-t-xl border border-b-0 pl-1 pr-0.5 transition-colors',
                      isActive
                        ? 'border-border bg-[rgb(var(--c-input))] text-text'
                        : 'border-transparent bg-transparent text-muted hover:bg-card/70 hover:text-text',
                    )}
                  >
                    <button
                      type="button"
                      onClick={() => setActiveTabId(tab.id)}
                      className="flex min-w-0 items-center gap-2 px-2 py-2 text-xs"
                      title={`${tab.shell}${tab.createdAt ? ` · ouvert à ${formatTime(tab.createdAt)}` : ''}`}
                    >
                      <StatusDot status={tab.status} />
                      <TerminalIcon size={13} className="shrink-0 opacity-70" />
                      <span className="max-w-[140px] truncate font-medium">{tab.title}</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => requestCloseTab(tab.id)}
                      className="rounded-md p-1 text-muted transition-colors hover:bg-danger/15 hover:text-danger"
                      aria-label={`Fermer ${tab.title}`}
                      title="Fermer le terminal"
                    >
                      <X size={13} />
                    </button>
                  </div>
                );
              })}
              {tabs.length === 0 && <span className="px-2 py-2 text-xs text-muted">Aucune session</span>}
            </div>
            <div className="flex shrink-0 items-center gap-1 pb-1.5">
              {activeTab && (
                <Badge
                  tone={
                    activeTab.status === 'connected'
                      ? 'success'
                      : activeTab.status === 'connecting'
                        ? 'warning'
                        : activeTab.status === 'disconnected' || activeTab.status === 'error'
                          ? 'danger'
                          : 'muted'
                  }
                  dot
                  pulse={activeTab.status === 'connected' || activeTab.status === 'connecting'}
                  className="hidden sm:inline-flex"
                >
                  {statusLabel(activeTab.status)}
                </Badge>
              )}
              <button
                type="button"
                className="btn-icon h-8 w-8"
                title="Effacer l'affichage du terminal actif"
                aria-label="Effacer l'affichage du terminal actif"
                disabled={!activeTab}
                onClick={() => {
                  if (activeTabId) handlesRef.current.get(activeTabId)?.clearView();
                }}
              >
                <Eraser size={15} />
              </button>
              {isFullscreen && (
                <button
                  type="button"
                  className="btn-icon h-8 w-8"
                  title="Quitter le plein écran"
                  aria-label="Quitter le plein écran"
                  onClick={() => void toggleFullscreen()}
                >
                  <Minimize2 size={15} />
                </button>
              )}
            </div>
          </div>

          {/* Zone terminal : tous les onglets restent montés, seul l'actif est visible */}
          <div className="relative min-h-0 flex-1">
            <div ref={terminalAreaRef} className="absolute inset-0">
              {tabs.map((tab) => (
                <TerminalTab
                  key={tab.id}
                  sessionId={tab.id}
                  shell={tab.shell}
                  active={tab.id === activeTabId}
                  fontSize={prefs.terminal.font_size}
                  cursorStyle={prefs.terminal.cursor_style}
                  cursorBlink={prefs.terminal.cursor_blink}
                  scrollback={prefs.terminal.scrollback}
                  themeKey={themeKey}
                  registerHandle={registerHandle}
                  onStatusChange={handleStatusChange}
                  onCommand={handleCommand}
                  onRelaunch={relaunchTab}
                  onCloseTab={requestCloseTab}
                />
              ))}
              {tabs.length === 0 && (
                <div className="flex h-full items-center justify-center p-6">
                  <EmptyState
                    icon={<SquareTerminal size={22} />}
                    title="Aucun terminal ouvert"
                    description="Ouvrez une nouvelle session shell interactive sur le serveur Fedora. Chaque onglet est une vraie session PTY indépendante avec son répertoire courant, ses variables et son historique."
                    action={
                      <Button
                        variant="primary"
                        icon={<Plus size={15} />}
                        loading={creating}
                        onClick={() => void createSession()}
                        disabled={!canUse || !selectedShell}
                      >
                        Nouveau terminal
                      </Button>
                    }
                  />
                </div>
              )}
            </div>
          </div>

          {/* Barre d'état et raccourcis */}
          <div className="flex items-center justify-between gap-3 border-t border-border/70 bg-surface/60 px-3 py-1.5 text-[11px] text-muted">
            <div className="flex min-w-0 items-center gap-2">
              {activeTab ? (
                <>
                  <StatusDot status={activeTab.status} />
                  <span className="truncate">
                    {statusLabel(activeTab.status)} · <span className="font-mono">{shellBaseName(activeTab.shell)}</span>
                  </span>
                </>
              ) : (
                <span>Aucune session active</span>
              )}
            </div>
            <div className="hidden items-center gap-3 md:flex">
              <span>
                <span className="kbd">Ctrl+Shift+C</span> copier
              </span>
              <span>
                <span className="kbd">Ctrl+Shift+V</span> coller
              </span>
              <span>
                <span className="kbd">Ctrl+L</span> effacer
              </span>
            </div>
          </div>
        </div>
      )}

      {/* Tiroir : historique local */}
      {historyOpen && (
        <div
          className="fixed inset-0 z-[75]"
          role="dialog"
          aria-modal="true"
          aria-label="Historique local du terminal"
        >
          <div className="absolute inset-0 bg-black/55 backdrop-blur-sm" onClick={() => setHistoryOpen(false)} />
          <aside className="absolute right-0 top-0 flex h-full w-full max-w-md flex-col border-l border-border bg-surface shadow-pop animate-slide-in-right">
            <header className="flex items-start justify-between gap-3 border-b border-border px-4 py-4">
              <div className="flex items-start gap-3">
                <span className="flex h-9 w-9 items-center justify-center rounded-xl bg-primary/15 text-primary">
                  <History size={17} />
                </span>
                <div>
                  <h2 className="text-base font-semibold text-text">Historique local</h2>
                  <p className="text-xs text-muted">
                    {history.length} commande{history.length > 1 ? 's' : ''} · stocké dans ce navigateur
                  </p>
                </div>
              </div>
              <button
                type="button"
                className="btn-icon"
                onClick={() => setHistoryOpen(false)}
                aria-label="Fermer l'historique"
              >
                <X size={18} />
              </button>
            </header>

            <div className="space-y-3 border-b border-border/70 px-4 py-3.5">
              <Toggle
                checked={prefs.terminal.save_history}
                onChange={(value) => updatePreferences({ terminal: { ...prefs.terminal, save_history: value } })}
                label="Enregistrer les commandes localement"
                description="Selon les préférences de confidentialité. Les mots de passe, jetons et clés ne sont jamais enregistrés."
              />
              <div className="flex items-start justify-between gap-2">
                <p className="text-[11px] leading-relaxed text-muted">
                  Cliquez sur une commande pour l'insérer dans le terminal actif (sans l'exécuter).
                </p>
                <Button
                  size="sm"
                  variant="ghost"
                  icon={<Trash2 size={13} />}
                  disabled={history.length === 0}
                  onClick={clearHistory}
                >
                  Effacer
                </Button>
              </div>
              {panelNotice && (
                <div className="rounded-lg border border-border bg-card px-3 py-2 text-xs text-text animate-fade-in" role="status">
                  {panelNotice}
                </div>
              )}
            </div>

            <div className="flex-1 overflow-y-auto p-3">
              {history.length === 0 ? (
                <EmptyState
                  icon={<History size={20} />}
                  title="Aucune commande enregistrée"
                  description={
                    prefs.terminal.save_history
                      ? "Les commandes saisies dans le terminal apparaîtront ici, à l'exception de celles contenant des secrets."
                      : "L'enregistrement local est désactivé dans les préférences de confidentialité."
                  }
                />
              ) : (
                <ul className="space-y-1.5">
                  {history.map((entry, index) => (
                    <li
                      key={`${entry.at}-${index}-${entry.cmd}`}
                      className="group rounded-xl border border-border/70 bg-card/60 p-2.5 transition-colors hover:border-primary/40"
                    >
                      <div className="flex items-start justify-between gap-2">
                        <button
                          type="button"
                          className="min-w-0 flex-1 text-left"
                          title="Insérer dans le terminal actif"
                          onClick={() => insertHistoryCommand(entry.cmd)}
                        >
                          <code className="block whitespace-pre-wrap break-all text-xs leading-relaxed text-text">
                            {entry.cmd}
                          </code>
                          {entry.at > 0 && (
                            <span className="mt-1 flex items-center gap-1 text-[10px] text-muted">
                              <Clock size={10} /> {formatShortDate(entry.at)}
                            </span>
                          )}
                        </button>
                        <div className="flex shrink-0 items-center gap-0.5">
                          <button
                            type="button"
                            className="btn-icon h-7 w-7"
                            title="Insérer dans le terminal actif"
                            aria-label={`Insérer la commande ${entry.cmd}`}
                            onClick={() => insertHistoryCommand(entry.cmd)}
                          >
                            <CornerDownLeft size={13} />
                          </button>
                          <button
                            type="button"
                            className="btn-icon h-7 w-7"
                            title="Copier la commande"
                            aria-label={`Copier la commande ${entry.cmd}`}
                            onClick={() => copyHistoryCommand(entry.cmd)}
                          >
                            <Copy size={13} />
                          </button>
                        </div>
                      </div>
                    </li>
                  ))}
                </ul>
              )}
            </div>

            <footer className="border-t border-border px-4 py-2.5 text-[11px] leading-relaxed text-muted">
              Historique conservé uniquement dans ce navigateur (localStorage). Le shell conserve aussi son propre
              historique côté serveur.
            </footer>
          </aside>
        </div>
      )}

      {/* Confirmation de fermeture d'un onglet actif */}
      <ConfirmDialog
        open={closeTarget !== null}
        title="Fermer le terminal ?"
        message={
          closeTarget ? (
            <>
              La session <span className="font-mono text-text">{closeTarget.title}</span> (
              <span className="font-mono">{closeTarget.shell}</span>) sera définitivement terminée sur le serveur. Le
              répertoire courant, les variables d'environnement et l'état du shell seront perdus.
            </>
          ) : undefined
        }
        confirmLabel="Fermer le terminal"
        cancelLabel="Annuler"
        tone="danger"
        loading={closing}
        onCancel={() => {
          if (!closing) setCloseTarget(null);
        }}
        onConfirm={() => void confirmClose()}
      />
    </div>
  );
}
