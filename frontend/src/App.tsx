import { Suspense, lazy } from 'react';
import { BrowserRouter, Navigate, Route, Routes } from 'react-router-dom';
import { AlphaGate } from './components/AlphaGate';
import { Spinner } from './components/ui';
import { AuthProvider, useAuth } from './hooks/useAuth';
import { EventsProvider } from './hooks/useEvents';
import { PreferencesProvider } from './hooks/usePreferences';
import { AppLayout } from './layouts/AppLayout';
import AudioPage from './pages/AudioPage';
import BackupsPage from './pages/BackupsPage';
import DashboardPage from './pages/DashboardPage';
import DiagnosticPage from './pages/DiagnosticPage';
import JournalPage from './pages/JournalPage';
import DiscordPage from './pages/DiscordPage';
import FilesPage from './pages/FilesPage';
import HardwarePage from './pages/HardwarePage';
import LoginPage from './pages/LoginPage';
import MinecraftPage from './pages/MinecraftPage';
import MonitoringPage from './pages/MonitoringPage';
import NetworkPage from './pages/NetworkPage';
import NotFoundPage from './pages/NotFoundPage';
import NotificationsPage from './pages/NotificationsPage';
import PlayitPage from './pages/PlayitPage';
import PowerPage from './pages/PowerPage';
import ServicesPage from './pages/ServicesPage';
import StatusPage from './pages/StatusPage';
import SettingsPage from './pages/SettingsPage';
import TerminalPage from './pages/TerminalPage';
import UpdatesPage from './pages/UpdatesPage';

// NOVA AI Studio (Monaco, Recharts, panneaux) est chargé à la demande pour garder un démarrage rapide.
const AiStudioPage = lazy(() => import('./pages/AiStudioPage'));
// Mon IA locale (moteur Ollama) est aussi chargée à la demande.
const AiLocalPage = lazy(() => import('./pages/AiLocalPage'));
const AgentPage = lazy(() => import('./pages/AgentPage'));
// Le module Musique est chargé à la demande.
const MusicPage = lazy(() => import('./pages/MusicPage'));

function FullScreenLoader() {
  return (
    <div className="flex min-h-screen flex-col items-center justify-center gap-3 text-muted">
      <Spinner size={26} className="text-primary" />
      <span className="text-sm">Chargement de NOVA…</span>
    </div>
  );
}

function ProtectedLayout() {
  const { user, loading } = useAuth();
  if (loading) return <FullScreenLoader />;
  if (!user) return <Navigate to="/login" replace />;
  return <AppLayout />;
}

function LoginRoute() {
  const { user, loading } = useAuth();
  if (loading) return <FullScreenLoader />;
  if (user) return <Navigate to="/" replace />;
  return <LoginPage />;
}

export default function App() {
  return (
    <BrowserRouter>
      <AuthProvider>
        <PreferencesProvider>
          <EventsProvider>
            <Routes>
              <Route path="/login" element={<LoginRoute />} />
              <Route path="/statut" element={<StatusPage />} />
              <Route element={<ProtectedLayout />}>
                <Route path="/" element={<DashboardPage />} />
                <Route path="/terminal" element={<TerminalPage />} />
                <Route path="/services" element={<ServicesPage />} />
                <Route path="/minecraft" element={<MinecraftPage />} />
                <Route path="/discord" element={<DiscordPage />} />
                <Route path="/playit" element={<PlayitPage />} />
                <Route
                  path="/ai"
                  element={
                    <AlphaGate>
                      <Suspense fallback={<FullScreenLoader />}>
                        <AiStudioPage />
                      </Suspense>
                    </AlphaGate>
                  }
                />
                <Route
                  path="/ai/local"
                  element={
                    <AlphaGate>
                      <Suspense fallback={<FullScreenLoader />}>
                        <AiLocalPage />
                      </Suspense>
                    </AlphaGate>
                  }
                />
                <Route
                  path="/agent"
                  element={
                    <AlphaGate>
                      <Suspense fallback={<FullScreenLoader />}>
                        <AgentPage />
                      </Suspense>
                    </AlphaGate>
                  }
                />
                <Route
                  path="/music"
                  element={
                    <Suspense fallback={<FullScreenLoader />}>
                      <MusicPage />
                    </Suspense>
                  }
                />
                <Route path="/audio" element={<AudioPage />} />
                <Route path="/monitoring" element={<MonitoringPage />} />
                <Route path="/files" element={<FilesPage />} />
                <Route path="/network" element={<NetworkPage />} />
                <Route path="/diagnostic" element={<DiagnosticPage />} />
                <Route path="/journal" element={<JournalPage />} />
                <Route path="/hardware" element={<HardwarePage />} />
                <Route path="/updates" element={<UpdatesPage />} />
                <Route path="/backups" element={<BackupsPage />} />
                <Route path="/power" element={<PowerPage />} />
                <Route path="/notifications" element={<NotificationsPage />} />
                <Route path="/settings" element={<SettingsPage />} />
                <Route path="*" element={<NotFoundPage />} />
              </Route>
            </Routes>
          </EventsProvider>
        </PreferencesProvider>
      </AuthProvider>
    </BrowserRouter>
  );
}
