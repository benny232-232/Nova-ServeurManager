/// <reference types="vite/client" />

export interface NovaDesktopBridge {
  isDesktop: boolean;
  platform: string;
  versions: { app: string; electron: string; chrome: string };
  notify: (title: string, body: string) => void;
  getSettings: () => Promise<{ serverUrl: string | null; autoStart: boolean; serverUrlConfigured: boolean }>;
  setAutoStart: (enabled: boolean) => Promise<{ autoStart: boolean }>;
  openServerSettings: () => void;
  checkForUpdates: () => Promise<{ ok: boolean; message: string; version?: string }>;
  onUpdateStatus?: (callback: (status: { status: string; message?: string; percent?: number; version?: string }) => void) => () => void;
  setFullScreen: (enabled: boolean) => void;
  toggleFullScreen: () => void;
}

declare global {
  interface Window {
    novaDesktop?: NovaDesktopBridge;
  }
}
