import { api, buildQuery, downloadUrl } from './api';

/** Piste audio renvoyée par le moteur musical NOVA. */
export interface MusicTrack {
  id: string;
  /** Chemin relatif au dossier musical autorisé. */
  path: string;
  title: string;
  artist: string | null;
  album: string | null;
  duration: number;
  format: string;
  size: number;
  modified: string | null;
  cover: boolean;
  /** Origine de la piste : fichier local du serveur ou source en ligne (YouTube, Spotify…). */
  source?: 'local' | 'online';
  /** Service d'origine pour une piste en ligne (YouTube, Spotify, SoundCloud…). */
  origin?: string | null;
}

export interface MusicOnlineList {
  tracks: MusicTrack[];
  total: number;
}

export interface MusicOnlineResolve {
  query: string;
  tracks: MusicTrack[];
}

export type MusicPlaybackState = 'stopped' | 'playing' | 'paused';
export type MusicRepeatMode = 'off' | 'one' | 'all';

/** État complet du lecteur (source de vérité : moteur serveur). */
export interface MusicStatus {
  state: MusicPlaybackState;
  current: MusicTrack | null;
  position: number;
  duration: number;
  volume: number;
  repeat: MusicRepeatMode;
  shuffle: boolean;
  queue: MusicTrack[];
  queue_length: number;
  next: MusicTrack | null;
  history_length: number;
  engine: { output: string | null; error: string | null };
  updated_at: string;
}

export interface MusicQueue {
  current: MusicTrack | null;
  queue: MusicTrack[];
  next: MusicTrack | null;
}

export interface MusicFolder {
  name: string;
  path: string;
}

export interface MusicLibrary {
  root: string;
  root_exists: boolean;
  path: string;
  parent: string | null;
  entries: MusicTrack[];
  folders: MusicFolder[];
  artists: string[];
  total: number;
  limit_hit: boolean;
}

export interface MusicLibraryQuery {
  path?: string;
  q?: string;
  artist?: string;
  sort?: 'title' | 'artist' | 'album' | 'path' | 'modified';
  order?: 'asc' | 'desc';
}

export const musicApi = {
  status: () => api<MusicStatus>('/music/status'),
  queue: () => api<MusicQueue>('/music/queue'),
  library: (params: MusicLibraryQuery = {}) =>
    api<MusicLibrary>(`/music/library${buildQuery({ ...params })}`),
  rescan: () => api<{ ok: boolean; count: number }>('/music/library/rescan', { method: 'POST' }),

  importFile: (file: File, folder?: string) => {
    const form = new FormData();
    form.append('file', file);
    return api<{ ok: boolean; path: string }>(`/music/library/import${buildQuery({ folder })}`, {
      method: 'POST',
      body: form,
    });
  },

  queueAdd: (paths: string[]) => api<MusicStatus>('/music/queue/add', { method: 'POST', json: { paths } }),
  queueRemove: (index: number) => api<MusicStatus>('/music/queue/remove', { method: 'POST', json: { index } }),
  queueReorder: (from: number, to: number) =>
    api<MusicStatus>('/music/queue/reorder', { method: 'POST', json: { from, to } }),
  queueClear: () => api<MusicStatus>('/music/queue', { method: 'DELETE' }),

  play: (target?: { path?: string; index?: number }) =>
    api<MusicStatus>('/music/play', { method: 'POST', json: target ?? {} }),
  pause: () => api<MusicStatus>('/music/pause', { method: 'POST' }),
  next: () => api<MusicStatus>('/music/next', { method: 'POST' }),
  previous: () => api<MusicStatus>('/music/previous', { method: 'POST' }),
  stop: () => api<MusicStatus>('/music/stop', { method: 'POST' }),

  volume: (volume: number) => api<MusicStatus>('/music/volume', { method: 'POST', json: { volume } }),
  repeat: (mode: MusicRepeatMode) => api<MusicStatus>('/music/repeat', { method: 'POST', json: { mode } }),
  shuffle: (enabled: boolean) => api<MusicStatus>('/music/shuffle', { method: 'POST', json: { enabled } }),

  online: () => api<MusicOnlineList>('/music/online'),
  onlineResolve: (input: string) =>
    api<MusicOnlineResolve>('/music/online/resolve', { method: 'POST', json: { input } }),
};

/** URL de la pochette d'une piste (servie par le backend NOVA, authentifiée par cookie). */
export function musicCoverUrl(trackId: string): string {
  return downloadUrl(`/music/cover${buildQuery({ id: trackId })}`);
}
