import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Search, Terminal as TerminalIcon, Zap, Clock, Plus, X } from 'lucide-react';
import { cn } from './ui';

export interface PaletteCommand {
  id: string;
  label: string;
  hint?: string;
  kind: 'page' | 'action' | 'snippet' | 'recent';
  run: () => void;
}

interface CommandPaletteProps {
  open: boolean;
  onClose: () => void;
  commands: PaletteCommand[];
  onAddSnippet?: (text: string) => void;
}

const KIND_LABEL: Record<PaletteCommand['kind'], string> = {
  page: 'Pages',
  action: 'Actions',
  snippet: 'Snippets',
  recent: 'Récents',
};

const KIND_ORDER: PaletteCommand['kind'][] = ['page', 'action', 'snippet', 'recent'];

function normalize(value: string): string {
  return value
    .toLowerCase()
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '');
}

export default function CommandPalette({ open, onClose, commands, onAddSnippet }: CommandPaletteProps) {
  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(0);
  const [snippetDraft, setSnippetDraft] = useState('');
  const inputRef = useRef<HTMLInputElement | null>(null);
  const listRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (open) {
      setQuery('');
      setActiveIndex(0);
      setSnippetDraft('');
      const timer = window.setTimeout(() => inputRef.current?.focus(), 30);
      return () => window.clearTimeout(timer);
    }
    return undefined;
  }, [open]);

  const filtered = useMemo(() => {
    const q = normalize(query.trim());
    if (!q) return commands;
    return commands.filter((command) => normalize(`${command.label} ${command.hint ?? ''}`).includes(q));
  }, [commands, query]);

  const grouped = useMemo(() => {
    const groups: Record<PaletteCommand['kind'], PaletteCommand[]> = {
      page: [],
      action: [],
      snippet: [],
      recent: [],
    };
    for (const command of filtered) groups[command.kind].push(command);
    return groups;
  }, [filtered]);

  const flat = useMemo(() => {
    const result: PaletteCommand[] = [];
    for (const kind of KIND_ORDER) result.push(...grouped[kind]);
    return result;
  }, [grouped]);

  useEffect(() => {
    if (activeIndex >= flat.length) setActiveIndex(Math.max(0, flat.length - 1));
  }, [flat.length, activeIndex]);

  const runActive = useCallback(() => {
    const command = flat[activeIndex];
    if (!command) return;
    command.run();
    onClose();
  }, [flat, activeIndex, onClose]);

  const handleKeyDown = (event: React.KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      onClose();
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      setActiveIndex((index) => Math.min(flat.length - 1, index + 1));
      return;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      setActiveIndex((index) => Math.max(0, index - 1));
      return;
    }
    if (event.key === 'Enter') {
      event.preventDefault();
      runActive();
      return;
    }
    if (event.key === 'Tab' && flat.length > 0) {
      event.preventDefault();
      const command = flat[activeIndex];
      if (command) setQuery(command.label);
    }
  };

  if (!open) return null;

  let runningIndex = 0;

  return (
    <div className="fixed inset-0 z-[90] flex items-start justify-center px-4 pt-[12vh]" role="dialog" aria-modal="true" aria-label="Palette de commandes">
      <div className="absolute inset-0 bg-black/60 backdrop-blur-sm" onClick={onClose} />
      <div className="relative w-full max-w-2xl overflow-hidden rounded-2xl border border-border bg-card shadow-pop animate-fade-in">
        <div className="flex items-center gap-2 border-b border-border px-4 py-3">
          <Search size={16} className="shrink-0 text-muted" />
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setActiveIndex(0);
            }}
            onKeyDown={handleKeyDown}
            placeholder="Rechercher une page, une action ou une commande…"
            className="flex-1 bg-transparent text-sm text-text outline-none placeholder:text-muted"
            aria-label="Recherche"
          />
          <button type="button" className="btn-icon h-7 w-7" aria-label="Fermer" onClick={onClose}>
            <X size={14} />
          </button>
        </div>

        <div ref={listRef} className="max-h-[60vh] overflow-y-auto p-2">
          {flat.length === 0 ? (
            <div className="px-3 py-6 text-center text-sm text-muted">Aucun résultat.</div>
          ) : (
            KIND_ORDER.map((kind) => {
              const items = grouped[kind];
              if (items.length === 0) return null;
              return (
                <div key={kind} className="mb-2">
                  <p className="px-2 py-1 text-[10px] font-semibold uppercase tracking-[0.16em] text-muted/70">{KIND_LABEL[kind]}</p>
                  <ul>
                    {items.map((command) => {
                      const index = runningIndex++;
                      const isActive = index === activeIndex;
                      return (
                        <li key={command.id}>
                          <button
                            type="button"
                            onMouseEnter={() => setActiveIndex(index)}
                            onClick={() => {
                              command.run();
                              onClose();
                            }}
                            className={cn(
                              'flex w-full items-center gap-3 rounded-xl px-3 py-2 text-left transition-colors',
                              isActive ? 'bg-primary/15 text-text' : 'text-text hover:bg-surface',
                            )}
                          >
                            {command.kind === 'page' && <TerminalIcon size={14} className="shrink-0 text-muted" />}
                            {command.kind === 'action' && <Zap size={14} className="shrink-0 text-muted" />}
                            {command.kind === 'snippet' && <TerminalIcon size={14} className="shrink-0 text-muted" />}
                            {command.kind === 'recent' && <Clock size={14} className="shrink-0 text-muted" />}
                            <span className="min-w-0 flex-1 truncate text-sm">{command.label}</span>
                            {command.hint && <span className="shrink-0 text-[11px] text-muted">{command.hint}</span>}
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                </div>
              );
            })
          )}
        </div>

        {onAddSnippet && (
          <div className="flex items-center gap-2 border-t border-border px-3 py-2.5">
            <input
              type="text"
              value={snippetDraft}
              onChange={(event) => setSnippetDraft(event.target.value)}
              placeholder="Ajouter un snippet (texte de commande)…"
              className="input input-sm flex-1"
              aria-label="Nouveau snippet"
            />
            <button
              type="button"
              className="btn btn-sm btn-secondary"
              disabled={!snippetDraft.trim()}
              onClick={() => {
                const value = snippetDraft.trim();
                if (!value) return;
                onAddSnippet(value);
                setSnippetDraft('');
              }}
            >
              <Plus size={13} /> Ajouter
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
