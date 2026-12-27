import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from 'react';
import {
  ArrowDown,
  ArrowUp,
  ChevronRight,
  Copy,
  Download,
  Eye,
  EyeOff,
  FileText,
  Folder,
  FolderOpen,
  FolderPlus,
  HardDrive,
  Home,
  Link2,
  Move,
  Pencil,
  RefreshCw,
  Search,
  Trash2,
  Upload,
  X,
} from 'lucide-react';
import {
  Alert,
  Badge,
  Button,
  Card,
  ConfirmDialog,
  EmptyState,
  Input,
  Modal,
  PageHeader,
  Spinner,
  cn,
} from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import { api, buildQuery, downloadBlob } from '../services/api';
import { errorMessage, formatBytes, formatDate } from '../services/format';

/* ------------------------------------------------------------------ Types */
interface FileEntry {
  name: string;
  path: string;
  real_path?: string;
  type: 'file' | 'dir' | 'symlink' | 'other' | string;
  is_dir: boolean;
  size: number;
  modified: string;
  modified_ts?: number;
  created?: string;
  permissions: string;
  mode?: string;
  owner: string;
  group: string;
  is_hidden: boolean;
  is_symlink: boolean;
  link_target?: string | null;
  link_valid?: boolean;
  virtual?: boolean;
  readable?: boolean;
  writable?: boolean;
}

interface Listing {
  path: string;
  virtual: boolean;
  parent: string | null;
  roots: string[];
  entries: FileEntry[];
  total: number;
  search: string | null;
}

interface ReadResponse {
  path: string;
  name: string;
  content: string;
  size: number;
  encoding: string;
  modified: string;
  permissions: string;
}

type SortKey = 'name' | 'modified' | 'size' | 'type';

type DialogState =
  | { type: 'mkdir' }
  | { type: 'rename'; entry: FileEntry }
  | { type: 'copy'; entry: FileEntry }
  | { type: 'move'; entry: FileEntry }
  | { type: 'delete'; entry: FileEntry }
  | null;

function joinPath(dir: string, name: string): string {
  const cleanName = name.replace(/^\/+/, '');
  if (!dir || dir === '/') return `/${cleanName}`;
  return `${dir.replace(/\/+$/, '')}/${cleanName}`;
}

/* ------------------------------------------------------------------ Page */
export default function FilesPage() {
  const t = useT();
  const { hasPerm } = useAuth();
  const canManage = hasPerm('files.manage');

  const [path, setPath] = useState('/');
  const [listing, setListing] = useState<Listing | null>(null);
  const [loading, setLoading] = useState(true);
  const [refreshTick, setRefreshTick] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const [showHidden, setShowHidden] = useState(false);
  const [sort, setSort] = useState<SortKey>('name');
  const [order, setOrder] = useState<'asc' | 'desc'>('asc');
  const [searchInput, setSearchInput] = useState('');
  const [query, setQuery] = useState('');

  const [uploading, setUploading] = useState(false);
  const [downloadingPath, setDownloadingPath] = useState<string | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const [dialog, setDialog] = useState<DialogState>(null);
  const [formValue, setFormValue] = useState('');
  const [formError, setFormError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  const [editEntry, setEditEntry] = useState<FileEntry | null>(null);
  const [editContent, setEditContent] = useState('');
  const [editMeta, setEditMeta] = useState<ReadResponse | null>(null);
  const [editLoading, setEditLoading] = useState(false);
  const [editSaving, setEditSaving] = useState(false);
  const [editError, setEditError] = useState<string | null>(null);

  const reload = useCallback(() => setRefreshTick((tick) => tick + 1), []);

  const navigate = useCallback((nextPath: string) => {
    setPath(nextPath);
    setQuery('');
    setSearchInput('');
    setError(null);
    setNotice(null);
    setDialog(null);
  }, []);

  // Chargement du dossier courant
  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    const qs = buildQuery({
      path,
      show_hidden: showHidden,
      sort,
      order,
      q: query || undefined,
    });
    api<Listing>(`/files${qs}`)
      .then((response) => {
        if (cancelled) return;
        setListing(response);
        setError(null);
      })
      .catch((err: unknown) => {
        if (cancelled) return;
        setListing(null);
        setError(errorMessage(err));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [path, showHidden, sort, order, query, refreshTick]);

  const currentDir = listing && !listing.virtual ? listing.path : null;
  const isVirtualRoot = Boolean(listing?.virtual);

  /* ---------------------------------------------------------------- fil d'Ariane */
  const crumbs = useMemo(() => {
    if (!listing || listing.virtual) return [] as { label: string; path: string }[];
    const root = [...listing.roots]
      .sort((a, b) => b.length - a.length)
      .find((r) => listing.path === r || listing.path.startsWith(`${r.replace(/\/+$/, '')}/`));
    if (!root) return [{ label: listing.path, path: listing.path }];
    const rest = listing.path.slice(root.length).replace(/^\/+/, '');
    const parts = rest ? rest.split('/') : [];
    const items: { label: string; path: string }[] = [{ label: root, path: root }];
    let current = root;
    for (const part of parts) {
      current = joinPath(current, part);
      items.push({ label: part, path: current });
    }
    return items;
  }, [listing]);

  /* ---------------------------------------------------------------- tri et recherche */
  const toggleSort = (key: SortKey) => {
    if (sort === key) {
      setOrder((prev) => (prev === 'asc' ? 'desc' : 'asc'));
    } else {
      setSort(key);
      setOrder(key === 'modified' ? 'desc' : 'asc');
    }
  };

  const submitSearch = (event: FormEvent) => {
    event.preventDefault();
    if (isVirtualRoot) return;
    setQuery(searchInput.trim());
  };

  const clearSearch = () => {
    setSearchInput('');
    setQuery('');
  };

  /* ---------------------------------------------------------------- upload / download */
  const handleUpload = async (file: File | null | undefined) => {
    if (!file || !currentDir) return;
    setUploading(true);
    setNotice(null);
    setError(null);
    try {
      const formData = new FormData();
      formData.append('file', file);
      await api(`/files/upload?path=${encodeURIComponent(currentDir)}`, { method: 'POST', body: formData });
      setNotice(`Fichier « ${file.name} » envoyé dans ${currentDir}.`);
      reload();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setUploading(false);
      if (fileInputRef.current) fileInputRef.current.value = '';
    }
  };

  const handleDownload = async (entry: FileEntry) => {
    setDownloadingPath(entry.path);
    setError(null);
    try {
      await downloadBlob(`/files/download${buildQuery({ path: entry.path })}`, entry.name);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setDownloadingPath(null);
    }
  };

  /* ---------------------------------------------------------------- boîte de dialogue d'action */
  const openDialog = (next: DialogState) => {
    if (!next && !dialog) return;
    setFormError(null);
    setNotice(null);
    if (!next) {
      setDialog(null);
      return;
    }
    setDialog(next);
    if (next.type === 'mkdir') {
      setFormValue('');
    } else if (next.type === 'rename') {
      setFormValue(next.entry.name);
    } else if (next.type === 'copy') {
      setFormValue(joinPath(currentDir ?? '/', `copie de ${next.entry.name}`));
    } else if (next.type === 'move') {
      setFormValue(joinPath(currentDir ?? '/', next.entry.name));
    }
  };

  const closeDialog = () => {
    if (submitting) return;
    setDialog(null);
    setFormError(null);
  };

  const submitDialog = async () => {
    if (!dialog || submitting) return;
    setFormError(null);
    const value = formValue.trim();

    if (dialog.type === 'mkdir' || dialog.type === 'rename') {
      if (!value) {
        setFormError('Le nom ne peut pas être vide.');
        return;
      }
      if (value.includes('/')) {
        setFormError('Le nom ne doit pas contenir de séparateur « / ».');
        return;
      }
    } else if ((dialog.type === 'copy' || dialog.type === 'move') && !value.startsWith('/')) {
      setFormError('La destination doit être un chemin absolu (commençant par « / »).');
      return;
    }

    setSubmitting(true);
    try {
      if (dialog.type === 'mkdir') {
        if (!currentDir) throw new Error('Impossible de créer un dossier à la racine virtuelle.');
        const target = joinPath(currentDir, value);
        await api('/files/mkdir', { method: 'POST', json: { path: target } });
        setNotice(`Dossier « ${value} » créé.`);
      } else if (dialog.type === 'rename') {
        await api('/files/rename', { method: 'POST', json: { path: dialog.entry.path, new_name: value } });
        setNotice(`« ${dialog.entry.name} » renommé en « ${value} ».`);
      } else if (dialog.type === 'copy') {
        await api('/files/copy', { method: 'POST', json: { source: dialog.entry.path, destination: value } });
        setNotice(`« ${dialog.entry.name} » copié vers ${value}.`);
      } else if (dialog.type === 'move') {
        await api('/files/move', { method: 'POST', json: { source: dialog.entry.path, destination: value } });
        setNotice(`« ${dialog.entry.name} » déplacé vers ${value}.`);
      } else if (dialog.type === 'delete') {
        const result = await api<{ ok: boolean; message?: string }>(`/files${buildQuery({ path: dialog.entry.path })}`, {
          method: 'DELETE',
        });
        setNotice(result.message || `« ${dialog.entry.name} » supprimé.`);
      }
      setDialog(null);
      reload();
    } catch (err) {
      setFormError(errorMessage(err));
    } finally {
      setSubmitting(false);
    }
  };

  /* ---------------------------------------------------------------- éditeur de texte */
  const openEditor = async (entry: FileEntry) => {
    setEditEntry(entry);
    setEditMeta(null);
    setEditContent('');
    setEditError(null);
    setEditLoading(true);
    setNotice(null);
    try {
      const response = await api<ReadResponse>(`/files/read${buildQuery({ path: entry.path })}`);
      setEditMeta(response);
      setEditContent(response.content);
    } catch (err) {
      setEditError(errorMessage(err));
    } finally {
      setEditLoading(false);
    }
  };

  const closeEditor = () => {
    if (editSaving) return;
    setEditEntry(null);
    setEditMeta(null);
    setEditContent('');
    setEditError(null);
  };

  const saveEditor = async () => {
    if (!editEntry || editSaving) return;
    setEditSaving(true);
    setEditError(null);
    try {
      await api('/files/write', { method: 'PUT', json: { path: editEntry.path, content: editContent } });
      setNotice(`Fichier « ${editEntry.name} » enregistré (copie de sécurité créée).`);
      setEditEntry(null);
      setEditMeta(null);
      reload();
    } catch (err) {
      setEditError(errorMessage(err));
    } finally {
      setEditSaving(false);
    }
  };

  /* ---------------------------------------------------------------- rendu */
  const entries = listing?.entries ?? [];
  const sortArrow = (key: SortKey) =>
    sort === key ? order === 'asc' ? <ArrowUp size={12} /> : <ArrowDown size={12} /> : null;

  return (
    <div className="space-y-5">
      <PageHeader
        title={t('nav.files')}
        subtitle="Explorateur de fichiers sécurisé : dossiers autorisés uniquement, secrets protégés."
        icon={<FolderOpen size={21} />}
        actions={
          <>
            <input
              ref={fileInputRef}
              type="file"
              className="hidden"
              onChange={(event) => void handleUpload(event.target.files?.[0])}
            />
            <Button
              variant="secondary"
              icon={<Upload size={15} />}
              loading={uploading}
              disabled={!canManage || !currentDir}
              title={!canManage ? 'Permission files.manage requise' : !currentDir ? 'Ouvrez un dossier réel' : undefined}
              onClick={() => fileInputRef.current?.click()}
            >
              {t('common.upload')}
            </Button>
            <Button
              variant="primary"
              icon={<FolderPlus size={15} />}
              disabled={!canManage || !currentDir}
              title={!canManage ? 'Permission files.manage requise' : !currentDir ? 'Ouvrez un dossier réel' : undefined}
              onClick={() => openDialog({ type: 'mkdir' })}
            >
              Nouveau dossier
            </Button>
            <Button
              variant="secondary"
              icon={<RefreshCw size={15} className={loading ? 'animate-spin' : ''} />}
              onClick={reload}
              disabled={loading}
            >
              {t('common.refresh')}
            </Button>
          </>
        }
      />

      {!canManage && (
        <Alert tone="info" title="Accès en lecture seule">
          Votre rôle permet de parcourir les fichiers et de les télécharger, mais pas de les modifier.
        </Alert>
      )}
      {error && (
        <Alert
          tone="danger"
          title="Erreur"
          action={
            <button type="button" className="btn-icon h-7 w-7" onClick={() => setError(null)} aria-label="Fermer">
              <X size={14} />
            </button>
          }
        >
          {error}
        </Alert>
      )}
      {notice && (
        <Alert
          tone="success"
          action={
            <button type="button" className="btn-icon h-7 w-7" onClick={() => setNotice(null)} aria-label="Fermer">
              <X size={14} />
            </button>
          }
        >
          {notice}
        </Alert>
      )}

      {/* Barre de navigation et d'outils */}
      <Card padded={false}>
        <div className="flex flex-col gap-3 p-3.5 sm:p-4">
          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="secondary"
              size="sm"
              icon={<ArrowUp size={14} />}
              disabled={!listing || listing.parent === null}
              onClick={() => listing?.parent !== null && listing?.parent !== undefined && navigate(listing.parent)}
              title="Dossier parent"
            >
              Parent
            </Button>
            <Button variant="ghost" size="sm" icon={<Home size={14} />} onClick={() => navigate('/')}>
              Racines
            </Button>
            <nav className="flex min-w-0 flex-1 flex-wrap items-center gap-0.5 text-xs" aria-label="Fil d'Ariane">
              <button
                type="button"
                onClick={() => navigate('/')}
                className={cn(
                  'rounded-md px-1.5 py-1 transition-colors hover:bg-surface hover:text-text',
                  isVirtualRoot ? 'font-semibold text-text' : 'text-muted',
                )}
              >
                Racines
              </button>
              {!isVirtualRoot &&
                crumbs.map((crumb, index) => {
                  const last = index === crumbs.length - 1;
                  return (
                    <span key={crumb.path} className="flex min-w-0 items-center gap-0.5">
                      <ChevronRight size={12} className="shrink-0 text-muted/70" />
                      <button
                        type="button"
                        onClick={() => navigate(crumb.path)}
                        className={cn(
                          'max-w-[220px] truncate rounded-md px-1.5 py-1 font-mono transition-colors hover:bg-surface hover:text-text',
                          last ? 'font-semibold text-text' : 'text-muted',
                        )}
                        title={crumb.path}
                      >
                        {crumb.label}
                      </button>
                    </span>
                  );
                })}
            </nav>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <form onSubmit={submitSearch} className="flex min-w-[200px] flex-1 items-center gap-1.5">
              <div className="relative min-w-0 flex-1">
                <Search size={14} className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-muted" />
                <input
                  className="input input-sm w-full pl-8 pr-8"
                  placeholder={isVirtualRoot ? 'Recherche indisponible à la racine' : 'Rechercher dans ce dossier et ses sous-dossiers…'}
                  value={searchInput}
                  disabled={isVirtualRoot}
                  onChange={(event) => setSearchInput(event.target.value)}
                  aria-label="Rechercher un fichier"
                />
                {(searchInput || query) && !isVirtualRoot && (
                  <button
                    type="button"
                    onClick={clearSearch}
                    className="absolute right-1.5 top-1/2 -translate-y-1/2 rounded-md p-1 text-muted hover:text-text"
                    aria-label="Effacer la recherche"
                  >
                    <X size={13} />
                  </button>
                )}
              </div>
              <Button type="submit" size="sm" variant="secondary" icon={<Search size={13} />} disabled={isVirtualRoot}>
                {t('common.search')}
              </Button>
            </form>

            <div className="flex flex-wrap items-center gap-1.5">
              <select
                className="input input-sm w-auto"
                value={sort}
                onChange={(event) => setSort(event.target.value as SortKey)}
                aria-label="Trier par"
              >
                <option value="name">Nom</option>
                <option value="modified">Date de modification</option>
                <option value="size">Taille</option>
                <option value="type">Type</option>
              </select>
              <Button
                size="sm"
                variant="ghost"
                icon={order === 'asc' ? <ArrowUp size={13} /> : <ArrowDown size={13} />}
                onClick={() => setOrder((prev) => (prev === 'asc' ? 'desc' : 'asc'))}
                title={order === 'asc' ? 'Ordre croissant' : 'Ordre décroissant'}
              >
                {order === 'asc' ? 'Croissant' : 'Décroissant'}
              </Button>
              <Button
                size="sm"
                variant={showHidden ? 'primary' : 'ghost'}
                icon={showHidden ? <Eye size={13} /> : <EyeOff size={13} />}
                onClick={() => setShowHidden((prev) => !prev)}
                title="Afficher ou masquer les fichiers cachés (les fichiers sensibles restent protégés)"
              >
                Cachés
              </Button>
            </div>
          </div>
        </div>
      </Card>

      {/* Liste */}
      <Card padded={false}>
        {loading && !listing ? (
          <div className="flex items-center justify-center gap-2 py-16 text-sm text-muted">
            <Spinner /> {t('common.loading')}
          </div>
        ) : !listing ? (
          <div className="flex flex-col items-center gap-3 py-12 text-center">
            <EmptyState
              compact
              icon={<FolderOpen size={20} />}
              title="Dossier inaccessible"
              description="Le dossier demandé est introuvable ou hors des racines autorisées."
            />
            <div className="flex gap-2">
              <Button variant="secondary" icon={<RefreshCw size={14} />} onClick={reload}>
                {t('common.retry')}
              </Button>
              <Button variant="primary" icon={<Home size={14} />} onClick={() => navigate('/')}>
                Racines
              </Button>
            </div>
          </div>
        ) : entries.length === 0 ? (
          <EmptyState
            icon={query ? <Search size={20} /> : <FolderOpen size={20} />}
            title={query ? 'Aucun résultat' : 'Dossier vide'}
            description={
              query
                ? `Aucun fichier ne correspond à « ${query} » dans ce dossier.`
                : 'Ce dossier ne contient aucun élément visible.'
            }
            action={
              query ? (
                <Button size="sm" variant="secondary" onClick={clearSearch}>
                  Effacer la recherche
                </Button>
              ) : undefined
            }
          />
        ) : (
          <div className={cn('transition-opacity', loading && 'pointer-events-none opacity-60')}>
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-4 py-2.5 text-xs text-muted">
              <span>
                {entries.length} élément{entries.length > 1 ? 's' : ''}
                {listing.search && (
                  <>
                    {' '}
                    · recherche « <span className="font-medium text-text">{listing.search}</span> »
                  </>
                )}
              </span>
              {listing.virtual && <span>Racines autorisées : {listing.roots.length}</span>}
            </div>
            <div className="overflow-x-auto">
              <table className="table-pro min-w-[760px]">
                <thead>
                  <tr>
                    <th>
                      <button type="button" className="inline-flex items-center gap-1 uppercase tracking-wider hover:text-text" onClick={() => toggleSort('name')}>
                        {t('common.name')} {sortArrow('name')}
                      </button>
                    </th>
                    <th>
                      <button type="button" className="inline-flex items-center gap-1 uppercase tracking-wider hover:text-text" onClick={() => toggleSort('size')}>
                        {t('common.size')} {sortArrow('size')}
                      </button>
                    </th>
                    <th>
                      <button type="button" className="inline-flex items-center gap-1 uppercase tracking-wider hover:text-text" onClick={() => toggleSort('modified')}>
                        {t('common.date')} {sortArrow('modified')}
                      </button>
                    </th>
                    <th>Permissions</th>
                    <th className="text-right">{t('common.actions')}</th>
                  </tr>
                </thead>
                <tbody>
                  {entries.map((entry) => {
                    const isRootItem = isVirtualRoot;
                    const entryIcon = entry.is_dir ? (
                      <Folder size={17} className="shrink-0 text-primary" />
                    ) : entry.is_symlink ? (
                      <Link2 size={16} className="shrink-0 text-warning" />
                    ) : (
                      <FileText size={16} className="shrink-0 text-muted" />
                    );
                    return (
                      <tr key={entry.path} className={entry.is_hidden ? 'opacity-80' : undefined}>
                        <td className="max-w-[360px]">
                          {entry.is_dir ? (
                            <button
                              type="button"
                              onClick={() => navigate(isRootItem ? entry.path : entry.path)}
                              className="group flex min-w-0 max-w-full items-center gap-2.5 text-left"
                              title={`Ouvrir ${entry.path}`}
                            >
                              {isRootItem ? <HardDrive size={17} className="shrink-0 text-primary" /> : entryIcon}
                              <span className={cn('truncate font-medium text-text group-hover:text-primary', isRootItem && 'font-mono text-[13px]')}>
                                {entry.name}
                              </span>
                            </button>
                          ) : (
                            <div className="flex min-w-0 items-center gap-2.5">
                              {entryIcon}
                              <span className="truncate text-text">{entry.name}</span>
                            </div>
                          )}
                          <div className="mt-0.5 flex flex-wrap items-center gap-1.5 pl-[26px]">
                            {entry.is_symlink && (
                              <span className="truncate font-mono text-[10px] text-muted" title={entry.link_target ?? undefined}>
                                → {entry.link_target ?? 'lien symbolique'}
                              </span>
                            )}
                            {entry.is_hidden && <Badge tone="muted">Caché</Badge>}
                            {isRootItem && <Badge tone="info">Racine autorisée</Badge>}
                          </div>
                        </td>
                        <td className="whitespace-nowrap font-mono text-xs text-muted">
                          {entry.is_dir ? '—' : formatBytes(entry.size)}
                        </td>
                        <td className="whitespace-nowrap text-xs text-muted" title={formatDate(entry.modified)}>
                          {formatDate(entry.modified)}
                        </td>
                        <td className="whitespace-nowrap">
                          {isRootItem ? (
                            <span className="text-xs text-muted">—</span>
                          ) : (
                            <>
                              <span className="block font-mono text-[11px] text-text">{entry.permissions}</span>
                              <span className="block text-[11px] text-muted">
                                {entry.owner}:{entry.group}
                              </span>
                            </>
                          )}
                        </td>
                        <td>
                          <div className="flex flex-wrap items-center justify-end gap-0.5">
                            {!entry.is_dir && (
                              <button
                                type="button"
                                className="btn-icon h-8 w-8"
                                title={t('common.download')}
                                aria-label={`Télécharger ${entry.name}`}
                                disabled={downloadingPath === entry.path}
                                onClick={() => void handleDownload(entry)}
                              >
                                {downloadingPath === entry.path ? <Spinner size={14} /> : <Download size={15} />}
                              </button>
                            )}
                            {canManage && !isRootItem && !entry.is_dir && entry.type !== 'other' && (
                              <button
                                type="button"
                                className="btn-icon h-8 w-8"
                                title={t('common.edit')}
                                aria-label={`Modifier ${entry.name}`}
                                onClick={() => void openEditor(entry)}
                              >
                                <Pencil size={14} />
                              </button>
                            )}
                            {canManage && !isRootItem && (
                              <>
                                <button
                                  type="button"
                                  className="btn-icon h-8 w-8"
                                  title={t('common.copy')}
                                  aria-label={`Copier ${entry.name}`}
                                  onClick={() => openDialog({ type: 'copy', entry })}
                                >
                                  <Copy size={14} />
                                </button>
                                <button
                                  type="button"
                                  className="btn-icon h-8 w-8"
                                  title="Déplacer"
                                  aria-label={`Déplacer ${entry.name}`}
                                  onClick={() => openDialog({ type: 'move', entry })}
                                >
                                  <Move size={14} />
                                </button>
                                <button
                                  type="button"
                                  className="btn-icon h-8 w-8"
                                  title="Renommer"
                                  aria-label={`Renommer ${entry.name}`}
                                  onClick={() => openDialog({ type: 'rename', entry })}
                                >
                                  <Pencil size={14} />
                                </button>
                                <button
                                  type="button"
                                  className="btn-icon h-8 w-8 hover:text-danger"
                                  title={t('common.delete')}
                                  aria-label={`Supprimer ${entry.name}`}
                                  onClick={() => openDialog({ type: 'delete', entry })}
                                >
                                  <Trash2 size={14} />
                                </button>
                              </>
                            )}
                          </div>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          </div>
        )}
      </Card>

      {/* Modales d'action */}
      <Modal
        open={dialog !== null && dialog.type !== 'delete'}
        onClose={closeDialog}
        title={
          dialog?.type === 'mkdir'
            ? 'Nouveau dossier'
            : dialog?.type === 'rename'
              ? 'Renommer'
              : dialog?.type === 'copy'
                ? 'Copier'
                : dialog?.type === 'move'
                  ? 'Déplacer'
                  : ''
        }
        icon={
          dialog?.type === 'mkdir' ? (
            <FolderPlus size={17} />
          ) : dialog?.type === 'rename' ? (
            <Pencil size={16} />
          ) : dialog?.type === 'copy' ? (
            <Copy size={16} />
          ) : (
            <Move size={16} />
          )
        }
        footer={
          <>
            <Button variant="secondary" onClick={closeDialog} disabled={submitting}>
              {t('common.cancel')}
            </Button>
            <Button variant="primary" onClick={() => void submitDialog()} loading={submitting}>
              {dialog?.type === 'delete' ? t('common.delete') : t('common.confirm')}
            </Button>
          </>
        }
      >
        {dialog?.type === 'mkdir' && (
          <div className="space-y-3">
            <p className="text-sm text-muted">
              Dossier parent : <span className="break-all font-mono text-xs text-text">{currentDir}</span>
            </p>
            <Input
              id="files-mkdir-name"
              label="Nom du dossier"
              value={formValue}
              onChange={(event) => setFormValue(event.target.value)}
              autoFocus
              placeholder="nouveau-dossier"
              error={formError}
              onKeyDown={(event) => {
                if (event.key === 'Enter') void submitDialog();
              }}
            />
          </div>
        )}
        {dialog?.type === 'rename' && (
          <div className="space-y-3">
            <p className="break-all text-sm text-muted">
              Élément : <span className="font-mono text-xs text-text">{dialog.entry.path}</span>
            </p>
            <Input
              id="files-rename-name"
              label="Nouveau nom"
              value={formValue}
              onChange={(event) => setFormValue(event.target.value)}
              autoFocus
              error={formError}
              onKeyDown={(event) => {
                if (event.key === 'Enter') void submitDialog();
              }}
            />
          </div>
        )}
        {(dialog?.type === 'copy' || dialog?.type === 'move') && (
          <div className="space-y-3">
            <p className="break-all text-sm text-muted">
              Source : <span className="font-mono text-xs text-text">{dialog.entry.path}</span>
            </p>
            <Input
              id="files-destination"
              label="Chemin absolu de destination (dossier + nom)"
              value={formValue}
              onChange={(event) => setFormValue(event.target.value)}
              autoFocus
              hint="La destination ne doit pas déjà exister et doit rester dans un dossier autorisé."
              error={formError}
              onKeyDown={(event) => {
                if (event.key === 'Enter') void submitDialog();
              }}
            />
          </div>
        )}
      </Modal>

      <ConfirmDialog
        open={dialog?.type === 'delete'}
        title="Supprimer cet élément ?"
        tone="danger"
        confirmLabel={t('common.delete')}
        loading={submitting}
        onCancel={closeDialog}
        onConfirm={() => void submitDialog()}
        message={
          dialog?.type === 'delete' ? (
            <>
              <p>
                <span className="font-semibold text-text">{dialog.entry.name}</span> sera supprimé
                {dialog.entry.is_dir ? ' avec tout son contenu' : ''}. Cette action est irréversible.
              </p>
              <p className="mt-2 break-all font-mono text-xs text-muted">{dialog.entry.path}</p>
              <p className="mt-2 text-xs text-muted">
                Une copie de sécurité automatique est créée avant la suppression.
              </p>
            </>
          ) : null
        }
      >
        {formError && <Alert tone="danger">{formError}</Alert>}
      </ConfirmDialog>

      {/* Éditeur de fichier texte */}
      <Modal
        open={editEntry !== null}
        onClose={closeEditor}
        title={editEntry ? `Modifier · ${editEntry.name}` : ''}
        subtitle={editMeta ? `${formatBytes(editMeta.size)} · ${formatDate(editMeta.modified)} · ${editMeta.permissions}` : editEntry?.path}
        icon={<FileText size={17} />}
        size="xl"
        footer={
          <>
            <Button variant="secondary" onClick={closeEditor} disabled={editSaving}>
              {t('common.cancel')}
            </Button>
            <Button
              variant="primary"
              onClick={() => void saveEditor()}
              loading={editSaving}
              disabled={editLoading || !editMeta}
            >
              {t('common.save')}
            </Button>
          </>
        }
      >
        {editLoading ? (
          <div className="flex items-center justify-center gap-2 py-16 text-sm text-muted">
            <Spinner /> {t('common.loading')}
          </div>
        ) : !editMeta ? (
          <Alert tone="danger" title="Impossible d'ouvrir ce fichier">
            {editError ?? 'Ce fichier ne peut pas être édité (binaire, trop volumineux ou accès refusé).'}
            {editEntry && (
              <div className="mt-3">
                <Button size="sm" variant="secondary" onClick={() => void openEditor(editEntry)}>
                  {t('common.retry')}
                </Button>
              </div>
            )}
          </Alert>
        ) : (
          <div className="space-y-2">
            <p className="text-xs text-muted">
              Les modifications sont enregistrées de façon atomique. Une copie de sécurité est créée avant l'écriture.
            </p>
            <textarea
              className="input h-[55vh] min-h-[260px] w-full resize-y whitespace-pre font-mono text-[13px] leading-relaxed"
              value={editContent}
              onChange={(event) => setEditContent(event.target.value)}
              spellCheck={false}
              aria-label="Contenu du fichier"
            />
            {editError && <Alert tone="danger">{editError}</Alert>}
          </div>
        )}
      </Modal>
    </div>
  );
}
