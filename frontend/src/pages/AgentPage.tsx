import { useEffect, useRef, useState } from 'react';
import { Bot, Send, Square, Shield, ShieldAlert, ShieldCheck } from 'lucide-react';
import { cn } from '../components/ui';
import { useT } from '../hooks/useI18n';

interface Msg {
  role: 'user' | 'assistant' | 'tool';
  text: string;
  level?: 'read_only' | 'mutating' | 'blocked';
}

export default function AgentPage() {
  const t = useT();
  const [input, setInput] = useState('');
  const [msgs, setMsgs] = useState<Msg[]>([]);
  const [streaming, setStreaming] = useState(false);
  const [autonomy, setAutonomy] = useState(0);
  const abortRef = useRef<AbortController | null>(null);

  const send = async () => {
    const text = input.trim();
    if (!text || streaming) return;
    setInput('');
    setMsgs((m) => [...m, { role: 'user', text }]);
    setStreaming(true);
    const ac = new AbortController();
    abortRef.current = ac;
    try {
      const res = await fetch('/api/agent/chat', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ message: text, autonomy }),
        signal: ac.signal,
      });
      if (!res.body) throw new Error('pas de flux');
      const reader = res.body.getReader();
      const dec = new TextDecoder();
      let buf = '';
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        buf += dec.decode(value, { stream: true });
        const lines = buf.split('\n');
        buf = lines.pop() || '';
        for (const line of lines) {
          if (!line.trim()) continue;
          try {
            const ev = JSON.parse(line);
            if (ev.type === 'delta' && ev.text) {
              setMsgs((m) => [...m, { role: 'assistant', text: ev.text }]);
            } else if (ev.type === 'approval_request') {
              setMsgs((m) => [...m, { role: 'tool', text: ev.args?.command || ev.tool || '', level: ev.level }]);
            } else if (ev.type === 'tool_result') {
              setMsgs((m) => [...m, { role: 'tool', text: ev.output || '' }]);
            } else if (ev.type === 'error') {
              setMsgs((m) => [...m, { role: 'assistant', text: 'Erreur : ' + (ev.message || '') }]);
            }
          } catch {
            /* ignore */
          }
        }
      }
    } catch (e: any) {
      if (e?.name !== 'AbortError') setMsgs((m) => [...m, { role: 'assistant', text: 'Erreur reseau.' }]);
    } finally {
      setStreaming(false);
      abortRef.current = null;
    }
  };

  const stop = () => abortRef.current?.abort();

  const levelColor = (l?: string) => (l === 'blocked' ? 'text-danger' : l === 'mutating' ? 'text-warning' : 'text-success');

  return (
    <div className="flex flex-col h-full gap-4">
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-2">
          <Bot className="w-5 h-5 text-primary" />
          <h1 className="text-lg font-semibold">{t('nav.agent')}</h1>
        </div>
        <label className="text-xs text-muted flex items-center gap-2">
          {t('ai.autonomy')}
          <select value={autonomy} onChange={(e) => setAutonomy(Number(e.target.value))} className="bg-surface border border-border rounded px-2 py-1 text-xs">
            <option value={0}>0</option>
            <option value={1}>1</option>
          </select>
        </label>
      </div>
      <div className="flex-1 overflow-auto space-y-3 pr-1">
        {msgs.map((m, i) => (
          <div key={i} className={cn('rounded-lg px-3 py-2 text-sm', m.role === 'user' ? 'bg-primary/10 ml-8' : m.role === 'assistant' ? 'bg-surface mr-8' : 'bg-surface/60 border border-border')}>
            {m.role === 'tool' && m.level && (
              <div className={cn('text-xs font-semibold mb-1 flex items-center gap-1', levelColor(m.level))}>
                {m.level === 'blocked' ? <ShieldAlert className="w-3 h-3" /> : m.level === 'mutating' ? <Shield className="w-3 h-3" /> : <ShieldCheck className="w-3 h-3" />}
                {m.level}
              </div>
            )}
            <div className="whitespace-pre-wrap break-words">{m.text}</div>
          </div>
        ))}
      </div>
      <div className="flex gap-2">
        <input
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); send(); } }}
          placeholder={t('ai.ask')}
          className="flex-1 bg-surface border border-border rounded-lg px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-primary/40"
          disabled={streaming}
        />
        {streaming ? (
          <button onClick={stop} className="px-3 py-2 rounded-lg bg-danger/20 text-danger border border-danger/40">
            <Square className="w-4 h-4" />
          </button>
        ) : (
          <button onClick={send} className="px-3 py-2 rounded-lg bg-primary text-white">
            <Send className="w-4 h-4" />
          </button>
        )}
      </div>
    </div>
  );
}
