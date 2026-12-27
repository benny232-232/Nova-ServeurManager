import { useState } from 'react';
import { Bot, HelpCircle, Loader2, Send, X } from 'lucide-react';
import { api, ApiError } from '../services/api';
import { useT } from '../hooks/useI18n';

interface HelpSource {
  title: string;
  doc: string;
}

interface HelpAnswer {
  answer: string;
  agent?: string;
  agent_label?: string;
  mode?: string;
  sources?: HelpSource[];
}

/**
 * Bouton « Aide » flottant : envoie la question au service d'aide NOVA
 * (`POST /api/help/ask`). L'IA vit hors de l'application.
 */
export default function HelpWidget() {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [question, setQuestion] = useState('');
  const [loading, setLoading] = useState(false);
  const [answer, setAnswer] = useState<HelpAnswer | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function ask() {
    const text = question.trim();
    if (!text || loading) return;
    setLoading(true);
    setError(null);
    setAnswer(null);
    try {
      const result = await api<HelpAnswer>('/help/ask', {
        method: 'POST',
        json: { question: text, lang: document.documentElement.lang === 'en' ? 'en' : 'fr' },
      });
      setAnswer(result);
    } catch (err) {
      setError(err instanceof ApiError ? err.detail : t('help.error'));
    } finally {
      setLoading(false);
    }
  }

  if (!open) {
    return (
      <button
        type="button"
        onClick={() => setOpen(true)}
        aria-label={t('help.open')}
        title={t('help.open')}
        className="fixed bottom-4 left-4 z-40 flex h-11 w-11 items-center justify-center rounded-full border border-border bg-card text-primary shadow-pop transition-colors hover:bg-surface"
      >
        <HelpCircle size={20} />
      </button>
    );
  }

  return (
    <div className="fixed bottom-4 left-4 z-40 flex max-h-[70vh] w-[min(92vw,26rem)] flex-col overflow-hidden rounded-2xl border border-border bg-card shadow-pop animate-fade-in">
      <div className="flex items-center justify-between border-b border-border px-4 py-3">
        <div className="flex items-center gap-2 text-sm font-semibold text-text">
          <Bot size={16} className="text-primary" />
          {t('help.title')}
        </div>
        <button
          type="button"
          onClick={() => setOpen(false)}
          aria-label={t('common.close')}
          className="rounded-lg p-1 text-muted transition-colors hover:bg-surface hover:text-text"
        >
          <X size={16} />
        </button>
      </div>

      <div className="flex-1 space-y-3 overflow-y-auto px-4 py-3 text-sm">
        {!answer && !error && !loading && (
          <p className="text-muted">{t('help.hint')}</p>
        )}

        {loading && (
          <p className="flex items-center gap-2 text-muted">
            <Loader2 size={14} className="animate-spin" /> {t('help.loading')}
          </p>
        )}

        {error && <p className="text-danger">{error}</p>}

        {answer && (
          <>
            <p className="whitespace-pre-wrap text-text">{answer.answer}</p>
            {answer.agent_label && (
              <p className="text-xs text-muted">{t('help.agent', { agent: answer.agent_label })}</p>
            )}
            {answer.sources && answer.sources.length > 0 && (
              <div className="text-xs text-muted">
                <div className="font-semibold">{t('help.sources')}</div>
                <ul className="mt-1 list-disc pl-4">
                  {answer.sources.map((source) => (
                    <li key={`${source.doc}-${source.title}`}>{source.title}</li>
                  ))}
                </ul>
              </div>
            )}
          </>
        )}
      </div>

      <div className="flex items-end gap-2 border-t border-border px-3 py-3">
        <textarea
          value={question}
          onChange={(event) => setQuestion(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === 'Enter' && !event.shiftKey) {
              event.preventDefault();
              void ask();
            }
          }}
          rows={1}
          maxLength={500}
          placeholder={t('help.placeholder')}
          className="max-h-24 min-h-[38px] flex-1 resize-none rounded-lg border border-border bg-surface px-3 py-2 text-sm text-text outline-none focus:border-primary"
        />
        <button
          type="button"
          onClick={() => void ask()}
          disabled={loading || !question.trim()}
          aria-label={t('help.send')}
          className="flex h-9 w-9 items-center justify-center rounded-lg bg-primary text-white transition-opacity disabled:opacity-50"
        >
          <Send size={16} />
        </button>
      </div>
    </div>
  );
}
