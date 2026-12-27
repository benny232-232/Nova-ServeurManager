import { useCallback, useEffect, useState, type FormEvent } from 'react';
import {
  Archive,
  Download,
  HardDrive,
  Info,
  Plus,
  RefreshCw,
  RotateCcw,
  Trash2,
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
  PageHeader,
  Spinner,
  cn,
} from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import { api, downloadBlob } from '../services/api';
import { errorMessage, formatBytes, formatDate } from '../services/format';

interface BackupRecord {
  id: string;
  name: string;
  kind: string;
  kind_label: string;
  filename: string;
  size_bytes: number;
  sha256: string;
  created_at: string;
  created_by: string | null;
  notes: string;
  meta: Record<string, unknown>;
}

interface KindOption {
  kind: string;
  label: string;
}

interface RestoreResult {
  restored: boolean;
  backup_id: string;
  safety_backup_id: string | null;
  service_restarted: boolean;
  message: string;
}

const KIND_DESCRIPTIONS: Record<string, string> = {
  minecraft_world:
    'Monde Minecraft complet. Si le serveur tourne, NOVA suspend l’écriture (RCON save-off / save-all) pour un instantané cohérent.',
  minecraft_config:
    'Configuration du serveur : server.properties (mot de passe RCON préservé), eula.txt, user_jvm_args.txt, config/ et defaultconfigs/.',
  minecraft_mods: 'Dossier mods/ du serveur Minecraft Celestech.',
  discord_bot: 'Code et fichiers du bot Discord. Les secrets (.env, jetons) sont strictement exclus de l’archive.',
  nova_config: 'Configuration de NOVA (/etc/nova) et copie cohérente de la base SQLite.',
  custom: 'Fichiers ou dossiers sélectionnés dans les racines autorisées (un chemin absolu par ligne).',
};

const RESTORE_DESCRIPTIONS: Record<string, string> = {
  minecraft_world:
    'Le monde Minecraft actuel sera remplacé par celui de la sauvegarde. Si le serveur tourne, il sera arrêté puis redémarré automatiquement.',
  minecraft_config:
    'Les fichiers de configuration Minecraft actuels seront remplacés par ceux de la sauvegarde. Un redémarrage de Minecraft est recommandé pour appliquer les changements.',
  minecraft_mods:
    'Le dossier mods/ actuel sera remplacé par celui de la sauvegarde. Redémarrez Minecraft pour appliquer les mods restaurés.',
  discord_bot:
    'Les fichiers du bot Discord seront remplacés par ceux de la sauvegarde. Le fichier .env et les secrets ne sont jamais touchés.',
  nova_config:
    'La configuration /etc/nova sera restaurée. La base de données en ligne n’est pas écrasée à chaud (elle reste disponible dans l’archive pour une restauration hors ligne).',
  custom: 'Les fichiers sélectionnés seront restaurés à leur emplacement d’origine.',
};

const FALLBACK_KINDS: KindOption[] = [
  { kind: 'minecraft_world', label: 'Monde Minecraft' },
  { kind: 'minecraft_config', label: 'Configuration Minecraft' },
  { kind: 'minecraft_mods', label: 'Mods Minecraft' },
  { kind: 'discord_bot', label: 'Bot Discord (sans secrets)' },
  { kind: 'nova_config', label: 'Configuration NOVA' },
  { kind: 'custom', label: 'Fichiers sélectionnés' },
];

type DialogState = { type: 'restore' | 'delete'; backup: BackupRecord } | null;

export default function BackupsPage() {
  const { hasPerm } = useAuth();
  const canManage = hasPerm('backups.manage');
  const t = useT();

  const [backups, setBackups] = useState<BackupRecord[]>([]);
  const [kinds, setKinds] = useState<KindOption[]>(FALLBACK_KINDS);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const [kind, setKind] = useState('minecraft_world');
  const [name, setName] = useState('');
  const [notes, setNotes] = useState('');
  const [pathsText, setPathsText] = useState('');
  const [creating, setCreating] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);

  const [downloadingId, setDownloadingId] = useState<string | null>(null);
  const [dialog, setDialog] = useState<DialogState>(null);
  const [submitting, setSubmitting] = useState(false);
  const [dialogError, setDialogError] = useState<string | null>(null);

  const load = useCallback(async (silent = false) => {
    if (!silent) setLoading(true);
    try {
      const response = await api<{ backups: BackupRecord[]; kinds?: KindOption[] }>('/backups');
      setBackups(response.backups ?? []);
      if (response.kinds && response.kinds.length > 0) setKinds(response.kinds);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      if (!silent) setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const selectedKind = kinds.find((item) => item.kind === kind);
  const selectedDescription = KIND_DESCRIPTIONS[kind] ?? '';

  const handleCreate = async (event: FormEvent) => {
    event.preventDefault();
    if (!canManage || creating) return;
    setFormError(null);
    setNotice(null);
    const paths = pathsText
      .split('\n')
      .map((line) => line.trim())
      .filter(Boolean);
    if (kind === 'custom' && paths.length === 0) {
      setFormError('Indiquez au moins un chemin absolu (un par ligne) pour une sauvegarde personnalisée.');
      return;
    }
    setCreating(true);
    try {
      const record = await api<BackupRecord>('/backups', {
        method: 'POST',
        json: {
          kind,
          name: name.trim() || undefined,
          notes: notes.trim(),
          paths: kind === 'custom' ? paths : undefined,
        },
      });
      setNotice(`Sauvegarde « ${record.name} » créée (${formatBytes(record.size_bytes)}).`);
      setName('');
      setNotes('');
      setPathsText('');
      await load(true);
    } catch (err) {
      setFormError(errorMessage(err));
    } finally {
      setCreating(false);
    }
  };

  const openDialog = (next: DialogState) => {
    setDialogError(null);
    setNotice(null);
    setDialog(next);
  };

  const closeDialog = () => {
    if (submitting) return;
    setDialog(null);
    setDialogError(null);
  };

  const confirmDialog = async () => {
    if (!dialog || submitting) return;
    setSubmitting(true);
    setDialogError(null);
    try {
      if (dialog.type === 'restore') {
        const result = await api<RestoreResult>(`/backups/${dialog.backup.id}/restore`, {
          method: 'POST',
          json: { confirm: true },
        });
        const safety = result.safety_backup_id
          ? ` Sauvegarde de sécurité de l’état précédent : ${result.safety_backup_id.slice(0, 8)}…`
          : '';
        setNotice(`${result.message}${safety}`);
      } else {
        await api(`/backups/${dialog.backup.id}`, { method: 'DELETE' });
        setNotice(`Sauvegarde « ${dialog.backup.name} » supprimée.`);
      }
      setDialog(null);
      await load(true);
    } catch (err) {
      setDialogError(errorMessage(err));
    } finally {
      setSubmitting(false);
    }
  };

  const handleDownload = async (backup: BackupRecord) => {
    setDownloadingId(backup.id);
    setError(null);
    try {
      await downloadBlob(`/backups/${backup.id}/download`, backup.filename);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setDownloadingId(null);
    }
  };

  const restoreTarget = dialog?.type === 'restore' ? dialog.backup : null;
  const deleteTarget = dialog?.type === 'delete' ? dialog.backup : null;

  return (
    <div className="space-y-5">
      <PageHeader
        title={t('nav.backups')}
        subtitle="Créez, restaurez et téléchargez des archives vérifiées par empreinte SHA-256."
        icon={<Archive size={21} />}
        actions={
          <Button
            variant="secondary"
            icon={<RefreshCw size={15} className={loading ? 'animate-spin' : ''} />}
            onClick={() => void load()}
            disabled={loading}
          >
            Actualiser
          </Button>
        }
      />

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
          title="Opération terminée"
          action={
            <button type="button" className="btn-icon h-7 w-7" onClick={() => setNotice(null)} aria-label="Fermer">
              <X size={14} />
            </button>
          }
        >
          {notice}
        </Alert>
      )}

      <div className="grid gap-4 xl:grid-cols-3">
        {/* Création */}
        <Card
          title="Nouvelle sauvegarde"
          icon={<Plus size={16} />}
          subtitle="Archive tar.gz stockée sur le serveur"
          className="h-fit"
        >
          {!canManage ? (
            <Alert tone="info" title="Lecture seule">
              Votre rôle permet de consulter les sauvegardes, mais pas d’en créer, d’en restaurer ni d’en supprimer.
            </Alert>
          ) : (
            <form onSubmit={handleCreate} className="space-y-3.5">
              <div>
                <label className="label" htmlFor="backup-kind">
                  Type de sauvegarde
                </label>
                <select
                  id="backup-kind"
                  className="input"
                  value={kind}
                  onChange={(event) => {
                    setKind(event.target.value);
                    setFormError(null);
                  }}
                >
                  {(kinds.length ? kinds : FALLBACK_KINDS).map((option) => (
                    <option key={option.kind} value={option.kind}>
                      {option.label}
                    </option>
                  ))}
                </select>
                <p className="mt-2 rounded-lg border border-border/70 bg-surface/60 px-3 py-2 text-xs leading-relaxed text-muted">
                  {selectedDescription}
                </p>
              </div>

              <Input
                id="backup-name"
                label="Nom (facultatif)"
                value={name}
                maxLength={80}
                placeholder={selectedKind ? `${selectedKind.label} — ${new Date().toLocaleDateString('fr-FR')}` : 'Nom de la sauvegarde'}
                onChange={(event) => setName(event.target.value)}
              />

              <Input
                id="backup-notes"
                label="Notes (facultatif)"
                value={notes}
                maxLength={500}
                placeholder="Ex. : avant ajout de mods"
                onChange={(event) => setNotes(event.target.value)}
              />

              {kind === 'custom' && (
                <div>
                  <label className="label" htmlFor="backup-paths">
                    Chemins à sauvegarder (un par ligne)
                  </label>
                  <textarea
                    id="backup-paths"
                    className="input min-h-[94px] resize-y font-mono text-xs leading-relaxed"
                    value={pathsText}
                    onChange={(event) => setPathsText(event.target.value)}
                    placeholder={'/srv/mon-dossier\n/home/nova-admin/minecraft/celestech/config'}
                    spellCheck={false}
                  />
                  <p className="mt-1.5 text-xs text-muted">
                    Chemins absolus situés dans les dossiers autorisés. Les fichiers sensibles (.env, clés privées) sont refusés.
                  </p>
                </div>
              )}

              {formError && <Alert tone="danger">{formError}</Alert>}

              <Button type="submit" variant="primary" icon={<Archive size={15} />} loading={creating} className="w-full">
                Créer la sauvegarde
              </Button>
              <p className="flex items-start gap-1.5 text-[11px] leading-relaxed text-muted">
                <Info size={13} className="mt-0.5 shrink-0" />
                La progression et la fin de l’opération sont signalées dans le centre de notifications.
              </p>
            </form>
          )}
        </Card>

        {/* Historique */}
        <Card
          title="Historique des sauvegardes"
          icon={<HardDrive size={16} />}
          subtitle={`${backups.length} sauvegarde${backups.length > 1 ? 's' : ''} disponible${backups.length > 1 ? 's' : ''}`}
          className="xl:col-span-2"
          padded={false}
        >
          {loading && backups.length === 0 ? (
            <div className="flex items-center justify-center gap-2 py-16 text-sm text-muted">
              <Spinner /> Chargement des sauvegardes…
            </div>
          ) : backups.length === 0 ? (
            <EmptyState
              icon={<Archive size={22} />}
              title="Aucune sauvegarde"
              description="Créez une première sauvegarde du monde Minecraft, de la configuration ou du bot Discord pour protéger vos données."
            />
          ) : (
            <ul className={cn('divide-y divide-border/60 transition-opacity', loading && 'opacity-60')}>
              {backups.map((backup) => {
                const meta = backup.meta || {};
                const fileCount = typeof meta.file_count === 'number' ? meta.file_count : null;
                return (
                  <li key={backup.id} className="flex flex-col gap-3 p-4 lg:flex-row lg:items-start lg:justify-between">
                    <div className="flex min-w-0 items-start gap-3">
                      <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl border border-primary/25 bg-primary/10 text-primary">
                        <Archive size={18} />
                      </span>
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <h3 className="break-words text-sm font-semibold text-text">{backup.name}</h3>
                          <Badge tone="primary">{backup.kind_label}</Badge>
                          {meta.quiesced === true && (
                            <Badge tone="success" dot>
                              Cohérent (RCON)
                            </Badge>
                          )}
                          {meta.consistent === false && <Badge tone="warning">Non cohérent</Badge>}
                          {fileCount !== null && <Badge tone="muted">{fileCount} élément(s)</Badge>}
                        </div>
                        <p className="mt-1.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted">
                          <span className="font-mono text-text">{formatBytes(backup.size_bytes)}</span>
                          <span>·</span>
                          <span title={backup.created_at}>{formatDate(backup.created_at)}</span>
                          <span>·</span>
                          <span>par {backup.created_by || '—'}</span>
                        </p>
                        {backup.notes && <p className="mt-1.5 break-words text-xs text-muted">{backup.notes}</p>}
                        <p className="mt-1 break-all font-mono text-[10px] text-muted/80" title={`SHA-256 : ${backup.sha256}`}>
                          SHA-256 {backup.sha256.slice(0, 20)}… · {backup.filename}
                        </p>
                      </div>
                    </div>

                    {canManage && (
                      <div className="flex shrink-0 flex-wrap items-center gap-1.5 lg:justify-end">
                        <Button
                          size="sm"
                          variant="warning"
                          icon={<RotateCcw size={13} />}
                          onClick={() => openDialog({ type: 'restore', backup })}
                        >
                          Restaurer
                        </Button>
                        <Button
                          size="sm"
                          variant="secondary"
                          icon={<Download size={13} />}
                          loading={downloadingId === backup.id}
                          onClick={() => void handleDownload(backup)}
                        >
                          Télécharger
                        </Button>
                        <Button
                          size="sm"
                          variant="ghost"
                          icon={<Trash2 size={13} />}
                          className="text-danger hover:bg-danger/10 hover:text-danger"
                          onClick={() => openDialog({ type: 'delete', backup })}
                        >
                          Supprimer
                        </Button>
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
        </Card>
      </div>

      <Alert tone="info" title="Bon à savoir">
        Une sauvegarde de sécurité de l’état actuel est créée automatiquement avant chaque restauration. Les archives du
        bot Discord n’incluent jamais le fichier <span className="font-mono">.env</span> ni les jetons.
        {!canManage && ' Le téléchargement et la restauration sont réservés aux opérateurs et administrateurs.'}
      </Alert>

      {/* Confirmation de restauration */}
      <ConfirmDialog
        open={dialog?.type === 'restore'}
        title="Restaurer cette sauvegarde ?"
        tone="danger"
        confirmLabel="Restaurer"
        loading={submitting}
        onCancel={closeDialog}
        onConfirm={() => void confirmDialog()}
        message={
          restoreTarget ? (
            <div className="space-y-3">
              <div className="rounded-xl border border-border/70 bg-surface/60 p-3 text-xs">
                <p className="font-semibold text-text">{restoreTarget.name}</p>
                <p className="mt-0.5 text-muted">
                  {restoreTarget.kind_label} · {formatBytes(restoreTarget.size_bytes)} · {formatDate(restoreTarget.created_at)}
                </p>
              </div>
              <p>{RESTORE_DESCRIPTIONS[restoreTarget.kind] ?? 'Les fichiers de la sauvegarde seront restaurés.'}</p>
              <Alert tone="warning" title="Sauvegarde de sécurité automatique">
                L’état actuel est sauvegardé avant toute écriture. L’empreinte SHA-256 de l’archive est vérifiée avant
                restauration.
              </Alert>
              {dialogError && <Alert tone="danger">{dialogError}</Alert>}
            </div>
          ) : null
        }
      />

      {/* Confirmation de suppression */}
      <ConfirmDialog
        open={dialog?.type === 'delete'}
        title="Supprimer cette sauvegarde ?"
        tone="danger"
        confirmLabel="Supprimer définitivement"
        loading={submitting}
        onCancel={closeDialog}
        onConfirm={() => void confirmDialog()}
        message={
          deleteTarget ? (
            <div className="space-y-3">
              <p>
                La sauvegarde <span className="font-semibold text-text">« {deleteTarget.name} »</span> (
                {formatBytes(deleteTarget.size_bytes)}, {formatDate(deleteTarget.created_at)}) sera supprimée
                définitivement, ainsi que son fichier archive sur le disque.
              </p>
              {dialogError && <Alert tone="danger">{dialogError}</Alert>}
            </div>
          ) : null
        }
      />
    </div>
  );
}
