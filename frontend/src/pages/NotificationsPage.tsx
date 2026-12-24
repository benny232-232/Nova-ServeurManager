import { useCallback, useEffect, useMemo, useState, type ComponentType } from 'react';
import {
  AlertTriangle,
  Archive,
  Bell,
  Bot,
  Check,
  CheckCheck,
  Gamepad2,
  RadioTower,
  RefreshCw,
  Server,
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
  PageHeader,
  Spinner,
  Tabs,
  cn,
  type BadgeTone,
} from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useEvents } from '../hooks/useEvents';
import { useT } from '../hooks/useI18n';
import { api } from '../services/api';
import { errorMessage, formatDate, timeAgo } from '../services/format';
import type { NotificationItem } from '../services/types';

const SEVERITY_STYLES: Record<string, { tone: BadgeTone; box: string; label: string }> = {
  success: { tone: 'success', box: 'bg-success/15 text-success', label: 'Succès' },
  warning: { tone: 'warning', box: 'bg-warning/15 text-warning', label: 'Avertissement' },
  critical: { tone: 'danger', box: 'bg-danger/15 text-danger', label: 'Critique' },
  info: { tone: 'info', box: 'bg-primary/15 text-primary', label: 'Information' },
};

function severityStyle(severity: string) {
  return SEVERITY_STYLES[severity] ?? SEVERITY_STYLES.info;
}

function iconForKind(kind: string): ComponentType<{ size?: number | string; className?: string }> {
  if (kind.startsWith('minecraft')) return Gamepad2;
  if (kind.startsWith('discord')) return Bot;
  if (kind.startsWith('playit')) return RadioTower;
  if (kind.startsWith('backup')) return Archive;
  if (kind.startsWith('update')) return RefreshCw;
  if (kind.startsWith('service')) return Server;
  if (kind.startsWith('ram') || kind.startsWith('disk') || kind.startsWith('system') || kind.startsWith('cpu')) {
    return AlertTriangle;
  }
  return Bell;
}

type Filter = 'all' | 'unread';

export default function NotificationsPage() {
  const t = useT();
  const { hasPerm } = useAuth();
  const canManage = hasPerm('notifications.manage');
  const {
    notifications: liveNotifications,
    refreshNotifications,
    markRead,
    markAllRead,
    removeNotification,
    clearNotifications,
  } = useEvents();

  const [fullList, setFullList] = useState<NotificationItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [filter, setFilter] = useState<Filter>('all');
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<number | null>(null);
  const [markingAll, setMarkingAll] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState<NotificationItem | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);
  const [clearing, setClearing] = useState(false);

  const fetchAll = useCallback(async (silent = false) => {
    if (!silent) setLoading(true);
    try {
      const response = await api<{ notifications: NotificationItem[]; unread_count: number }>(
        '/notifications?limit=200',
      );
      setFullList(response.notifications);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      if (!silent) setLoading(false);
    }
  }, []);

  useEffect(() => {
    void fetchAll();
  }, [fetchAll]);

  // Fusion : historique complet (200) + flux temps réel du contexte, sans doublons.
  const merged = useMemo(() => {
    const map = new Map<number, NotificationItem>();
    for (const item of fullList) map.set(item.id, item);
    for (const item of liveNotifications) map.set(item.id, item);
    return Array.from(map.values()).sort((a, b) => {
      const diff = new Date(b.created_at).getTime() - new Date(a.created_at).getTime();
      return diff !== 0 ? diff : b.id - a.id;
    });
  }, [fullList, liveNotifications]);

  const unreadTotal = useMemo(() => merged.filter((item) => !item.read).length, [merged]);
  const visible = useMemo(
    () => (filter === 'unread' ? merged.filter((item) => !item.read) : merged),
    [merged, filter],
  );

  const refreshAll = async () => {
    setRefreshing(true);
    try {
      await Promise.all([fetchAll(true), refreshNotifications()]);
    } finally {
      setRefreshing(false);
    }
  };

  const handleMarkRead = async (item: NotificationItem) => {
    if (item.read || busyId !== null) return;
    setBusyId(item.id);
    setError(null);
    try {
      if (liveNotifications.some((n) => n.id === item.id)) {
        await markRead(item.id);
      } else {
        await api(`/notifications/${item.id}/read`, { method: 'POST' });
        await refreshNotifications();
      }
      setFullList((prev) =>
        prev.map((n) => (n.id === item.id ? { ...n, read: true, read_at: new Date().toISOString() } : n)),
      );
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyId(null);
    }
  };

  const handleMarkAllRead = async () => {
    if (markingAll || unreadTotal === 0) return;
    setMarkingAll(true);
    setError(null);
    try {
      await markAllRead();
      setFullList((prev) => prev.map((n) => ({ ...n, read: true, read_at: n.read_at ?? new Date().toISOString() })));
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setMarkingAll(false);
    }
  };

  const handleDeleteConfirm = async () => {
    if (!confirmDelete || busyId !== null) return;
    const target = confirmDelete;
    setBusyId(target.id);
    setError(null);
    try {
      if (liveNotifications.some((n) => n.id === target.id)) {
        await removeNotification(target.id);
      } else {
        await api(`/notifications/${target.id}`, { method: 'DELETE' });
        await refreshNotifications();
      }
      setFullList((prev) => prev.filter((n) => n.id !== target.id));
      setConfirmDelete(null);
    } catch (err) {
      setError(errorMessage(err));
      setConfirmDelete(null);
    } finally {
      setBusyId(null);
    }
  };

  const handleClearConfirm = async () => {
    if (clearing) return;
    setClearing(true);
    setError(null);
    try {
      await clearNotifications();
      setFullList([]);
      setConfirmClear(false);
    } catch (err) {
      setError(errorMessage(err));
      setConfirmClear(false);
    } finally {
      setClearing(false);
    }
  };

  const tabs = [
    { id: 'all', label: 'Toutes', count: merged.length, icon: <Bell size={14} /> },
    { id: 'unread', label: 'Non lues', count: unreadTotal, icon: <CheckCheck size={14} /> },
  ];

  return (
    <div className="space-y-5">
      <PageHeader
        title={t('notif.title')}
        subtitle="Événements des services, ressources, sauvegardes et mises à jour — conservés sur le serveur."
        icon={<Bell size={21} />}
        badge={
          unreadTotal > 0 ? (
            <Badge tone="primary" dot pulse>
              {unreadTotal} non lue{unreadTotal > 1 ? 's' : ''}
            </Badge>
          ) : (
            <Badge tone="success" dot>
              Tout est lu
            </Badge>
          )
        }
        actions={
          <>
            <Button
              variant="secondary"
              icon={<RefreshCw size={15} className={refreshing ? 'animate-spin' : ''} />}
              onClick={() => void refreshAll()}
              disabled={refreshing}
            >
              {t('common.refresh')}
            </Button>
            <Button
              variant="secondary"
              icon={<CheckCheck size={15} />}
              onClick={() => void handleMarkAllRead()}
              loading={markingAll}
              disabled={unreadTotal === 0 || markingAll}
            >
              Tout marquer comme lu
            </Button>
            {canManage && (
              <Button
                variant="ghost"
                icon={<Trash2 size={15} />}
                className="text-danger hover:bg-danger/10 hover:text-danger"
                onClick={() => setConfirmClear(true)}
                disabled={merged.length === 0}
              >
                Tout effacer
              </Button>
            )}
          </>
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

      <div className="flex flex-wrap items-center justify-between gap-3">
        <Tabs tabs={tabs} active={filter} onChange={(id) => setFilter(id as Filter)} />
        <span className="text-xs text-muted">
          {visible.length} notification{visible.length > 1 ? 's' : ''}
          {filter === 'unread' ? ' non lue' + (visible.length > 1 ? 's' : '') : ''}
          {!canManage && ' · suppression réservée aux opérateurs'}
        </span>
      </div>

      <Card padded={false}>
        {loading && merged.length === 0 ? (
          <div className="flex items-center justify-center gap-2 py-16 text-sm text-muted">
            <Spinner /> {t('common.loading')}
          </div>
        ) : visible.length === 0 ? (
          <EmptyState
            icon={<Bell size={22} />}
            title={filter === 'unread' && merged.length > 0 ? 'Aucune notification non lue' : t('notif.empty')}
            description={
              filter === 'unread' && merged.length > 0
                ? 'Toutes les notifications ont été lues. Basculez sur « Toutes » pour revoir l’historique.'
                : t('notif.empty_desc')
            }
            action={
              filter === 'unread' && merged.length > 0 ? (
                <Button size="sm" variant="secondary" onClick={() => setFilter('all')}>
                  Voir toutes les notifications
                </Button>
              ) : undefined
            }
          />
        ) : (
          <ul className={cn('divide-y divide-border/60', refreshing && 'opacity-70')}>
            {visible.map((item) => {
              const style = severityStyle(item.severity);
              const KindIcon = iconForKind(item.kind);
              return (
                <li
                  key={item.id}
                  className={cn(
                    'flex flex-col gap-3 p-4 transition-colors sm:flex-row sm:items-start',
                    !item.read && 'bg-primary/[0.045]',
                  )}
                >
                  <span className={cn('flex h-10 w-10 shrink-0 items-center justify-center rounded-xl', style.box)}>
                    <KindIcon size={18} />
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <h3 className={cn('break-words text-sm', item.read ? 'font-medium text-muted' : 'font-semibold text-text')}>
                        {item.title}
                      </h3>
                      <Badge tone={style.tone}>{style.label}</Badge>
                      {!item.read && (
                        <Badge tone="primary" dot pulse>
                          Non lue
                        </Badge>
                      )}
                    </div>
                    {item.message && (
                      <p className="mt-1 break-words text-sm leading-relaxed text-muted">{item.message}</p>
                    )}
                    <p className="mt-1.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] text-muted/80">
                      <span title={item.created_at}>{formatDate(item.created_at)}</span>
                      <span>·</span>
                      <span>{timeAgo(item.created_at)}</span>
                    </p>
                  </div>
                  <div className="flex shrink-0 items-center gap-1 self-end sm:self-start">
                    {!item.read && (
                      <Button
                        size="sm"
                        variant="secondary"
                        icon={<Check size={13} />}
                        loading={busyId === item.id}
                        disabled={busyId !== null && busyId !== item.id}
                        onClick={() => void handleMarkRead(item)}
                      >
                        Marquer comme lue
                      </Button>
                    )}
                    {canManage && (
                      <button
                        type="button"
                        className="btn-icon h-8 w-8 hover:text-danger"
                        title={t('common.delete')}
                        aria-label={`Supprimer la notification : ${item.title}`}
                        disabled={busyId === item.id}
                        onClick={() => setConfirmDelete(item)}
                      >
                        <Trash2 size={15} />
                      </button>
                    )}
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </Card>

      <ConfirmDialog
        open={confirmDelete !== null}
        title="Supprimer cette notification ?"
        tone="danger"
        confirmLabel="Supprimer"
        loading={busyId !== null && confirmDelete !== null && busyId === confirmDelete.id}
        onCancel={() => {
          if (busyId === null) setConfirmDelete(null);
        }}
        onConfirm={() => void handleDeleteConfirm()}
        message={
          confirmDelete ? (
            <>
              La notification <span className="font-semibold text-text">« {confirmDelete.title} »</span> sera retirée
              définitivement du centre de notifications.
            </>
          ) : null
        }
      />

      <ConfirmDialog
        open={confirmClear}
        title="Effacer toutes les notifications ?"
        tone="danger"
        confirmLabel="Tout effacer"
        loading={clearing}
        onCancel={() => {
          if (!clearing) setConfirmClear(false);
        }}
        onConfirm={() => void handleClearConfirm()}
        message={
          <>
            Les <span className="font-semibold text-text">{merged.length}</span> notifications de l’historique seront
            supprimées définitivement pour tous les utilisateurs. Les événements futurs continueront d’être enregistrés.
          </>
        }
      />
    </div>
  );
}
