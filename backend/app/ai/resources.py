"""Ressources matérielles utilisées par NOVA AI Studio (CPU, RAM, GPU, stockage, limites)."""
from __future__ import annotations

import os
import platform
import shutil
import socket
import subprocess
from typing import Any

import psutil

from app.ai.paths import ai_root, dir_size_bytes
from app.core.config import get_settings


def _gpu_info() -> list[dict[str, Any]]:
    """Détecte un éventuel GPU NVIDIA via nvidia-smi. Aucun GPU n'est jamais supposé présent."""
    binary = shutil.which("nvidia-smi")
    if not binary:
        return []
    try:
        completed = subprocess.run(
            [binary, "--query-gpu=name,memory.total,memory.used,utilization.gpu", "--format=csv,noheader,nounits"],
            capture_output=True,
            text=True,
            timeout=2.5,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired):
        return []
    if completed.returncode != 0:
        return []
    gpus: list[dict[str, Any]] = []
    for line in completed.stdout.strip().splitlines()[:4]:
        parts = [p.strip() for p in line.split(",")]
        if len(parts) < 4:
            continue
        try:
            total = float(parts[1])
            used = float(parts[2])
            util = float(parts[3])
        except ValueError:
            continue
        gpus.append(
            {
                "name": parts[0],
                "memory_total_mb": round(total, 1),
                "memory_used_mb": round(used, 1),
                "memory_percent": round((used / total) * 100.0, 1) if total > 0 else 0.0,
                "utilization_percent": round(util, 1),
            }
        )
    return gpus


def resources_snapshot() -> dict[str, Any]:
    settings = get_settings()
    from app.ai.runner import runner
    from app.ai.training import training_manager

    root = ai_root()
    cpu_percent = psutil.cpu_percent(interval=0.1)
    per_cpu = psutil.cpu_percent(percpu=True, interval=None)
    memory = psutil.virtual_memory()
    swap = psutil.swap_memory()
    try:
        disk = psutil.disk_usage(str(root))
        disk_info = {"path": str(root), "total": disk.total, "used": disk.used, "free": disk.free, "percent": disk.percent}
    except OSError:
        disk_info = {"path": str(root), "total": 0, "used": 0, "free": 0, "percent": 0.0}
    try:
        load = list(os.getloadavg())
    except (OSError, AttributeError):
        load = [0.0, 0.0, 0.0]
    storage_used = dir_size_bytes(root, skip={".venv", "node_modules", "__pycache__"})
    storage_total = dir_size_bytes(root, max_files=50000)
    gpus = _gpu_info()
    active_jobs = [job.summary() for job in runner._jobs.values() if job.status in ("running", "pending")]  # noqa: SLF001
    active_runs = []
    with training_manager._lock:  # noqa: SLF001
        for run in training_manager._runs.values():  # noqa: SLF001
            if run.status in ("pending", "running", "paused", "stopping"):
                active_runs.append({"id": run.id, "project_id": run.project_id, "status": run.status, "epoch": run.epoch, "total_epochs": run.total_epochs})
    process = psutil.Process(os.getpid())
    try:
        proc_memory = process.memory_info().rss
        proc_cpu = process.cpu_percent(interval=None)
    except psutil.Error:
        proc_memory, proc_cpu = 0, 0.0
    return {
        "hostname": socket.gethostname(),
        "platform": f"{platform.system()} {platform.release()}",
        "cpu": {
            "percent": round(cpu_percent, 1),
            "per_core": [round(v, 1) for v in per_cpu],
            "cores_logical": psutil.cpu_count(logical=True),
            "cores_physical": psutil.cpu_count(logical=False),
            "load_average": [round(v, 2) for v in load],
        },
        "memory": {
            "total": memory.total,
            "available": memory.available,
            "used": memory.used,
            "percent": round(memory.percent, 1),
            "swap_total": swap.total,
            "swap_used": swap.used,
        },
        "gpu": {
            "available": len(gpus) > 0,
            "devices": gpus,
            "reason": None if gpus else "Aucun GPU NVIDIA/CUDA détecté : les calculs utilisent le processeur (NumPy).",
        },
        "storage": {
            "ai_dir": str(root),
            "ai_used_bytes": storage_used,
            "ai_total_bytes": storage_total,
            "disk": disk_info,
        },
        "process": {
            "pid": os.getpid(),
            "rss_bytes": proc_memory,
            "cpu_percent": round(proc_cpu, 1),
            "threads": process.num_threads(),
            "nice": os.nice(0),
        },
        "tasks": {
            "active_scripts": active_jobs,
            "active_trainings": active_runs,
            "active_total": len(active_jobs) + len(active_runs),
            "running_jobs": [*[j["id"] for j in active_jobs], *[r["id"] for r in active_runs]],
        },
        "limits": {
            "max_concurrent_jobs": settings.ai_max_concurrent_jobs,
            "max_memory_mb": settings.ai_max_memory_mb,
            "job_cpu_seconds": settings.ai_job_cpu_seconds,
            "job_timeout_seconds": settings.ai_job_timeout_seconds,
            "max_threads": settings.ai_max_threads,
            "nice": settings.ai_nice,
            "max_file_kb": settings.ai_max_file_kb,
            "max_upload_mb": settings.ai_max_upload_mb,
            "max_dataset_rows": settings.ai_max_dataset_rows,
            "max_epochs": settings.ai_max_epochs,
        },
        "recommendations": [
            "Serveur cible : Intel Core i5-6200, 16 Go de RAM, SSD 256 Go, sans GPU CUDA supposé.",
            f"Les scripts et entraînements sont limités à {settings.ai_max_memory_mb} Mio de RAM, {settings.ai_max_threads} thread(s) BLAS et une priorité réduite (nice {settings.ai_nice}) pour préserver Minecraft.",
            "Commencez par de petits réseaux (quelques centaines à quelques milliers de paramètres) et des datasets de moins de 10 000 lignes.",
        ],
    }


__all__ = ["resources_snapshot"]
