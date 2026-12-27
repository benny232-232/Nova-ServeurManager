import { useCallback, useEffect, useState, type FormEvent, type ReactNode } from 'react';
import {
  Activity,
  Cable,
  Globe,
  Network,
  Play,
  RefreshCw,
  Router,
  Shield,
  Terminal,
  Wifi,
} from 'lucide-react';
import {
  Alert,
  Badge,
  Button,
  Card,
  EmptyState,
  Input,
  PageHeader,
  Spinner,
  Tabs,
  cn,
} from '../components/ui';
import { useAuth } from '../hooks/useAuth';
import { useT } from '../hooks/useI18n';
import { api } from '../services/api';
import { errorMessage } from '../services/format';

/* ------------------------------------------------------------------ Types */
interface NetInterface {
  name: string;
  ipv4: string[];
  ipv6: string[];
  mac: string | null;
  is_up: boolean;
  speed_mbps: number;
  mtu: number | null;
}

interface EthernetInfo {
  name: string;
  is_up: boolean;
  speed_mbps: number;
  ipv4: string[];
}

interface FirewallInfo {
  available: boolean;
  running: boolean;
  state: string;
  output: string | null;
  error: string | null;
}

interface TailscaleInfo {
  installed: boolean;
  connected: boolean;
  backend_state?: string;
  hostname?: string | null;
  dns_name?: string | null;
  ips?: string[];
  online_peers?: number;
  peer_count?: number;
  magic_dns?: string | null;
  error?: string | null;
}

interface NetworkOverview {
  hostname: string;
  ipv4: string | null;
  ipv6: string | null;
  gateway: string | null;
  dns: string[];
  interfaces: NetInterface[];
  ethernet: EthernetInfo[];
  active_connections_count: number;
  listening_ports: number;
  firewall: FirewallInfo;
  tailscale: TailscaleInfo;
}

interface ConnectionInfo {
  fd: number | null;
  type: string;
  local: string | null;
  remote: string | null;
  status: string;
  pid: number | null;
}

interface ToolResult {
  tool: string;
  target: string;
  ok: boolean;
  output: string;
  error: string | null;
  duration_ms: number;
  status_code?: number;
  addresses?: string[];
}

interface DiagnosticResult {
  command: string;
  ok: boolean;
  output: string;
  error: string | null;
  duration_ms: number;
}

type ToolType = 'ping' | 'dns' | 'http' | 'tcp';

const TOOL_TABS = [
  { id: 'ping', label: 'Ping' },
  { id: 'dns', label: 'Test DNS' },
  { id: 'http', label: 'Test HTTP' },
  { id: 'tcp', label: 'Test TCP' },
];

const TOOL_PLACEHOLDERS: Record<ToolType, string> = {
  ping: 'Adresse IP ou nom d’hôte (ex. 1.1.1.1, tailscale.com)',
  dns: 'Nom de domaine à résoudre (ex. github.com)',
  http: 'URL complète (ex. https://exemple.com)',
  tcp: 'Hôte ou adresse IP (ex. 192.0.2.10)',
};

const TOOL_HINTS: Record<ToolType, string> = {
  ping: 'Envoie 4 requêtes ICMP depuis le serveur Fedora et affiche les temps de réponse.',
  dns: 'Résout le nom via le résolveur DNS du serveur (adresses IPv4 et IPv6).',
  http: 'Envoie une requête GET (http:// ou https://, redirections suivies, certificat vérifié).',
  tcp: 'Teste l’ouverture d’une connexion TCP vers l’hôte et le port indiqués.',
};

const DIAGNOSTICS: Array<{ key: string; label: string }> = [
  { key: 'ip_addr', label: 'ip addr' },
  { key: 'ip_route', label: 'ip route' },
  { key: 'nmcli', label: 'nmcli' },
  { key: 'ss', label: 'ss -tulpn' },
  { key: 'firewall', label: 'firewall-cmd --list-all' },
  { key: 'resolvectl', label: 'resolvectl' },
  { key: 'tailscale', label: 'tailscale status' },
];

/* ------------------------------------------------------------------ Petits composants */
function DetailRow({ label, value, mono = true }: { label: string; value: ReactNode; mono?: boolean }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <dt className="text-muted">{label}</dt>
      <dd className={cn('min-w-0 truncate text-right text-text', mono && 'font-mono')}>{value}</dd>
    </div>
  );
}

function MiniStat({
  icon,
  label,
  value,
  sub,
  mono = true,
  badge,
}: {
  icon: ReactNode;
  label: string;
  value: string;
  sub?: ReactNode;
  mono?: boolean;
  badge?: ReactNode;
}) {
  return (
    <div className="card card-hover p-4">
      <div className="flex items-start justify-between gap-2">
        <div className="flex items-center gap-2.5">
          <span className="flex h-9 w-9 items-center justify-center rounded-xl bg-primary/15 text-primary">{icon}</span>
          <span className="text-xs font-semibold uppercase tracking-wider text-muted">{label}</span>
        </div>
        {badge}
      </div>
      <p
        className={cn('mt-3.5 truncate text-xl font-bold tracking-tight text-text sm:text-2xl', mono && 'font-mono')}
        title={value}
      >
        {value}
      </p>
      {sub && <div className="mt-1.5 break-words text-xs leading-relaxed text-muted">{sub}</div>}
    </div>
  );
}

/* ------------------------------------------------------------------ Page */
export default function NetworkPage() {
  const t = useT();
  const { hasPerm } = useAuth();
  const canUseTools = hasPerm('network.tools');

  const [overview, setOverview] = useState<NetworkOverview | null>(null);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [connections, setConnections] = useState<ConnectionInfo[]>([]);
  const [connectionsTotal, setConnectionsTotal] = useState(0);
  const [connectionsLoading, setConnectionsLoading] = useState(true);
  const [connectionsRefreshing, setConnectionsRefreshing] = useState(false);
  const [connectionsError, setConnectionsError] = useState<string | null>(null);

  const [tool, setTool] = useState<ToolType>('ping');
  const [target, setTarget] = useState('');
  const [port, setPort] = useState('443');
  const [toolLoading, setToolLoading] = useState(false);
  const [toolResult, setToolResult] = useState<ToolResult | null>(null);
  const [toolError, setToolError] = useState<string | null>(null);

  const [diagLoading, setDiagLoading] = useState<string | null>(null);
  const [diagResult, setDiagResult] = useState<DiagnosticResult | null>(null);
  const [diagError, setDiagError] = useState<string | null>(null);

  const loadOverview = useCallback(async (silent = false) => {
    if (!silent) setLoading(true);
    try {
      const response = await api<NetworkOverview>('/network/overview');
      setOverview(response);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      if (!silent) setLoading(false);
    }
  }, []);

  const loadConnections = useCallback(async (silent = false) => {
    if (silent) setConnectionsRefreshing(true);
    else setConnectionsLoading(true);
    try {
      const response = await api<{ connections: ConnectionInfo[]; total: number }>('/network/connections');
      setConnections(response.connections);
      setConnectionsTotal(response.total);
      setConnectionsError(null);
    } catch (err) {
      setConnectionsError(errorMessage(err));
    } finally {
      setConnectionsLoading(false);
      setConnectionsRefreshing(false);
    }
  }, []);

  useEffect(() => {
    void loadOverview();
    void loadConnections();
  }, [loadOverview, loadConnections]);

  useEffect(() => {
    const overviewTimer = window.setInterval(() => void loadOverview(true), 15000);
    const connectionsTimer = window.setInterval(() => void loadConnections(true), 20000);
    return () => {
      window.clearInterval(overviewTimer);
      window.clearInterval(connectionsTimer);
    };
  }, [loadOverview, loadConnections]);

  const refreshAll = async () => {
    setRefreshing(true);
    await Promise.all([loadOverview(true), loadConnections(true)]);
    setRefreshing(false);
  };

  const handleToolChange = (next: ToolType) => {
    setTool(next);
    setToolResult(null);
    setToolError(null);
  };

  const submitTool = async (event: FormEvent) => {
    event.preventDefault();
    if (!canUseTools || toolLoading) return;
    const trimmed = target.trim();
    if (!trimmed) {
      setToolError('Saisissez une cible avant de lancer le test.');
      setToolResult(null);
      return;
    }
    let portNumber: number | undefined;
    if (tool === 'tcp') {
      portNumber = Number(port);
      if (!Number.isInteger(portNumber) || portNumber < 1 || portNumber > 65535) {
        setToolError('Port invalide : indiquez un nombre entier entre 1 et 65535.');
        setToolResult(null);
        return;
      }
    }
    setToolLoading(true);
    setToolError(null);
    setToolResult(null);
    try {
      const response = await api<ToolResult>('/network/tools', {
        method: 'POST',
        json: { tool, target: trimmed, port: portNumber },
      });
      setToolResult(response);
      if (tool === 'tcp') void loadConnections(true);
    } catch (err) {
      setToolError(errorMessage(err));
    } finally {
      setToolLoading(false);
    }
  };

  const runDiagnostic = async (key: string) => {
    if (diagLoading) return;
    setDiagLoading(key);
    setDiagError(null);
    setDiagResult(null);
    try {
      const response = await api<DiagnosticResult>(`/network/diagnostics/${key}`);
      setDiagResult(response);
    } catch (err) {
      setDiagError(errorMessage(err));
    } finally {
      setDiagLoading(null);
    }
  };

  const tailscale = overview?.tailscale;
  const firewall = overview?.firewall;

  return (
    <div className="space-y-6">
      <PageHeader
        title={t('nav.network')}
        subtitle="Interfaces, passerelle, DNS, pare-feu, Tailscale et outils de diagnostic."
        icon={<Network size={21} />}
        actions={
          <Button
            variant="secondary"
            icon={<RefreshCw size={15} className={refreshing ? 'animate-spin' : ''} />}
            onClick={() => void refreshAll()}
            disabled={refreshing}
          >
            {t('common.refresh')}
          </Button>
        }
      />

      {error && (
        <Alert
          tone="danger"
          title="Impossible de charger l’état du réseau"
          action={
            <Button size="sm" variant="secondary" onClick={() => void loadOverview()}>
              {t('common.retry')}
            </Button>
          }
        >
          {error}
        </Alert>
      )}

      {loading && !overview ? (
        <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
          {[0, 1, 2, 3].map((index) => (
            <div key={index} className="card h-32 animate-pulse p-4">
              <div className="skeleton h-8 w-32" />
              <div className="skeleton mt-5 h-7 w-40" />
              <div className="skeleton mt-3 h-3 w-full" />
            </div>
          ))}
        </div>
      ) : overview && tailscale && firewall ? (
        <>
          {/* Résumé */}
          <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
            <MiniStat
              icon={<Globe size={18} />}
              label="Adresse IPv4"
              value={overview.ipv4 || '—'}
              sub={
                <>
                  <span className="block">
                    Hôte : <span className="font-mono text-text">{overview.hostname}</span>
                  </span>
                  <span className="mt-0.5 block truncate font-mono">IPv6 : {overview.ipv6 || 'aucune'}</span>
                </>
              }
            />
            <MiniStat
              icon={<Router size={18} />}
              label="Passerelle & DNS"
              value={overview.gateway || '—'}
              sub={
                <>
                  <span className="block">DNS :</span>
                  <span className="mt-0.5 block break-words font-mono text-text">
                    {overview.dns.length > 0 ? overview.dns.join(', ') : '—'}
                  </span>
                </>
              }
            />
            <MiniStat
              icon={<Cable size={18} />}
              label="Connexions actives"
              value={String(overview.active_connections_count)}
              mono={false}
              sub={`${overview.listening_ports} port(s) en écoute sur le serveur`}
            />
            <MiniStat
              icon={<Network size={18} />}
              label="Tailscale"
              value={tailscale.connected ? 'Connecté' : tailscale.installed ? 'Déconnecté' : 'Non installé'}
              mono={false}
              badge={
                tailscale.installed ? (
                  <Badge tone={tailscale.connected ? 'success' : 'warning'} dot pulse={tailscale.connected}>
                    {tailscale.connected ? 'En ligne' : 'Hors ligne'}
                  </Badge>
                ) : (
                  <Badge tone="muted">Absent</Badge>
                )
              }
              sub={
                tailscale.connected
                  ? `${tailscale.hostname || '—'}${tailscale.ips && tailscale.ips.length > 0 ? ` · ${tailscale.ips.join(', ')}` : ''}`
                  : tailscale.error || `Backend : ${tailscale.backend_state || 'inconnu'}`
              }
            />
          </div>

          {/* Interfaces + Tailscale */}
          <div className="grid gap-4 lg:grid-cols-3">
            <Card
              title="Interfaces réseau"
              subtitle="Adresses, état et débit des cartes"
              icon={<Wifi size={16} />}
              padded={false}
              className="lg:col-span-2"
            >
              {overview.ethernet.length > 0 && (
                <div className="flex flex-wrap items-center gap-2 border-b border-border/70 px-4 py-3">
                  <span className="section-title mr-1">Ethernet</span>
                  {overview.ethernet.map((eth) => (
                    <Badge key={eth.name} tone={eth.is_up ? 'success' : 'muted'} dot pulse={eth.is_up}>
                      <span className="font-mono">{eth.name}</span> · {eth.is_up ? 'connecté' : 'déconnecté'}
                      {eth.speed_mbps > 0 ? ` · ${eth.speed_mbps} Mb/s` : ''}
                    </Badge>
                  ))}
                </div>
              )}
              {overview.interfaces.length === 0 ? (
                <EmptyState compact icon={<Wifi size={18} />} title="Aucune interface détectée" />
              ) : (
                <div className="overflow-x-auto">
                  <table className="table-pro">
                    <thead>
                      <tr>
                        <th>Nom</th>
                        <th>État</th>
                        <th>Débit</th>
                        <th>IPv4</th>
                        <th>IPv6</th>
                        <th>MAC</th>
                      </tr>
                    </thead>
                    <tbody>
                      {overview.interfaces.map((iface) => (
                        <tr key={iface.name}>
                          <td className="whitespace-nowrap font-mono text-xs font-semibold text-text">{iface.name}</td>
                          <td>
                            <Badge tone={iface.is_up ? 'success' : 'muted'} dot pulse={iface.is_up}>
                              {iface.is_up ? 'Connectée' : 'Désactivée'}
                            </Badge>
                          </td>
                          <td className="whitespace-nowrap font-mono text-xs">
                            {iface.speed_mbps > 0 ? `${iface.speed_mbps} Mb/s` : '—'}
                          </td>
                          <td className="font-mono text-[11px] leading-relaxed">
                            {iface.ipv4.length > 0
                              ? iface.ipv4.map((ip) => (
                                  <span key={ip} className="block whitespace-nowrap">
                                    {ip}
                                  </span>
                                ))
                              : '—'}
                          </td>
                          <td className="max-w-[220px] break-all font-mono text-[11px] leading-relaxed">
                            {iface.ipv6.length > 0
                              ? iface.ipv6.map((ip) => (
                                  <span key={ip} className="block">
                                    {ip}
                                  </span>
                                ))
                              : '—'}
                          </td>
                          <td className="whitespace-nowrap font-mono text-[11px] text-muted">{iface.mac || '—'}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </Card>

            <Card
              title="Tailscale"
              subtitle="Accès distant recommandé"
              icon={<Network size={16} />}
              actions={
                <Button
                  size="sm"
                  variant="ghost"
                  icon={<RefreshCw size={13} />}
                  onClick={() => void loadOverview(true)}
                >
                  Actualiser
                </Button>
              }
            >
              {tailscale.installed ? (
                <>
                  <div className="flex flex-wrap items-center gap-2">
                    <Badge tone={tailscale.connected ? 'success' : 'warning'} dot pulse={tailscale.connected}>
                      {tailscale.connected ? 'Connecté' : 'Déconnecté'}
                    </Badge>
                    <Badge tone="muted">Backend : {tailscale.backend_state || 'inconnu'}</Badge>
                  </div>
                  <dl className="mt-4 space-y-2 text-xs">
                    <DetailRow label="Nom d’hôte" value={tailscale.hostname || '—'} />
                    <DetailRow label="Nom DNS" value={tailscale.dns_name || '—'} />
                    <DetailRow
                      label="Pairs en ligne"
                      value={`${tailscale.online_peers ?? 0} / ${tailscale.peer_count ?? 0}`}
                    />
                    {tailscale.magic_dns && <DetailRow label="MagicDNS" value={tailscale.magic_dns} />}
                  </dl>
                  <div className="mt-3 flex flex-wrap gap-1.5">
                    {tailscale.ips && tailscale.ips.length > 0 ? (
                      tailscale.ips.map((ip) => (
                        <Badge key={ip} tone="info" className="font-mono">
                          {ip}
                        </Badge>
                      ))
                    ) : (
                      <span className="text-xs text-muted">Aucune adresse Tailscale.</span>
                    )}
                  </div>
                  {tailscale.error && (
                    <Alert tone="warning" className="mt-3">
                      {tailscale.error}
                    </Alert>
                  )}
                </>
              ) : (
                <EmptyState
                  compact
                  icon={<Network size={18} />}
                  title="Tailscale n’est pas installé"
                  description={
                    tailscale.error ||
                    'Installez Tailscale sur Fedora pour accéder à NOVA à distance de façon sécurisée.'
                  }
                />
              )}
              <p className="mt-3 text-[11px] leading-relaxed text-muted">
                Vérifiez la connexion complète avec le diagnostic « tailscale status » dans la section Diagnostics.
              </p>
            </Card>
          </div>

          {/* Pare-feu + diagnostics */}
          <div className="grid gap-4 lg:grid-cols-2">
            <Card
              title="Pare-feu (firewalld)"
              subtitle={firewall.available ? `État firewalld : ${firewall.state}` : 'firewall-cmd indisponible'}
              icon={<Shield size={16} />}
              actions={
                <Badge
                  tone={!firewall.available ? 'muted' : firewall.running ? 'success' : 'danger'}
                  dot
                  pulse={firewall.available && firewall.running}
                >
                  {!firewall.available ? 'Indisponible' : firewall.running ? 'Actif' : 'Inactif'}
                </Badge>
              }
            >
              {firewall.error && firewall.available && (
                <Alert tone="warning" className="mb-3">
                  {firewall.error}
                </Alert>
              )}
              {firewall.output ? (
                <pre className="code-block max-h-72 whitespace-pre-wrap">{firewall.output}</pre>
              ) : (
                <p className="text-xs leading-relaxed text-muted">
                  {!firewall.available
                    ? 'firewall-cmd n’est pas installé sur ce serveur.'
                    : firewall.running
                      ? 'Aucune règle à afficher.'
                      : 'Le pare-feu n’est pas actif : aucune règle affichée.'}
                </p>
              )}
            </Card>

            <Card
              title="Diagnostics système"
              subtitle="Commandes réseau exécutées sur le serveur"
              icon={<Terminal size={16} />}
            >
              <div className="flex flex-wrap gap-1.5">
                {DIAGNOSTICS.map((diag) => (
                  <Button
                    key={diag.key}
                    size="sm"
                    variant={diagResult?.command === diag.key ? 'primary' : 'secondary'}
                    loading={diagLoading === diag.key}
                    disabled={diagLoading !== null && diagLoading !== diag.key}
                    icon={<Play size={11} />}
                    onClick={() => void runDiagnostic(diag.key)}
                    className="font-mono"
                  >
                    {diag.label}
                  </Button>
                ))}
              </div>
              <div className="mt-3">
                {diagLoading && !diagResult ? (
                  <p className="flex items-center gap-2 text-xs text-muted">
                    <Spinner size={13} /> Exécution du diagnostic…
                  </p>
                ) : diagError ? (
                  <Alert tone="danger" title="Diagnostic impossible">
                    {diagError}
                  </Alert>
                ) : diagResult ? (
                  <>
                    <div className="mb-2 flex flex-wrap items-center gap-2 text-xs">
                      <Badge tone={diagResult.ok ? 'success' : 'danger'} dot>
                        {diagResult.ok ? 'Réussi' : 'Échec'}
                      </Badge>
                      <span className="font-mono text-muted">{diagResult.command}</span>
                      <span className="text-muted">· {diagResult.duration_ms.toFixed(0)} ms</span>
                    </div>
                    {diagResult.error && (
                      <Alert tone="warning" className="mb-2">
                        {diagResult.error}
                      </Alert>
                    )}
                    <pre className="code-block max-h-80 whitespace-pre-wrap">
                      {diagResult.output || 'Aucune sortie.'}
                    </pre>
                  </>
                ) : (
                  <p className="text-xs leading-relaxed text-muted">
                    Choisissez un diagnostic pour afficher sa sortie : ip addr, ip route, nmcli, ss -tulpn,
                    firewall-cmd --list-all, resolvectl ou tailscale status.
                  </p>
                )}
              </div>
            </Card>
          </div>
        </>
      ) : null}

      {/* Outils */}
      <Card title="Outils réseau" subtitle="Tests exécutés depuis le serveur Fedora" icon={<Activity size={16} />}>
            {!canUseTools && (
              <Alert tone="warning" className="mb-3">
                Votre rôle ne permet pas d’exécuter des outils réseau (permission{' '}
                <span className="font-mono">network.tools</span> requise).
              </Alert>
            )}
            <Tabs tabs={TOOL_TABS} active={tool} onChange={(id) => handleToolChange(id as ToolType)} />
            <form onSubmit={(event) => void submitTool(event)} className="mt-3 flex flex-col gap-2 sm:flex-row sm:items-end">
              <div className="min-w-0 flex-1">
                <label className="label" htmlFor="tool-target">
                  Cible
                </label>
                <Input
                  id="tool-target"
                  value={target}
                  onChange={(event) => setTarget(event.target.value)}
                  placeholder={TOOL_PLACEHOLDERS[tool]}
                  disabled={!canUseTools || toolLoading}
                  autoComplete="off"
                  spellCheck={false}
                />
              </div>
              {tool === 'tcp' && (
                <div className="sm:w-28">
                  <label className="label" htmlFor="tool-port">
                    Port
                  </label>
                  <Input
                    id="tool-port"
                    value={port}
                    onChange={(event) => setPort(event.target.value.replace(/[^0-9]/g, ''))}
                    inputMode="numeric"
                    placeholder="443"
                    disabled={!canUseTools || toolLoading}
                  />
                </div>
              )}
              <Button
                type="submit"
                variant="primary"
                icon={<Play size={14} />}
                loading={toolLoading}
                disabled={!canUseTools || toolLoading}
                className="shrink-0"
              >
                {toolLoading ? 'Test en cours…' : 'Lancer le test'}
              </Button>
            </form>
            <p className="mt-2 text-[11px] leading-relaxed text-muted">{TOOL_HINTS[tool]}</p>

            {toolError && (
              <Alert tone="danger" className="mt-3" title="Test refusé">
                {toolError}
              </Alert>
            )}
            {toolResult && (
              <div className="mt-4">
                <div className="mb-2 flex flex-wrap items-center gap-2 text-xs">
                  <Badge tone={toolResult.ok ? 'success' : 'danger'} dot>
                    {toolResult.ok ? 'Réussi' : 'Échec'}
                  </Badge>
                  <span className="font-mono text-muted">
                    {toolResult.tool} · {toolResult.target}
                  </span>
                  <span className="text-muted">· {toolResult.duration_ms.toFixed(0)} ms</span>
                  {typeof toolResult.status_code === 'number' && (
                    <Badge tone="muted">HTTP {toolResult.status_code}</Badge>
                  )}
                </div>
                {toolResult.error && (
                  <Alert tone={toolResult.ok ? 'warning' : 'danger'} className="mb-2">
                    {toolResult.error}
                  </Alert>
                )}
                {toolResult.output && (
                  <pre className="code-block max-h-80 whitespace-pre-wrap">{toolResult.output}</pre>
                )}
              </div>
            )}
          </Card>

          {/* Connexions actives */}
          <Card
            title="Connexions actives"
            icon={<Cable size={16} />}
            subtitle={
              connectionsTotal > 0 ? `${connectionsTotal} connexion(s) détectée(s)` : 'Aucune connexion détectée'
            }
            padded={false}
            actions={
              <Button
                size="sm"
                variant="ghost"
                icon={<RefreshCw size={13} className={connectionsRefreshing ? 'animate-spin' : ''} />}
                onClick={() => void loadConnections(true)}
                disabled={connectionsRefreshing}
              >
                Actualiser
              </Button>
            }
          >
            {connectionsError && (
              <div className="p-4">
                <Alert tone="danger" title="Impossible de lister les connexions">
                  {connectionsError}
                </Alert>
              </div>
            )}
            {connectionsLoading && connections.length === 0 ? (
              <div className="flex items-center justify-center gap-2 py-8 text-sm text-muted">
                <Spinner size={14} /> Chargement des connexions…
              </div>
            ) : connections.length === 0 ? (
              <EmptyState
                compact
                icon={<Cable size={18} />}
                title="Aucune connexion active"
                description="Les connexions réseau actives du serveur apparaîtront ici."
              />
            ) : (
              <div className="max-h-[420px] overflow-auto">
                <table className="table-pro">
                  <thead>
                    <tr>
                      <th>Type</th>
                      <th>Adresse locale</th>
                      <th>Adresse distante</th>
                      <th>État</th>
                      <th className="text-right">PID</th>
                    </tr>
                  </thead>
                  <tbody>
                    {connections.map((conn, index) => {
                      const isListen = conn.status === 'LISTEN';
                      const established = conn.status === 'ESTABLISHED';
                      return (
                        <tr key={`${conn.type}-${conn.local}-${conn.remote}-${conn.pid}-${index}`}>
                          <td>
                            <Badge tone="muted" className="uppercase">
                              {conn.type}
                            </Badge>
                          </td>
                          <td className="whitespace-nowrap font-mono text-xs">{conn.local || '—'}</td>
                          <td className="whitespace-nowrap font-mono text-xs">{conn.remote || '—'}</td>
                          <td>
                            <Badge tone={isListen ? 'success' : established ? 'info' : 'muted'}>
                              {conn.status || '—'}
                            </Badge>
                          </td>
                          <td className="text-right font-mono text-xs text-muted">{conn.pid ?? '—'}</td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            )}
            <p className="border-t border-border/70 px-4 py-2.5 text-[11px] text-muted">
              Les processus des autres utilisateurs peuvent apparaître sans PID (le compte de service NOVA ne les voit
              pas tous).
            </p>
      </Card>
    </div>
  );
}
