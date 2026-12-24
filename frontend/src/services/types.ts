export interface User {
  id: number;
  username: string;
  role: 'admin' | 'operator' | 'viewer' | string;
  is_active: boolean;
  permissions: string[];
  last_login_at?: string | null;
  created_at?: string | null;
}

export interface NotificationItem {
  id: number;
  created_at: string;
  kind: string;
  severity: 'info' | 'success' | 'warning' | 'critical' | string;
  title: string;
  message: string;
  data?: Record<string, unknown> | null;
  read: boolean;
  read_at?: string | null;
}

export interface InterfaceInfo {
  name: string;
  ipv4: string[];
  ipv6: string[];
  mac: string | null;
  is_up: boolean;
  speed_mbps: number;
  mtu: number | null;
}

export interface PartitionInfo {
  device: string;
  mountpoint: string;
  fstype: string;
  total: number | null;
  used: number | null;
  free: number | null;
  percent: number | null;
}

export interface MetricsSnapshot {
  ts: string;
  cpu: {
    percent: number;
    per_core: number[];
    count: number;
    physical: number;
    model: string;
    load: number[];
    temperature: number | null;
  };
  ram: {
    total: number;
    used: number;
    available: number;
    percent: number;
    swap_total: number;
    swap_used: number;
    swap_free: number;
    swap_percent: number;
  };
  disk: {
    total: number;
    used: number;
    free: number;
    percent: number;
    partitions: PartitionInfo[];
  };
  network: {
    in_bps: number;
    out_bps: number;
    total_in: number;
    total_out: number;
    interfaces: InterfaceInfo[];
  };
  uptime_seconds: number;
}

export interface HistoryPoint {
  ts: string;
  cpu: number;
  ram: number;
  disk: number;
  net_in: number;
  net_out: number;
  temperature: number | null;
  load1: number;
}

export interface SystemdUnit {
  name: string;
  unit: string;
  description: string;
  load_state: string;
  active_state: string;
  sub_state: string;
  unit_file_state: string;
  active: boolean;
  failed: boolean;
  main_pid: number | null;
  uptime_seconds: number | null;
  active_since: string | null;
  last_change: string | null;
  fragment_path?: string | null;
  working_directory?: string | null;
  memory_current?: number | null;
  tasks_current?: number | null;
  managed: boolean;
  error?: string;
}

export interface ServiceCard {
  key: 'minecraft' | 'discord' | 'playit' | 'nova' | string;
  name: string;
  unit: string;
  href: string;
  description: string;
  active: boolean;
  failed: boolean;
  state: string;
  sub_state: string;
  load_state: string;
  uptime_seconds: number | null;
  last_activity: string | null;
  active_since: string | null;
  main_pid: number | null;
  managed: boolean;
  error?: string;
}

export interface SystemInfo {
  hostname: string;
  os: string;
  kernel: string;
  architecture: string;
  cpu_model: string;
  cpu_cores_physical: number;
  cpu_cores_logical: number;
  ram_total: number;
  ram_available: number;
  ram_used: number;
  ram_percent: number;
  swap_total: number;
  swap_used: number;
  disk_total: number;
  disk_available: number;
  disk_used: number;
  disk_percent: number;
  ip_addresses: { ipv4: string | null; ipv6: string | null };
  interfaces: InterfaceInfo[];
  uptime_seconds: number;
  boot_time: string;
  fedora_version: string;
  temperature: number | null;
}

export interface OverviewResponse {
  info: SystemInfo;
  metrics: MetricsSnapshot | null;
  services: ServiceCard[];
  server_time: string;
  version: string;
}

export interface TaskMeta {
  id: string;
  kind: string;
  title: string;
  status: 'running' | 'success' | 'failed' | string;
  returncode: number | null;
  created_at: string;
  finished_at: string | null;
  created_by: string | null;
  error: string | null;
  line_count: number;
  lines?: string[];
}
