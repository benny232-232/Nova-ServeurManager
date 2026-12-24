"""Outils réseau : état des interfaces, pare-feu, Tailscale, ping, DNS, HTTP, TCP."""
from __future__ import annotations

import asyncio
import ipaddress
import json
import os
import re
import shutil
import socket
import time
from pathlib import Path
from typing import Any
from urllib.parse import urlparse

import httpx
import psutil

from app.core.config import get_settings
from app.monitoring.collector import get_interfaces, get_primary_ips
from app.services import command_runner as cr
from app.services.command_runner import error_summary
from app.services.secrets_filter import redact_secrets

HOST_RE = re.compile(r"^(?=.{1,253}$)[A-Za-z0-9](?:[A-Za-z0-9._-]*[A-Za-z0-9])?$")


class NetworkToolError(Exception):
    def __init__(self, message: str, status_code: int = 400) -> None:
        super().__init__(message)
        self.message = message
        self.status_code = status_code


def validate_host(target: str) -> str:
    if not isinstance(target, str):
        raise NetworkToolError("Cible invalide.")
    target = target.strip()
    if not target or len(target) > 253 or target.startswith("-"):
        raise NetworkToolError("Cible invalide.")
    try:
        ipaddress.ip_address(target)
        return target
    except ValueError:
        pass
    if not HOST_RE.match(target) or ".." in target:
        raise NetworkToolError("Nom d'hôte ou adresse IP invalide.")
    return target


def default_gateway() -> str | None:
    try:
        for line in Path("/proc/net/route").read_text(encoding="utf-8", errors="replace").splitlines()[1:]:
            fields = line.split()
            if len(fields) >= 3 and fields[1] == "00000000":
                raw = fields[2]
                if len(raw) == 8:
                    octets = [str(int(raw[i : i + 2], 16)) for i in (6, 4, 2, 0)]
                    return ".".join(octets)
    except OSError:
        pass
    return None


def dns_servers() -> list[str]:
    servers: list[str] = []
    try:
        for line in Path("/etc/resolv.conf").read_text(encoding="utf-8", errors="replace").splitlines():
            stripped = line.strip()
            if stripped.startswith("nameserver"):
                parts = stripped.split()
                if len(parts) >= 2 and parts[1] not in servers:
                    servers.append(parts[1])
    except OSError:
        pass
    return servers


def _extract_tailscale(data: dict[str, Any]) -> dict[str, Any]:
    self_info = data.get("Self") or {}
    peers = data.get("Peer") or {}
    online_peers = 0
    if isinstance(peers, dict):
        for peer in peers.values():
            if isinstance(peer, dict) and peer.get("Online"):
                online_peers += 1
    return {
        "installed": True,
        "connected": data.get("BackendState") == "Running",
        "backend_state": data.get("BackendState") or "Unknown",
        "hostname": self_info.get("HostName"),
        "dns_name": self_info.get("DNSName"),
        "ips": self_info.get("TailscaleIPs") or [],
        "online_peers": online_peers,
        "peer_count": len(peers) if isinstance(peers, dict) else 0,
        "magic_dns": data.get("MagicDNSSuffix"),
    }


async def tailscale_status() -> dict[str, Any]:
    settings = get_settings()
    binary = shutil.which(settings.tailscale_bin) or (settings.tailscale_bin if os.path.exists(settings.tailscale_bin) else None)
    if not binary:
        return {"installed": False, "connected": False, "error": "Tailscale n'est pas installé sur ce serveur."}
    attempts = [[*cr.sudo_prefix(), binary, "status", "--json"], [binary, "status", "--json"]]
    last_error = "Réponse Tailscale illisible."
    for args in attempts:
        res = await cr.run_command(args, timeout=6)
        if res.ok and res.stdout.strip().startswith("{"):
            try:
                data = json.loads(res.stdout)
                result = _extract_tailscale(data)
                result["error"] = None
                return result
            except (ValueError, TypeError):
                continue
        last_error = redact_secrets(error_summary(res))
        # Ne réessayer sans sudo que si l'échec vient de sudo
        if "password is required" not in (res.stderr or "").lower() and "a password is required" not in (res.stderr or "").lower():
            if "sudo:" not in (res.stderr or "").lower():
                break
    return {"installed": True, "connected": False, "error": last_error}


async def _firewall_overview() -> dict[str, Any]:
    settings = get_settings()
    binary = shutil.which(settings.firewall_cmd_bin) or (settings.firewall_cmd_bin if os.path.exists(settings.firewall_cmd_bin) else None)
    if not binary:
        return {"available": False, "running": False, "state": "absent", "output": None, "error": "firewall-cmd n'est pas installé."}
    state = await cr.run_command([*cr.sudo_prefix(), binary, "--state"], timeout=8)
    if not state.ok:
        return {
            "available": True,
            "running": False,
            "state": "unknown",
            "output": None,
            "error": redact_secrets(error_summary(state)),
        }
    running = state.stdout.strip().lower() == "running"
    output = None
    if running:
        listing = await cr.run_command([*cr.sudo_prefix(), binary, "--list-all"], timeout=8)
        output = redact_secrets(listing.stdout.strip())[:6000] if listing.ok else redact_secrets(error_summary(listing))
    return {"available": True, "running": running, "state": state.stdout.strip(), "output": output, "error": None}


async def run_diagnostic(key: str) -> dict[str, Any]:
    settings = get_settings()
    commands: dict[str, list[str]] = {
        "ip_addr": ["ip", "-color=never", "addr"],
        "ip_route": ["ip", "-color=never", "route"],
        "nmcli": ["nmcli", "device", "status"],
        "ss": [*cr.sudo_prefix(), settings.ss_bin, "-tulpn"],
        "firewall": [*cr.sudo_prefix(), settings.firewall_cmd_bin, "--list-all"],
        "resolvectl": ["resolvectl", "status"],
        "tailscale": [*cr.sudo_prefix(), settings.tailscale_bin, "status"],
    }
    if key not in commands:
        raise NetworkToolError("Diagnostic inconnu.")
    started = time.monotonic()
    if key == "tailscale":
        ts = await tailscale_status()
        return {
            "command": key,
            "ok": bool(ts.get("installed")) and ts.get("error") is None,
            "output": redact_secrets(json.dumps(ts, ensure_ascii=False, indent=2)),
            "error": ts.get("error"),
            "duration_ms": round((time.monotonic() - started) * 1000, 1),
        }
    res = await cr.run_command(commands[key], timeout=15)
    output = redact_secrets((res.stdout or "").rstrip())[:15000]
    error = None
    if not res.ok:
        error = redact_secrets(error_summary(res))
        # Repli sans sudo pour les commandes qui n'en ont pas besoin
        if key in ("ss", "firewall") and "password is required" in (res.stderr or "").lower():
            fallback = await cr.run_command(commands[key][2:] if settings.use_sudo else commands[key], timeout=15)
            if fallback.ok or fallback.stdout:
                output = redact_secrets((fallback.stdout or "").rstrip())[:15000]
                error = None if fallback.ok else error
    return {
        "command": key,
        "ok": res.ok or bool(output and error is None),
        "output": output,
        "error": error,
        "duration_ms": round((time.monotonic() - started) * 1000, 1),
    }


async def active_connections() -> list[dict[str, Any]]:
    def _collect() -> list[dict[str, Any]]:
        items: list[dict[str, Any]] = []
        try:
            conns = psutil.net_connections(kind="inet")
        except (psutil.AccessDenied, OSError):
            return items
        for c in conns:
            laddr = f"{c.laddr.ip}:{c.laddr.port}" if c.laddr else None
            raddr = f"{c.raddr.ip}:{c.raddr.port}" if c.raddr else None
            items.append({"fd": c.fd, "type": "tcp" if c.type == socket.SOCK_STREAM else "udp", "local": laddr, "remote": raddr, "status": c.status, "pid": c.pid})
        items.sort(key=lambda x: (x["status"] != "LISTEN", x["local"] or ""))
        return items

    return await asyncio.to_thread(_collect)


async def get_network_overview() -> dict[str, Any]:
    ips = await asyncio.to_thread(get_primary_ips)
    interfaces = await asyncio.to_thread(get_interfaces)
    gateway = await asyncio.to_thread(default_gateway)
    dns = await asyncio.to_thread(dns_servers)
    conns = await active_connections()
    firewall = await _firewall_overview()
    tailscale = await tailscale_status()
    ethernet = [
        {"name": i["name"], "is_up": i["is_up"], "speed_mbps": i["speed_mbps"], "ipv4": i["ipv4"]}
        for i in interfaces
        if i["name"] != "lo" and not i["name"].startswith(("docker", "veth", "br-", "virbr", "tailscale"))
    ]
    return {
        "hostname": socket.gethostname(),
        "ipv4": ips.get("ipv4"),
        "ipv6": ips.get("ipv6"),
        "gateway": gateway,
        "dns": dns,
        "interfaces": interfaces,
        "ethernet": ethernet,
        "active_connections_count": len(conns),
        "listening_ports": len([c for c in conns if c["status"] == "LISTEN"]),
        "firewall": firewall,
        "tailscale": tailscale,
    }


def _http_preview(response: httpx.Response) -> str:
    content_type = response.headers.get("content-type", "")
    if "text" in content_type or "json" in content_type or "xml" in content_type or "javascript" in content_type:
        try:
            return response.text[:1500]
        except Exception:
            return ""
    return ""


async def run_tool(tool: str, target: str = "", port: int | None = None) -> dict[str, Any]:
    started = time.monotonic()
    if tool == "ping":
        host = validate_host(target)
        ping_bin = shutil.which("ping")
        if not ping_bin:
            raise NetworkToolError("La commande ping n'est pas installée sur le serveur.", 503)
        res = await cr.run_command([ping_bin, "-c", "4", "-W", "2", host], timeout=20)
        return {
            "tool": "ping", "target": host, "ok": res.ok,
            "output": redact_secrets(res.output.strip())[:8000],
            "error": None if res.ok else redact_secrets(error_summary(res)),
            "duration_ms": round((time.monotonic() - started) * 1000, 1),
        }
    if tool == "dns":
        host = validate_host(target)
        try:
            infos = await asyncio.to_thread(socket.getaddrinfo, host, None, 0, socket.SOCK_STREAM)
        except socket.gaierror as exc:
            return {"tool": "dns", "target": host, "ok": False, "output": "", "error": f"Résolution DNS impossible : {exc}", "duration_ms": round((time.monotonic() - started) * 1000, 1), "addresses": []}
        addresses: list[str] = []
        for family, _type, _proto, _canon, sockaddr in infos:
            ip = sockaddr[0]
            if ip not in addresses:
                addresses.append(f"{'IPv4' if family == socket.AF_INET else 'IPv6'} : {ip}")
        return {"tool": "dns", "target": host, "ok": True, "output": "\n".join([f"{host} :"] + addresses), "error": None, "duration_ms": round((time.monotonic() - started) * 1000, 1), "addresses": addresses}
    if tool == "http":
        if not isinstance(target, str) or not target.strip():
            raise NetworkToolError("URL requise.")
        url = target.strip()
        parsed = urlparse(url)
        if parsed.scheme not in ("http", "https") or not parsed.netloc or parsed.username or parsed.password:
            raise NetworkToolError("URL invalide (http:// ou https:// uniquement, sans identifiants).")
        try:
            async with httpx.AsyncClient(follow_redirects=True, max_redirects=4, timeout=httpx.Timeout(10.0, connect=6.0), verify=True) as client:
                async with client.stream("GET", url) as response:
                    chunks = b""
                    async for chunk in response.aiter_bytes():
                        chunks += chunk
                        if len(chunks) >= 4096:
                            break
                    raw_preview = chunks[:1500].decode("utf-8", "replace")
                    ok = response.status_code < 500
                    return {
                        "tool": "http", "target": url, "ok": ok,
                        "output": f"HTTP {response.status_code} {response.reason_phrase}\nURL finale : {response.url}\nDurée : {response.elapsed.total_seconds() * 1000:.0f} ms\nServeur : {response.headers.get('server', 'n/a')}\nType : {response.headers.get('content-type', 'n/a')}\n\n{redact_secrets(raw_preview)}",
                        "error": None if ok else f"Le serveur a répondu avec le code HTTP {response.status_code}.",
                        "duration_ms": round((time.monotonic() - started) * 1000, 1),
                        "status_code": response.status_code,
                    }
        except httpx.HTTPError as exc:
            return {"tool": "http", "target": url, "ok": False, "output": "", "error": f"Échec de la requête HTTP : {redact_secrets(str(exc))}", "duration_ms": round((time.monotonic() - started) * 1000, 1)}
    if tool == "tcp":
        host = validate_host(target)
        try:
            port_int = int(port) if port is not None else 0
        except (TypeError, ValueError) as exc:
            raise NetworkToolError("Port invalide.") from exc
        if not (1 <= port_int <= 65535):
            raise NetworkToolError("Le port doit être compris entre 1 et 65535.")
        try:
            reader, writer = await asyncio.wait_for(asyncio.open_connection(host, port_int), timeout=6)
            writer.close()
            try:
                await writer.wait_closed()
            except Exception:
                pass
            ms = round((time.monotonic() - started) * 1000, 1)
            return {"tool": "tcp", "target": f"{host}:{port_int}", "ok": True, "output": f"Connexion TCP réussie vers {host}:{port_int} en {ms} ms.", "error": None, "duration_ms": ms}
        except (OSError, asyncio.TimeoutError) as exc:
            ms = round((time.monotonic() - started) * 1000, 1)
            return {"tool": "tcp", "target": f"{host}:{port_int}", "ok": False, "output": "", "error": f"Connexion impossible : {exc or 'délai dépassé'}", "duration_ms": ms}
    raise NetworkToolError("Outil réseau inconnu.")
