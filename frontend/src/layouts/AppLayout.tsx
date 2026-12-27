import { useEffect, useMemo, useRef, useState, type ComponentType } from 'react';
import { Link, NavLink, Outlet, useLocation, useNavigate } from 'react-router-dom';
import {
  Activity,
  AlertTriangle,
  Archive,
  Bell,
  Bot,
  BrainCircuit,
  CheckCheck,
  Cpu,
  ChevronDown,
  Cog,
  FolderOpen,
  Gamepad2,
  History,
  KeyRound,
  LayoutDashboard,
  LogOut,
  Menu,
  Moon,
  Music2,
  Network,
  Power,
  RadioTower,
  RefreshCw,
  Settings,
  SquareTerminal,
  Stethoscope,
  Sun,
  Trash2,
  User as UserIcon,
  Volume2,
  Wifi,
  WifiOff,
  X,
  Zap,
} from 'lucide-react';
import { NeonLogo, NeonSignature } from '../components/NeonSignature';
import CommandPalette, { type PaletteCommand } from '../components/CommandPalette';
import { PageBoundary } from '../components/PageBoundary';
import HelpWidget from '../components/HelpWidget';
import MaintenanceBanner from '../components/MaintenanceBanner';
import { StatusRing } from '../components/StatusRing';
import { Badge, Button, EmptyState, cn } from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useEvents, type ToastItem } from '../hooks/useEvents';
import { useT } from '../hooks/useI18n';
import { usePreferences } from '../hooks/usePreferences';
import { formatDate, timeAgo } from '../services/format';
import type { NotificationItem } from '../services/types';

interface NavItem {
  to: string;
  labelKey: string;
  icon: ComponentType<{ size?: number | string; className?: string }>;
  end?: boolean;
  /** Permission NOVA requise pour voir l'entrée. */
  permission?: string;
  /** Entrée visible seulement quand le mode alpha est activé (fonctions non terminées). */
  alphaOnly?: boolean;
}

interface NavGroup {
  labelKey: string;
  items: NavItem[];
}

const NAV_GROUPS: NavGroup[] = [
  {
    labelKey: 'group.control',
    items: [
      { to: '/', labelKey: 'nav.dashboard', icon: LayoutDashboard, end: true },
      { to: '/terminal', labelKey: 'nav.terminal', icon: SquareTerminal },
      { to: '/minecraft', labelKey: 'nav.minecraft', icon: Gamepad2 },
      { to: '/discord', labelKey: 'nav.discord', icon: Bot },
      { to: '/playit', labelKey: 'nav.playit', icon: RadioTower },
      // NOVA AI Studio n'est pas terminé : ces entrées demandent le mode alpha.
      { to: '/ai', labelKey: 'nav.ai', icon: BrainCircuit, permission: 'ai.view', alphaOnly: true },
      { to: '/music', labelKey: 'nav.music', icon: Music2, permission: 'music.view' },
      { to: '/audio', labelKey: 'nav.audio', icon: Volume2, permission: 'music.view' },
      { to: '/ai/local', labelKey: 'nav.ai_local', icon: Cpu, permission: 'ai.view', alphaOnly: true },
      { to: '/agent', labelKey: 'nav.agent', icon: Zap, permission: 'ai.view', alphaOnly: true },
    ],
  },
  {
    labelKey: 'group.system',
    items: [
      { to: '/services', labelKey: 'nav.services', icon: Cog },
      { to: '/monitoring', labelKey: 'nav.monitoring', icon: Activity },
      { to: '/hardware', labelKey: 'nav.hardware', icon: Cpu },
      { to: '/network', labelKey: 'nav.network', icon: Network },
      { to: '/diagnostic', labelKey: 'nav.diagnostic', icon: Stethoscope, permission: 'metrics.view' },
      { to: '/journal', labelKey: 'nav.journal', icon: History },
      { to: '/updates', labelKey: 'nav.updates', icon: RefreshCw },
    ],
  },
  {
    labelKey: 'group.data',
    items: [
      { to: '/files', labelKey: 'nav.files', icon: FolderOpen },
      { to: '/backups', labelKey: 'nav.backups', icon: Archive },
      { to: '/power', labelKey: 'nav.power', icon: Power },
      { to: '/notifications', labelKey: 'nav.notifications', icon: Bell },
      { to: '/settings', labelKey: 'nav.settings', icon: Settings },
    ],
  },
];

function severityStyle(severity: string): { box: string; icon: ComponentType<{ size?: number | string }> } {
  switch (severity) {
    case 'success':
      return { box: 'bg-success/15 text-success', icon: CheckCheck };
    case 'warning':
      return { box: 'bg-warning/15 text-warning', icon: AlertTriangle };
    case 'critical':
    case 'danger':
      return { box: 'bg-danger/15 text-danger', icon: AlertTriangle };
    default:
      return { box: 'bg-primary/15 text-primary', icon: Bell };
  }
}

function ToastStack({ toasts, onDismiss }: { toasts: ToastItem[]; onDismiss: (id: string) => void }) {
  if (!toasts.length) return null;
  return (
    <div className="pointer-events-none fixed bottom-4 right-4 z-[95] flex w-[min(92vw,380px)] flex-col gap-2">
      {toasts.map((toast) => {
        const style = severityStyle(toast.severity);
        const Icon = style.icon;
        return (
          <div
            key={toast.id}
            className="pointer-events-auto flex items-start gap-3 rounded-2xl border border-border bg-card/95 p-3.5 shadow-pop backdrop-blur animate-fade-in"
            role="status"
          >
            <span className={cn('flex h-8 w-8 shrink-0 items-center justify-center rounded-xl', style.box)}>
              <Icon size={16} />
            </span>
            <div className="min-w-0 flex-1">
              <p className="text-sm font-semibold text-text">{toast.title}</p>
              {toast.message && <p className="mt-0.5 text-xs leading-relaxed text-muted">{toast.message}</p>}
            </div>
            <button type="button" onClick={() => onDismiss(toast.id)} className="btn-icon h-7 w-7" aria-label="Fermer">
              <X size={14} />
            </button>
          </div>
        );
      })}
    </div>
  );
}

function NotificationDrawer({ open, onClose }: { open: boolean; onClose: () => void }) {
  const t = useT();
  const navigate = useNavigate();
  const { hasPerm } = useAuth();
  const { notifications, unreadCount, markRead, markAllRead, removeNotification, refreshNotifications } = useEvents();
  const canDelete = hasPerm('notifications.manage');

  if (!open) return null;

  const handleOpen = (item: NotificationItem) => {
    if (!item.read) void markRead(item.id).catch(() => undefined);
  };

  return (
    <div className="fixed inset-0 z-[70]">
      <div className="absolute inset-0 bg-black/55 backdrop-blur-sm" onClick={onClose} />
      <aside className="absolute right-0 top-0 flex h-full w-full max-w-md flex-col border-l border-border bg-surface shadow-pop animate-slide-in-right">
        <header className="flex items-center justify-between gap-3 border-b border-border px-4 py-4">
          <div>
            <h2 className="text-base font-semibold text-text">{t('notif.title')}</h2>
            <p className="text-xs text-muted">
              {unreadCount} {t('notif.unread')}
            </p>
          </div>
          <div className="flex items-center gap-1">
            {unreadCount > 0 && (
              <Button size="sm" variant="ghost" icon={<CheckCheck size={14} />} onClick={() => void markAllRead().catch(() => undefined)}>
                {t('notif.mark_all')}
              </Button>
            )}
            <button type="button" onClick={onClose} className="btn-icon" aria-label={t('common.close')}>
              <X size={18} />
            </button>
          </div>
        </header>
        <div className="flex-1 overflow-y-auto p-3">
          {notifications.length === 0 ? (
            <EmptyState icon={<Bell size={20} />} title={t('notif.empty')} description={t('notif.empty_desc')} />
          ) : (
            <ul className="space-y-2">
              {notifications.map((item) => {
                const style = severityStyle(item.severity);
                const Icon = style.icon;
                return (
                  <li
                    key={item.id}
                    className={cn(
                      'group flex items-start gap-3 rounded-xl border p-3 transition-colors',
                      item.read ? 'border-border/60 bg-card/40' : 'border-primary/30 bg-primary/5',
                    )}
                  >
                    <span className={cn('mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-xl', style.box)}>
                      <Icon size={15} />
                    </span>
                    <button type="button" className="min-w-0 flex-1 text-left" onClick={() => handleOpen(item)}>
                      <p className={cn('text-sm', item.read ? 'font-medium text-muted' : 'font-semibold text-text')}>{item.title}</p>
                      {item.message && <p className="mt-0.5 line-clamp-2 text-xs text-muted">{item.message}</p>}
                      <p className="mt-1 text-[10px] text-muted/80" title={formatDate(item.created_at)}>
                        {timeAgo(item.created_at)}
                      </p>
                    </button>
                    {canDelete && (
                      <button
                        type="button"
                        className="btn-icon h-7 w-7 opacity-60 hover:text-danger group-hover:opacity-100"
                        aria-label="Supprimer la notification"
                        onClick={() => void removeNotification(item.id).catch(() => undefined)}
                      >
                        <Trash2 size={13} />
                      </button>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
        </div>
        <footer className="flex items-center justify-between gap-2 border-t border-border px-4 py-3">
          <Button size="sm" variant="ghost" icon={<RefreshCw size={13} />} onClick={() => void refreshNotifications()}>
            {t('common.refresh')}
          </Button>
          <Button
            size="sm"
            variant="secondary"
            onClick={() => {
              onClose();
              navigate('/notifications');
            }}
          >
            {t('notif.see_all')}
          </Button>
        </footer>
      </aside>
    </div>
  );
}

function SidebarContent({ onNavigate }: { onNavigate?: () => void }) {
  const t = useT();
  const { unreadCount } = useEvents();
  const { hasPerm } = useAuth();
  const { prefs } = usePreferences();
  const alphaEnabled = prefs.alpha === 1;
  const canSee = (item: NavItem): boolean =>
    (!item.permission || hasPerm(item.permission)) && (!item.alphaOnly || alphaEnabled);
  return (
    <div className="flex h-full flex-col">
      <div className="flex h-16 items-center border-b border-border/60 px-4">
        <Link to="/" onClick={onNavigate} className="rounded-xl focus-visible:ring-2 focus-visible:ring-primary/60">
          <NeonLogo size={34} showText />
        </Link>
      </div>
      <nav className="flex-1 space-y-5 overflow-y-auto px-3 py-4">
        {NAV_GROUPS.map((group) => (
          <div key={group.labelKey}>
            <p className="mb-1.5 px-3 text-[10px] font-semibold uppercase tracking-[0.16em] text-muted/70">{t(group.labelKey)}</p>
            <ul className="space-y-0.5">
              {group.items.filter(canSee).map((item) => {
                const Icon = item.icon;
                return (
                  <li key={item.to}>
                    <NavLink
                      to={item.to}
                      end={item.end}
                      onClick={onNavigate}
                      className={({ isActive }) => cn('nav-item', isActive && 'nav-item-active')}
                    >
                      <Icon size={17} />
                      <span className="flex-1">{t(item.labelKey)}</span>
                      {item.to === '/notifications' && unreadCount > 0 && (
                        <span className="rounded-full bg-danger px-1.5 py-0.5 text-[10px] font-bold leading-none text-white">
                          {unreadCount > 99 ? '99+' : unreadCount}
                        </span>
                      )}
                    </NavLink>
                  </li>
                );
              })}
            </ul>
          </div>
        ))}
      </nav>
      <div className="border-t border-border/60 px-4 py-3.5">
        <div className="flex items-center justify-between text-[11px] text-muted">
          <span>NOVA Server Manager</span>
          <span className="font-mono">v1.0.0</span>
        </div>
      </div>
    </div>
  );
}

export function AppLayout() {
  const t = useT();
  const location = useLocation();
  const navigate = useNavigate();
  const { user, logout, hasPerm } = useAuth();
  const { connected, unreadCount, toasts, dismissToast } = useEvents();
  const { prefs, updatePreferences } = usePreferences();
  const [mobileOpen, setMobileOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [userMenuOpen, setUserMenuOpen] = useState(false);
  const userMenuRef = useRef<HTMLDivElement | null>(null);

  const currentLabel = useMemo(() => {
    for (const group of NAV_GROUPS) {
      for (const item of group.items) {
        if (item.end ? location.pathname === item.to : location.pathname.startsWith(item.to)) {
          return t(item.labelKey);
        }
      }
    }
    return 'NOVA';
  }, [location.pathname, t]);

  useEffect(() => {
    setMobileOpen(false);
    setUserMenuOpen(false);
  }, [location.pathname]);

  useEffect(() => {
    if (!userMenuOpen) return;
    const onClick = (event: MouseEvent) => {
      if (userMenuRef.current && !userMenuRef.current.contains(event.target as Node)) setUserMenuOpen(false);
    };
    window.addEventListener('mousedown', onClick);
    return () => window.removeEventListener('mousedown', onClick);
  }, [userMenuOpen]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && (event.key === 'k' || event.key === 'K')) {
        event.preventDefault();
        setPaletteOpen(true);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  const handleLogout = async () => {
    await logout();
    navigate('/login', { replace: true });
  };

  const toggleTheme = () => {
    updatePreferences({ theme: prefs.theme === 'light' ? 'dark' : 'light' });
  };

  const roleKey = user ? `role.${user.role}` : '';

  const paletteCommands: PaletteCommand[] = useMemo(() => {
    const alphaEnabled = prefs.alpha === 1;
    const pages: PaletteCommand[] = NAV_GROUPS.flatMap((group) =>
      group.items
        .filter((item) => (!item.permission || hasPerm(item.permission)) && (!item.alphaOnly || alphaEnabled))
        .map((item) => ({
          id: `page:${item.to}`,
          label: t(item.labelKey),
          hint: item.to,
          kind: 'page' as const,
          run: () => navigate(item.to),
        })),
    );
    const actions: PaletteCommand[] = [
      { id: 'action:terminal', label: 'Ouvrir le terminal', kind: 'action', run: () => navigate('/terminal') },
      { id: 'action:settings', label: 'Ouvrir les paramètres', kind: 'action', run: () => navigate('/settings') },
    ];
    return [...pages, ...actions];
  }, [hasPerm, navigate, prefs.alpha, t]);

  return (
    <div className="min-h-screen">
      <NeonSignature />
      {/* Sidebar desktop */}
      <aside className="fixed inset-y-0 left-0 z-40 hidden w-64 border-r border-border/60 bg-surface/70 backdrop-blur-xl lg:block">
        <SidebarContent />
      </aside>

      {/* Sidebar mobile */}
      {mobileOpen && (
        <div className="fixed inset-0 z-[60] lg:hidden">
          <div className="absolute inset-0 bg-black/60 backdrop-blur-sm" onClick={() => setMobileOpen(false)} />
          <aside className="absolute inset-y-0 left-0 w-72 max-w-[85vw] border-r border-border bg-surface shadow-pop animate-fade-in">
            <SidebarContent onNavigate={() => setMobileOpen(false)} />
          </aside>
        </div>
      )}

      <div className="flex min-h-screen flex-col lg:pl-64">
        {/* Topbar */}
        <header className="sticky top-0 z-30 flex h-16 items-center justify-between gap-3 border-b border-border/60 bg-bg/80 px-4 backdrop-blur-xl sm:px-6 lg:px-8">
          <div className="flex min-w-0 items-center gap-2.5">
            <button
              type="button"
              className="btn-icon lg:hidden"
              onClick={() => setMobileOpen(true)}
              aria-label={t('topbar.menu')}
            >
              <Menu size={20} />
            </button>
            <span className="truncate text-sm font-semibold text-text sm:text-base">{currentLabel}</span>
          </div>
          <div className="flex items-center gap-1.5 sm:gap-2.5">
            <span
              className={cn(
                'hidden items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] font-medium sm:inline-flex',
                connected
                  ? 'border-success/30 bg-success/10 text-success'
                  : 'border-warning/30 bg-warning/10 text-warning',
              )}
              title={connected ? 'Connexion temps réel active' : 'Connexion temps réel interrompue — reconnexion automatique'}
            >
              {connected ? <StatusRing status="ok" size={9} title={t('topbar.live')} /> : <StatusRing status="warn" size={9} title={t('topbar.offline')} />}
              {connected ? <Wifi size={12} /> : <WifiOff size={12} />}
              {connected ? t('topbar.live') : t('topbar.offline')}
            </span>
            <button
              type="button"
              className="btn-icon"
              onClick={toggleTheme}
              title={t('topbar.theme')}
              aria-label={t('topbar.theme')}
            >
              {prefs.theme === 'light' ? <Moon size={17} /> : <Sun size={17} />}
            </button>
            <button
              type="button"
              className="btn-icon relative"
              onClick={() => setDrawerOpen(true)}
              title={t('topbar.notifications')}
              aria-label={t('topbar.notifications')}
            >
              <Bell size={18} />
              {unreadCount > 0 && (
                <span className="absolute -right-0.5 -top-0.5 flex h-4 min-w-4 items-center justify-center rounded-full bg-danger px-1 text-[9px] font-bold leading-none text-white">
                  {unreadCount > 99 ? '99+' : unreadCount}
                </span>
              )}
            </button>
            <div className="relative" ref={userMenuRef}>
              <button
                type="button"
                onClick={() => setUserMenuOpen((open) => !open)}
                className="flex items-center gap-2 rounded-xl border border-border bg-surface/70 px-2.5 py-1.5 text-sm transition-colors hover:border-primary/40"
                aria-haspopup="menu"
                aria-expanded={userMenuOpen}
              >
                <span className="flex h-7 w-7 items-center justify-center rounded-lg bg-primary/15 text-primary">
                  <UserIcon size={15} />
                </span>
                <span className="hidden max-w-[120px] truncate text-left sm:block">
                  <span className="block text-xs font-semibold leading-4 text-text">{user?.username}</span>
                  <span className="block text-[10px] leading-3 text-muted">{t(roleKey)}</span>
                </span>
                <ChevronDown size={14} className="text-muted" />
              </button>
              {userMenuOpen && (
                <div className="absolute right-0 top-[calc(100%+8px)] z-50 w-60 overflow-hidden rounded-2xl border border-border bg-card shadow-pop animate-fade-in" role="menu">
                  <div className="border-b border-border/70 px-4 py-3">
                    <p className="truncate text-sm font-semibold text-text">{user?.username}</p>
                    <div className="mt-1.5 flex items-center gap-2">
                      <Badge tone="primary">{t(roleKey)}</Badge>
                    </div>
                  </div>
                  <div className="p-1.5">
                    <button
                      type="button"
                      className="flex w-full items-center gap-2.5 rounded-lg px-3 py-2 text-left text-sm text-muted transition-colors hover:bg-surface hover:text-text"
                      onClick={() => {
                        setUserMenuOpen(false);
                        navigate('/settings');
                      }}
                      role="menuitem"
                    >
                      <Settings size={15} /> {t('topbar.profile')}
                    </button>
                    <button
                      type="button"
                      className="flex w-full items-center gap-2.5 rounded-lg px-3 py-2 text-left text-sm text-muted transition-colors hover:bg-surface hover:text-text"
                      onClick={() => {
                        setUserMenuOpen(false);
                        navigate('/settings?tab=security');
                      }}
                      role="menuitem"
                    >
                      <KeyRound size={15} /> {t('topbar.change_password')}
                    </button>
                    {hasPerm('terminal.use') && (
                      <button
                        type="button"
                        className="flex w-full items-center gap-2.5 rounded-lg px-3 py-2 text-left text-sm text-muted transition-colors hover:bg-surface hover:text-text"
                        onClick={() => {
                          setUserMenuOpen(false);
                          navigate('/terminal');
                        }}
                        role="menuitem"
                      >
                        <SquareTerminal size={15} /> {t('nav.terminal')}
                      </button>
                    )}
                    <button
                      type="button"
                      className="flex w-full items-center gap-2.5 rounded-lg px-3 py-2 text-left text-sm text-danger transition-colors hover:bg-danger/10"
                      onClick={() => void handleLogout()}
                      role="menuitem"
                    >
                      <LogOut size={15} /> {t('topbar.logout')}
                    </button>
                  </div>
                </div>
              )}
            </div>
          </div>
        </header>

        <MaintenanceBanner />

        <main className="mx-auto w-full max-w-[1600px] flex-1 px-4 py-5 sm:px-6 lg:px-8 lg:py-7">
          <PageBoundary key={location.pathname}>
            <Outlet />
          </PageBoundary>
        </main>
      </div>

      <CommandPalette open={paletteOpen} onClose={() => setPaletteOpen(false)} commands={paletteCommands} />
      <NotificationDrawer open={drawerOpen} onClose={() => setDrawerOpen(false)} />
      <HelpWidget />
      <ToastStack toasts={toasts} onDismiss={dismissToast} />
    </div>
  );
}
