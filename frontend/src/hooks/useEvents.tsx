import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';
import { api, wsUrl } from '../services/api';
import type { MetricsSnapshot, NotificationItem } from '../services/types';
import { useAuth } from './useAuth';
import { usePreferences } from './usePreferences';

export interface NovaEvent {
  type: string;
  data?: unknown;
  [key: string]: unknown;
}

export interface ToastItem {
  id: string;
  title: string;
  message?: string;
  severity: string;
}

type EventHandler = (event: NovaEvent) => void;

interface EventsContextValue {
  connected: boolean;
  metrics: MetricsSnapshot | null;
  notifications: NotificationItem[];
  unreadCount: number;
  toasts: ToastItem[];
  dismissToast: (id: string) => void;
  refreshNotifications: () => Promise<void>;
  markRead: (id: number) => Promise<void>;
  markAllRead: () => Promise<void>;
  removeNotification: (id: number) => Promise<void>;
  clearNotifications: () => Promise<void>;
  subscribe: (type: string, handler: EventHandler) => () => void;
}

const EventsContext = createContext<EventsContextValue | null>(null);

function showDesktopNotification(item: NotificationItem, enabled: boolean): void {
  if (!enabled) return;
  try {
    if (window.novaDesktop?.notify) {
      window.novaDesktop.notify(item.title, item.message || '');
      return;
    }
    if (typeof Notification !== 'undefined' && Notification.permission === 'granted' && document.visibilityState !== 'visible') {
      new Notification(item.title, { body: item.message || '', icon: '/favicon.svg' });
    }
  } catch {
    // notification système indisponible
  }
}

export function EventsProvider({ children }: { children: ReactNode }) {
  const { user } = useAuth();
  const { prefs } = usePreferences();
  const prefsRef = useRef(prefs);
  prefsRef.current = prefs;

  const [connected, setConnected] = useState(false);
  const [metrics, setMetrics] = useState<MetricsSnapshot | null>(null);
  const [notifications, setNotifications] = useState<NotificationItem[]>([]);
  const [unreadCount, setUnreadCount] = useState(0);
  const [toasts, setToasts] = useState<ToastItem[]>([]);

  const listenersRef = useRef<Map<string, Set<EventHandler>>>(new Map());
  const knownIdsRef = useRef<Set<number>>(new Set());
  const toastTimersRef = useRef<Map<string, number>>(new Map());

  const dismissToast = useCallback((id: string) => {
    setToasts((prev) => prev.filter((t) => t.id !== id));
    const timer = toastTimersRef.current.get(id);
    if (timer) {
      window.clearTimeout(timer);
      toastTimersRef.current.delete(id);
    }
  }, []);

  const pushToast = useCallback(
    (item: NotificationItem) => {
      const id = `toast-${item.id}-${Date.now()}`;
      setToasts((prev) => [...prev.slice(-3), { id, title: item.title, message: item.message, severity: item.severity }]);
      const timer = window.setTimeout(() => {
        setToasts((prev) => prev.filter((t) => t.id !== id));
        toastTimersRef.current.delete(id);
      }, 7000);
      toastTimersRef.current.set(id, timer);
    },
    [],
  );

  const refreshNotifications = useCallback(async () => {
    try {
      const response = await api<{ notifications: NotificationItem[]; unread_count: number }>('/notifications?limit=50');
      setNotifications(response.notifications);
      setUnreadCount(response.unread_count);
      knownIdsRef.current = new Set(response.notifications.map((n) => n.id));
    } catch {
      // silencieux : l'interface réessaiera
    }
  }, []);

  // Chargement initial + réinitialisation au changement d'utilisateur
  useEffect(() => {
    if (!user) {
      setNotifications([]);
      setUnreadCount(0);
      setMetrics(null);
      setConnected(false);
      knownIdsRef.current = new Set();
      return;
    }
    void refreshNotifications();
  }, [user?.id, refreshNotifications]);

  // Flux WebSocket temps réel (métriques, notifications, tâches)
  useEffect(() => {
    if (!user) return;
    let stopped = false;
    let socket: WebSocket | null = null;
    let attempt = 0;
    let retryTimer: number | undefined;
    let heartbeat: number | undefined;

    const handleMessage = (raw: string) => {
      let message: NovaEvent;
      try {
        message = JSON.parse(raw) as NovaEvent;
      } catch {
        return;
      }
      const handlers = listenersRef.current.get(message.type);
      if (handlers) {
        for (const handler of Array.from(handlers)) {
          try {
            handler(message);
          } catch {
            // un abonné défaillant ne doit pas casser le flux
          }
        }
      }
      if (message.type === 'metrics' && message.data) {
        setMetrics(message.data as MetricsSnapshot);
      } else if (message.type === 'notification' && message.data) {
        const item = message.data as NotificationItem;
        if (!knownIdsRef.current.has(item.id)) {
          knownIdsRef.current.add(item.id);
          setNotifications((prev) => [item, ...prev].slice(0, 100));
          if (!item.read) setUnreadCount((count) => count + 1);
          pushToast(item);
          showDesktopNotification(item, prefsRef.current.notifications);
        }
      }
    };

    const scheduleReconnect = () => {
      if (stopped) return;
      const delay = Math.min(15000, 1000 * 2 ** Math.min(attempt, 4));
      attempt += 1;
      retryTimer = window.setTimeout(connect, delay);
    };

    const connect = () => {
      if (stopped) return;
      try {
        socket = new WebSocket(wsUrl('/api/ws/events'));
      } catch {
        scheduleReconnect();
        return;
      }
      socket.onopen = () => {
        attempt = 0;
        setConnected(true);
        heartbeat = window.setInterval(() => {
          try {
            if (socket && socket.readyState === WebSocket.OPEN) socket.send('ping');
          } catch {
            // ignore
          }
        }, 25000);
      };
      socket.onmessage = (event) => {
        if (typeof event.data === 'string') handleMessage(event.data);
      };
      socket.onerror = () => {
        try {
          socket?.close();
        } catch {
          // ignore
        }
      };
      socket.onclose = () => {
        setConnected(false);
        if (heartbeat) {
          window.clearInterval(heartbeat);
          heartbeat = undefined;
        }
        scheduleReconnect();
      };
    };

    connect();
    return () => {
      stopped = true;
      if (retryTimer) window.clearTimeout(retryTimer);
      if (heartbeat) window.clearInterval(heartbeat);
      try {
        socket?.close();
      } catch {
        // ignore
      }
    };
  }, [user?.id, pushToast]);

  useEffect(() => {
    const timers = toastTimersRef.current;
    return () => {
      for (const timer of timers.values()) window.clearTimeout(timer);
      timers.clear();
    };
  }, []);

  const markRead = useCallback(async (id: number) => {
    const target = notifications.find((n) => n.id === id);
    await api(`/notifications/${id}/read`, { method: 'POST' });
    setNotifications((prev) => prev.map((n) => (n.id === id ? { ...n, read: true, read_at: new Date().toISOString() } : n)));
    if (target && !target.read) setUnreadCount((count) => Math.max(0, count - 1));
  }, [notifications]);

  const markAllRead = useCallback(async () => {
    await api('/notifications/read-all', { method: 'POST' });
    setNotifications((prev) => prev.map((n) => ({ ...n, read: true })));
    setUnreadCount(0);
  }, []);

  const removeNotification = useCallback(async (id: number) => {
    const target = notifications.find((n) => n.id === id);
    await api(`/notifications/${id}`, { method: 'DELETE' });
    setNotifications((prev) => prev.filter((n) => n.id !== id));
    knownIdsRef.current.delete(id);
    if (target && !target.read) setUnreadCount((count) => Math.max(0, count - 1));
  }, [notifications]);

  const clearNotifications = useCallback(async () => {
    await api('/notifications', { method: 'DELETE' });
    setNotifications([]);
    setUnreadCount(0);
    knownIdsRef.current = new Set();
  }, []);

  const subscribe = useCallback((type: string, handler: EventHandler) => {
    const map = listenersRef.current;
    let set = map.get(type);
    if (!set) {
      set = new Set();
      map.set(type, set);
    }
    set.add(handler);
    return () => {
      set?.delete(handler);
    };
  }, []);

  const value = useMemo(
    () => ({
      connected,
      metrics,
      notifications,
      unreadCount,
      toasts,
      dismissToast,
      refreshNotifications,
      markRead,
      markAllRead,
      removeNotification,
      clearNotifications,
      subscribe,
    }),
    [
      connected, metrics, notifications, unreadCount, toasts, dismissToast, refreshNotifications,
      markRead, markAllRead, removeNotification, clearNotifications, subscribe,
    ],
  );

  return <EventsContext.Provider value={value}>{children}</EventsContext.Provider>;
}

export function useEvents(): EventsContextValue {
  const ctx = useContext(EventsContext);
  if (!ctx) throw new Error('useEvents doit être utilisé dans EventsProvider');
  return ctx;
}
