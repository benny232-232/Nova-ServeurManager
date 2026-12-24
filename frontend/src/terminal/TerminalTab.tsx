import { useCallback, useEffect, useRef, useState } from 'react';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { WebLinksAddon } from '@xterm/addon-web-links';
import { AlertTriangle, PlugZap, RefreshCw, RotateCcw, WifiOff, XCircle } from 'lucide-react';
import { Button, Spinner, cn } from '../components/ui';
import { useNeonEffects } from '../components/NeonSignature';
import { wsUrl } from '../services/api';
import { CommandLineTracker } from './history';
import { buildTerminalTheme } from './theme';

export type TerminalStatus = 'connecting' | 'connected' | 'disconnected' | 'exited' | 'error';

export interface TerminalTabItem {
  id: string;
  shell: string;
  title: string;
  status: TerminalStatus;
  exitCode?: number | null;
  createdAt?: string;
}

export interface TerminalHandle {
  /** Insère du texte dans le PTY (sans appuyer sur Entrée) et donne le focus. */
  sendInput: (data: string) => void;
  focus: () => void;
  fit: () => void;
  clearView: () => void;
  reconnect: () => void;
}

interface TerminalTabProps {
  sessionId: string;
  shell: string;
  active: boolean;
  fontSize: number;
  cursorStyle: 'block' | 'underline' | 'bar';
  cursorBlink: boolean;
  scrollback: number;
  /** Chaîne qui change quand le thème (dark/light/midnight/custom) change. */
  themeKey: string;
  registerHandle: (id: string, handle: TerminalHandle | null) => void;
  onStatusChange: (id: string, status: TerminalStatus, exitCode?: number | null) => void;
  onCommand: (command: string) => void;
  onRelaunch: (tabId: string, shell: string) => void;
  onCloseTab: (tabId: string) => void;
}

interface ServerControlMessage {
  type?: string;
  code?: number | null;
  message?: string;
}

const FONT_FAMILY = '"JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, monospace';

/**
 * Un onglet de terminal = une session PTY réelle côté serveur, reliée par WebSocket.
 * Le composant reste monté lorsqu'on change d'onglet (masqué en CSS) pour conserver
 * l'état de xterm.js et la connexion.
 */
export function TerminalTab({
  sessionId,
  shell,
  active,
  fontSize,
  cursorStyle,
  cursorBlink,
  scrollback,
  themeKey,
  registerHandle,
  onStatusChange,
  onCommand,
  onRelaunch,
  onCloseTab,
}: TerminalTabProps) {
  const { neon, effects } = useNeonEffects();
  const containerRef = useRef<HTMLDivElement | null>(null);
  const mountRef = useRef<HTMLDivElement | null>(null);
  const termRef = useRef<Terminal | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const wsRef = useRef<WebSocket | null>(null);
  const statusRef = useRef<TerminalStatus>('connecting');
  const exitCodeRef = useRef<number | null>(null);
  const mountedRef = useRef(true);
  const trackerRef = useRef(new CommandLineTracker());
  const noticeTimerRef = useRef<number | null>(null);
  const connectRef = useRef<(reset?: boolean) => void>(() => undefined);
  const sendInputRef = useRef<(data: string) => boolean>(() => false);
  const onCommandRef = useRef(onCommand);
  const onStatusChangeRef = useRef(onStatusChange);
  onCommandRef.current = onCommand;
  onStatusChangeRef.current = onStatusChange;

  const [status, setStatus] = useState<TerminalStatus>('connecting');
  const [exitCode, setExitCode] = useState<number | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const applyStatus = useCallback(
    (next: TerminalStatus, code?: number | null, error?: string | null) => {
      statusRef.current = next;
      if (code !== undefined) exitCodeRef.current = code;
      if (mountedRef.current) {
        setStatus(next);
        if (code !== undefined) setExitCode(code);
        if (error !== undefined) setErrorMsg(error);
      }
      onStatusChangeRef.current(sessionId, next, code !== undefined ? code : exitCodeRef.current);
    },
    [sessionId],
  );

  const flashNotice = useCallback((message: string) => {
    if (!mountedRef.current) return;
    setNotice(message);
    if (noticeTimerRef.current) window.clearTimeout(noticeTimerRef.current);
    noticeTimerRef.current = window.setTimeout(() => {
      if (mountedRef.current) setNotice(null);
    }, 2800);
  }, []);

  sendInputRef.current = (data: string): boolean => {
    const socket = wsRef.current;
    if (!socket || socket.readyState !== WebSocket.OPEN) return false;
    try {
      socket.send(JSON.stringify({ type: 'input', data }));
      return true;
    } catch {
      return false;
    }
  };

  const connect = useCallback(
    (reset = false) => {
      if (!mountedRef.current) return;
      const term = termRef.current;
      if (!term) return;

      // Ferme proprement une éventuelle connexion précédente sans déclencher onclose.
      const previous = wsRef.current;
      wsRef.current = null;
      if (previous) {
        previous.onopen = null;
        previous.onmessage = null;
        previous.onclose = null;
        previous.onerror = null;
        try {
          previous.close();
        } catch {
          // ignore
        }
      }

      if (reset) {
        try {
          term.reset();
        } catch {
          // ignore
        }
      }
      trackerRef.current.reset();
      if (reset) setExitCode(null);
      setErrorMsg(null);
      applyStatus('connecting');

      let socket: WebSocket;
      try {
        socket = new WebSocket(wsUrl(`/api/ws/terminal/${sessionId}`));
      } catch {
        applyStatus('disconnected');
        return;
      }
      wsRef.current = socket;
      socket.binaryType = 'arraybuffer';

      socket.onopen = () => {
        if (wsRef.current !== socket) return;
        applyStatus('connected');
        const currentTerm = termRef.current;
        if (!currentTerm) return;
        try {
          fitRef.current?.fit();
        } catch {
          // ignore
        }
        try {
          socket.send(JSON.stringify({ type: 'resize', cols: currentTerm.cols, rows: currentTerm.rows }));
        } catch {
          // ignore
        }
      };

      socket.onmessage = (event: MessageEvent) => {
        if (wsRef.current !== socket) return;
        const currentTerm = termRef.current;
        if (typeof event.data === 'string') {
          try {
            const message = JSON.parse(event.data) as ServerControlMessage;
            if (message.type === 'exit') {
              const code = typeof message.code === 'number' ? message.code : null;
              exitCodeRef.current = code;
              applyStatus('exited', code, null);
              try {
                socket.close();
              } catch {
                // ignore
              }
            } else if (message.type === 'error' && message.message) {
              flashNotice(message.message);
            }
          } catch {
            // trame texte non JSON : ignorée
          }
          return;
        }
        if (!currentTerm) return;
        if (event.data instanceof ArrayBuffer) {
          currentTerm.write(new Uint8Array(event.data));
        } else if (event.data instanceof Blob) {
          void event.data
            .arrayBuffer()
            .then((buffer) => {
              if (wsRef.current === socket) termRef.current?.write(new Uint8Array(buffer));
            })
            .catch(() => undefined);
        }
      };

      socket.onerror = () => {
        // onclose est appelé juste après.
      };

      socket.onclose = (event: CloseEvent) => {
        if (wsRef.current !== socket) return;
        wsRef.current = null;
        if (statusRef.current === 'exited') return;
        if (event.code === 4401 || event.code === 4403 || event.code === 4404) {
          const reason =
            event.code === 4401
              ? 'Votre session NOVA a expiré. Reconnectez-vous puis rouvrez le terminal.'
              : event.code === 4403
                ? "Accès refusé : cette session terminal ne vous appartient pas ou le terminal n'est pas autorisé."
                : 'Session introuvable ou terminée sur le serveur.';
          applyStatus('error', null, reason);
        } else {
          applyStatus('disconnected');
        }
      };
    },
    [sessionId, applyStatus, flashNotice],
  );
  connectRef.current = connect;

  // Création unique du terminal xterm.js + connexion WebSocket de la session.
  useEffect(() => {
    mountedRef.current = true;
    const mount = mountRef.current;
    const container = containerRef.current;
    if (!mount) return;

    const term = new Terminal({
      fontFamily: FONT_FAMILY,
      fontSize,
      fontWeight: '400',
      fontWeightBold: '600',
      cursorStyle,
      cursorBlink,
      scrollback,
      theme: buildTerminalTheme(),
      allowTransparency: false,
      convertEol: false,
      lineHeight: 1.2,
      minimumContrastRatio: 1,
      rightClickSelectsWord: false,
      scrollOnUserInput: true,
      smoothScrollDuration: 0,
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.loadAddon(
      new WebLinksAddon((_event, uri) => {
        // Les liens s'ouvrent uniquement dans le navigateur externe, jamais dans l'application.
        if (/^https?:\/\//i.test(uri)) window.open(uri, '_blank', 'noopener,noreferrer');
      }),
    );
    term.open(mount);
    termRef.current = term;
    fitRef.current = fit;
    applyStatus('connecting');

    const doFit = () => {
      try {
        fit.fit();
      } catch {
        // conteneur non mesurable (onglet masqué, plein écran en transition…)
      }
    };
    const rafInitial = window.requestAnimationFrame(doFit);

    // Toutes les frappes (caractères, flèches, Tab, Ctrl+C/D/L/Z, ANSI) partent vers le PTY.
    const dataDisposable = term.onData((data) => {
      sendInputRef.current(data);
      trackerRef.current.feed(data, (command) => onCommandRef.current(command));
    });

    // Redimensionnement du PTY à chaque changement de taille de xterm.js.
    const resizeDisposable = term.onResize(({ cols, rows }) => {
      const socket = wsRef.current;
      if (socket && socket.readyState === WebSocket.OPEN) {
        try {
          socket.send(JSON.stringify({ type: 'resize', cols, rows }));
        } catch {
          // ignore
        }
      }
    });

    // Raccourcis : Ctrl+Shift+C (copier), Ctrl+Shift+V (coller). Ctrl+L reste géré par le shell.
    term.attachCustomKeyEventHandler((event: KeyboardEvent) => {
      if (event.type !== 'keydown') return true;
      if (event.ctrlKey && event.shiftKey && !event.altKey && event.code === 'KeyC') {
        event.preventDefault();
        const selection = term.getSelection();
        if (!selection) {
          flashNotice("Aucun texte sélectionné à copier.");
          return false;
        }
        if (navigator.clipboard?.writeText) {
          navigator.clipboard
            .writeText(selection)
            .then(() => flashNotice('Texte copié dans le presse-papiers.'))
            .catch(() => flashNotice('Copie impossible : presse-papiers refusé (HTTPS requis).'));
        } else {
          flashNotice('Copie impossible : presse-papiers indisponible.');
        }
        return false;
      }
      if (event.ctrlKey && event.shiftKey && !event.altKey && event.code === 'KeyV') {
        event.preventDefault();
        if (!navigator.clipboard?.readText) {
          flashNotice('Collage impossible : presse-papiers indisponible (HTTPS requis).');
          return false;
        }
        navigator.clipboard
          .readText()
          .then((text) => {
            if (!text) return;
            sendInputRef.current(text);
            trackerRef.current.feed(text, (command) => onCommandRef.current(command));
          })
          .catch(() => flashNotice("Collage impossible : autorisez l'accès au presse-papiers."));
        return false;
      }
      return true;
    });

    // Ajustement automatique au conteneur (fenêtre redimensionnée, clavier mobile, plein écran…).
    let resizeRaf = 0;
    const observer = new ResizeObserver(() => {
      window.cancelAnimationFrame(resizeRaf);
      resizeRaf = window.requestAnimationFrame(doFit);
    });
    if (container) observer.observe(container);

    registerHandle(sessionId, {
      sendInput: (data) => {
        sendInputRef.current(data);
        trackerRef.current.feed(data, (command) => onCommandRef.current(command));
        term.focus();
      },
      focus: () => term.focus(),
      fit: doFit,
      clearView: () => {
        try {
          term.clear();
        } catch {
          // ignore
        }
        term.focus();
      },
      reconnect: () => connectRef.current(true),
    });

    connectRef.current(false);

    return () => {
      mountedRef.current = false;
      window.cancelAnimationFrame(rafInitial);
      window.cancelAnimationFrame(resizeRaf);
      observer.disconnect();
      dataDisposable.dispose();
      resizeDisposable.dispose();
      const socket = wsRef.current;
      wsRef.current = null;
      if (socket) {
        socket.onopen = null;
        socket.onmessage = null;
        socket.onclose = null;
        socket.onerror = null;
        try {
          socket.close();
        } catch {
          // ignore
        }
      }
      registerHandle(sessionId, null);
      if (noticeTimerRef.current) {
        window.clearTimeout(noticeTimerRef.current);
        noticeTimerRef.current = null;
      }
      try {
        term.dispose();
      } catch {
        // ignore
      }
      termRef.current = null;
      fitRef.current = null;
    };
    // Le terminal n'est créé qu'une fois par session ; les options sont mises à jour séparément.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sessionId]);

  // Mise à jour des préférences du terminal (taille, curseur, scrollback) sans recréer la session.
  useEffect(() => {
    const term = termRef.current;
    if (!term) return;
    term.options.fontSize = fontSize;
    term.options.cursorStyle = cursorStyle;
    term.options.cursorBlink = cursorBlink;
    term.options.scrollback = scrollback;
    try {
      fitRef.current?.fit();
    } catch {
      // ignore
    }
  }, [fontSize, cursorStyle, cursorBlink, scrollback]);

  // Mise à jour du thème lorsque le thème NOVA change (les variables CSS sont appliquées
  // par le fournisseur de préférences ; on attend la frame suivante pour les lire).
  useEffect(() => {
    const term = termRef.current;
    if (!term) return;
    const raf = window.requestAnimationFrame(() => {
      if (termRef.current !== term) return;
      term.options.theme = buildTerminalTheme();
      try {
        fitRef.current?.fit();
      } catch {
        // ignore
      }
    });
    return () => window.cancelAnimationFrame(raf);
  }, [themeKey]);

  // Au passage sur l'onglet actif : recalculer la taille et rendre le focus au terminal.
  useEffect(() => {
    if (!active) return;
    const raf = window.requestAnimationFrame(() => {
      try {
        fitRef.current?.fit();
      } catch {
        // ignore
      }
      termRef.current?.focus();
    });
    return () => window.cancelAnimationFrame(raf);
  }, [active]);

  const showOverlay = status === 'disconnected' || status === 'exited' || status === 'error';

  return (
    <div
      className={cn('absolute inset-0', active ? 'visible z-10' : 'invisible z-0 pointer-events-none')}
      aria-hidden={!active}
      data-session-id={sessionId}
    >
      <div
        ref={containerRef}
        className={cn(
          'xterm-wrapper relative h-full w-full overflow-hidden',
          neon && effects !== 'none' && 'scanlines',
        )}
      >
        <div ref={mountRef} className="h-full w-full" />

        {status === 'connecting' && (
          <div className="pointer-events-none absolute right-3 top-2 z-10 flex items-center gap-1.5 rounded-full border border-border bg-card/90 px-2.5 py-1 text-[11px] text-muted shadow backdrop-blur">
            <Spinner size={11} /> Connexion à la session…
          </div>
        )}

        {notice && (
          <div
            className="pointer-events-none absolute right-3 top-10 z-20 max-w-[85%] rounded-lg border border-border bg-card/95 px-3 py-1.5 text-xs text-text shadow-pop backdrop-blur animate-fade-in"
            role="status"
          >
            {notice}
          </div>
        )}

        {showOverlay && (
          <div className="absolute inset-0 z-10 flex items-center justify-center bg-black/55 p-4 backdrop-blur-[2px]">
            <div className="w-full max-w-md rounded-2xl border border-border bg-card p-5 text-center shadow-pop animate-fade-in">
              {status === 'disconnected' && (
                <>
                  <span className="mx-auto flex h-12 w-12 items-center justify-center rounded-2xl bg-warning/15 text-warning">
                    <WifiOff size={22} />
                  </span>
                  <h3 className="mt-3 text-sm font-semibold text-text">Connexion perdue</h3>
                  <p className="mt-1.5 text-xs leading-relaxed text-muted">
                    La session shell <span className="font-mono text-text">{shell}</span> est toujours active sur le
                    serveur. Reconnectez-vous pour reprendre la main : l'écran sera restauré depuis le tampon de la session.
                  </p>
                  <div className="mt-4 flex flex-wrap justify-center gap-2">
                    <Button variant="primary" icon={<RefreshCw size={14} />} onClick={() => connectRef.current(true)}>
                      Reconnecter
                    </Button>
                    <Button variant="ghost" icon={<XCircle size={14} />} onClick={() => onCloseTab(sessionId)}>
                      Fermer l'onglet
                    </Button>
                  </div>
                </>
              )}

              {status === 'exited' && (
                <>
                  <span className="mx-auto flex h-12 w-12 items-center justify-center rounded-2xl bg-muted/15 text-muted">
                    <PlugZap size={22} />
                  </span>
                  <h3 className="mt-3 text-sm font-semibold text-text">Session terminée</h3>
                  <p className="mt-1.5 text-xs leading-relaxed text-muted">
                    Le shell <span className="font-mono text-text">{shell}</span> s'est arrêté avec le code{' '}
                    <span className="font-mono text-text">{exitCode ?? 'inconnu'}</span>.
                  </p>
                  <div className="mt-4 flex flex-wrap justify-center gap-2">
                    <Button variant="primary" icon={<RotateCcw size={14} />} onClick={() => onRelaunch(sessionId, shell)}>
                      Relancer un terminal
                    </Button>
                    <Button variant="ghost" icon={<XCircle size={14} />} onClick={() => onCloseTab(sessionId)}>
                      Fermer l'onglet
                    </Button>
                  </div>
                </>
              )}

              {status === 'error' && (
                <>
                  <span className="mx-auto flex h-12 w-12 items-center justify-center rounded-2xl bg-danger/15 text-danger">
                    <AlertTriangle size={22} />
                  </span>
                  <h3 className="mt-3 text-sm font-semibold text-text">Session indisponible</h3>
                  <p className="mt-1.5 text-xs leading-relaxed text-muted">
                    {errorMsg ?? "Cette session n'est plus accessible."}
                  </p>
                  <div className="mt-4 flex justify-center">
                    <Button variant="secondary" icon={<XCircle size={14} />} onClick={() => onCloseTab(sessionId)}>
                      Fermer l'onglet
                    </Button>
                  </div>
                </>
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
