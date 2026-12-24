export class ApiError extends Error {
  status: number;
  detail: string;
  payload: unknown;

  constructor(status: number, detail: string, payload?: unknown) {
    super(detail);
    this.name = 'ApiError';
    this.status = status;
    this.detail = detail;
    this.payload = payload;
  }
}

export function getCookie(name: string): string | null {
  const cookies = document.cookie ? document.cookie.split('; ') : [];
  for (const cookie of cookies) {
    const index = cookie.indexOf('=');
    if (index === -1) continue;
    if (cookie.slice(0, index) === name) {
      return decodeURIComponent(cookie.slice(index + 1));
    }
  }
  return null;
}

type ApiInit = Omit<RequestInit, 'body'> & { json?: unknown; body?: BodyInit | null };

function extractDetail(data: unknown, fallback: string): string {
  if (typeof data === 'string' && data.trim()) return data;
  if (data && typeof data === 'object') {
    const detail = (data as { detail?: unknown }).detail;
    if (typeof detail === 'string') return detail;
    if (Array.isArray(detail)) {
      return detail
        .map((item) => {
          if (item && typeof item === 'object' && 'msg' in item) {
            const rec = item as { loc?: unknown[]; msg?: string };
            const loc = Array.isArray(rec.loc) ? rec.loc.filter((p) => p !== 'body').join('.') : '';
            return loc ? `${loc} : ${rec.msg}` : String(rec.msg);
          }
          return String(item);
        })
        .join(' ');
    }
    const message = (data as { message?: unknown }).message;
    if (typeof message === 'string') return message;
  }
  return fallback;
}

export async function api<T = unknown>(path: string, init: ApiInit = {}): Promise<T> {
  const { json, body, headers: rawHeaders, ...rest } = init;
  const method = (rest.method || 'GET').toUpperCase();
  const headers = new Headers(rawHeaders);
  let finalBody: BodyInit | null | undefined = body;
  if (json !== undefined) {
    headers.set('Content-Type', 'application/json');
    finalBody = JSON.stringify(json);
  } else if (typeof finalBody === 'string' && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }
  if (!['GET', 'HEAD', 'OPTIONS'].includes(method)) {
    const csrf = getCookie('nova_csrf');
    if (csrf) headers.set('X-CSRF-Token', csrf);
  }
  let response: Response;
  try {
    response = await fetch(`/api${path}`, {
      credentials: 'include',
      ...rest,
      method,
      headers,
      body: finalBody ?? null,
    });
  } catch {
    throw new ApiError(0, 'Serveur injoignable. Vérifiez la connexion au serveur NOVA.');
  }
  const contentType = response.headers.get('content-type') || '';
  let data: unknown = null;
  if (response.status !== 204) {
    if (contentType.includes('application/json')) {
      data = await response.json().catch(() => null);
    } else {
      data = await response.text().catch(() => '');
    }
  }
  if (!response.ok) {
    const detail = extractDetail(data, `Erreur ${response.status} : ${response.statusText || 'requête refusée'}`);
    if (response.status === 401 && path !== '/auth/login' && !path.startsWith('/auth/me')) {
      window.dispatchEvent(new CustomEvent('nova:unauthorized'));
    }
    throw new ApiError(response.status, detail, data);
  }
  return data as T;
}

export function wsUrl(path: string): string {
  const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
  return `${protocol}//${window.location.host}${path}`;
}

export function downloadUrl(path: string): string {
  return `/api${path}`;
}

export async function downloadBlob(path: string, fallbackName: string): Promise<void> {
  const response = await fetch(`/api${path}`, { credentials: 'include' });
  if (!response.ok) {
    let payload: unknown = null;
    try {
      payload = await response.json();
    } catch {
      payload = null;
    }
    throw new ApiError(response.status, extractDetail(payload, `Téléchargement impossible (${response.status})`), payload);
  }
  const disposition = response.headers.get('content-disposition') || '';
  let filename = fallbackName;
  const utf8Match = disposition.match(/filename\*=UTF-8''([^;]+)/i);
  const plainMatch = disposition.match(/filename="?([^";]+)"?/i);
  if (utf8Match) {
    try {
      filename = decodeURIComponent(utf8Match[1]);
    } catch {
      filename = utf8Match[1];
    }
  } else if (plainMatch) {
    filename = plainMatch[1];
  }
  const blob = await response.blob();
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = filename;
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  setTimeout(() => URL.revokeObjectURL(url), 2000);
}

export function buildQuery(params: Record<string, string | number | boolean | null | undefined>): string {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value === undefined || value === null || value === '') continue;
    search.set(key, String(value));
  }
  const text = search.toString();
  return text ? `?${text}` : '';
}

/* ============================================================================
   Mon IA locale — moteur Ollama sur 127.0.0.1 (phase 3)
   ============================================================================ */
export interface AiLocalStatus {
  installed: boolean;
  running: boolean;
  base_url: string;
  version: string | null;
  error: string | null;
  models_count: number | null;
  permissions: { chat: boolean; build: boolean; manage: boolean };
  limits: {
    max_context: number;
    max_concurrency: number;
    max_prompt_bytes: number;
    keep_alive: string;
    threads: number | null;
  } | null;
}

export interface AiHardwareGpu {
  kind: 'nvidia' | 'amd' | 'none' | string;
  name: string | null;
  memory_total_bytes: number | null;
  memory_free_bytes: number | null;
}

export interface AiHardware {
  ram_total_bytes: number | null;
  ram_available_bytes: number | null;
  ram_for_ai_bytes: number | null;
  cores_logical: number | null;
  cores_physical: number | null;
  avx2: boolean | null;
  gpu: AiHardwareGpu | null;
  disk_free_bytes: number | null;
  minecraft: { running: boolean | null; services: string[]; ram_bytes: number | null };
  warnings: string[];
  suggestion: { max_model_bytes: number | null; reason: string | null };
}

export interface AiLocalModel {
  name: string;
  size_bytes: number | null;
  modified_at: string | null;
  family: string | null;
  parameter_size: string | null;
  quantization: string | null;
  digest: string | null;
}

export interface AiLocalModelsResponse {
  models: AiLocalModel[];
  disk_used_bytes: number | null;
  disk_free_bytes: number | null;
}

export interface AiModelPullEvent {
  type: 'progress' | 'done' | 'error' | 'pong';
  model?: string;
  status?: string;
  completed?: number | null;
  total?: number | null;
  percent?: number | null;
  message?: string;
}

export interface AiChatSource {
  document: string;
  chunk: number;
  score: number | null;
}

export interface AiChatMessage {
  id: string;
  role: 'user' | 'assistant' | 'system';
  content: string;
  created_at: string;
  sources: AiChatSource[];
  error?: string | null;
}

export interface AiConversation {
  id: string;
  title: string;
  assistant_id: string | null;
  model: string;
  created_at: string;
  updated_at: string;
  message_count: number;
}

export interface AiConversationDetail extends AiConversation {
  system_prompt: string;
  temperature: number;
  context: number;
  messages: AiChatMessage[];
}

export type AiChatStreamEvent =
  | { type: 'start'; conversation_id: string; model: string }
  | { type: 'delta'; text: string }
  | { type: 'sources'; sources: AiChatSource[] }
  | { type: 'done'; message: AiChatMessage | null }
  | { type: 'error'; message: string };

export interface AiAssistantProfile {
  id: string;
  name: string;
  base_model: string;
  system_prompt: string;
  temperature: number;
  top_p: number;
  context: number;
  knowledge_documents: number;
  version: number;
  ollama_name: string | null;
  created_at: string;
  updated_at: string;
  last_error: string | null;
}

export interface AiKnowledgeDocument {
  id: string;
  name: string;
  path: string;
  size_bytes: number;
  chunks: number;
  added_at: string;
  skipped_reason: string | null;
}

export interface AiAssistantTestResult {
  answer: string;
  sources: AiChatSource[];
  model: string;
  duration_ms: number | null;
}

/** Envoie un message et lit la réponse en flux (NDJSON : une ligne = un événement). */
export async function aiChatStream(
  payload: {
    conversation_id?: string | null;
    assistant_id?: string | null;
    model: string;
    message: string;
    system_prompt?: string;
    temperature?: number;
    context?: number;
    use_knowledge?: boolean;
  },
  onEvent: (event: AiChatStreamEvent) => void,
  signal?: AbortSignal,
): Promise<void> {
  const headers = new Headers({ 'Content-Type': 'application/json' });
  const csrf = getCookie('nova_csrf');
  if (csrf) headers.set('X-CSRF-Token', csrf);
  let response: Response;
  try {
    response = await fetch('/api/ai/chat', {
      method: 'POST',
      credentials: 'include',
      headers,
      body: JSON.stringify(payload),
      signal,
    });
  } catch (error) {
    if ((error as Error)?.name === 'AbortError') return;
    throw new ApiError(0, 'Serveur injoignable. Vérifiez la connexion au serveur NOVA.');
  }
  if (!response.ok || !response.body) {
    let detail = `Erreur ${response.status}`;
    try {
      const data = await response.json();
      detail = extractDetail(data, detail);
    } catch {
      // corps non JSON : on garde le code HTTP
    }
    throw new ApiError(response.status, detail);
  }
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let buffer = '';
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      let index = buffer.indexOf('\n');
      while (index !== -1) {
        const line = buffer.slice(0, index).trim();
        buffer = buffer.slice(index + 1);
        if (line) {
          try {
            onEvent(JSON.parse(line) as AiChatStreamEvent);
          } catch {
            // ligne incomplète ou non JSON : ignorée
          }
        }
        index = buffer.indexOf('\n');
      }
    }
    const rest = buffer.trim();
    if (rest) {
      try {
        onEvent(JSON.parse(rest) as AiChatStreamEvent);
      } catch {
        // ignorée
      }
    }
  } catch (error) {
    if ((error as Error)?.name === 'AbortError') return;
    throw error;
  }
}

export const aiLocalApi = {
  status: () => api<AiLocalStatus>('/ai/local/status'),
  installEngine: () => api<{ ok: boolean; detail: string }>('/ai/local/engine/install', { method: 'POST' }),
  startEngine: () => api<{ ok: boolean; detail: string }>('/ai/local/engine/start', { method: 'POST' }),
  hardware: () => api<AiHardware>('/ai/hardware'),

  models: () => api<AiLocalModelsResponse>('/ai/models'),
  deleteModel: (name: string) => api<{ ok: boolean }>(`/ai/models/${encodeURIComponent(name)}`, { method: 'DELETE' }),
  modelDetails: (name: string) => api<{ model: AiLocalModel; modelfile: string | null }>(`/ai/models/${encodeURIComponent(name)}`),

  conversations: () => api<{ conversations: AiConversation[] }>('/ai/conversations'),
  conversation: (id: string) => api<AiConversationDetail>(`/ai/conversations/${encodeURIComponent(id)}`),
  deleteConversation: (id: string) => api<{ ok: boolean }>(`/ai/conversations/${encodeURIComponent(id)}`, { method: 'DELETE' }),

  assistants: () => api<{ assistants: AiAssistantProfile[] }>('/ai/assistants'),
  createAssistant: (payload: {
    name: string;
    base_model: string;
    system_prompt: string;
    temperature: number;
    top_p: number;
    context: number;
    knowledge_ids: string[];
  }) => api<AiAssistantProfile>('/ai/assistants', { method: 'POST', json: payload }),
  updateAssistant: (id: string, payload: Partial<{ name: string; system_prompt: string; temperature: number; top_p: number; context: number; knowledge_ids: string[] }>) =>
    api<AiAssistantProfile>(`/ai/assistants/${encodeURIComponent(id)}`, { method: 'PATCH', json: payload }),
  deleteAssistant: (id: string) => api<{ ok: boolean }>(`/ai/assistants/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  duplicateAssistant: (id: string) => api<AiAssistantProfile>(`/ai/assistants/${encodeURIComponent(id)}/duplicate`, { method: 'POST' }),
  assistantVersion: (id: string) => api<AiAssistantProfile>(`/ai/assistants/${encodeURIComponent(id)}/version`, { method: 'POST' }),
  assistantModelfile: (id: string) => api<{ name: string; modelfile: string }>(`/ai/assistants/${encodeURIComponent(id)}/modelfile`),
  testAssistant: (id: string, message: string) =>
    api<AiAssistantTestResult>(`/ai/assistants/${encodeURIComponent(id)}/test`, { method: 'POST', json: { message } }),

  knowledge: () => api<{ documents: AiKnowledgeDocument[]; excluded_patterns: string[] }>('/ai/knowledge'),
  addKnowledge: (file: File, folder?: string) => {
    const form = new FormData();
    form.append('file', file);
    if (folder) form.append('folder', folder);
    return api<AiKnowledgeDocument>('/ai/knowledge', { method: 'POST', body: form });
  },
  addKnowledgeFolder: (path: string) =>
    api<{ documents: AiKnowledgeDocument[]; skipped: Array<{ path: string; reason: string }> }>('/ai/knowledge/folder', {
      method: 'POST',
      json: { path },
    }),
  deleteKnowledge: (id: string) => api<{ ok: boolean }>(`/ai/knowledge/${encodeURIComponent(id)}`, { method: 'DELETE' }),

  clearPrivacy: () => api<{ ok: boolean; conversations: number; documents: number }>('/ai/privacy/clear', { method: 'POST' }),
};

/* ============================================================================
   Agent NOVA — l'IA locale propose, l'utilisateur valide (phase 4)
   ============================================================================ */
export type AgentRiskLevel = 'read' | 'mutating' | 'blocked';

export interface AgentApprovalRequest {
  id: string;
  tool: string;
  command: string;
  cwd: string | null;
  user: string | null;
  risk: AgentRiskLevel;
  reason: string;
}

export type AgentStreamEvent =
  | { type: 'thinking'; text: string }
  | { type: 'delta'; text: string }
  | { type: 'tool_call'; tool: string; args: Record<string, unknown> }
  | { type: 'approval_request'; approval: AgentApprovalRequest }
  | { type: 'tool_result'; tool: string; output: string; truncated?: boolean; exit_code?: number | null }
  | { type: 'done'; message?: string | null }
  | { type: 'error'; message: string };

export async function agentChatStream(
  payload: { message: string; conversation_id?: string | null },
  onEvent: (event: AgentStreamEvent) => void,
  signal?: AbortSignal,
): Promise<void> {
  const headers = new Headers({ 'Content-Type': 'application/json' });
  const csrf = getCookie('nova_csrf');
  if (csrf) headers.set('X-CSRF-Token', csrf);
  let response: Response;
  try {
    response = await fetch('/api/agent/chat', {
      method: 'POST',
      credentials: 'include',
      headers,
      body: JSON.stringify(payload),
      signal,
    });
  } catch (error) {
    if ((error as Error)?.name === 'AbortError') return;
    throw new ApiError(0, 'Serveur injoignable. Vérifiez la connexion au serveur NOVA.');
  }
  if (!response.ok || !response.body) {
    let detail = `Erreur ${response.status}`;
    try {
      const data = await response.json();
      detail = extractDetail(data, detail);
    } catch {
      // corps non JSON
    }
    throw new ApiError(response.status, detail);
  }
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let buffer = '';
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      let index = buffer.indexOf('\n');
      while (index !== -1) {
        const line = buffer.slice(0, index).trim();
        buffer = buffer.slice(index + 1);
        if (line) {
          try {
            onEvent(JSON.parse(line) as AgentStreamEvent);
          } catch {
            // ligne incomplète ou non JSON
          }
        }
        index = buffer.indexOf('\n');
      }
    }
    const rest = buffer.trim();
    if (rest) {
      try {
        onEvent(JSON.parse(rest) as AgentStreamEvent);
      } catch {
        // ignorée
      }
    }
  } catch (error) {
    if ((error as Error)?.name === 'AbortError') return;
    throw error;
  }
}

export async function agentApprove(payload: {
  id: string;
  decision: 'run' | 'edit' | 'refuse';
  edited_command?: string;
}): Promise<{ ok: boolean; detail?: string }> {
  return api<{ ok: boolean; detail?: string }>('/agent/approve', { method: 'POST', json: payload });
}

export async function agentStop(): Promise<{ ok: boolean }> {
  return api<{ ok: boolean }>('/agent/stop', { method: 'POST' });
}

export const AI_MODEL_PULL_WS = (name: string) => `/api/ws/ai/models/pull${buildQuery({ name })}`;
