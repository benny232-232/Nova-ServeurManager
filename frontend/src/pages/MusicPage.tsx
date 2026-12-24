import { useCallback, useEffect, useMemo, useRef, useState, type ChangeEvent, type DragEvent } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  ArrowUpDown,
  ChevronDown,
  ChevronUp,
  Disc3,
  FolderOpen,
  Globe,
  GripVertical,
  ListMusic,
  ListPlus,
  Music2,
  Pause,
  Play,
  RefreshCw,
  Repeat,
  Repeat1,
  Search,
  Shuffle,
  SkipBack,
  SkipForward,
  Square,
  Trash2,
  Upload,
  Volume2,
  VolumeX,
  X,
} from 'lucide-react';
import {
  Alert,
  Badge,
  Button,
  Card,
  ConfirmDialog,
  EmptyState,
  PageHeader,
  ProgressBar,
  cn,
} from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import { wsUrl } from '../services/api';
import { errorMessage } from '../services/format';
import {
  musicApi,
  musicCoverUrl,
  type MusicLibrary,
  type MusicRepeatMode,
  type MusicStatus,
  type MusicTrack,
} from '../services/music';

/* ------------------------------------------------------------------ Utilitaires */

/** Formate une durée en secondes au format mm:ss (ou h:mm:ss). */
function formatDuration(totalSeconds: number | null | undefined): string {
  if (totalSeconds === null || totalSeconds === undefined || !Number.isFinite(totalSeconds) || totalSeconds < 0) {
    return '0:00';
  }
  const total = Math.floor(totalSeconds);
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  if (hours > 0) {
    return `${hours}:${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`;
  }
  return `${minutes}:${String(seconds).padStart(2, '0')}`;
}

const NEXT_REPEAT: Record<MusicRepeatMode, MusicRepeatMode> = { off: 'all', all: 'one', one: 'off' };

const LIBRARY_LIMIT = 500;

/* ------------------------------------------------------------------ Pochette */
function TrackCover({
  track,
  size = 'thumb',
  className = '',
}: {
  track: MusicTrack | null;
  size?: 'thumb' | 'hero';
  className?: string;
}) {
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    setFailed(false);
  }, [track?.id]);

  const box = size === 'hero' ? 'h-40 w-40 sm:h-48 sm:w-48 rounded-2xl' : 'h-10 w-10 rounded-lg';
  const iconSize = size === 'hero' ? 56 : 18;

  if (!track || !track.cover || failed) {
    return (
      <div
        className={cn(
          'flex shrink-0 items-center justify-center border border-border bg-gradient-to-br from-primary/20 via-secondary/10 to-transparent text-primary/80',
          box,
          className,
        )}
        aria-hidden="true"
      >
        <Music2 size={iconSize} />
      </div>
    );
  }

  return (
    <img
      src={musicCoverUrl(track.id)}
      alt={track.title}
      loading="lazy"
      onError={() => setFailed(true)}
      className={cn('shrink-0 border border-border object-cover shadow-card', box, className)}
    />
  );
}

/* ------------------------------------------------------------------ Page */
export default function MusicPage() {
  const t = useT();
  const { hasPerm } = useAuth();
  const canManage = hasPerm('music.manage');

  /* --- État lecteur (serveur uniquement, jamais simulé) --- */
  const [status, setStatus] = useState<MusicStatus | null>(null);
  const [statusAt, setStatusAt] = useState<number>(0);
  const [statusError, setStatusError] = useState<string | null>(null);
  const [loadingStatus, setLoadingStatus] = useState(true);
  const [wsLost, setWsLost] = useState(false);
  const [nowTick, setNowTick] = useState<number>(Date.now());

  /* --- Actions --- */
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<string | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);

  /* --- Volume (retour optimiste local, valeur confirmée par le serveur) --- */
  const [volumeOverride, setVolumeOverride] = useState<number | null>(null);
  const volumeTimer = useRef<number | undefined>(undefined);

  /* --- Bibliothèque --- */
  const [library, setLibrary] = useState<MusicLibrary | null>(null);
  const [libLoading, setLibLoading] = useState(true);
  const [libError, setLibError] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [debouncedQuery, setDebouncedQuery] = useState('');
  const [artist, setArtist] = useState('');
  const [sort, setSort] = useState<'title' | 'artist' | 'album' | 'modified'>('title');
  const [order, setOrder] = useState<'asc' | 'desc'>('asc');
  const [folderPath, setFolderPath] = useState('');
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [rescanning, setRescanning] = useState(false);
  const libRequestRef = useRef(0);

  /* --- Import --- */
  const [importing, setImporting] = useState<{ done: number; total: number } | null>(null);
  const importInputRef = useRef<HTMLInputElement | null>(null);

  /* --- Sources en ligne (YouTube, Spotify, SoundCloud…) --- */
  const [onlineInput, setOnlineInput] = useState('');
  const [onlineResults, setOnlineResults] = useState<MusicTrack[]>([]);
  const [onlineStored, setOnlineStored] = useState<MusicTrack[]>([]);
  const [onlineLoading, setOnlineLoading] = useState(false);
  const [onlineError, setOnlineError] = useState<string | null>(null);

  /* --- Glisser-déposer de la file --- */
  const [dragFrom, setDragFrom] = useState<number | null>(null);
  const [dragOver, setDragOver] = useState<number | null>(null);

  const applyStatus = useCallback((next: MusicStatus) => {
    setStatus(next);
    setStatusAt(Date.now());
    setStatusError(null);
  }, []);

  /* ---------------------------------------------------------------- Statut */
  const loadStatus = useCallback(
    async (silent = false) => {
      if (!silent) setLoadingStatus(true);
      try {
        const response = await musicApi.status();
        applyStatus(response);
      } catch (err) {
        setStatusError(errorMessage(err));
      } finally {
        setLoadingStatus(false);
      }
    },
    [applyStatus],
  );

  const perform = useCallback(
    async (key: string, action: () => Promise<MusicStatus>, successMessage?: string) => {
      if (busy) return;
      setBusy(key);
      setError(null);
      setFeedback(null);
      try {
        const next = await action();
        if (next && typeof next === 'object' && 'state' in next) applyStatus(next);
        if (successMessage) setFeedback(successMessage);
      } catch (err) {
        setError(errorMessage(err));
      } finally {
        setBusy(null);
      }
    },
    [applyStatus, busy],
  );

  /* ---------------------------------------------------------------- Bibliothèque */
  const loadLibrary = useCallback(async () => {
    const requestId = libRequestRef.current + 1;
    libRequestRef.current = requestId;
    setLibLoading(true);
    setLibError(null);
    try {
      const response = await musicApi.library({
        path: folderPath || undefined,
        q: debouncedQuery.trim() || undefined,
        artist: artist || undefined,
        sort,
        order,
      });
      if (requestId !== libRequestRef.current) return;
      setLibrary(response);
    } catch (err) {
      if (requestId !== libRequestRef.current) return;
      setLibError(errorMessage(err));
    } finally {
      if (requestId === libRequestRef.current) setLibLoading(false);
    }
  }, [artist, debouncedQuery, folderPath, order, sort]);

  useEffect(() => {
    void loadStatus();
  }, [loadStatus]);

  useEffect(() => {
    void loadLibrary();
  }, [loadLibrary]);

  const loadOnline = useCallback(async () => {
    try {
      const response = await musicApi.online();
      setOnlineStored(response.tracks);
    } catch {
      // Section secondaire : une erreur ici ne bloque pas le lecteur.
    }
  }, []);

  useEffect(() => {
    void loadOnline();
  }, [loadOnline]);

  /* Recherche débouncée */
  useEffect(() => {
    const timer = window.setTimeout(() => setDebouncedQuery(query), 350);
    return () => window.clearTimeout(timer);
  }, [query]);

  /* Progression fluide : uniquement quand le serveur indique « playing » */
  useEffect(() => {
    if (status?.state !== 'playing') return;
    const timer = window.setInterval(() => setNowTick(Date.now()), 250);
    return () => window.clearInterval(timer);
  }, [status?.state]);

  /* WebSocket temps réel */
  useEffect(() => {
    let stopped = false;
    let socket: WebSocket | null = null;
    let attempt = 0;
    let retryTimer: number | undefined;

    const scheduleReconnect = () => {
      if (stopped) return;
      const delay = Math.min(15000, 1000 * 2 ** Math.min(attempt, 4));
      attempt += 1;
      retryTimer = window.setTimeout(connect, delay);
    };

    const connect = () => {
      if (stopped) return;
      try {
        socket = new WebSocket(wsUrl('/api/ws/music'));
      } catch {
        setWsLost(true);
        scheduleReconnect();
        return;
      }
      socket.onopen = () => {
        attempt = 0;
        setWsLost(false);
      };
      socket.onmessage = (event) => {
        if (typeof event.data !== 'string') return;
        try {
          const message = JSON.parse(event.data) as { type?: string; data?: MusicStatus };
          if (message.type === 'music.status' && message.data) {
            applyStatus(message.data);
            setWsLost(false);
          } else if (message.type === 'music.error') {
            setWsLost(true);
          }
        } catch {
          // message non JSON ignoré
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
        setWsLost(true);
        scheduleReconnect();
      };
    };

    connect();
    return () => {
      stopped = true;
      if (retryTimer) window.clearTimeout(retryTimer);
      try {
        socket?.close();
      } catch {
        // ignore
      }
    };
  }, [applyStatus]);

  /* Rafraîchit l'état réel au retour sur l'onglet */
  useEffect(() => {
    const onVisible = () => {
      if (document.visibilityState === 'visible') void loadStatus(true);
    };
    document.addEventListener('visibilitychange', onVisible);
    return () => document.removeEventListener('visibilitychange', onVisible);
  }, [loadStatus]);

  useEffect(() => {
    return () => {
      if (volumeTimer.current) window.clearTimeout(volumeTimer.current);
    };
  }, []);

  /* ---------------------------------------------------------------- Commandes */
  const togglePlay = () => {
    if (!canManage || !status) return;
    if (status.state === 'playing') {
      void perform('pause', () => musicApi.pause());
    } else {
      void perform('play', () => musicApi.play());
    }
  };

  const cycleRepeat = () => {
    if (!canManage || !status) return;
    const mode = NEXT_REPEAT[status.repeat] ?? 'off';
    void perform('repeat', () => musicApi.repeat(mode));
  };

  const toggleShuffle = () => {
    if (!canManage || !status) return;
    void perform('shuffle', () => musicApi.shuffle(!status.shuffle));
  };

  const changeVolume = (value: number) => {
    if (!canManage) return;
    const clamped = Math.min(100, Math.max(0, Math.round(value)));
    setVolumeOverride(clamped);
    if (volumeTimer.current) window.clearTimeout(volumeTimer.current);
    volumeTimer.current = window.setTimeout(() => {
      void (async () => {
        try {
          const next = await musicApi.volume(clamped);
          applyStatus(next);
          setError(null);
        } catch (err) {
          setError(errorMessage(err));
        } finally {
          setVolumeOverride(null);
        }
      })();
    }, 200);
  };

  /* ---------------------------------------------------------------- File d'attente */
  const toggleDragOver = (index: number, event: DragEvent<HTMLElement>) => {
    event.preventDefault();
    event.dataTransfer.dropEffect = 'move';
    if (dragOver !== index) setDragOver(index);
  };

  const handleDrop = (index: number, event: DragEvent<HTMLElement>) => {
    event.preventDefault();
    const from = dragFrom;
    setDragFrom(null);
    setDragOver(null);
    if (from === null || from === index || !canManage) return;
    void perform('reorder', () => musicApi.queueReorder(from, index));
  };

  const clearQueue = () => {
    setConfirmClear(false);
    void perform('clear-queue', () => musicApi.queueClear(), t('music.cleared'));
  };

  /* ---------------------------------------------------------------- Bibliothèque (actions) */
  const toggleSelect = (path: string) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  };

  const addPathsToQueue = (paths: string[]) => {
    if (!canManage || paths.length === 0) return;
    void perform('queue-add', () => musicApi.queueAdd(paths), t('music.added', { count: paths.length })).then(() => {
      setSelected(new Set());
    });
  };

  const playTrack = (track: MusicTrack) => {
    if (!canManage) return;
    void perform('play-track', () => musicApi.play({ path: track.path }));
  };

  const rescan = async () => {
    if (!canManage || rescanning) return;
    setRescanning(true);
    setError(null);
    setFeedback(null);
    try {
      const response = await musicApi.rescan();
      setFeedback(t('music.scanned', { count: response.count }));
      await loadLibrary();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setRescanning(false);
    }
  };

  const handleImport = async (event: ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(event.target.files ?? []);
    event.target.value = '';
    if (!files.length || !canManage || importing) return;
    setImporting({ done: 0, total: files.length });
    setError(null);
    setFeedback(null);
    let ok = 0;
    const failures: string[] = [];
    for (const file of files) {
      try {
        await musicApi.importFile(file, folderPath || undefined);
        ok += 1;
      } catch (err) {
        failures.push(`${file.name} : ${errorMessage(err)}`);
      }
      setImporting((prev) => (prev ? { ...prev, done: prev.done + 1 } : prev));
    }
    setImporting(null);
    if (ok > 0) setFeedback(t('music.import.done', { count: ok }));
    if (failures.length > 0) setError(failures.join(' · '));
    await loadLibrary();
  };

  const navigateFolder = (path: string) => {
    setFolderPath(path);
    setSelected(new Set());
  };

  /* ---------------------------------------------------------------- Sources en ligne */
  const resolveOnline = async () => {
    const input = onlineInput.trim();
    if (!input || !canManage || onlineLoading) return;
    setOnlineLoading(true);
    setOnlineError(null);
    setError(null);
    setFeedback(null);
    try {
      const response = await musicApi.onlineResolve(input);
      setOnlineResults(response.tracks);
      if (response.tracks.length > 0) setFeedback(t('music.online.found', { count: response.tracks.length }));
      void loadOnline();
    } catch (err) {
      setOnlineError(errorMessage(err));
    } finally {
      setOnlineLoading(false);
    }
  };

  /* ---------------------------------------------------------------- Valeurs dérivées */
  const duration = status?.duration ?? 0;
  const elapsed = useMemo(() => {
    if (!status) return 0;
    if (status.state !== 'playing') return Math.min(duration, Math.max(0, status.position));
    const delta = Math.max(0, (nowTick - statusAt) / 1000);
    return Math.min(duration || Number.MAX_SAFE_INTEGER, Math.max(0, status.position + delta));
  }, [duration, nowTick, status, statusAt]);

  const percent = duration > 0 ? Math.min(100, (elapsed / duration) * 100) : 0;
  const volume = volumeOverride ?? status?.volume ?? 0;
  const repeat: MusicRepeatMode = status?.repeat ?? 'off';
  const repeatLabel =
    repeat === 'one' ? t('music.repeat_one') : repeat === 'all' ? t('music.repeat_all') : t('music.repeat_off');
  const stateLabel =
    status?.state === 'playing'
      ? t('music.state.playing')
      : status?.state === 'paused'
        ? t('music.state.paused')
        : t('music.state.stopped');

  const entries = library?.entries ?? [];
  const visibleEntries = useMemo(() => entries.slice(0, LIBRARY_LIMIT), [entries]);
  const allVisibleSelected = visibleEntries.length > 0 && visibleEntries.every((entry) => selected.has(entry.path));

  const libraryRoot = library?.root ?? '';
  const folderBreadcrumb = folderPath ? folderPath.split('/').filter(Boolean) : [];

  const onlineList = onlineResults.length > 0 ? onlineResults : onlineStored;
  const onlineIsResults = onlineResults.length > 0;

  const playerDisabled = !canManage || !status || busy !== null;
  const controlsDisabled = !canManage || !status || busy !== null;

  /* ---------------------------------------------------------------- Rendu */
  return (
    <div className="space-y-5">
      <PageHeader
        title={t('music.title')}
        subtitle={t('music.subtitle')}
        icon={<Music2 size={21} />}
        badge={
          <Badge tone={status?.state === 'playing' ? 'success' : status?.state === 'paused' ? 'warning' : 'muted'} dot pulse={status?.state === 'playing'}>
            {loadingStatus && !status ? t('common.loading') : stateLabel}
          </Badge>
        }
        actions={
          <>
            <input
              ref={importInputRef}
              type="file"
              className="hidden"
              multiple
              accept=".mp3,.wav,.flac,.ogg,.opus,.m4a,.aac,audio/*"
              onChange={(event) => void handleImport(event)}
            />
            <Button
              variant="primary"
              icon={<Upload size={15} />}
              loading={importing !== null}
              disabled={!canManage || importing !== null}
              title={!canManage ? t('music.readonly.title') : t('music.library.import')}
              onClick={() => importInputRef.current?.click()}
            >
              {importing ? t('music.library.importing', { done: importing.done, total: importing.total }) : t('music.library.import')}
            </Button>
            <Button
              variant="secondary"
              icon={<RefreshCw size={15} className={loadingStatus ? 'animate-spin' : ''} />}
              onClick={() => {
                void loadStatus(true);
                void loadLibrary();
              }}
            >
              {t('common.refresh')}
            </Button>
          </>
        }
      />

      {!canManage && (
        <Alert tone="info" title={t('music.readonly.title')}>
          {t('music.readonly.desc')}
        </Alert>
      )}

      {feedback && (
        <Alert
          tone="success"
          action={
            <button type="button" className="btn-icon h-7 w-7" onClick={() => setFeedback(null)} aria-label={t('common.close')}>
              <X size={14} />
            </button>
          }
        >
          {feedback}
        </Alert>
      )}

      {error && (
        <Alert
          tone="danger"
          title={t('common.error')}
          action={
            <button type="button" className="btn-icon h-7 w-7" onClick={() => setError(null)} aria-label={t('common.close')}>
              <X size={14} />
            </button>
          }
        >
          {error}
        </Alert>
      )}

      {wsLost && !statusError && (
        <Alert tone="warning" title={t('music.ws_lost.title')}>
          {t('music.ws_lost.desc')}
        </Alert>
      )}

      {statusError && !status && (
        <Alert
          tone="danger"
          title={t('music.load_error')}
          action={
            <Button size="sm" variant="secondary" icon={<RefreshCw size={13} />} onClick={() => void loadStatus()}>
              {t('common.retry')}
            </Button>
          }
        >
          {statusError}
        </Alert>
      )}

      {status?.engine?.error && (
        <Alert tone="warning" title={t('music.engine.warning')}>
          {status.engine.error}
          {status.engine.output ? ` (${t('music.engine.output')} : ${status.engine.output})` : ''}
        </Alert>
      )}

      {/* ============================================================ LECTEUR */}
      <Card padded={false} className="overflow-hidden">
        <div className="p-4 sm:p-5">
          {!status ? (
            loadingStatus ? (
              <div className="flex items-center gap-3 text-sm text-muted">
                <RefreshCw size={16} className="animate-spin" />
                {t('common.loading')}
              </div>
            ) : (
              <EmptyState
                icon={<Disc3 size={20} />}
                title={t('music.player.unavailable')}
                description={statusError ?? t('music.player.unavailable_desc')}
                compact
              />
            )
          ) : !status.current ? (
            <EmptyState
              icon={<Disc3 size={20} />}
              title={t('music.player.no_track')}
              description={t('music.player.no_track_desc')}
              compact
            />
          ) : (
            <div className="flex flex-col gap-5 lg:flex-row lg:items-center">
              <TrackCover track={status.current} size="hero" className="mx-auto lg:mx-0" />
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="min-w-0">
                    <p className="text-[11px] font-semibold uppercase tracking-[0.14em] text-primary">{t('music.player.now_playing')}</p>
                    <h2 className="mt-1 truncate text-xl font-bold tracking-tight text-text sm:text-2xl" title={status.current.title}>
                      {status.current.title}
                    </h2>
                    <p className="mt-1 truncate text-sm text-muted">
                      {status.current.artist || t('music.player.unknown_artist')}
                      {' · '}
                      {status.current.album || t('music.player.unknown_album')}
                    </p>
                  </div>
                  <div className="flex items-center gap-2">
                    <Badge tone="muted">{status.current.format.toUpperCase()}</Badge>
                    {status.current.source === 'online' && (
                      <Badge tone="muted">{(status.current.origin || 'web').toUpperCase()}</Badge>
                    )}
                    <Badge tone={status.state === 'playing' ? 'success' : status.state === 'paused' ? 'warning' : 'muted'} dot pulse={status.state === 'playing'}>
                      {stateLabel}
                    </Badge>
                  </div>
                </div>

                {/* Progression */}
                <div className="mt-4">
                  <ProgressBar value={percent} tone={status.state === 'paused' ? 'warning' : 'primary'} />
                  <div className="mt-1.5 flex items-center justify-between font-mono text-xs text-muted">
                    <span>{formatDuration(elapsed)}</span>
                    <span>{formatDuration(duration)}</span>
                  </div>
                </div>

                {/* Commandes */}
                <div className="mt-4 flex flex-wrap items-center gap-3">
                  <div className="flex items-center gap-1.5 rounded-2xl border border-border bg-surface/70 p-1.5">
                    <button
                      type="button"
                      className={cn('btn-icon', status.shuffle && 'bg-primary/15 text-primary hover:bg-primary/20 hover:text-primary')}
                      onClick={toggleShuffle}
                      disabled={controlsDisabled}
                      title={`${t('music.controls.shuffle')} — ${status.shuffle ? t('common.enabled') : t('common.disabled')}`}
                      aria-label={t('music.controls.shuffle')}
                      aria-pressed={status.shuffle}
                    >
                      <Shuffle size={17} />
                    </button>
                    <button
                      type="button"
                      className="btn-icon"
                      onClick={() => void perform('previous', () => musicApi.previous())}
                      disabled={controlsDisabled}
                      title={t('music.controls.previous')}
                      aria-label={t('music.controls.previous')}
                    >
                      <SkipBack size={19} />
                    </button>
                    <button
                      type="button"
                      className="inline-flex h-11 w-11 items-center justify-center rounded-full bg-primary text-[rgb(var(--c-ink))] shadow-glow transition-all hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-50"
                      onClick={togglePlay}
                      disabled={playerDisabled}
                      title={status.state === 'playing' ? t('music.controls.pause') : t('music.controls.play')}
                      aria-label={status.state === 'playing' ? t('music.controls.pause') : t('music.controls.play')}
                    >
                      {busy === 'pause' || busy === 'play' ? (
                        <RefreshCw size={19} className="animate-spin" />
                      ) : status.state === 'playing' ? (
                        <Pause size={20} />
                      ) : (
                        <Play size={20} className="translate-x-[1px]" />
                      )}
                    </button>
                    <button
                      type="button"
                      className="btn-icon"
                      onClick={() => void perform('next', () => musicApi.next())}
                      disabled={controlsDisabled}
                      title={t('music.controls.next')}
                      aria-label={t('music.controls.next')}
                    >
                      <SkipForward size={19} />
                    </button>
                    <button
                      type="button"
                      className="btn-icon hover:text-danger"
                      onClick={() => void perform('stop', () => musicApi.stop())}
                      disabled={controlsDisabled}
                      title={t('music.controls.stop')}
                      aria-label={t('music.controls.stop')}
                    >
                      <Square size={15} />
                    </button>
                    <button
                      type="button"
                      className={cn('btn-icon w-auto gap-1.5 px-2.5', repeat !== 'off' && 'bg-primary/15 text-primary hover:bg-primary/20 hover:text-primary')}
                      onClick={cycleRepeat}
                      disabled={controlsDisabled}
                      title={`${t('music.controls.repeat')} — ${repeatLabel}`}
                      aria-label={t('music.controls.repeat')}
                    >
                      {repeat === 'one' ? <Repeat1 size={17} /> : <Repeat size={17} />}
                      <span className="text-[10px] font-semibold uppercase tracking-wide">{repeatLabel}</span>
                    </button>
                  </div>

                  {/* Volume */}
                  <div className="flex min-w-[170px] flex-1 items-center gap-2.5 sm:max-w-[260px]">
                    <button
                      type="button"
                      className="btn-icon"
                      onClick={() => changeVolume(volume > 0 ? 0 : 80)}
                      disabled={!canManage || !status}
                      title={volume === 0 ? t('music.controls.unmute') : t('music.controls.mute')}
                      aria-label={volume === 0 ? t('music.controls.unmute') : t('music.controls.mute')}
                    >
                      {volume === 0 ? <VolumeX size={17} /> : <Volume2 size={17} />}
                    </button>
                    <input
                      type="range"
                      min={0}
                      max={100}
                      step={1}
                      value={volume}
                      onChange={(event) => changeVolume(Number(event.target.value))}
                      disabled={!canManage || !status}
                      className="h-1.5 w-full cursor-pointer accent-[rgb(var(--c-primary))] disabled:cursor-not-allowed disabled:opacity-50"
                      aria-label={t('music.controls.volume')}
                    />
                    <span className="w-9 shrink-0 text-right font-mono text-xs text-muted">{Math.round(volume)}%</span>
                  </div>
                </div>
              </div>
            </div>
          )}
        </div>
      </Card>

      {/* ============================================================ SOURCES EN LIGNE */}
      <Card
        title={t('music.online.title')}
        subtitle={t('music.online.subtitle')}
        icon={<Globe size={16} />}
        actions={
          onlineIsResults ? (
            <Button
              size="sm"
              variant="secondary"
              icon={<ListPlus size={13} />}
              disabled={!canManage || busy !== null}
              onClick={() => addPathsToQueue(onlineResults.map((track) => track.path))}
            >
              {t('music.online.add_all')}
            </Button>
          ) : undefined
        }
      >
        <div className="flex flex-col gap-2 sm:flex-row">
          <div className="relative min-w-0 flex-1">
            <Search size={15} className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-muted" />
            <input
              type="search"
              className="input pl-9"
              value={onlineInput}
              onChange={(event) => setOnlineInput(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  event.preventDefault();
                  void resolveOnline();
                }
              }}
              placeholder={t('music.online.placeholder')}
              aria-label={t('music.online.label')}
              maxLength={300}
              disabled={!canManage || onlineLoading}
            />
          </div>
          <Button
            variant="primary"
            icon={<Globe size={15} />}
            loading={onlineLoading}
            disabled={!canManage || onlineLoading || !onlineInput.trim()}
            onClick={() => void resolveOnline()}
          >
            {onlineLoading ? t('music.online.searching') : t('music.online.action')}
          </Button>
        </div>
        <p className="mt-2 text-[11px] text-muted">{t('music.online.hint')}</p>

        {onlineError && (
          <Alert
            tone="danger"
            title={t('music.online.error')}
            className="mt-3"
            action={
              <button type="button" className="btn-icon h-7 w-7" onClick={() => setOnlineError(null)} aria-label={t('common.close')}>
                <X size={14} />
              </button>
            }
          >
            {onlineError}
          </Alert>
        )}

        {onlineList.length > 0 && (
          <div className="mt-4">
            <p className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-muted">
              {onlineIsResults ? t('music.online.results') : t('music.online.recent')}
            </p>
            <ul className="max-h-[360px] space-y-1.5 overflow-y-auto pr-1">
              {onlineList.map((track) => {
                const isCurrent = status?.current?.path === track.path;
                return (
                  <li
                    key={track.path}
                    className={cn(
                      'flex items-center gap-2.5 rounded-xl border p-2 transition-colors',
                      isCurrent ? 'border-primary/40 bg-primary/5' : 'border-border/60 bg-card/40 hover:border-primary/30',
                    )}
                  >
                    <TrackCover track={track} />
                    <div className="min-w-0 flex-1">
                      <p className={cn('truncate text-sm font-medium', isCurrent ? 'text-primary' : 'text-text')} title={track.title}>
                        {track.title}
                      </p>
                      <p className="truncate text-[11px] text-muted">
                        {track.artist || t('music.player.unknown_artist')}
                        {track.album ? ` · ${track.album}` : ''}
                      </p>
                    </div>
                    <Badge tone="muted" className="hidden sm:inline-flex">
                      {(track.origin || 'web').toUpperCase()}
                    </Badge>
                    <span className="hidden shrink-0 font-mono text-[11px] text-muted sm:inline">{formatDuration(track.duration)}</span>
                    <div className="flex shrink-0 items-center">
                      <button
                        type="button"
                        className="btn-icon h-8 w-8"
                        disabled={!canManage || busy !== null}
                        onClick={() => playTrack(track)}
                        title={t('music.online.play_now')}
                        aria-label={t('music.online.play_now')}
                      >
                        <Play size={14} />
                      </button>
                      <button
                        type="button"
                        className="btn-icon h-8 w-8"
                        disabled={!canManage || busy !== null}
                        onClick={() => addPathsToQueue([track.path])}
                        title={t('music.online.add_queue')}
                        aria-label={t('music.online.add_queue')}
                      >
                        <ListPlus size={15} />
                      </button>
                    </div>
                  </li>
                );
              })}
            </ul>
          </div>
        )}
      </Card>

      <div className="grid gap-5 xl:grid-cols-[minmax(0,0.9fr)_minmax(0,1.4fr)]">
        {/* ============================================================ FILE D'ATTENTE */}
        <Card
          title={t('music.queue.title')}
          subtitle={t('music.queue.subtitle')}
          icon={<ListMusic size={16} />}
          actions={
            <div className="flex items-center gap-2">
              <Badge tone="muted">{t('music.queue.count', { count: status?.queue_length ?? 0 })}</Badge>
              <Button
                size="sm"
                variant="secondary"
                icon={<Trash2 size={13} />}
                disabled={!canManage || !status || status.queue_length === 0 || busy !== null}
                onClick={() => setConfirmClear(true)}
              >
                {t('music.queue.clear')}
              </Button>
            </div>
          }
        >
          {status?.current && (
            <div className="mb-3 rounded-xl border border-primary/25 bg-primary/5 p-2.5">
              <p className="mb-2 text-[10px] font-semibold uppercase tracking-wider text-primary">{t('music.queue.now')}</p>
              <div className="flex items-center gap-3">
                <TrackCover track={status.current} />
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-semibold text-text">{status.current.title}</p>
                  <p className="truncate text-xs text-muted">
                    {status.current.artist || t('music.player.unknown_artist')}
                  </p>
                </div>
                <span className="shrink-0 font-mono text-xs text-muted">{formatDuration(status.current.duration)}</span>
              </div>
            </div>
          )}

          {status?.next && (
            <div className="mb-3 rounded-xl border border-border bg-surface/60 p-2.5">
              <p className="mb-2 text-[10px] font-semibold uppercase tracking-wider text-muted">{t('music.queue.next')}</p>
              <div className="flex items-center gap-3">
                <TrackCover track={status.next} />
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium text-text">{status.next.title}</p>
                  <p className="truncate text-xs text-muted">{status.next.artist || t('music.player.unknown_artist')}</p>
                </div>
                <span className="shrink-0 font-mono text-xs text-muted">{formatDuration(status.next.duration)}</span>
              </div>
            </div>
          )}

          {!status || status.queue.length === 0 ? (
            <EmptyState
              icon={<ListMusic size={20} />}
              title={t('music.queue.empty')}
              description={t('music.queue.empty_desc')}
              compact
            />
          ) : (
            <>
              <p className="mb-2 flex items-center gap-1.5 text-[11px] text-muted">
                <GripVertical size={12} /> {t('music.queue.drag_hint')}
              </p>
              <ul className="max-h-[460px] space-y-1.5 overflow-y-auto pr-1">
                {status.queue.map((track, index) => (
                  <li
                    key={`${track.id}-${index}`}
                    draggable={canManage && busy === null}
                    onDragStart={(event) => {
                      setDragFrom(index);
                      event.dataTransfer.effectAllowed = 'move';
                      event.dataTransfer.setData('text/plain', String(index));
                    }}
                    onDragEnd={() => {
                      setDragFrom(null);
                      setDragOver(null);
                    }}
                    onDragOver={(event) => toggleDragOver(index, event)}
                    onDragLeave={() => setDragOver((current) => (current === index ? null : current))}
                    onDrop={(event) => handleDrop(index, event)}
                    className={cn(
                      'group flex items-center gap-2.5 rounded-xl border bg-card/60 p-2 transition-all',
                      dragOver === index && dragFrom !== null && dragFrom !== index
                        ? 'border-primary ring-2 ring-primary/30'
                        : 'border-border/70 hover:border-primary/40',
                      dragFrom === index && 'opacity-50',
                    )}
                  >
                    <span className="flex h-6 w-5 shrink-0 cursor-grab items-center justify-center text-muted/70 active:cursor-grabbing" title={t('music.queue.drag_hint')}>
                      <GripVertical size={14} />
                    </span>
                    <TrackCover track={track} />
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-sm font-medium text-text">{track.title}</p>
                      <p className="truncate text-[11px] text-muted">
                        {track.artist || t('music.player.unknown_artist')}
                        {track.album ? ` · ${track.album}` : ''}
                      </p>
                    </div>
                    <span className="hidden shrink-0 font-mono text-[11px] text-muted sm:inline">{formatDuration(track.duration)}</span>
                    <div className="flex shrink-0 items-center">
                      <button
                        type="button"
                        className="btn-icon h-8 w-8"
                        disabled={controlsDisabled}
                        onClick={() => void perform('play-index', () => musicApi.play({ index }))}
                        title={t('music.queue.play_now')}
                        aria-label={t('music.queue.play_now')}
                      >
                        <Play size={14} />
                      </button>
                      <button
                        type="button"
                        className="btn-icon h-8 w-8"
                        disabled={controlsDisabled || index === 0}
                        onClick={() => void perform('move-up', () => musicApi.queueReorder(index, index - 1))}
                        title={t('music.queue.move_up')}
                        aria-label={t('music.queue.move_up')}
                      >
                        <ChevronUp size={15} />
                      </button>
                      <button
                        type="button"
                        className="btn-icon h-8 w-8"
                        disabled={controlsDisabled || index === status.queue.length - 1}
                        onClick={() => void perform('move-down', () => musicApi.queueReorder(index, index + 1))}
                        title={t('music.queue.move_down')}
                        aria-label={t('music.queue.move_down')}
                      >
                        <ChevronDown size={15} />
                      </button>
                      <button
                        type="button"
                        className="btn-icon h-8 w-8 hover:text-danger"
                        disabled={controlsDisabled}
                        onClick={() => void perform('remove', () => musicApi.queueRemove(index))}
                        title={t('music.queue.remove')}
                        aria-label={t('music.queue.remove')}
                      >
                        <X size={15} />
                      </button>
                    </div>
                  </li>
                ))}
              </ul>
            </>
          )}
        </Card>

        {/* ============================================================ BIBLIOTHÈQUE */}
        <Card
          title={t('music.library.title')}
          subtitle={
            libraryRoot ? (
              <span className="inline-flex flex-wrap items-center gap-1.5">
                <FolderOpen size={12} />
                <code className="rounded bg-surface px-1.5 py-0.5 font-mono text-[11px]">{libraryRoot}</code>
                <span>· {t('music.library.total', { count: library?.total ?? 0 })}</span>
              </span>
            ) : (
              t('music.library.subtitle')
            )
          }
          icon={<Disc3 size={16} />}
          actions={
            <div className="flex flex-wrap items-center gap-2">
              {selected.size > 0 && (
                <Button
                  size="sm"
                  variant="primary"
                  icon={<ListPlus size={13} />}
                  disabled={!canManage || busy !== null}
                  onClick={() => addPathsToQueue(Array.from(selected))}
                >
                  {t('music.library.add_selected', { count: selected.size })}
                </Button>
              )}
              <Button
                size="sm"
                variant="secondary"
                icon={<ListPlus size={13} />}
                disabled={!canManage || busy !== null || visibleEntries.length === 0}
                onClick={() => addPathsToQueue(visibleEntries.map((entry) => entry.path))}
              >
                {t('music.library.add_all')}
              </Button>
              <Button
                size="sm"
                variant="secondary"
                icon={<RefreshCw size={13} className={rescanning ? 'animate-spin' : ''} />}
                disabled={!canManage || rescanning}
                onClick={() => void rescan()}
                title={t('music.library.rescan')}
              >
                {t('music.library.rescan')}
              </Button>
            </div>
          }
        >
          {library && !library.root_exists && (
            <Alert tone="danger" title={t('music.library.root_missing.title')} className="mb-4">
              {t('music.library.root_missing.desc', { root: library.root })}
            </Alert>
          )}

          {/* Filtres */}
          <div className="mb-4 flex flex-col gap-2.5">
            <div className="flex flex-col gap-2.5 sm:flex-row">
              <div className="relative min-w-0 flex-1">
                <Search size={15} className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-muted" />
                <input
                  type="search"
                  className="input pl-9"
                  value={query}
                  onChange={(event) => setQuery(event.target.value)}
                  placeholder={t('music.library.search_placeholder')}
                  aria-label={t('music.library.search')}
                />
              </div>
              <select
                className="input w-auto min-w-[150px]"
                value={artist}
                onChange={(event) => setArtist(event.target.value)}
                aria-label={t('music.library.artist_filter')}
              >
                <option value="">{t('music.library.all_artists')}</option>
                {(library?.artists ?? []).map((name) => (
                  <option key={name} value={name}>
                    {name}
                  </option>
                ))}
                {artist && !(library?.artists ?? []).includes(artist) && <option value={artist}>{artist}</option>}
              </select>
            </div>
            <div className="flex flex-wrap items-center gap-2.5">
              <select
                className="input input-sm w-auto"
                value={sort}
                onChange={(event) => setSort(event.target.value as typeof sort)}
                aria-label={t('music.library.sort')}
              >
                <option value="title">{t('music.library.sort_title')}</option>
                <option value="artist">{t('music.library.sort_artist')}</option>
                <option value="album">{t('music.library.sort_album')}</option>
                <option value="modified">{t('music.library.sort_modified')}</option>
              </select>
              <button
                type="button"
                className="btn-secondary btn-sm"
                onClick={() => setOrder((current) => (current === 'asc' ? 'desc' : 'asc'))}
                title={order === 'asc' ? t('music.library.order_asc') : t('music.library.order_desc')}
              >
                <ArrowUpDown size={13} />
                {order === 'asc' ? t('music.library.order_asc') : t('music.library.order_desc')}
              </button>
              {folderPath && (
                <button
                  type="button"
                  className="btn-secondary btn-sm"
                  onClick={() => {
                    const parent = library?.parent;
                    navigateFolder(parent && parent !== '/' ? parent : '');
                  }}
                >
                  <ArrowLeft size={13} />
                  {t('music.library.all_files')}
                </button>
              )}
              <span className="ml-auto inline-flex items-center gap-1.5 text-xs text-muted">
                <FolderOpen size={13} />
                <button type="button" className="link" onClick={() => navigateFolder('')}>
                  {t('music.library.all_files')}
                </button>
                {folderBreadcrumb.map((segment, index) => {
                  const target = folderBreadcrumb.slice(0, index + 1).join('/');
                  return (
                    <span key={target} className="inline-flex items-center gap-1.5">
                      <span>/</span>
                      <button
                        type="button"
                        className={cn(index === folderBreadcrumb.length - 1 ? 'font-semibold text-text' : 'link')}
                        onClick={() => navigateFolder(target)}
                      >
                        {segment}
                      </button>
                    </span>
                  );
                })}
              </span>
            </div>
          </div>

          {libError && (
            <Alert
              tone="danger"
              title={t('music.library.load_error')}
              className="mb-4"
              action={
                <Button size="sm" variant="secondary" icon={<RefreshCw size={13} />} onClick={() => void loadLibrary()}>
                  {t('common.retry')}
                </Button>
              }
            >
              {libError}
            </Alert>
          )}

          {libLoading && !library ? (
            <div className="space-y-2">
              {[0, 1, 2, 3, 4].map((index) => (
                <div key={index} className="flex animate-pulse items-center gap-3 rounded-xl border border-border/60 p-2.5">
                  <div className="skeleton h-10 w-10" />
                  <div className="flex-1 space-y-2">
                    <div className="skeleton h-3.5 w-1/3" />
                    <div className="skeleton h-2.5 w-1/4" />
                  </div>
                </div>
              ))}
            </div>
          ) : (
            <div className={cn('space-y-3', libLoading && 'opacity-60 transition-opacity')}>
              {library && library.folders.length > 0 && (
                <div className="flex flex-wrap gap-1.5">
                  {library.folders.map((folder) => (
                    <button
                      key={folder.path}
                      type="button"
                      className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface/70 px-2.5 py-1.5 text-xs font-medium text-muted transition-colors hover:border-primary/40 hover:text-text"
                      onClick={() => navigateFolder(folder.path)}
                    >
                      <FolderOpen size={13} />
                      {folder.name}
                    </button>
                  ))}
                </div>
              )}

              {entries.length === 0 ? (
                <EmptyState
                  icon={<Music2 size={20} />}
                  title={t('music.library.empty')}
                  description={
                    debouncedQuery || artist || folderPath
                      ? t('music.library.empty_filtered')
                      : t('music.library.empty_desc')
                  }
                  action={
                    canManage && !debouncedQuery && !artist && !folderPath ? (
                      <Button variant="secondary" icon={<Upload size={14} />} onClick={() => importInputRef.current?.click()}>
                        {t('music.library.import')}
                      </Button>
                    ) : undefined
                  }
                />
              ) : (
                <>
                  <div className="flex items-center justify-between gap-2 px-1">
                    <label className="inline-flex cursor-pointer items-center gap-2 text-xs text-muted">
                      <input
                        type="checkbox"
                        className="h-3.5 w-3.5 accent-[rgb(var(--c-primary))]"
                        checked={allVisibleSelected}
                        onChange={() => {
                          setSelected((prev) => {
                            const next = new Set(prev);
                            if (allVisibleSelected) {
                              for (const entry of visibleEntries) next.delete(entry.path);
                            } else {
                              for (const entry of visibleEntries) next.add(entry.path);
                            }
                            return next;
                          });
                        }}
                      />
                      {t('music.library.select_all')}
                    </label>
                    <span className="text-xs text-muted">{t('music.library.shown', { shown: visibleEntries.length, total: library?.total ?? entries.length })}</span>
                  </div>

                  <ul className="max-h-[520px] space-y-1.5 overflow-y-auto pr-1">
                    {visibleEntries.map((track) => {
                      const isSelected = selected.has(track.path);
                      const isCurrent = status?.current?.path === track.path;
                      return (
                        <li
                          key={track.id}
                          className={cn(
                            'flex items-center gap-2.5 rounded-xl border p-2 transition-colors',
                            isCurrent ? 'border-primary/40 bg-primary/5' : 'border-border/60 bg-card/40 hover:border-primary/30',
                          )}
                        >
                          <input
                            type="checkbox"
                            className="h-3.5 w-3.5 shrink-0 accent-[rgb(var(--c-primary))]"
                            checked={isSelected}
                            onChange={() => toggleSelect(track.path)}
                            aria-label={`${t('music.library.select')} ${track.title}`}
                          />
                          <TrackCover track={track} />
                          <div className="min-w-0 flex-1">
                            <p className={cn('truncate text-sm font-medium', isCurrent ? 'text-primary' : 'text-text')} title={track.title}>
                              {track.title}
                            </p>
                            <p className="truncate text-[11px] text-muted" title={track.path}>
                              {track.artist || t('music.player.unknown_artist')}
                              {track.album ? ` · ${track.album}` : ''}
                            </p>
                          </div>
                          <span className="hidden shrink-0 font-mono text-[11px] text-muted sm:inline">{formatDuration(track.duration)}</span>
                          <Badge tone="muted" className="hidden md:inline-flex">
                            {track.format.toUpperCase()}
                          </Badge>
                          <div className="flex shrink-0 items-center">
                            <button
                              type="button"
                              className="btn-icon h-8 w-8"
                              disabled={!canManage || busy !== null}
                              onClick={() => playTrack(track)}
                              title={t('music.library.play_now')}
                              aria-label={t('music.library.play_now')}
                            >
                              <Play size={14} />
                            </button>
                            <button
                              type="button"
                              className="btn-icon h-8 w-8"
                              disabled={!canManage || busy !== null}
                              onClick={() => addPathsToQueue([track.path])}
                              title={t('music.library.add_queue')}
                              aria-label={t('music.library.add_queue')}
                            >
                              <ListPlus size={15} />
                            </button>
                          </div>
                        </li>
                      );
                    })}
                  </ul>

                  {entries.length > visibleEntries.length && (
                    <p className="flex items-center gap-1.5 px-1 text-xs text-muted">
                      <AlertTriangle size={13} />
                      {t('music.library.more', { count: entries.length - visibleEntries.length })}
                    </p>
                  )}
                </>
              )}
            </div>
          )}
        </Card>
      </div>

      <ConfirmDialog
        open={confirmClear}
        title={t('music.queue.clear_title')}
        message={t('music.queue.clear_confirm')}
        confirmLabel={t('music.queue.clear')}
        cancelLabel={t('common.cancel')}
        tone="danger"
        loading={busy === 'clear-queue'}
        onConfirm={clearQueue}
        onCancel={() => setConfirmClear(false)}
      />
    </div>
  );
}
