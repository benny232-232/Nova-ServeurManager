"""Composants du PC : processeur, mémoire, carte mère, disques, cartes graphiques.

Lecture seule, sans privilège particulier : `/proc`, `/sys/class/dmi/id` et les
outils `lsblk`, `lspci`, `nvidia-smi` quand ils sont installés. Ce qui manque
reste `null` : la page affiche « — ».
"""
from __future__ import annotations

import json
import platform
import re
import shutil
import subprocess
from pathlib import Path
from typing import Any

DMI = Path("/sys/class/dmi/id")


def _read(path: str | Path) -> str | None:
    try:
        text = Path(path).read_text(encoding="utf-8", errors="replace").strip()
    except OSError:
        return None
    return text or None


def _run(command: list[str]) -> str | None:
    if not shutil.which(command[0]):
        return None
    try:
        result = subprocess.run(command, capture_output=True, text=True, timeout=8, check=False)
    except (OSError, subprocess.SubprocessError):
        return None
    return result.stdout if result.returncode == 0 else None


def _cpu() -> dict[str, Any]:
    text = _read("/proc/cpuinfo") or ""
    model: str | None = None
    frequency: float | None = None
    cache_kb: int | None = None
    pairs: set[tuple[str, str]] = set()
    blocks = [block for block in text.split("\n\n") if block.strip()]

    for block in blocks:
        fields: dict[str, str] = {}
        for line in block.splitlines():
            key, _, value = line.partition(":")
            fields[key.strip()] = value.strip()
        if model is None:
            model = fields.get("model name")
        if frequency is None and fields.get("cpu MHz"):
            try:
                frequency = float(fields["cpu MHz"])
            except ValueError:
                frequency = None
        if cache_kb is None and fields.get("cache size"):
            digits = re.match(r"(\d+)", fields["cache size"])
            if digits:
                cache_kb = int(digits.group(1))
        if fields.get("physical id") and fields.get("core id"):
            pairs.add((fields["physical id"], fields["core id"]))

    temperature = None
    try:
        from app.monitoring.collector import _read_cpu_temperature

        temperature = _read_cpu_temperature()
    except Exception:  # noqa: BLE001 - la température est facultative
        temperature = None

    return {
        "model": model,
        "cores": len(pairs) or None,
        "threads": len(blocks) or None,
        "frequency_mhz": frequency,
        "cache_kb": cache_kb,
        "architecture": platform.machine() or None,
        "temperature": temperature,
    }


def _memory() -> dict[str, Any]:
    text = _read("/proc/meminfo") or ""
    values: dict[str, int] = {}
    for line in text.splitlines():
        key, _, rest = line.partition(":")
        number = rest.strip().split(" ")[0] if rest.strip() else ""
        if number.isdigit():
            values[key] = int(number) * 1024

    total = values.get("MemTotal")
    available = values.get("MemAvailable")
    return {
        "total_bytes": total,
        "available_bytes": available,
        "used_bytes": (total - available) if total is not None and available is not None else None,
        "swap_total_bytes": values.get("SwapTotal"),
    }


def _system() -> dict[str, Any]:
    os_release: dict[str, str] = {}
    for line in (_read("/etc/os-release") or "").splitlines():
        key, _, value = line.partition("=")
        os_release[key.strip()] = value.strip().strip('"')

    return {
        "os": os_release.get("PRETTY_NAME"),
        "kernel": platform.release() or None,
        "architecture": platform.machine() or None,
        "hostname": platform.node() or None,
        "machine_vendor": _read(DMI / "sys_vendor"),
        "machine_model": _read(DMI / "product_name"),
        "board_vendor": _read(DMI / "board_vendor"),
        "board_name": _read(DMI / "board_name"),
        "bios_vendor": _read(DMI / "bios_vendor"),
        "bios_version": _read(DMI / "bios_version"),
        "bios_date": _read(DMI / "bios_date"),
    }


def _number(value: Any) -> int | None:
    if isinstance(value, bool):
        return None
    if isinstance(value, int):
        return value
    if isinstance(value, str) and value.strip().isdigit():
        return int(value.strip())
    return None


def _disks() -> list[dict[str, Any]]:
    text = _run(["lsblk", "-J", "-b", "-d", "-o", "NAME,MODEL,SIZE,ROTA"])
    if not text:
        return []
    try:
        data = json.loads(text)
    except ValueError:
        return []

    disks: list[dict[str, Any]] = []
    for item in data.get("blockdevices") or []:
        if not isinstance(item, dict):
            continue
        disks.append(
            {
                "name": item.get("name"),
                "model": (item.get("model") or "").strip() or None,
                "size_bytes": _number(item.get("size")),
                "rotational": bool(item.get("rota")),
            }
        )
    return disks


def _gpus() -> list[dict[str, Any]]:
    gpus: list[dict[str, Any]] = []

    for line in (_run(["lspci"]) or "").splitlines():
        lowered = line.lower()
        if not any(key in lowered for key in ("vga compatible controller", "3d controller", "display controller")):
            continue
        name = line.split(": ", 2)[-1].strip() if ": " in line else line.strip()
        gpus.append({"name": name, "memory_bytes": None, "driver": None, "source": "lspci"})

    nvidia = _run(["nvidia-smi", "--query-gpu=name,memory.total,driver_version", "--format=csv,noheader,nounits"])
    for line in (nvidia or "").splitlines():
        parts = [part.strip() for part in line.split(",")]
        if not parts or not parts[0]:
            continue
        memory = _number(parts[1]) if len(parts) > 1 else None
        gpus.append(
            {
                "name": parts[0],
                "memory_bytes": memory * 1024 * 1024 if memory is not None else None,
                "driver": parts[2] if len(parts) > 2 else None,
                "source": "nvidia-smi",
            }
        )
    return gpus


def _network() -> list[dict[str, Any]]:
    try:
        from app.monitoring.collector import get_interfaces

        return get_interfaces()
    except Exception:  # noqa: BLE001
        return []


def collect() -> dict[str, Any]:
    """Rassemble les composants du serveur."""
    return {
        "cpu": _cpu(),
        "memory": _memory(),
        "system": _system(),
        "disks": _disks(),
        "gpus": _gpus(),
        "network": _network(),
    }
