"""Monitoring : métriques en direct, historique, processus."""
from __future__ import annotations

import asyncio
import os
import signal as signal_mod
from typing import Any

import psutil
from fastapi import APIRouter, Depends, HTTPException, Query, Request
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app.core.deps import require_permission
from app.core.security import AuthContext, client_ip, write_audit
from app.database.base import get_db
from app.monitoring.collector import collect_processes

router = APIRouter(prefix="/api/monitoring", tags=["monitoring"])


class ProcessSignalRequest(BaseModel):
    signal: str = "TERM"
    confirm: bool = False


@router.get("/latest")
async def latest_metrics(request: Request, auth: AuthContext = Depends(require_permission("metrics.view"))):
    monitoring = request.app.state.monitoring
    return await monitoring.get_latest()


@router.get("/history")
async def metrics_history(
    request: Request,
    hours: float = Query(default=1.0, ge=0.05, le=168.0),
    auth: AuthContext = Depends(require_permission("metrics.view")),
):
    monitoring = request.app.state.monitoring
    points = await asyncio.to_thread(monitoring.history, hours)
    return {"hours": hours, "points": points}


def _own_ancestors() -> set[int]:
    pids: set[int] = set()
    try:
        proc = psutil.Process(os.getpid())
        for parent in proc.parents():
            pids.add(parent.pid)
        pids.add(proc.pid)
    except (psutil.Error, OSError):
        pids.add(os.getpid())
    return pids


@router.get("/processes")
async def list_processes(
    search: str | None = Query(default=None, max_length=100),
    sort: str = Query(default="cpu", pattern="^(cpu|memory|name|pid)$"),
    limit: int = Query(default=200, ge=1, le=1000),
    auth: AuthContext = Depends(require_permission("metrics.view")),
):
    processes = await asyncio.to_thread(collect_processes)
    total = len(processes)
    if search:
        needle = search.strip().lower()
        processes = [
            p for p in processes
            if needle in p["name"].lower() or needle in str(p["pid"]) or needle in p["username"].lower() or needle in p["cmdline"].lower()
        ]
    if sort == "memory":
        processes.sort(key=lambda p: (-p["memory_rss"], -p["cpu"]))
    elif sort == "name":
        processes.sort(key=lambda p: p["name"].lower())
    elif sort == "pid":
        processes.sort(key=lambda p: p["pid"])
    else:
        processes.sort(key=lambda p: (-p["cpu"], -p["memory_rss"]))
    uid = os.getuid()
    ancestors = _own_ancestors()
    for p in processes[:limit]:
        p["can_signal"] = p["pid"] > 1 and p["pid"] not in ancestors and _process_owned_by(uid, p["pid"])
    return {
        "processes": processes[:limit],
        "total": total,
        "filtered": len(processes),
        "current_uid": uid,
        "current_pid": os.getpid(),
        "sort": sort,
    }


def _process_owned_by(uid: int, pid: int) -> bool:
    try:
        return psutil.Process(pid).uids().real == uid
    except (psutil.Error, OSError):
        return False


@router.post("/processes/{pid}/signal")
async def signal_process(
    pid: int,
    payload: ProcessSignalRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("process.manage")),
    db: Session = Depends(get_db),
):
    if not payload.confirm:
        raise HTTPException(status_code=400, detail="Confirmation requise pour envoyer un signal à un processus.")
    sig_name = payload.signal.strip().upper()
    if sig_name not in ("TERM", "KILL"):
        raise HTTPException(status_code=400, detail="Signal non autorisé (TERM ou KILL).")
    if pid <= 1:
        raise HTTPException(status_code=403, detail="Refus : ce processus système est protégé.")
    ancestors = _own_ancestors()
    if pid in ancestors:
        raise HTTPException(status_code=403, detail="Refus : ce processus fait partie de NOVA ou de ses parents.")
    try:
        proc = psutil.Process(pid)
        proc_name = proc.name()
        if proc.uids().real != os.getuid():
            raise HTTPException(
                status_code=403,
                detail="Refus : NOVA ne peut agir que sur les processus de son propre compte de service.",
            )
        proc.send_signal(signal_mod.SIGTERM if sig_name == "TERM" else signal_mod.SIGKILL)
    except psutil.NoSuchProcess:
        raise HTTPException(status_code=404, detail="Processus introuvable.")
    except psutil.AccessDenied:
        raise HTTPException(status_code=403, detail="Permission refusée par le système pour ce processus.")
    write_audit(
        db, "process.signal", user=auth.user, target=str(pid),
        detail={"name": proc_name, "signal": sig_name}, ip_address=client_ip(request),
    )
    label = "arrêt demandé (SIGTERM)" if sig_name == "TERM" else "arrêt forcé (SIGKILL)"
    return {"ok": True, "pid": pid, "name": proc_name, "signal": sig_name, "message": f"Processus {pid} ({proc_name}) : {label}."}
