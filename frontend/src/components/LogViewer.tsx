import { useCallback, useEffect, useRef, useState } from 'react';
import { Pause, Play, Trash2, Wifi, WifiOff } from 'lucide-react';
import { api, wsUrl } from '../services/api';
import { Badge, Button, Spinner } from './ui';

const MAX_LINES = 1200;

/**
 * Visionneuse de journaux systemd en direct (WebSocket + chargement initial REST).
 * Les secrets sont déjà masqués côté serveur.
 */
export function LogViewer({
  unit,
  heightClass = 'h-96',
  className = '',
}: {
  unit: string;
  heightClass?: string;
  className?: string;
}) {
  const [lines, setLines] = useState<string[]>([]);
  const [connected, setConnected] = useState(false);
  const [loading, setLoading] = useState(true);
  const [paused, setPaused] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const pausedRef = useRef(false);
  const bufferRef = useRef<string[]>([]);
  const autoScrollRef = useRef(true);

  pausedRef.current = paused;

  const appendLines = useCallback((incoming: string[]) => {
    if (!incoming.length) return;
    setLines((prev) => {
      const next = [...prev, ...incoming];
      return next.length > MAX_LINES ? next.slice(next.length - MAX_LINES) : next;
    });
  }, []);

  const scrollToBottom = useCallback(() => {
    const el = containerRef.current;
    if (el && autoScrollRef.current) el.scrollTop = el.scrollHeight;
  }, []);

  useEffect(() => {
    scrollToBottom();
  }, [lines, scrollToBottom]);

  useEffect(() => {
    if (!unit) return;
    let stopped = false;
    let socket: WebSocket | null = null;
    let retry: number | undefined;

    setLines([]);
    setError(null);
    setLoading(true);
    setConnected(false);

    // Chargement initial des dernières lignes
    api<{ lines: string[]; error: string | null }>(`/services/${encodeURIComponent(unit)}/logs?lines=200`)
      .then((response) => {
        if (stopped) return;
        setLines(response.lines.slice(-MAX_LINES));
        if (response.error) setError(response.error);
      })
      .catch((err: unknown) => {
        if (stopped) return;
        setError(err instanceof Error ? err.message : 'Impossible de charger les journaux.');
      })
      .finally(() => {
        if (!stopped) setLoading(false);
      });

    const connect = () => {
      if (stopped) return;
      try {
        socket = new WebSocket(wsUrl(`/api/ws/logs/${encodeURIComponent(unit)}`));
      } catch {
        retry = window.setTimeout(connect, 4000);
        return;
      }
      socket.onopen = () => {
        if (stopped) return;
        setConnected(true);
        setError(null);
      };
      socket.onmessage = (event) => {
        if (typeof event.data !== 'string') return;
        try {
          const message = JSON.parse(event.data) as { type?: string; line?: string; message?: string };
          if (message.type === 'log' && typeof message.line === 'string') {
            if (pausedRef.current) {
              bufferRef.current.push(message.line);
              if (bufferRef.current.length > MAX_LINES) bufferRef.current.splice(0, bufferRef.current.length - MAX_LINES);
            } else {
              appendLines([message.line]);
            }
          } else if (message.type === 'error' && message.message) {
            setError(message.message);
          }
        } catch {
          // trame ignorée
        }
      };
      socket.onerror = () => {
        try {
          socket?.close();
        } catch {
          // ignore
        }
      };
      socket.onclose = () => {
        if (stopped) return;
        setConnected(false);
        retry = window.setTimeout(connect, 4000);
      };
    };

    connect();
    return () => {
      stopped = true;
      if (retry) window.clearTimeout(retry);
      try {
        socket?.close();
      } catch {
        // ignore
      }
    };
  }, [unit, appendLines]);

  const togglePause = () => {
    setPaused((prev) => {
      const next = !prev;
      if (!next && bufferRef.current.length) {
        const pending = bufferRef.current;
        bufferRef.current = [];
        appendLines(pending);
      }
      return next;
    });
  };

  return (
    <div className={className}>
      <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Badge tone={connected ? 'success' : 'muted'} dot pulse={connected}>
            {connected ? 'Flux en direct' : 'Déconnecté'}
          </Badge>
          {paused && <Badge tone="warning">En pause</Badge>}
          <span className="text-[11px] text-muted">{lines.length} ligne(s)</span>
        </div>
        <div className="flex items-center gap-1.5">
          <Button
            size="sm"
            variant="secondary"
            icon={paused ? <Play size={13} /> : <Pause size={13} />}
            onClick={togglePause}
          >
            {paused ? 'Reprendre' : 'Pause'}
          </Button>
          <Button
            size="sm"
            variant="ghost"
            icon={<Trash2 size={13} />}
            onClick={() => {
              bufferRef.current = [];
              setLines([]);
            }}
          >
            Effacer
          </Button>
        </div>
      </div>
      {error && (
        <div className="mb-2 flex items-center gap-2 rounded-lg border border-warning/30 bg-warning/10 px-3 py-2 text-xs text-warning">
          <WifiOff size={13} /> {error}
        </div>
      )}
      <div
        ref={containerRef}
        onScroll={(event) => {
          const el = event.currentTarget;
          autoScrollRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
        }}
        className={`code-block ${heightClass} whitespace-pre-wrap break-words`}
        aria-live="polite"
      >
        {loading && lines.length === 0 ? (
          <span className="flex items-center gap-2 text-muted">
            <Spinner size={14} /> Chargement des journaux…
          </span>
        ) : lines.length === 0 ? (
          <span className="text-muted">Aucune ligne de journal pour le moment.</span>
        ) : (
          lines.map((line, index) => (
            <div key={`${index}-${line.slice(0, 24)}`} className="border-b border-border/20 py-0.5 last:border-b-0">
              {line || '\u00A0'}
            </div>
          ))
        )}
      </div>
      {!connected && (
        <p className="mt-2 flex items-center gap-1.5 text-[11px] text-muted">
          <Wifi size={12} /> Reconnexion automatique au flux de journaux…
        </p>
      )}
    </div>
  );
}
