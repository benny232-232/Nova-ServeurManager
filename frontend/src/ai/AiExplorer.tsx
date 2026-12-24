import { useMemo, useState } from 'react';
import {
  Braces,
  ChevronDown,
  ChevronRight,
  Copy,
  FileCode2,
  FileJson,
  FilePlus2,
  FileText,
  FileType2,
  Folder,
  FolderOpen,
  FolderPlus,
  Lock,
  Pencil,
  RefreshCw,
  Search,
  Trash2,
} from 'lucide-react';
import { Button, Spinner, cn } from '../components/ui';
import type { AiTreeNode } from '../services/ai';

const PROTECTED_TOP_DIRS = new Set(['data', 'models', 'results', 'logs', 'docs', 'src']);

function iconForFile(name: string) {
  const lower = name.toLowerCase();
  if (lower.endsWith('.py')) return <FileCode2 size={14} className="text-sky-400" />;
  if (lower.endsWith('.json')) return <FileJson size={14} className="text-amber-400" />;
  if (lower.endsWith('.md')) return <FileText size={14} className="text-violet-300" />;
  if (lower.endsWith('.csv') || lower.endsWith('.tsv')) return <FileType2 size={14} className="text-emerald-400" />;
  if (lower.endsWith('.yaml') || lower.endsWith('.yml') || lower.endsWith('.toml') || lower.endsWith('.ini')) return <Braces size={14} className="text-pink-300" />;
  return <FileText size={14} className="text-muted" />;
}

function matchesFilter(node: AiTreeNode, filter: string): boolean {
  if (!filter) return true;
  if (node.name.toLowerCase().includes(filter) || node.path.toLowerCase().includes(filter)) return true;
  return Boolean(node.children?.some((child) => matchesFilter(child, filter)));
}

interface AiExplorerProps {
  tree: AiTreeNode[];
  loading: boolean;
  activePath: string | null;
  canUse: boolean;
  onOpen: (path: string) => void;
  onRefresh: () => void;
  onCreate: (kind: 'file' | 'dir', parentDir: string) => void;
  onRename: (node: AiTreeNode) => void;
  onDuplicate: (node: AiTreeNode) => void;
  onDelete: (node: AiTreeNode) => void;
}

export function AiExplorer({ tree, loading, activePath, canUse, onOpen, onRefresh, onCreate, onRename, onDuplicate, onDelete }: AiExplorerProps) {
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const [selected, setSelected] = useState<AiTreeNode | null>(null);
  const [filter, setFilter] = useState('');

  const normalizedFilter = filter.trim().toLowerCase();
  const visibleTree = useMemo(() => {
    if (!normalizedFilter) return tree;
    const prune = (nodes: AiTreeNode[]): AiTreeNode[] =>
      nodes
        .map((node) => (node.type === 'dir' ? { ...node, children: prune(node.children ?? []) } : node))
        .filter((node) => matchesFilter(node, normalizedFilter));
    return prune(tree);
  }, [tree, normalizedFilter]);

  // Si un nœud sélectionné disparaît (suppression / renommage), on oublie la sélection.
  const selectedStillExists = useMemo(() => {
    if (!selected) return false;
    const walk = (nodes: AiTreeNode[]): boolean => nodes.some((node) => node.path === selected.path || (node.children ? walk(node.children) : false));
    return walk(tree);
  }, [selected, tree]);
  const activeSelected = selectedStillExists ? selected : null;

  const toggleDir = (path: string) => {
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  };

  const handleSelect = (node: AiTreeNode) => {
    setSelected(node);
    if (node.type === 'dir') toggleDir(node.path);
  };

  const handleOpen = (node: AiTreeNode) => {
    setSelected(node);
    if (node.type === 'file' && !node.protected) onOpen(node.path);
  };

  const targetDir = activeSelected ? (activeSelected.type === 'dir' ? activeSelected.path : activeSelected.path.includes('/') ? activeSelected.path.slice(0, activeSelected.path.lastIndexOf('/')) : '') : '';
  const canRename = Boolean(activeSelected && canUse && !activeSelected.protected && !(activeSelected.type === 'dir' && PROTECTED_TOP_DIRS.has(activeSelected.path)));
  const canDelete = canRename && !(activeSelected && activeSelected.type === 'dir' && PROTECTED_TOP_DIRS.has(activeSelected.path));

  const renderNode = (node: AiTreeNode, depth: number) => {
    const isDir = node.type === 'dir';
    const isCollapsed = collapsed.has(node.path) && !normalizedFilter;
    const isSelected = activeSelected?.path === node.path;
    const isActive = activePath === node.path;
    const locked = !isDir && Boolean(node.protected);
    return (
      <li key={node.path}>
        <div
          role="button"
          tabIndex={0}
          className={cn(
            'group flex w-full items-center gap-1.5 rounded-lg py-1 pr-1.5 text-left text-[12.5px] transition-colors',
            isActive ? 'bg-primary/20 text-text' : isSelected ? 'bg-primary/10 text-text' : 'text-muted hover:bg-card hover:text-text',
          )}
          style={{ paddingLeft: 6 + depth * 12 }}
          onClick={() => (isDir ? handleSelect(node) : handleOpen(node))}
          onDoubleClick={() => (isDir ? handleSelect(node) : handleOpen(node))}
          onKeyDown={(event) => {
            if (event.key === 'Enter') {
              if (isDir) handleSelect(node);
              else handleOpen(node);
            }
          }}
          title={node.path}
        >
          {isDir ? (
            isCollapsed ? (
              <ChevronRight size={12} className="shrink-0 text-muted" />
            ) : (
              <ChevronDown size={12} className="shrink-0 text-muted" />
            )
          ) : (
            <span className="w-3 shrink-0" />
          )}
          {isDir ? (
            isCollapsed ? (
              <Folder size={14} className="shrink-0 text-indigo-300/80" />
            ) : (
              <FolderOpen size={14} className="shrink-0 text-indigo-300/80" />
            )
          ) : (
            iconForFile(node.name)
          )}
          <span className={cn('min-w-0 flex-1 truncate', isActive && 'font-semibold text-text')}>{node.name}</span>
          {locked && <Lock size={11} className="shrink-0 text-muted/70" />}
          {node.type === 'file' && node.modified_at && !isActive && (
            <span className="hidden shrink-0 text-[10px] text-muted/60 group-hover:inline">{node.name.endsWith('.py') ? '' : ''}</span>
          )}
        </div>
        {isDir && !isCollapsed && node.children && node.children.length > 0 && (
          <ul>{node.children.map((child) => renderNode(child, depth + 1))}</ul>
        )}
      </li>
    );
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center justify-between gap-1 border-b border-border/60 px-2.5 py-2">
        <span className="text-[11px] font-semibold uppercase tracking-wider text-muted">Explorateur</span>
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            className="btn-icon h-6 w-6 rounded-lg"
            title="Nouveau fichier"
            aria-label="Nouveau fichier"
            disabled={!canUse}
            onClick={() => onCreate('file', targetDir)}
          >
            <FilePlus2 size={14} />
          </button>
          <button
            type="button"
            className="btn-icon h-6 w-6 rounded-lg"
            title="Nouveau dossier"
            aria-label="Nouveau dossier"
            disabled={!canUse}
            onClick={() => onCreate('dir', targetDir)}
          >
            <FolderPlus size={14} />
          </button>
          <button type="button" className="btn-icon h-6 w-6 rounded-lg" title="Actualiser l'arborescence" aria-label="Actualiser" onClick={onRefresh}>
            <RefreshCw size={13} />
          </button>
        </div>
      </div>
      <div className="border-b border-border/60 px-2.5 py-2">
        <div className="relative">
          <Search size={12} className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-muted" />
          <input
            className="input input-sm w-full pl-7 text-[11.5px]"
            placeholder="Filtrer les fichiers…"
            value={filter}
            onChange={(event) => setFilter(event.target.value)}
            aria-label="Filtrer les fichiers"
          />
        </div>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-1.5 py-2">
        {loading && tree.length === 0 ? (
          <div className="flex items-center gap-2 px-2 py-3 text-xs text-muted">
            <Spinner size={13} /> Chargement…
          </div>
        ) : visibleTree.length === 0 ? (
          <p className="px-2 py-3 text-xs text-muted">{normalizedFilter ? 'Aucun fichier ne correspond au filtre.' : 'Projet vide.'}</p>
        ) : (
          <ul>{visibleTree.map((node) => renderNode(node, 0))}</ul>
        )}
      </div>
      {activeSelected && (
        <div className="border-t border-border/60 bg-surface/50 px-2.5 py-2">
          <p className="truncate font-mono text-[10.5px] text-muted" title={activeSelected.path}>
            {activeSelected.path}
          </p>
          <div className="mt-1.5 flex flex-wrap items-center gap-1">
            {canUse && (
              <Button size="sm" variant="ghost" icon={<Pencil size={12} />} disabled={!canRename} onClick={() => onRename(activeSelected)} className="px-2 py-1 text-[11px]">
                Renommer
              </Button>
            )}
            {canUse && (
              <Button size="sm" variant="ghost" icon={<Copy size={12} />} disabled={!canDelete} onClick={() => onDuplicate(activeSelected)} className="px-2 py-1 text-[11px]">
                Dupliquer
              </Button>
            )}
            {canUse && (
              <Button size="sm" variant="ghost" icon={<Trash2 size={12} />} disabled={!canDelete} onClick={() => onDelete(activeSelected)} className="px-2 py-1 text-[11px] text-danger hover:text-danger">
                Supprimer
              </Button>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
