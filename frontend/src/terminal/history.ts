/**
 * Historique local des commandes du terminal (localStorage, jamais envoyé au serveur).
 * Les commandes contenant des secrets ne sont jamais enregistrées.
 */
export const HISTORY_STORAGE_KEY = 'nova.terminal.history';
export const HISTORY_LIMIT = 200;

export interface HistoryEntry {
  cmd: string;
  at: number;
}

const SECRET_PATTERNS: RegExp[] = [
  /password/i,
  /passwd/i,
  /\btoken\b/i,
  /secret/i,
  /api[_-]?key/i,
  /private[_-]?key/i,
  /authorization/i,
  /\bbearer\b/i,
  /credential/i,
  /rcon\.password/i,
  /--?pass(?:word|wd)?[=\s]/i,
  /\bexport\b[^|;&]*\b(?:key|token|secret|pass|cred|auth)/i,
  /\bexport\s+[A-Za-z_][A-Za-z0-9_]*\s*=/i,
];

/** Retourne true si la commande semble contenir un secret (mot de passe, jeton, clé…). */
export function isSensitiveCommand(command: string): boolean {
  const text = (command || '').trim();
  if (!text) return false;
  return SECRET_PATTERNS.some((pattern) => pattern.test(text));
}

function normalizeEntries(raw: unknown): HistoryEntry[] {
  if (!Array.isArray(raw)) return [];
  const entries: HistoryEntry[] = [];
  for (const item of raw) {
    if (typeof item === 'string') {
      if (item.trim()) entries.push({ cmd: item, at: 0 });
    } else if (item && typeof item === 'object') {
      const record = item as { cmd?: unknown; at?: unknown };
      if (typeof record.cmd === 'string' && record.cmd.trim()) {
        entries.push({ cmd: record.cmd, at: typeof record.at === 'number' && Number.isFinite(record.at) ? record.at : 0 });
      }
    }
    if (entries.length >= HISTORY_LIMIT) break;
  }
  return entries;
}

export function loadHistory(): HistoryEntry[] {
  try {
    const raw = localStorage.getItem(HISTORY_STORAGE_KEY);
    if (!raw) return [];
    return normalizeEntries(JSON.parse(raw) as unknown);
  } catch {
    return [];
  }
}

export function saveHistory(entries: HistoryEntry[]): void {
  try {
    localStorage.setItem(HISTORY_STORAGE_KEY, JSON.stringify(entries.slice(0, HISTORY_LIMIT)));
  } catch {
    // quota dépassé ou stockage local indisponible : l'historique reste en mémoire
  }
}

export function appendHistory(entries: HistoryEntry[], command: string, now = Date.now()): HistoryEntry[] {
  const cmd = command.trim();
  if (!cmd) return entries;
  if (isSensitiveCommand(cmd)) return entries;
  if (entries.length > 0 && entries[0].cmd === cmd) return entries;
  return [{ cmd, at: now }, ...entries].slice(0, HISTORY_LIMIT);
}

export function clearStoredHistory(): void {
  try {
    localStorage.removeItem(HISTORY_STORAGE_KEY);
  } catch {
    // ignore
  }
}

/**
 * Reconstitue la ligne de commande saisie à partir des frappes brutes envoyées au PTY.
 * Gère Retour arrière, Ctrl+C, Ctrl+U, Ctrl+W, les séquences d'échappement (flèches…)
 * et le collage entre crochets (bracketed paste).
 */
export class CommandLineTracker {
  private buffer = '';

  reset(): void {
    this.buffer = '';
  }

  feed(data: string, onSubmit: (command: string) => void): void {
    if (!data) return;
    let index = 0;
    while (index < data.length) {
      // Marqueurs de collage entre crochets envoyés par xterm.js
      if (data.startsWith('\x1b[200~', index)) {
        index += 6;
        continue;
      }
      if (data.startsWith('\x1b[201~', index)) {
        index += 6;
        continue;
      }
      const ch = data[index];
      if (ch === '\x1b') {
        // Séquence d'échappement (flèches, F1-F12, alt+…) : non enregistrée.
        const rest = data.slice(index);
        const match = /^\x1b(?:\[[0-9;?]*[ -/]*[@-~]|O.)/.exec(rest);
        index += match ? match[0].length : 1;
        continue;
      }
      if (ch === '\r' || ch === '\n') {
        const line = this.buffer.trim();
        this.buffer = '';
        if (line) onSubmit(line);
        index += 1;
        continue;
      }
      if (ch === '\x7f' || ch === '\b') {
        const chars = Array.from(this.buffer);
        chars.pop();
        this.buffer = chars.join('');
        index += 1;
        continue;
      }
      if (ch === '\x03' || ch === '\x15') {
        // Ctrl+C ou Ctrl+U : la ligne courante est abandonnée
        this.buffer = '';
        index += 1;
        continue;
      }
      if (ch === '\x17') {
        // Ctrl+W : suppression du dernier mot
        this.buffer = this.buffer.replace(/\S+\s*$/, '');
        index += 1;
        continue;
      }
      const code = ch.charCodeAt(0);
      if (code >= 0x20 && code !== 0x7f) {
        this.buffer += ch;
        if (this.buffer.length > 4000) this.buffer = this.buffer.slice(-4000);
      }
      index += 1;
    }
  }
}
