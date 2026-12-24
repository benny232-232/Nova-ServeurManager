"""Collecte des métriques système (psutil + /proc + /sys)."""
from __future__ import annotations

import asyncio
import os
import platform
import socket
import time
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import Any

import psutil
from sqlalchemy import delete, select

from app.core.config import get_settings
from app.database.base import get_session_factory
from app.database.models import MetricSample
from app.services.hub import hub


def _iso_now() -> str:
    return datetime.now(timezone.utc).isoformat()


def read_os_release() -> dict[str, str]:
    data: dict[str, str] = {}
    try:
        for line in Path("/etc/os-release").read_text(encoding="utf-8", errors="replace").splitlines():
            if "=" in line and not line.startswith("#"):
                key, value = line.split("=", 1)
                data[key.strip()] = value.strip().strip('"')
    except OSError:
        pass
    return data


def get_os_name() -> str:
    release = read_os_release()
    return release.get("PRETTY_NAME") or release.get("NAME") or platform.system() or "Linux"


def get_fedora_version() -> str:
    release = read_os_release()
    return release.get("VERSION_ID") or release.get("VERSION") or release.get("PRETTY_NAME", "Inconnu")


def get_kernel() -> str:
    try:
        return platform.release()
    except Exception:
        return "Inconnu"


def get_cpu_model() -> str:
    try:
        text = Path("/proc/cpuinfo").read_text(encoding="utf-8", errors="replace")
        for line in text.splitlines():
            if line.lower().startswith(("model name", "hardware", "processor\t:")):
                if ":" in line:
                    value = line.split(":", 1)[1].strip()
                    if value and not value.isdigit():
                        return value
        for line in text.splitlines():
            if line.lower().startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or "Inconnu"


def _read_cpu_temperature() -> float | None:
    # 1) psutil (coretemp, k10temp, zenpower, cpu_thermal...)
    try:
        temps = psutil.sensors_temperatures() or {}
        preferred = ["coretemp", "k10temp", "zenpower", "cpu_thermal", "soc_thermal", "acpitz"]
        for name in preferred:
            entries = temps.get(name)
            if entries:
                values = [e.current for e in entries if e.current and e.current > 0]
                if values:
                    return round(float(max(values)), 1)
        for entries in temps.values():
            values = [e.current for e in entries if e.current and e.current > 0]
            if values:
                return round(float(max(values)), 1)
    except Exception:
        pass
    # 2) /sys/class/thermal
    try:
        for zone in sorted(Path("/sys/class/thermal").glob("thermal_zone*")):
            try:
                ztype = (zone / "type").read_text().strip().lower()
                raw = float((zone / "temp").read_text().strip())
            except (OSError, ValueError):
                continue
            if any(k in ztype for k in ("cpu", "x86_pkg_temp", "coretemp", "k10temp", "soc")):
                value = raw / 1000 if raw > 500 else raw
                if 0 < value < 150:
                    return round(value, 1)
    except Exception:
        pass
    # 3) /sys/class/hwmon
    try:
        for hwmon in sorted(Path("/sys/class/hwmon").glob("hwmon*")):
            for temp_file in sorted(hwmon.glob("temp*_input")):
                try:
                    raw = float(temp_file.read_text().strip())
                    value = raw / 1000 if raw > 500 else raw
                    if 0 < value < 150:
                        return round(value, 1)
                except (OSError, ValueError):
                    continue
    except Exception:
        pass
    return None


def get_interfaces() -> list[dict[str, Any]]:
    result: list[dict[str, Any]] = []
    try:
        addrs = psutil.net_if_addrs()
        stats = psutil.net_if_stats()
    except Exception:
        return result
    for name, entries in addrs.items():
        ipv4 = [e.address for e in entries if e.family == socket.AF_INET]
        ipv6 = [e.address.split("%")[0] for e in entries if e.family == socket.AF_INET6]
        mac = next((e.address for e in entries if getattr(psutil, "AF_LINK", None) == e.family), None)
        if mac is None:
            import psutil as _ps

            for e in entries:
                if e.family == _ps.AF_LINK:
                    mac = e.address
                    break
        st = stats.get(name)
        result.append(
            {
                "name": name,
                "ipv4": ipv4,
                "ipv6": ipv6,
                "mac": mac,
                "is_up": bool(st.isup) if st else False,
                "speed_mbps": st.speed if st else 0,
                "mtu": st.mtu if st else None,
            }
        )
    result.sort(key=lambda i: (not i["is_up"], i["name"]))
    return result


def get_primary_ips() -> dict[str, Any]:
    ipv4 = None
    ipv6 = None
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.settimeout(0.3)
            s.connect(("192.0.2.1", 80))  # adresse de documentation, aucun paquet envoyé
            ipv4 = s.getsockname()[0]
    except OSError:
        pass
    ifaces = get_interfaces()
    if not ipv4:
        for iface in ifaces:
            if iface["is_up"] and iface["ipv4"]:
                ipv4 = next((a for a in iface["ipv4"] if not a.startswith("127.")), iface["ipv4"][0])
                break
    for iface in ifaces:
        if iface["is_up"] and iface["name"] != "lo":
            candidate = next((a for a in iface["ipv6"] if not a.startswith("fe80") and a != "::1"), None)
            if candidate:
                ipv6 = candidate
                break
    return {"ipv4": ipv4, "ipv6": ipv6}


def get_partitions() -> list[dict[str, Any]]:
    parts: list[dict[str, Any]] = []
    try:
        for part in psutil.disk_partitions(all=False):
            usage = None
            try:
                usage = psutil.disk_usage(part.mountpoint)
            except (PermissionError, OSError):
                pass
            parts.append(
                {
                    "device": part.device,
                    "mountpoint": part.mountpoint,
                    "fstype": part.fstype,
                    "total": usage.total if usage else None,
                    "used": usage.used if usage else None,
                    "free": usage.free if usage else None,
                    "percent": usage.percent if usage else None,
                }
            )
    except Exception:
        pass
    return parts


def collect_processes() -> list[dict[str, Any]]:
    """Liste des processus (pour la page Monitoring)."""
    processes: list[dict[str, Any]] = []
    for proc in psutil.process_iter(
        ["pid", "ppid", "name", "username", "cpu_percent", "memory_percent", "memory_info", "status", "create_time", "cmdline"]
    ):
        try:
            info = proc.info
            mem_rss = info["memory_info"].rss if info.get("memory_info") else 0
            cmdline = info.get("cmdline") or []
            cmd = " ".join(cmdline)[:300] if cmdline else (info.get("name") or "")
            processes.append(
                {
                    "pid": info["pid"],
                    "ppid": info.get("ppid"),
                    "name": info.get("name") or "",
                    "username": info.get("username") or "",
                    "cpu": round(float(info.get("cpu_percent") or 0.0), 1),
                    "memory": round(float(info.get("memory_percent") or 0.0), 2),
                    "memory_rss": mem_rss,
                    "status": info.get("status") or "",
                    "created": info.get("create_time"),
                    "cmdline": cmd,
                }
            )
        except (psutil.NoSuchProcess, psutil.AccessDenied, psutil.ZombieProcess):
            continue
    processes.sort(key=lambda p: (-p["cpu"], -p["memory_rss"]))
    return processes


def get_process_tree_usage(pid: int | None) -> dict[str, Any]:
    """CPU et RAM agrégés d'un processus et de ses enfants."""
    if not pid:
        return {"pid": None, "cpu": 0.0, "memory": 0, "memory_percent": 0.0, "process_name": None, "children": []}
    try:
        root = psutil.Process(pid)
        procs = [root, *root.children(recursive=True)]
    except (psutil.NoSuchProcess, psutil.AccessDenied):
        return {"pid": pid, "cpu": 0.0, "memory": 0, "memory_percent": 0.0, "process_name": None, "children": []}
    cpu = 0.0
    memory = 0
    children: list[dict[str, Any]] = []
    name = None
    try:
        name = root.name()
    except (psutil.NoSuchProcess, psutil.AccessDenied):
        pass
    for p in procs:
        try:
            with p.oneshot():
                cpu += float(p.cpu_percent(interval=None))
                mem = p.memory_info().rss
                memory += mem
                if p.pid != pid:
                    children.append({"pid": p.pid, "name": p.name()})
        except (psutil.NoSuchProcess, psutil.AccessDenied, psutil.ZombieProcess):
            continue
    total = psutil.virtual_memory().total or 1
    return {
        "pid": pid,
        "cpu": round(cpu, 1),
        "memory": memory,
        "memory_percent": round(memory / total * 100, 2),
        "process_name": name,
        "children": children,
        "process_count": len(procs),
    }


def get_system_info() -> dict[str, Any]:
    vm = psutil.virtual_memory()
    disk = psutil.disk_usage("/")
    boot = psutil.boot_time()
    ips = get_primary_ips()
    return {
        "hostname": socket.gethostname(),
        "os": get_os_name(),
        "kernel": get_kernel(),
        "architecture": platform.machine(),
        "cpu_model": get_cpu_model(),
        "cpu_cores_physical": psutil.cpu_count(logical=False) or 0,
        "cpu_cores_logical": psutil.cpu_count(logical=True) or 0,
        "ram_total": vm.total,
        "ram_available": vm.available,
        "ram_used": vm.used,
        "ram_percent": vm.percent,
        "swap_total": psutil.swap_memory().total,
        "swap_used": psutil.swap_memory().used,
        "disk_total": disk.total,
        "disk_available": disk.free,
        "disk_used": disk.used,
        "disk_percent": disk.percent,
        "ip_addresses": ips,
        "interfaces": get_interfaces(),
        "uptime_seconds": max(0.0, time.time() - boot),
        "boot_time": datetime.fromtimestamp(boot, timezone.utc).isoformat(),
        "fedora_version": get_fedora_version(),
        "temperature": _read_cpu_temperature(),
    }


class MetricsCollector:
    """Échantillonneur de métriques ; à appeler périodiquement dans un thread."""

    def __init__(self) -> None:
        self._last_net: Any = None
        self._last_net_ts: float | None = None
        self._last_parts_ts = 0.0
        self._cached_parts: list[dict[str, Any]] = []
        try:
            psutil.cpu_percent(interval=None)
            psutil.cpu_percent(interval=None, percpu=True)
            for p in psutil.process_iter():
                try:
                    p.cpu_percent(interval=None)
                except Exception:
                    pass
        except Exception:
            pass

    def collect(self) -> dict[str, Any]:
        now = time.monotonic()
        cpu_percent = float(psutil.cpu_percent(interval=None))
        per_core = [round(float(c), 1) for c in psutil.cpu_percent(interval=None, percpu=True)]
        vm = psutil.virtual_memory()
        sm = psutil.swap_memory()
        try:
            disk = psutil.disk_usage("/")
            disk_data = {"total": disk.total, "used": disk.used, "free": disk.free, "percent": disk.percent}
        except OSError:
            disk_data = {"total": 0, "used": 0, "free": 0, "percent": 0.0}
        try:
            net = psutil.net_io_counters()
            total_in, total_out = net.bytes_recv, net.bytes_sent
            in_bps = out_bps = 0.0
            if self._last_net is not None and self._last_net_ts is not None:
                dt = max(1e-6, now - self._last_net_ts)
                in_bps = max(0.0, (net.bytes_recv - self._last_net.bytes_recv) / dt)
                out_bps = max(0.0, (net.bytes_sent - self._last_net.bytes_sent) / dt)
            self._last_net = net
            self._last_net_ts = now
        except Exception:
            total_in = total_out = 0
            in_bps = out_bps = 0.0
        if now - self._last_parts_ts > 15:
            self._cached_parts = get_partitions()
            self._last_parts_ts = now
        try:
            load = list(os.getloadavg())
        except OSError:
            load = [0.0, 0.0, 0.0]
        return {
            "ts": _iso_now(),
            "cpu": {
                "percent": round(cpu_percent, 1),
                "per_core": per_core,
                "count": psutil.cpu_count(logical=True) or len(per_core),
                "physical": psutil.cpu_count(logical=False) or 0,
                "model": get_cpu_model(),
                "load": [round(x, 2) for x in load],
                "temperature": _read_cpu_temperature(),
            },
            "ram": {
                "total": vm.total,
                "used": vm.used,
                "available": vm.available,
                "percent": round(float(vm.percent), 1),
                "swap_total": sm.total,
                "swap_used": sm.used,
                "swap_free": sm.free,
                "swap_percent": round(float(sm.percent), 1),
            },
            "disk": {**disk_data, "percent": round(float(disk_data["percent"]), 1), "partitions": self._cached_parts},
            "network": {
                "in_bps": round(in_bps, 1),
                "out_bps": round(out_bps, 1),
                "total_in": total_in,
                "total_out": total_out,
                "interfaces": get_interfaces(),
            },
            "uptime_seconds": max(0.0, time.time() - psutil.boot_time()),
        }


class MonitoringService:
    def __init__(self) -> None:
        self.collector = MetricsCollector()
        self.latest: dict[str, Any] | None = None
        self._task: asyncio.Task | None = None
        self._stop = asyncio.Event()
        self._ticks = 0
        self._persist_every = 1

    async def start(self) -> None:
        settings = get_settings()
        self._stop = asyncio.Event()
        interval = max(0.5, settings.metrics_interval_seconds)
        self._persist_every = max(1, int(round(settings.metrics_persist_seconds / interval)))
        self._task = asyncio.create_task(self._run(), name="nova-metrics")

    async def stop(self) -> None:
        self._stop.set()
        if self._task:
            self._task.cancel()
            try:
                await self._task
            except (asyncio.CancelledError, Exception):
                pass
            self._task = None

    async def _run(self) -> None:
        while not self._stop.is_set():
            try:
                data = await asyncio.to_thread(self.collector.collect)
                self.latest = data
                await hub.broadcast({"type": "metrics", "data": data})
                self._ticks += 1
                if self._ticks % self._persist_every == 0:
                    await asyncio.to_thread(self._save_sample, data)
                    if self._ticks % (self._persist_every * 30) == 0:
                        await asyncio.to_thread(self.prune)
            except asyncio.CancelledError:
                raise
            except Exception:
                pass
            try:
                await asyncio.wait_for(self._stop.wait(), timeout=max(0.5, get_settings().metrics_interval_seconds))
            except asyncio.TimeoutError:
                continue

    def _save_sample(self, data: dict[str, Any]) -> None:
        try:
            factory = get_session_factory()
            with factory() as db:
                db.add(
                    MetricSample(
                        ts=datetime.now(timezone.utc),
                        cpu=float(data["cpu"]["percent"]),
                        ram_percent=float(data["ram"]["percent"]),
                        ram_used=float(data["ram"]["used"]),
                        ram_total=float(data["ram"]["total"]),
                        swap_percent=float(data["ram"]["swap_percent"]),
                        disk_percent=float(data["disk"]["percent"]),
                        disk_used=float(data["disk"]["used"]),
                        disk_total=float(data["disk"]["total"]),
                        net_in=float(data["network"]["in_bps"]),
                        net_out=float(data["network"]["out_bps"]),
                        temperature=data["cpu"].get("temperature"),
                        load1=float(data["cpu"]["load"][0]) if data["cpu"].get("load") else 0.0,
                    )
                )
                db.commit()
        except Exception:
            pass

    def prune(self) -> None:
        try:
            settings = get_settings()
            cutoff = datetime.now(timezone.utc) - timedelta(hours=settings.metrics_retention_hours)
            factory = get_session_factory()
            with factory() as db:
                db.execute(delete(MetricSample).where(MetricSample.ts < cutoff))
                db.commit()
        except Exception:
            pass

    def history(self, hours: float = 1.0) -> list[dict[str, Any]]:
        hours = max(0.05, min(float(hours), 168.0))
        cutoff = datetime.now(timezone.utc) - timedelta(hours=hours)
        factory = get_session_factory()
        with factory() as db:
            rows = list(
                db.scalars(
                    select(MetricSample).where(MetricSample.ts >= cutoff).order_by(MetricSample.ts.asc())
                ).all()
            )
        points = [
            {
                "ts": (r.ts.replace(tzinfo=timezone.utc) if r.ts.tzinfo is None else r.ts).isoformat(),
                "cpu": round(r.cpu, 1),
                "ram": round(r.ram_percent, 1),
                "disk": round(r.disk_percent, 1),
                "net_in": round(r.net_in, 1),
                "net_out": round(r.net_out, 1),
                "temperature": r.temperature,
                "load1": round(r.load1, 2),
            }
            for r in rows
        ]
        # Sous-échantillonnage si trop de points (max ~600 pour les graphiques).
        if len(points) > 600:
            step = max(1, len(points) // 600)
            points = points[::step]
        return points

    async def get_latest(self) -> dict[str, Any]:
        if self.latest is None:
            self.latest = await asyncio.to_thread(self.collector.collect)
        return self.latest
