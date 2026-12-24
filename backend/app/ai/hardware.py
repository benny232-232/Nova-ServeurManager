"""Matériel réel du serveur et recommandation de modèles locaux (phase 3).

Aucun nom de modèle n'est codé en dur : la recommandation part du catalogue
réellement installé (ou du catalogue fourni par le moteur) et de la RAM libre,
en gardant une réserve pour Minecraft et les autres services.
"""
from __future__ import annotations

import os
import platform
import shutil
import subprocess
from dataclasses import dataclass
from typing import Any

# Réserve gardée pour le serveur de jeu et le système, en Mo.
DEFAULT_RESERVE_MB = 2048
# Marge de sécurité au-dessus de la taille annoncée du modèle.
MODEL_OVERHEAD_FACTOR = 1.25
# Part de la RAM libre utilisable par le moteur, au plus.
MAX_FREE_RAM_SHARE = 0.75


class HardwareError(Exception):
    """Lecture du matériel impossible."""


@dataclass(frozen=True)
class Recommendation:
    name: str
    size_bytes: int
    needed_mb: float
    fits: bool
    reason: str

    def as_dict(self) -> dict[str, Any]:
        return {
            "name": self.name,
            "size_bytes": self.size_bytes,
            "needed_mb": round(self.needed_mb),
            "fits": self.fits,
            "reason": self.reason,
        }


def _read_meminfo() -> dict[str, int] | None:
    try:
        with open("/proc/meminfo", encoding="ascii", errors="replace") as handle:
            values: dict[str, int] = {}
            for line in handle:
                key, _, rest = line.partition(":")
                number = rest.strip().split(" ")[0]
                if number.isdigit():
                    values[key] = int(number)
            return values or None
    except OSError:
        return None


def memory_snapshot(percent_used: float | None = None) -> dict[str, Any]:
    """RAM totale et libre en Mo. Utilise /proc/meminfo, puis psutil, puis rien."""
    meminfo = _read_meminfo()
    if meminfo and "MemTotal" in meminfo:
        total = meminfo["MemTotal"] / 1024.0
        available = meminfo.get("MemAvailable", meminfo.get("MemFree", 0)) / 1024.0
        return {"total_mb": round(total, 1), "available_mb": round(available, 1), "source": "procfs"}
    try:  # psutil si présent (installation Fedora standard)
        import psutil  # noqa: PLC0415 - import facultatif

        memory = psutil.virtual_memory()
        return {"total_mb": round(memory.total / 1024 / 1024, 1), "available_mb": round(memory.available / 1024 / 1024, 1), "source": "psutil"}
    except Exception:  # noqa: BLE001 - repli silencieux et honnête
        return {"total_mb": 0.0, "available_mb": 0.0, "source": "indisponible"}


def cpu_snapshot() -> dict[str, Any]:
    flags: list[str] = []
    try:
        with open("/proc/cpuinfo", encoding="ascii", errors="replace") as handle:
            for line in handle:
                if line.startswith("flags") or line.startswith("Features"):
                    flags = line.split(":", 1)[1].split()
                    break
    except OSError:
        flags = []
    model = platform.processor() or ""
    try:
        with open("/proc/cpuinfo", encoding="ascii", errors="replace") as handle:
            for line in handle:
                if line.startswith("model name"):
                    model = line.split(":", 1)[1].strip()
                    break
    except OSError:
        pass
    return {
        "cores": os.cpu_count() or 0,
        "avx2": "avx2" in {flag.lower() for flag in flags},
        "model": model,
        "architecture": platform.machine(),
    }


def gpu_snapshot() -> dict[str, Any]:
    """Détecte un GPU réel. Aucun GPU n'est supposé présent."""
    binary = shutil.which("nvidia-smi")
    if binary:
        try:
            completed = subprocess.run(
                [binary, "--query-gpu=name,memory.total", "--format=csv,noheader,nounits"],
                capture_output=True,
                text=True,
                timeout=2.5,
                check=False,
            )
        except (OSError, subprocess.TimeoutExpired):
            completed = None
        if completed is not None and completed.returncode == 0 and completed.stdout.strip():
            first = completed.stdout.strip().splitlines()[0].split(",")
            return {
                "vendor": "nvidia",
                "name": first[0].strip(),
                "memory_total_mb": float(first[1]) if len(first) > 1 and first[1].strip().replace(".", "", 1).isdigit() else None,
            }
    if os.path.exists("/opt/rocm/bin/rocminfo"):
        return {"vendor": "amd-rocm", "name": "ROCm détecté", "memory_total_mb": None}
    return {"vendor": "cpu", "name": "CPU seul", "memory_total_mb": None}


def disk_snapshot(path: str = "/var/lib/nova") -> dict[str, Any]:
    target = path if os.path.exists(path) else "/"
    try:
        usage = shutil.disk_usage(target)
    except OSError as exc:
        raise HardwareError(f"Espace disque illisible : {exc}") from exc
    return {
        "path": target,
        "total_gb": round(usage.total / 1024**3, 1),
        "free_gb": round(usage.free / 1024**3, 1),
    }


def snapshot(disk_path: str = "/var/lib/nova") -> dict[str, Any]:
    """Photo complète destinée à ``GET /api/ai/hardware``."""
    memory = memory_snapshot()
    return {
        "memory": memory,
        "cpu": cpu_snapshot(),
        "gpu": gpu_snapshot(),
        "disk": disk_snapshot(disk_path),
        "engine_hint": "gpu" if gpu_snapshot()["vendor"] != "cpu" else "cpu",
    }


def usable_memory_mb(available_mb: float, reserve_mb: float = DEFAULT_RESERVE_MB) -> float:
    """RAM que le moteur peut prendre sans étouffer Minecraft."""
    if available_mb <= 0:
        return 0.0
    free_after_reserve = max(available_mb - max(reserve_mb, 0.0), 0.0)
    return round(min(free_after_reserve, available_mb * MAX_FREE_RAM_SHARE), 1)


def recommend_models(
    catalog: list[dict[str, Any]],
    available_mb: float,
    reserve_mb: float = DEFAULT_RESERVE_MB,
    installed: set[str] | None = None,
) -> list[Recommendation]:
    """Classe le catalogue réel selon la RAM utilisable. Ne propose rien d'inventé."""
    budget = usable_memory_mb(available_mb, reserve_mb)
    known = installed or set()
    results: list[Recommendation] = []
    for entry in catalog:
        name = entry.get("name") or entry.get("model")
        if not isinstance(name, str) or not name:
            continue
        size_bytes = entry.get("size_bytes") or entry.get("size") or 0
        if not isinstance(size_bytes, (int, float)) or size_bytes <= 0:
            results.append(
                Recommendation(
                    name=name,
                    size_bytes=0,
                    needed_mb=0.0,
                    fits=False,
                    reason="taille inconnue : lancez le moteur pour la mesurer",
                )
            )
            continue
        needed_mb = round(size_bytes / 1024**2 * MODEL_OVERHEAD_FACTOR, 1)
        if budget <= 0:
            reason = "RAM libre inconnue ou insuffisante"
            fits = False
        elif needed_mb <= budget:
            fits = True
            reason = "tient dans la RAM libre en gardant la réserve pour Minecraft"
        else:
            fits = False
            reason = f"demande environ {round(needed_mb)} Mo, budget {round(budget)} Mo"
        if name in known:
            reason = "déjà installé — " + reason
        results.append(Recommendation(name=name, size_bytes=int(size_bytes), needed_mb=needed_mb, fits=fits, reason=reason))
    results.sort(key=lambda item: (not item.fits, item.needed_mb, item.name))
    return results
