import { useEffect, useMemo, useState } from 'react';
import { History } from 'lucide-react';
import { Badge, Card, EmptyState, PageHeader, Spinner, type BadgeTone } from '../components/ui';
import { api } from '../services/api';
import { formatDate } from '../services/format';
import { useT } from '../hooks/useI18n';

interface NotificationItem {
  id: number;
  created_at: string | null;
  kind: string;
  severity: string;
  title: string;
  message: string;
}

const SEVERITY_TONE: Record<string, BadgeTone> = {
  success: 'success',
  warning: 'warning',
  critical: 'danger',
  danger: 'danger',
  info: 'info',
};

function dayKey(iso: string | null): string {
  if (!iso) return 'older';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return 'older';
  const today = new Date();
  const startOfToday = new Date(today.getFullYear(), today.getMonth(), today.getDate()).getTime();
  const startOfItem = new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
  const diff = Math.round((startOfToday - startOfItem) / 86400000);
  if (diff <= 0) return 'today';
  if (diff === 1) return 'yesterday';
  return 'older';
}

function timeOnly(iso: string | null): string {
  if (!iso) return '';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '';
  return date.toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' });
}

/** Journal de bord : ce qui s'est passé sur le serveur, du plus récent au plus ancien. */
export default function JournalPage() {
  const t = useT();
  const [items, setItems] = useState<NotificationItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    api<{ notifications: NotificationItem[] }>('/notifications?limit=200')
      .then((response) => {
        if (alive) setItems(response.notifications ?? []);
      })
      .catch(() => {
        if (alive) setError(t('journal.error'));
      })
      .finally(() => {
        if (alive) setLoading(false);
      });
    return () => {
      alive = false;
    };
  }, [t]);

  const groups = useMemo(() => {
    const buckets: Record<'today' | 'yesterday' | 'older', NotificationItem[]> = {
      today: [],
      yesterday: [],
      older: [],
    };
    for (const item of items) {
      buckets[dayKey(item.created_at) as 'today' | 'yesterday' | 'older'].push(item);
    }
    return buckets;
  }, [items]);

  const section = (key: 'today' | 'yesterday' | 'older', rows: NotificationItem[]) => {
    if (rows.length === 0) return null;
    return (
      <Card key={key} title={t(`journal.${key}`)} subtitle={t('journal.count', { count: rows.length })}>
        <ul className="divide-y divide-border/60">
          {rows.map((item) => (
            <li key={item.id} className="flex items-start gap-3 py-2.5">
              <span className="w-12 shrink-0 text-xs text-muted">{timeOnly(item.created_at)}</span>
              <span className="min-w-0 flex-1">
                <span className="flex flex-wrap items-center gap-2">
                  <span className="text-sm font-medium text-text">{item.title}</span>
                  <Badge tone={SEVERITY_TONE[item.severity] ?? 'muted'}>{item.kind}</Badge>
                </span>
                {item.message && <span className="mt-0.5 block text-xs text-muted">{item.message}</span>}
              </span>
            </li>
          ))}
        </ul>
      </Card>
    );
  };

  return (
    <div>
      <PageHeader title={t('journal.title')} subtitle={t('journal.subtitle')} icon={<History size={21} />} />

      {loading && (
        <p className="flex items-center gap-2 text-sm text-muted">
          <Spinner size={15} /> {t('common.loading')}
        </p>
      )}
      {error && <p className="text-sm text-danger">{error}</p>}
      {!loading && !error && items.length === 0 && (
        <EmptyState icon={<History size={20} />} title={t('journal.empty')} description={t('journal.empty_desc')} />
      )}

      <div className="space-y-4">
        {section('today', groups.today)}
        {section('yesterday', groups.yesterday)}
        {section('older', groups.older)}
      </div>

      {items.length > 0 && (
        <p className="mt-4 text-xs text-muted">{t('journal.footer', { date: formatDate(items[0].created_at) })}</p>
      )}
    </div>
  );
}
