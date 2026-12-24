import { forwardRef, useCallback, useEffect, useImperativeHandle, useRef, useState, type KeyboardEvent } from 'react';
import { ChevronRight, CircleStop, Eraser, History, PackagePlus, Play, RefreshCw, TerminalSquare } from 'lucide-react';
import { Badge, Button, Spinner, cn } from '../components/ui';
import { useNeonEffects } from '../components/NeonSignature';
import { wsUrl } from '../services/api';
import {
  AI_TERMINAL_WS,
  JOB_STATUS_LABELS,
  aiApi,
  isActiveJobStatus,
  runStatusTone,
  type AiJobWsEvent,
  type AiTerminalInfo,
  type AiTerminalJob,
} from '../services/ai';
import { errorMessage, formatDate } from '../services/format';
import { formatDuration, shortCommand } from './shared';

export interface AiTerminalHandle {
  runCommand: (command: string) => void;
  focusInput: () => void;
}

interface AiTerminalProps {
  projectId: string;
  canUse: boolean;
  onCommandFinished?: () => void;
}

const QUICK_COMMANDS = [
  { label: 'python main.py', command: 'python main.py' },
  { label: 'python test.py', command: 'python test.py' },
  { label: 'python neuron.py', command: 'python neuron.py' },
  { label: 'python train.py', command: 'python train.py' },
  { label: 'régression (points.csv)', command: 'python train.py --data data/points.csv --target y --task regression --epochs 500' },
];

function historyKey(projectId: string): string {
  return `nova.ai.terminal.history.${projectId}`;
}

export const AiTerminal = forwardRef<AiTerminalHandle, AiTerminalProps>(function AiTerminal({ projectId, canUse, onCommandFinished }, ref) {
  const { neon, effects } = useNeonEffects();
  const [command, setCommand] = useState('');
  const [history, setHistory] = useState<string[]>([]);
  const [historyIndex, setHistoryIndex] = useState(-1);
  const [info, setInfo] = useState<AiTerminalInfo | null>(null);
  const [jobs, setJobs] = useState<AiTerminalJob[]>([]);
  const [current, setCurrent] = useState<AiTerminalJob | null>(null);
  const [output, setOutput] = useState('');
  const [busy, setBusy] = useState(false);
  const [starting, setStarting] = useState(false);
  const [venvBusy, setVenvBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<'output' | 'history'>('output');

  const wsRef = useRef<WebSocket | null>(null);
  const fallbackTimerRef = useRef<number | null>(null);
  const finishedRef = useRef(true);
  const streamJobIdRef = useRef<string | null>(null);
  const outputRef = useRef<HTMLPreElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const busyRef = useRef(false);
  busyRef.current = busy;
  const onFinishedRef = useRef(onCommandFinished);
  onFinishedRef.current = onCommandFinished;
  const projectRef = useRef(projectId);
  projectRef.current = projectId;

  const closeStream = useCallback(() => {
    finishedRef.current = true;
    streamJobIdRef.current = null;
    if (fallbackTimerRef.current) {
      window.clearTimeout(fallbackTimerRef.current);
      fallbackTimerRef.current = null;
    }
    const ws = wsRef.current;
    wsRef.current = null;
    if (ws) {
      ws.onmessage = null;
      ws.onclose = null;
      ws.onerror = null;
      try {
        ws.close();
      } catch {
        // ignore
      }
    }
  }, []);

  const refreshInfo = useCallback(async () => {
    try {
      const response = await aiApi.terminalInfo(projectId);
      setInfo(response);
      setJobs(response.jobs);
    } catch {
      // silencieux : l'interface réessaie au prochain événement
    }
  }, [projectId]);

  useEffect(() => {
    closeStream();
    setCurrent(null);
    setOutput('');
    setBusy(false);
    setError(null);
    setTab('output');
    setInfo(null);
    setJobs([]);
    try {
      const raw = window.localStorage.getItem(historyKey(projectId));
      const parsed = raw ? (JSON.parse(raw) as unknown) : [];
      setHistory(Array.isArray(parsed) ? parsed.filter((item): item is string => typeof item === 'string').slice(-60) : []);
    } catch {
      setHistory([]);
    }
    setHistoryIndex(-1);
    void refreshInfo();
    return closeStream;
  }, [projectId, refreshInfo, closeStream]);

  // Si le WebSocket tombe pendant l'exécution, on bascule sur une interrogation périodique.
  const followJob = useCallback(
    (jobId: string, pid: string) => {
      const check = async () => {
        if (projectRef.current !== pid) return;
        try {
          const job = await aiApi.getJob(pid, jobId);
          if (projectRef.current !== pid) return;
          setCurrent(job);
          setOutput(job.output ?? '');
          if (isActiveJobStatus(job.status)) {
            fallbackTimerRef.current = window.setTimeout(() => void check(), 800);
          } else {
            finishedRef.current = true;
            setBusy(false);
            void refreshInfo();
            onFinishedRef.current?.();
          }
        } catch {
          setBusy(false);
        }
      };
      if (fallbackTimerRef.current) window.clearTimeout(fallbackTimerRef.current);
      fallbackTimerRef.current = window.setTimeout(() => void check(), 800);
    },
    [refreshInfo],
  );

  const openJobStream = useCallback(
    (job: AiTerminalJob, initialOutput = '') => {
      const pid = projectRef.current;
      closeStream();
      setCurrent(job);
      setOutput(initialOutput);
      setError(null);
      setTab('output');
      streamJobIdRef.current = job.id;
      if (!isActiveJobStatus(job.status)) {
        finishedRef.current = true;
        setBusy(false);
        return;
      }
      finishedRef.current = false;
      setBusy(true);
      try {
        const ws = new WebSocket(wsUrl(AI_TERMINAL_WS(pid, job.id)));
        wsRef.current = ws;
        ws.onmessage = (message) => {
          let payload: AiJobWsEvent;
          try {
            payload = JSON.parse(String(message.data)) as AiJobWsEvent;
          } catch {
            return;
          }
          if (payload.type === 'pong' || !payload.data) return;
          const data = payload.data;
          if (data.event === 'snapshot' || data.event === 'started') {
            if (data.job) setCurrent(data.job);
            if (data.event === 'snapshot' && typeof data.output === 'string') setOutput(data.output);
          } else if (data.event === 'output') {
            const chunk = data.data ?? '';
            setOutput((previous) => {
              const next = previous + chunk;
              return next.length > 500_000 ? next.slice(-500_000) : next;
            });
          } else if (data.event === 'finished') {
            finishedRef.current = true;
            if (data.job) {
              setCurrent(data.job);
              if (typeof data.job.output === 'string') setOutput(data.job.output);
            }
            setBusy(false);
            void refreshInfo();
            onFinishedRef.current?.();
            if (fallbackTimerRef.current) {
              window.clearTimeout(fallbackTimerRef.current);
              fallbackTimerRef.current = null;
            }
          }
        };
        ws.onerror = () => {
          try {
            ws.close();
          } catch {
            // ignore
          }
        };
        ws.onclose = () => {
          if (wsRef.current === ws) wsRef.current = null;
          if (projectRef.current !== pid) return;
          // Coupure avant l'événement « finished » : on vérifie l'état réel du processus.
          if (!finishedRef.current && streamJobIdRef.current === job.id) followJob(job.id, pid);
        };
      } catch {
        followJob(job.id, pid);
      }
    },
    [closeStream, followJob, refreshInfo],
  );

  useImperativeHandle(
    ref,
    () => ({
      runCommand: (value: string) => {
        if (!canUse) {
          setError("Votre compte n'a pas la permission d'exécuter des scripts (ai.use).");
          return;
        }
        if (busyRef.current) {
          setError('Une commande est déjà en cours. Arrêtez-la avant d\'en lancer une autre.');
          return;
        }
        void startCommand(value);
      },
      focusInput: () => inputRef.current?.focus(),
    }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [canUse, projectId],
  );

  useEffect(() => {
    if (outputRef.current) outputRef.current.scrollTop = outputRef.current.scrollHeight;
  }, [output]);

  const pushHistory = (value: string) => {
    setHistory((previous) => {
      const next = [...previous.filter((item) => item !== value), value].slice(-60);
      try {
        window.localStorage.setItem(historyKey(projectId), JSON.stringify(next));
      } catch {
        // stockage local indisponible
      }
      return next;
    });
    setHistoryIndex(-1);
  };

  async function startCommand(raw: string) {
    const trimmed = raw.trim();
    if (!trimmed || starting) return;
    setStarting(true);
    setError(null);
    try {
      const job = await aiApi.runCommand(projectId, trimmed);
      pushHistory(trimmed);
      setCommand('');
      openJobStream(job, '');
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setStarting(false);
    }
  }

  const handleVenv = async () => {
    if (!canUse || starting) return;
    if (busy) {
      setError("Une commande est déjà en cours. Attendez sa fin avant de créer l'environnement.");
      return;
    }
    setVenvBusy(true);
    setError(null);
    try {
      const job = await aiApi.createVenv(projectId);
      openJobStream(job, '');
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setVenvBusy(false);
    }
  };

  const handleStop = async () => {
    if (!current || !busy) return;
    setError(null);
    try {
      const job = await aiApi.stopJob(projectId, current.id);
      // La réponse REST peut arriver après l'événement WebSocket « finished » : ne jamais
      // écraser un état déjà terminé (arrêté, expiré, erreur) par l'état « en cours ».
      setCurrent((previous) => {
        if (!previous || previous.id !== job.id) return job;
        if (!isActiveJobStatus(previous.status)) return previous;
        return { ...previous, ...job };
      });
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  const viewJob = async (job: AiTerminalJob) => {
    if (busy && current && isActiveJobStatus(current.status)) {
      // On ne détache pas le flux du job en cours.
      setTab('output');
      return;
    }
    setError(null);
    try {
      const full = await aiApi.getJob(projectId, job.id);
      if (isActiveJobStatus(full.status)) openJobStream(full, full.output ?? '');
      else {
        closeStream();
        setCurrent(full);
        setOutput(full.output ?? '');
        setBusy(false);
        setTab('output');
      }
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Enter') {
      event.preventDefault();
      void startCommand(command);
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      if (!history.length) return;
      const next = historyIndex < 0 ? history.length - 1 : Math.max(0, historyIndex - 1);
      setHistoryIndex(next);
      setCommand(history[next] ?? '');
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (historyIndex < 0) return;
      const next = historyIndex + 1;
      if (next >= history.length) {
        setHistoryIndex(-1);
        setCommand('');
      } else {
        setHistoryIndex(next);
        setCommand(history[next] ?? '');
      }
    }
  };

  const venvExists = Boolean(info?.venv.exists);
  const statusTone = current ? runStatusTone(current.status) : 'muted';
  const isRunningCommand = Boolean(current && current.kind !== 'venv');

  return (
    <div
      className={cn(
        'flex h-full min-h-0 flex-col bg-input text-text',
        neon && effects !== 'none' && 'scanlines',
      )}
    >
      {/* En-tête du terminal */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-2.5 py-1.5">
        <div className="flex min-w-0 items-center gap-2">
          <TerminalSquare size={14} className="text-primary" />
          <span className="text-[11px] font-semibold uppercase tracking-wider text-muted">Terminal IA</span>
          {info && (
            <Badge tone={venvExists ? 'success' : 'muted'} className="text-[10px]">
              {venvExists ? 'environnement isolé (.venv)' : 'Python hôte'}
            </Badge>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-1">
          <button
            type="button"
            className={cn('inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium transition-colors', tab === 'output' ? 'bg-primary/15 text-text' : 'text-muted hover:bg-card hover:text-text')}
            onClick={() => setTab('output')}
          >
            Sortie
          </button>
          <button
            type="button"
            className={cn('inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium transition-colors', tab === 'history' ? 'bg-primary/15 text-text' : 'text-muted hover:bg-card hover:text-text')}
            onClick={() => setTab('history')}
          >
            <History size={12} /> Historique ({jobs.length})
          </button>
          {canUse && !venvExists && (
            <Button size="sm" variant="secondary" icon={venvBusy ? <Spinner size={12} /> : <PackagePlus size={12} />} disabled={venvBusy || busy} onClick={() => void handleVenv()} className="px-2 py-1 text-[11px]" title="Créer un environnement Python isolé pour ce projet (venv + numpy)">
              Créer l'environnement Python
            </Button>
          )}
          {canUse && busy && (
            <Button size="sm" variant="danger" icon={<CircleStop size={12} />} onClick={() => void handleStop()} className="px-2 py-1 text-[11px]">
              Arrêter
            </Button>
          )}
          <button type="button" className="btn-icon h-6 w-6 rounded-lg" title="Effacer la sortie affichée" aria-label="Effacer la sortie" onClick={() => setOutput('')}>
            <Eraser size={12} />
          </button>
          <button type="button" className="btn-icon h-6 w-6 rounded-lg" title="Actualiser" aria-label="Actualiser le terminal" onClick={() => void refreshInfo()}>
            <RefreshCw size={12} />
          </button>
        </div>
      </div>

      {error && (
        <div className="border-b border-danger/30 bg-danger/10 px-3 py-1.5 text-[11.5px] text-danger" role="alert">
          {error}
        </div>
      )}

      {tab === 'history' ? (
        <div className="min-h-0 flex-1 overflow-y-auto p-2">
          {jobs.length === 0 ? (
            <p className="px-2 py-4 text-center text-xs text-muted">Aucune commande lancée pour ce projet.</p>
          ) : (
            <ul className="space-y-1">
              {jobs.map((job) => (
                <li key={job.id} className="flex items-center gap-2 rounded-lg border border-border/50 bg-card/40 px-2.5 py-1.5">
                  <Badge tone={runStatusTone(job.status)} className="shrink-0 text-[10px]">
                    {job.kind === 'venv' ? 'venv' : JOB_STATUS_LABELS[job.status] ?? job.status}
                  </Badge>
                  <div className="min-w-0 flex-1">
                    <p className="truncate font-mono text-[11.5px] text-text" title={job.command}>
                      {shortCommand(job.command, 70)}
                    </p>
                    <p className="text-[10px] text-muted">
                      {formatDate(job.created_at)}
                      {job.exit_code !== null ? ` · code ${job.exit_code}` : ''} · {formatDuration(job.duration_seconds)}
                    </p>
                  </div>
                  <Button size="sm" variant="ghost" onClick={() => void viewJob(job)} className="px-2 py-1 text-[11px]">
                    Voir
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </div>
      ) : (
        <pre
          ref={outputRef}
          className="min-h-0 flex-1 overflow-auto whitespace-pre-wrap break-words px-3 py-2 font-mono text-[12px] leading-[1.55] text-slate-200"
          aria-label="Sortie du terminal IA"
        >
          {output ? (
            output
          ) : (
            <span className="text-slate-500">
              {busy
                ? 'Exécution en cours…'
                : 'La sortie du script apparaîtra ici. Exemples : python main.py · python test.py · python train.py · pip list (après création de l\'environnement).'}
            </span>
          )}
        </pre>
      )}

      {/* Barre d'état du job courant */}
      {current && (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-border/60 bg-surface/30 px-3 py-1 text-[10.5px] text-muted">
          <Badge tone={statusTone} dot pulse={busy} className="text-[10px]">
            {JOB_STATUS_LABELS[current.status] ?? current.status}
          </Badge>
          {current.exit_code !== null && <span>code de sortie : <span className={cn('font-mono', current.exit_code === 0 ? 'text-success' : 'text-danger')}>{current.exit_code}</span></span>}
          <span>durée : <span className="font-mono text-text/80">{formatDuration(current.duration_seconds)}</span></span>
          <span className="truncate font-mono" title={current.python_used ?? ''}>
            {current.venv_used ? 'venv du projet' : 'Python hôte'}
          </span>
          {current.truncated && <span className="text-warning">sortie tronquée</span>}
          {current.error && <span className="min-w-0 flex-1 truncate text-warning" title={current.error}>{current.error}</span>}
        </div>
      )}

      {/* Ligne de commande */}
      <div className="border-t border-border/60 px-2.5 pb-2 pt-1.5">
        <div className="flex flex-wrap items-center gap-1.5 pb-1.5">
          {QUICK_COMMANDS.map((item) => (
            <button
              key={item.label}
              type="button"
              disabled={!canUse || busy || starting}
              onClick={() => void startCommand(item.command)}
              className="rounded-full border border-border/70 bg-card/50 px-2 py-0.5 font-mono text-[10.5px] text-muted transition-colors hover:border-primary/40 hover:text-text disabled:cursor-not-allowed disabled:opacity-40"
            >
              {item.label}
            </button>
          ))}
        </div>
        <form
          className="flex items-center gap-1.5"
          onSubmit={(event) => {
            event.preventDefault();
            void startCommand(command);
          }}
        >
          <div className="relative min-w-0 flex-1">
            <ChevronRight size={15} className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-primary" />
            <input
              ref={inputRef}
              id="ai-terminal-input"
              className="input input-sm w-full py-1.5 pl-8 font-mono text-[12px]"
              placeholder={canUse ? 'python train.py   ·   pip install numpy (environnement du projet requis)' : 'Lecture seule : permission ai.use requise'}
              value={command}
              onChange={(event) => setCommand(event.target.value)}
              onKeyDown={onKeyDown}
              disabled={!canUse || busy}
              autoComplete="off"
              spellCheck={false}
              aria-label="Commande Python"
            />
          </div>
          <Button
            type="submit"
            size="sm"
            variant="primary"
            icon={starting ? <Spinner size={12} /> : <Play size={12} />}
            disabled={!canUse || busy || starting || !command.trim()}
            className="shrink-0"
          >
            {isRunningCommand && busy ? 'En cours…' : 'Exécuter'}
          </Button>
        </form>
      </div>
    </div>
  );
});
