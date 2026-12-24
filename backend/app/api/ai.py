"""API REST et WebSocket de NOVA AI Studio (intégré à NOVA Server Manager)."""
from __future__ import annotations

import asyncio
import sys
from typing import Any

from fastapi import APIRouter, Body, Depends, File, Form, Query, UploadFile, WebSocket, WebSocketDisconnect
from fastapi.responses import Response
from pydantic import BaseModel, Field

from app.ai import assistant as assistant_service
from app.ai import datasets as datasets_service
from app.ai import files as files_service
from app.ai import models as models_service
from app.ai import projects as projects_service
from app.ai.errors import AIError
from app.ai.paths import project_dir
from app.ai.projects import append_event
from app.ai.resources import resources_snapshot
from app.ai.runner import runner
from app.ai.training import training_manager
from app.core.config import get_settings
from app.core.deps import require_permission
from app.core.permissions import has_permission
from app.core.security import SESSION_COOKIE, AuthContext, origin_is_allowed, resolve_session
from app.database.base import get_session_factory

router = APIRouter(prefix="/api/ai", tags=["ai"])
ws_router = APIRouter(tags=["ai-websocket"])

ViewAuth = require_permission("ai.view")
UseAuth = require_permission("ai.use")


def _require_enabled() -> None:
    if not get_settings().ai_enabled:
        raise AIError("NOVA AI Studio est désactivé (NOVA_AI_ENABLED=false).", 403)


# --------------------------------------------------------------------------- schémas
class ProjectCreate(BaseModel):
    name: str = Field(min_length=1, max_length=60)
    description: str = Field(default="", max_length=300)
    template: str = Field(default="nova", pattern="^(nova|blank)$")


class ProjectUpdate(BaseModel):
    name: str | None = Field(default=None, min_length=1, max_length=60)
    description: str | None = Field(default=None, max_length=300)


class ArchiveRequest(BaseModel):
    archived: bool


class FileWriteRequest(BaseModel):
    path: str = Field(min_length=1, max_length=500)
    content: str = Field(max_length=2_000_000)
    message: str | None = Field(default=None, max_length=160)


class FileCreateRequest(BaseModel):
    path: str = Field(min_length=1, max_length=500)
    kind: str = Field(pattern="^(file|dir)$")
    content: str = Field(default="", max_length=2_000_000)


class FileRenameRequest(BaseModel):
    path: str = Field(min_length=1, max_length=500)
    new_name: str = Field(min_length=1, max_length=80)


class PathRequest(BaseModel):
    path: str = Field(min_length=1, max_length=500)


class DiagnosticsRequest(BaseModel):
    path: str = Field(min_length=1, max_length=500)
    code: str | None = Field(default=None, max_length=2_000_000)


class FormatRequest(BaseModel):
    path: str = Field(min_length=1, max_length=500)
    code: str = Field(max_length=2_000_000)


class DatasetCreateRequest(BaseModel):
    name: str = Field(min_length=1, max_length=80)
    description: str = Field(default="", max_length=300)
    columns: list[Any]
    rows: list[Any]
    split: dict[str, Any] | None = None


class DatasetUpdateRequest(BaseModel):
    name: str | None = Field(default=None, max_length=80)
    description: str | None = Field(default=None, max_length=300)
    split: dict[str, Any] | None = None
    columns: list[Any] | None = None


class RowPayload(BaseModel):
    values: list[Any] | None = None
    row: list[Any] | None = None
    rows: list[list[Any]] | None = None


class ModelSaveRequest(BaseModel):
    run_id: str = Field(min_length=3, max_length=120)
    name: str | None = Field(default=None, max_length=60)
    notes: str = Field(default="", max_length=500)


class ModelDuplicateRequest(BaseModel):
    name: str | None = Field(default=None, max_length=60)


class ModelCompareRequest(BaseModel):
    ids: list[str] = Field(min_length=2, max_length=4)


class ModelEvaluateRequest(BaseModel):
    dataset_id: str = Field(min_length=1, max_length=80)
    split: str = Field(default="test", pattern="^(all|train|val|test)$")


class TerminalRunRequest(BaseModel):
    command: str = Field(min_length=1, max_length=500)


class VenvCreateRequest(BaseModel):
    packages: list[str] | None = Field(default=None, max_length=10)


class AssistantRequest(BaseModel):
    mode: str = Field(default="general", max_length=40)
    question: str = Field(default="", max_length=4000)
    code: str = Field(default="", max_length=1_000_000)
    error: str = Field(default="", max_length=12_000)
    path: str | None = Field(default=None, max_length=500)
    function_name: str | None = Field(default=None, max_length=120)


def _download(content: bytes, filename: str, media_type: str = "application/zip") -> Response:
    return Response(
        content=content,
        media_type=media_type,
        headers={"Content-Disposition": f'attachment; filename="{filename}"', "Cache-Control": "no-store"},
    )


# --------------------------------------------------------------------------- état / ressources
@router.get("/status")
async def ai_status(auth: AuthContext = Depends(ViewAuth)):
    settings = get_settings()
    projects = await asyncio.to_thread(projects_service.list_projects, True)
    default_project = next((p for p in projects if p.get("default")), None)
    try:
        import numpy as _np

        numpy_version = _np.__version__
    except Exception:  # noqa: BLE001
        numpy_version = None
    try:
        from importlib.metadata import version as _pkg_version

        ruff_version = _pkg_version("ruff")
    except Exception:  # noqa: BLE001
        ruff_version = None
    return {
        "enabled": settings.ai_enabled,
        "python": {
            "executable": sys.executable,
            "version": sys.version.split()[0],
            "numpy": numpy_version,
            "ruff": ruff_version,
            "host_has_numpy": numpy_version is not None,
        },
        "git_available": projects_service.git_available(),
        "default_project_id": default_project["id"] if default_project else None,
        "projects_count": len(projects),
        "permissions": {
            "view": True,
            "use": has_permission(auth.user.role, "ai.use"),
        },
        "role": auth.user.role,
        "limits": {
            "max_concurrent_jobs": settings.ai_max_concurrent_jobs,
            "max_memory_mb": settings.ai_max_memory_mb,
            "max_file_kb": settings.ai_max_file_kb,
            "max_upload_mb": settings.ai_max_upload_mb,
            "max_dataset_rows": settings.ai_max_dataset_rows,
            "max_epochs": settings.ai_max_epochs,
            "max_threads": settings.ai_max_threads,
            "job_timeout_seconds": settings.ai_job_timeout_seconds,
        },
    }


@router.get("/resources")
async def ai_resources(auth: AuthContext = Depends(ViewAuth)):
    return await asyncio.to_thread(resources_snapshot)


# --------------------------------------------------------------------------- projets
@router.get("/projects")
async def ai_list_projects(include_archived: bool = True, auth: AuthContext = Depends(ViewAuth)):
    projects = await asyncio.to_thread(projects_service.list_projects, include_archived)
    return {
        "projects": projects,
        "templates": [
            {"id": "nova", "name": "Projet NOVA (recommandé)", "description": "Neurone, réseau, entraînement, datasets jouets et guide pour construire NOVA progressivement."},
            {"id": "blank", "name": "Projet vierge", "description": "Un simple main.py pour partir de zéro."},
        ],
    }


@router.post("/projects")
async def ai_create_project(payload: ProjectCreate, auth: AuthContext = Depends(UseAuth)):
    _require_enabled()
    return await projects_service.create_project(payload.name, payload.description, payload.template, auth.user.username)


@router.post("/projects/import")
async def ai_import_project(file: UploadFile = File(...), auth: AuthContext = Depends(UseAuth)):
    _require_enabled()
    data = await file.read()
    return await projects_service.import_project(data, file.filename or "projet.novaproject.zip", auth.user.username)


@router.get("/projects/{project_id}")
async def ai_get_project(project_id: str, auth: AuthContext = Depends(ViewAuth)):
    return await asyncio.to_thread(projects_service.get_project, project_id)


@router.patch("/projects/{project_id}")
async def ai_update_project(project_id: str, payload: ProjectUpdate, auth: AuthContext = Depends(UseAuth)):
    return await projects_service.update_project(project_id, name=payload.name, description=payload.description)


@router.delete("/projects/{project_id}")
async def ai_delete_project(project_id: str, auth: AuthContext = Depends(UseAuth)):
    await projects_service.delete_project(project_id, auth.user.username)
    return {"ok": True}


@router.post("/projects/{project_id}/duplicate")
async def ai_duplicate_project(project_id: str, auth: AuthContext = Depends(UseAuth)):
    _require_enabled()
    return await projects_service.duplicate_project(project_id, auth.user.username)


@router.post("/projects/{project_id}/archive")
async def ai_archive_project(project_id: str, payload: ArchiveRequest, auth: AuthContext = Depends(UseAuth)):
    return await projects_service.set_archived(project_id, payload.archived, auth.user.username)


@router.get("/projects/{project_id}/export")
async def ai_export_project(project_id: str, auth: AuthContext = Depends(ViewAuth)):
    data, filename = await projects_service.export_project(project_id)
    return _download(data, filename)


@router.get("/projects/{project_id}/events")
async def ai_project_events(project_id: str, limit: int = Query(default=150, ge=1, le=1000), auth: AuthContext = Depends(ViewAuth)):
    events = await asyncio.to_thread(projects_service.read_events, project_id, limit)
    return {"events": events}


# --------------------------------------------------------------------------- fichiers
@router.get("/projects/{project_id}/files")
async def ai_files_tree(project_id: str, auth: AuthContext = Depends(ViewAuth)):
    tree = await asyncio.to_thread(files_service.list_tree, project_id)
    return {"tree": tree}


@router.get("/projects/{project_id}/files/content")
async def ai_file_read(project_id: str, path: str = Query(..., min_length=1, max_length=500), auth: AuthContext = Depends(ViewAuth)):
    return await asyncio.to_thread(files_service.read_file, project_id, path)


@router.put("/projects/{project_id}/files/content")
async def ai_file_write(project_id: str, payload: FileWriteRequest, auth: AuthContext = Depends(UseAuth)):
    return await asyncio.to_thread(files_service.write_file, project_id, payload.path, payload.content, author=auth.user.username, message=payload.message)


@router.post("/projects/{project_id}/files")
async def ai_file_create(project_id: str, payload: FileCreateRequest, auth: AuthContext = Depends(UseAuth)):
    return await asyncio.to_thread(files_service.create_entry, project_id, payload.path, payload.kind, content=payload.content, author=auth.user.username)


@router.post("/projects/{project_id}/files/rename")
async def ai_file_rename(project_id: str, payload: FileRenameRequest, auth: AuthContext = Depends(UseAuth)):
    return await asyncio.to_thread(files_service.rename_entry, project_id, payload.path, payload.new_name, author=auth.user.username)


@router.post("/projects/{project_id}/files/duplicate")
async def ai_file_duplicate(project_id: str, payload: PathRequest, auth: AuthContext = Depends(UseAuth)):
    return await asyncio.to_thread(files_service.duplicate_entry, project_id, payload.path, author=auth.user.username)


@router.delete("/projects/{project_id}/files")
async def ai_file_delete(project_id: str, path: str = Query(..., min_length=1, max_length=500), auth: AuthContext = Depends(UseAuth)):
    await asyncio.to_thread(files_service.delete_entry, project_id, path, author=auth.user.username)
    return {"ok": True}


@router.post("/projects/{project_id}/files/diagnostics")
async def ai_file_diagnostics(project_id: str, payload: DiagnosticsRequest, auth: AuthContext = Depends(ViewAuth)):
    return await files_service.diagnostics(project_id, payload.path, payload.code)


@router.post("/projects/{project_id}/files/format")
async def ai_file_format(project_id: str, payload: FormatRequest, auth: AuthContext = Depends(UseAuth)):
    return await files_service.format_code(project_id, payload.path, payload.code)


@router.get("/projects/{project_id}/files/history")
async def ai_file_history(
    project_id: str,
    path: str | None = Query(default=None, max_length=500),
    limit: int = Query(default=60, ge=1, le=300),
    auth: AuthContext = Depends(ViewAuth),
):
    items = await asyncio.to_thread(files_service.list_history, project_id, path, limit)
    return {"revisions": items}


@router.get("/projects/{project_id}/files/revision/{revision_id}")
async def ai_file_revision(project_id: str, revision_id: str, auth: AuthContext = Depends(ViewAuth)):
    return await asyncio.to_thread(files_service.get_revision, project_id, revision_id)


@router.post("/projects/{project_id}/files/revision/{revision_id}/restore")
async def ai_file_restore(project_id: str, revision_id: str, auth: AuthContext = Depends(UseAuth)):
    result = await asyncio.to_thread(files_service.restore_revision, project_id, revision_id, author=auth.user.username)
    append_event(project_id, "file.restored", f"Révision restaurée : {result.get('path')}", detail=revision_id, username=auth.user.username)
    return result


@router.get("/projects/{project_id}/files/diff")
async def ai_file_diff(
    project_id: str,
    from_id: str = Query(..., alias="from", min_length=3, max_length=80),
    to: str = Query(default="current", min_length=3, max_length=80),
    auth: AuthContext = Depends(ViewAuth),
):
    return await asyncio.to_thread(files_service.diff_revisions, project_id, from_id, to)


# --------------------------------------------------------------------------- datasets
@router.get("/projects/{project_id}/datasets")
async def ai_list_datasets(project_id: str, auth: AuthContext = Depends(ViewAuth)):
    items = await asyncio.to_thread(datasets_service.list_datasets, project_id)
    return {"datasets": items}


@router.post("/projects/{project_id}/datasets/import")
async def ai_import_dataset(
    project_id: str,
    file: UploadFile = File(...),
    name: str | None = Form(default=None),
    description: str = Form(default=""),
    auth: AuthContext = Depends(UseAuth),
):
    _require_enabled()
    data = await file.read()
    dataset = await asyncio.to_thread(
        datasets_service.import_dataset, project_id, file.filename or "dataset.csv", data, name=name, description=description, author=auth.user.username
    )
    return dataset


@router.post("/projects/{project_id}/datasets")
async def ai_create_dataset(project_id: str, payload: DatasetCreateRequest, auth: AuthContext = Depends(UseAuth)):
    _require_enabled()
    dataset = await asyncio.to_thread(
        datasets_service.create_manual_dataset,
        project_id,
        payload.name,
        payload.columns,
        payload.rows,
        description=payload.description,
        split=payload.split,
        author=auth.user.username,
    )
    return dataset


@router.get("/projects/{project_id}/datasets/{dataset_id}")
async def ai_get_dataset(project_id: str, dataset_id: str, auth: AuthContext = Depends(ViewAuth)):
    return await asyncio.to_thread(datasets_service.get_dataset, project_id, dataset_id)


@router.patch("/projects/{project_id}/datasets/{dataset_id}")
async def ai_update_dataset(project_id: str, dataset_id: str, payload: DatasetUpdateRequest, auth: AuthContext = Depends(UseAuth)):
    update: dict[str, Any] = {}
    for key in ("name", "description", "split", "columns"):
        value = getattr(payload, key)
        if value is not None:
            update[key] = value
    return await asyncio.to_thread(datasets_service.update_dataset, project_id, dataset_id, update, author=auth.user.username)


@router.delete("/projects/{project_id}/datasets/{dataset_id}")
async def ai_delete_dataset(project_id: str, dataset_id: str, auth: AuthContext = Depends(UseAuth)):
    await asyncio.to_thread(datasets_service.delete_dataset, project_id, dataset_id, author=auth.user.username)
    return {"ok": True}


@router.get("/projects/{project_id}/datasets/{dataset_id}/rows")
async def ai_dataset_rows(
    project_id: str,
    dataset_id: str,
    split: str = Query(default="all", pattern="^(all|train|val|test)$"),
    offset: int = Query(default=0, ge=0),
    limit: int = Query(default=100, ge=1, le=1000),
    auth: AuthContext = Depends(ViewAuth),
):
    return await asyncio.to_thread(datasets_service.preview_dataset, project_id, dataset_id, split=split, offset=offset, limit=limit)


@router.post("/projects/{project_id}/datasets/{dataset_id}/rows")
async def ai_dataset_add_rows(project_id: str, dataset_id: str, payload: RowPayload, auth: AuthContext = Depends(UseAuth)):
    body = {key: value for key, value in {"values": payload.values, "row": payload.row, "rows": payload.rows}.items() if value is not None}
    return await asyncio.to_thread(datasets_service.add_rows, project_id, dataset_id, body, author=auth.user.username)


@router.patch("/projects/{project_id}/datasets/{dataset_id}/rows/{index}")
async def ai_dataset_update_row(project_id: str, dataset_id: str, index: int, payload: RowPayload, auth: AuthContext = Depends(UseAuth)):
    body = {key: value for key, value in {"values": payload.values, "row": payload.row}.items() if value is not None}
    return await asyncio.to_thread(datasets_service.update_row, project_id, dataset_id, index, body, author=auth.user.username)


@router.delete("/projects/{project_id}/datasets/{dataset_id}/rows/{index}")
async def ai_dataset_delete_row(project_id: str, dataset_id: str, index: int, auth: AuthContext = Depends(UseAuth)):
    return await asyncio.to_thread(datasets_service.delete_row, project_id, dataset_id, index)


# --------------------------------------------------------------------------- entraînement
@router.get("/projects/{project_id}/training")
async def ai_list_runs(project_id: str, limit: int = Query(default=30, ge=1, le=100), auth: AuthContext = Depends(ViewAuth)):
    runs = await asyncio.to_thread(training_manager.list_runs, project_id, limit)
    return {"runs": runs, "active_count": training_manager.active_count()}


@router.post("/projects/{project_id}/training")
async def ai_start_training(project_id: str, payload: dict[str, Any] = Body(...), auth: AuthContext = Depends(UseAuth)):
    _require_enabled()
    return await training_manager.start_training(project_id, payload, created_by=auth.user.username, user_id=auth.user.id)


@router.get("/projects/{project_id}/training/{run_id}")
async def ai_get_run(project_id: str, run_id: str, auth: AuthContext = Depends(ViewAuth)):
    return await asyncio.to_thread(training_manager.get_run_meta, project_id, run_id)


@router.post("/projects/{project_id}/training/{run_id}/pause")
async def ai_pause_run(project_id: str, run_id: str, auth: AuthContext = Depends(UseAuth)):
    return await asyncio.to_thread(training_manager.pause, project_id, run_id)


@router.post("/projects/{project_id}/training/{run_id}/resume")
async def ai_resume_run(project_id: str, run_id: str, auth: AuthContext = Depends(UseAuth)):
    return await asyncio.to_thread(training_manager.resume, project_id, run_id)


@router.post("/projects/{project_id}/training/{run_id}/stop")
async def ai_stop_run(project_id: str, run_id: str, auth: AuthContext = Depends(UseAuth)):
    return await asyncio.to_thread(training_manager.stop, project_id, run_id)


@router.post("/projects/{project_id}/training/{run_id}/reset")
async def ai_reset_run(project_id: str, run_id: str, auth: AuthContext = Depends(UseAuth)):
    _require_enabled()
    meta = training_manager.get_run_meta(project_id, run_id)
    config = meta.get("config")
    if not isinstance(config, dict):
        raise AIError("Configuration de l'entraînement introuvable.", 400)
    # Réinitialiser = repartir de zéro avec la même configuration dans un nouvel entraînement.
    return await training_manager.reset_training(project_id, config, created_by=auth.user.username, user_id=auth.user.id)


@router.delete("/projects/{project_id}/training/{run_id}")
async def ai_delete_run(project_id: str, run_id: str, auth: AuthContext = Depends(UseAuth)):
    await training_manager.delete_run(project_id, run_id, auth.user.username)
    return {"ok": True}


@router.get("/projects/{project_id}/training/{run_id}/network")
async def ai_run_network(project_id: str, run_id: str, auth: AuthContext = Depends(ViewAuth)):
    return await asyncio.to_thread(training_manager.network, project_id, run_id)


# --------------------------------------------------------------------------- modèles
@router.get("/projects/{project_id}/models")
async def ai_list_models(project_id: str, auth: AuthContext = Depends(ViewAuth)):
    items = await asyncio.to_thread(models_service.list_models, project_id)
    return {"models": items}


@router.post("/projects/{project_id}/models/from-run")
async def ai_save_model(project_id: str, payload: ModelSaveRequest, auth: AuthContext = Depends(UseAuth)):
    return await asyncio.to_thread(models_service.save_model_from_run, project_id, payload.run_id, name=payload.name, notes=payload.notes, created_by=auth.user.username)


@router.post("/projects/{project_id}/models/import")
async def ai_import_model(project_id: str, file: UploadFile = File(...), auth: AuthContext = Depends(UseAuth)):
    _require_enabled()
    data = await file.read()
    return await asyncio.to_thread(models_service.import_model, project_id, data, file.filename or "modele.novamodel", created_by=auth.user.username)


@router.post("/projects/{project_id}/models/compare")
async def ai_compare_models(project_id: str, payload: ModelCompareRequest, auth: AuthContext = Depends(ViewAuth)):
    return await asyncio.to_thread(models_service.compare_models, project_id, payload.ids)


@router.get("/projects/{project_id}/models/{model_id}")
async def ai_get_model(project_id: str, model_id: str, auth: AuthContext = Depends(ViewAuth)):
    return await asyncio.to_thread(models_service.get_model, project_id, model_id)


@router.delete("/projects/{project_id}/models/{model_id}")
async def ai_delete_model(project_id: str, model_id: str, auth: AuthContext = Depends(UseAuth)):
    await asyncio.to_thread(models_service.delete_model, project_id, model_id, created_by=auth.user.username)
    return {"ok": True}


@router.post("/projects/{project_id}/models/{model_id}/duplicate")
async def ai_duplicate_model(project_id: str, model_id: str, payload: ModelDuplicateRequest | None = None, auth: AuthContext = Depends(UseAuth)):
    name = payload.name if payload else None
    return await asyncio.to_thread(models_service.duplicate_model, project_id, model_id, name=name, created_by=auth.user.username)


@router.get("/projects/{project_id}/models/{model_id}/export")
async def ai_export_model(project_id: str, model_id: str, auth: AuthContext = Depends(ViewAuth)):
    data, filename = await asyncio.to_thread(models_service.export_model, project_id, model_id)
    return _download(data, filename, media_type="application/octet-stream")


@router.get("/projects/{project_id}/models/{model_id}/network")
async def ai_model_network(project_id: str, model_id: str, auth: AuthContext = Depends(ViewAuth)):
    return await asyncio.to_thread(models_service.model_network, project_id, model_id)


@router.post("/projects/{project_id}/models/{model_id}/evaluate")
async def ai_evaluate_model(project_id: str, model_id: str, payload: ModelEvaluateRequest, auth: AuthContext = Depends(UseAuth)):
    return await asyncio.to_thread(models_service.evaluate_model, project_id, model_id, payload.dataset_id, split=payload.split)


# --------------------------------------------------------------------------- historique / Git
@router.get("/projects/{project_id}/history")
async def ai_history(
    project_id: str,
    limit: int = Query(default=60, ge=1, le=300),
    auth: AuthContext = Depends(ViewAuth),
):
    revisions = await asyncio.to_thread(files_service.list_history, project_id, None, limit)
    events = await asyncio.to_thread(projects_service.read_events, project_id, limit)
    runs = await asyncio.to_thread(training_manager.list_runs, project_id, 30)
    models = await asyncio.to_thread(models_service.list_models, project_id)
    git_status = await projects_service.git_status(project_id)
    git_log = await projects_service.git_log(project_id, 30)
    return {"revisions": revisions, "events": events, "runs": runs, "models": models, "git": {"status": git_status, "log": git_log}}


@router.get("/projects/{project_id}/git/status")
async def ai_git_status(project_id: str, auth: AuthContext = Depends(ViewAuth)):
    return await projects_service.git_status(project_id)


@router.post("/projects/{project_id}/git/commit")
async def ai_git_commit(project_id: str, payload: dict[str, Any] = Body(...), auth: AuthContext = Depends(UseAuth)):
    message = str(payload.get("message") or "").strip()
    if not message:
        raise AIError("Message de commit requis.", 400)
    if len(message) > 200:
        raise AIError("Message de commit trop long (200 caractères maximum).", 400)
    return await projects_service.git_commit(project_id, message, auth.user.username)


@router.get("/projects/{project_id}/git/log")
async def ai_git_log(project_id: str, limit: int = Query(default=30, ge=1, le=100), auth: AuthContext = Depends(ViewAuth)):
    return {"commits": await projects_service.git_log(project_id, limit)}


@router.get("/projects/{project_id}/git/diff")
async def ai_git_diff(project_id: str, auth: AuthContext = Depends(ViewAuth)):
    return await projects_service.git_diff(project_id)


# --------------------------------------------------------------------------- terminal IA
@router.get("/projects/{project_id}/terminal")
async def ai_terminal_jobs(project_id: str, limit: int = Query(default=20, ge=1, le=100), auth: AuthContext = Depends(ViewAuth)):
    jobs = await asyncio.to_thread(runner.list_jobs, project_id, limit)
    root = await asyncio.to_thread(project_dir, project_id)
    venv_path = runner.venv_python(root)
    return {
        "jobs": jobs,
        "venv": {"exists": venv_path is not None, "python": str(venv_path) if venv_path else None},
        "default_python": runner.default_python(root),
    }


@router.post("/projects/{project_id}/terminal/run")
async def ai_terminal_run(project_id: str, payload: TerminalRunRequest, auth: AuthContext = Depends(UseAuth)):
    _require_enabled()
    job = await runner.start_job(project_id, payload.command, username=auth.user.username, user_id=auth.user.id)
    return job.summary()


@router.post("/projects/{project_id}/terminal/venv")
async def ai_terminal_venv(project_id: str, payload: VenvCreateRequest | None = None, auth: AuthContext = Depends(UseAuth)):
    _require_enabled()
    packages = payload.packages if payload else None
    job = await runner.create_venv(project_id, username=auth.user.username, user_id=auth.user.id, packages=packages)
    return job.summary()


@router.get("/projects/{project_id}/terminal/jobs/{job_id}")
async def ai_terminal_job(project_id: str, job_id: str, auth: AuthContext = Depends(ViewAuth)):
    job = runner.get_job(job_id)
    if job.project_id != project_id:
        raise AIError("Tâche introuvable pour ce projet.", 404)
    return job.summary(include_output=True)


@router.post("/projects/{project_id}/terminal/jobs/{job_id}/stop")
async def ai_terminal_stop(project_id: str, job_id: str, auth: AuthContext = Depends(UseAuth)):
    job = runner.get_job(job_id)
    if job.project_id != project_id:
        raise AIError("Tâche introuvable pour ce projet.", 404)
    await runner.stop_job(job_id)
    return job.summary()


# --------------------------------------------------------------------------- assistant
@router.post("/projects/{project_id}/assistant")
async def ai_assistant(project_id: str, payload: AssistantRequest, auth: AuthContext = Depends(ViewAuth)):
    code = payload.code
    filename = "script.py"
    if payload.path:
        from app.ai.paths import project_rel

        target, normalized = project_rel(project_id, payload.path)
        filename = normalized
        if not code:
            if target.is_file():
                try:
                    code = await asyncio.to_thread(files_service.read_file, project_id, payload.path)
                    code = code["content"]
                except AIError:
                    code = ""
            if not code:
                raise AIError("Fichier introuvable ou illisible pour l'assistant.", 404)
    if payload.mode == "improve":
        result = assistant_service.improve_code(code, filename=filename)
    elif payload.mode in ("analyze", "analyze_code") and code:
        result = assistant_service.analyze_code(code, filename=filename)
    elif payload.mode == "explain_function" and code:
        result = assistant_service.explain_function(code, payload.function_name)
    else:
        result = assistant_service.run_assistant(
            mode=payload.mode,
            question=payload.question,
            code=code,
            error=payload.error,
            function_name=payload.function_name,
        )
    if "analysis" in result and code:
        result["analysis"]["filename"] = filename
    result["suggestions"] = list(result.get("suggestions") or [])
    result["applied"] = False
    append_event(project_id, "assistant.used", f"Assistant : {result.get('mode', payload.mode)}", username=auth.user.username, data={"mode": result.get("mode")})
    return result


# --------------------------------------------------------------------------- WebSockets
async def _ws_authenticate(websocket: WebSocket, permission: str) -> AuthContext | None:
    settings = get_settings()
    if not origin_is_allowed(websocket.headers.get("origin"), websocket.headers.get("host"), settings.cors_origins):
        await websocket.close(code=4403)
        return None
    token = websocket.cookies.get(SESSION_COOKIE)
    factory = get_session_factory()
    db = factory()
    try:
        ctx = resolve_session(db, token)
        if ctx is None:
            await websocket.close(code=4401)
            return None
        if not has_permission(ctx.user.role, permission):
            await websocket.close(code=4403)
            return None
        db.expunge(ctx.user)
        db.expunge(ctx.session)
        return ctx
    finally:
        db.close()


@ws_router.websocket("/api/ws/ai/terminal/{project_id}/{job_id}")
async def ws_ai_terminal(websocket: WebSocket, project_id: str, job_id: str) -> None:
    ctx = await _ws_authenticate(websocket, "ai.use")
    if ctx is None:
        return
    try:
        job = runner.get_job(job_id)
    except AIError:
        await websocket.close(code=4404)
        return
    if job.project_id != project_id:
        await websocket.close(code=4404)
        return
    await websocket.accept()
    queue = runner.subscribe(job_id)
    try:
        hello = {"type": "ai.job", "data": {"job_id": job.id, "project_id": job.project_id, "event": "snapshot", "job": job.summary(include_output=True), "output": job.output}}
        await websocket.send_json(hello)
        if job.status in ("exited", "stopped", "error", "timeout"):
            return

        async def _sender() -> None:
            while True:
                event = await queue.get()
                await websocket.send_json(event)

        async def _receiver() -> None:
            while True:
                message = await websocket.receive_text()
                if message == "ping":
                    await websocket.send_json({"type": "pong"})
                elif message == "stop":
                    try:
                        await runner.stop_job(job_id)
                    except AIError:
                        pass

        sender = asyncio.create_task(_sender())
        receiver = asyncio.create_task(_receiver())
        done, pending = await asyncio.wait({sender, receiver}, return_when=asyncio.FIRST_COMPLETED)
        for task in pending:
            task.cancel()
        await asyncio.gather(*pending, *done, return_exceptions=True)
    except WebSocketDisconnect:
        pass
    except Exception:  # noqa: BLE001
        pass
    finally:
        runner.unsubscribe(job_id, queue)
        try:
            await websocket.close()
        except Exception:  # noqa: BLE001
            pass


@ws_router.websocket("/api/ws/ai/training/{project_id}")
async def ws_ai_training(websocket: WebSocket, project_id: str) -> None:
    ctx = await _ws_authenticate(websocket, "ai.view")
    if ctx is None:
        return
    await websocket.accept()
    queue = training_manager.subscribe(project_id)
    try:
        await websocket.send_json({"type": "hello", "username": ctx.user.username})
        try:
            runs = await asyncio.to_thread(training_manager.list_runs, project_id, 10)
        except AIError:
            runs = []
        await websocket.send_json({"type": "ai.training.snapshot", "data": {"project_id": project_id, "runs": runs}})
        while True:
            getter = asyncio.create_task(queue.get())
            receiver = asyncio.create_task(websocket.receive_text())
            done, pending = await asyncio.wait({getter, receiver}, timeout=25.0, return_when=asyncio.FIRST_COMPLETED)
            if not done:
                for task in pending:
                    task.cancel()
                await asyncio.gather(*pending, return_exceptions=True)
                await websocket.send_json({"type": "heartbeat"})
                continue
            for task in pending:
                task.cancel()
            await asyncio.gather(*pending, return_exceptions=True)
            if receiver in done:
                message = receiver.result()
                if message == "ping":
                    await websocket.send_json({"type": "pong"})
            if getter in done:
                payload = getter.result()
                await websocket.send_json(payload)
    except WebSocketDisconnect:
        pass
    except Exception:  # noqa: BLE001
        pass
    finally:
        training_manager.unsubscribe(project_id, queue)
        try:
            await websocket.close()
        except Exception:  # noqa: BLE001
            pass


__all__ = ["router", "ws_router"]
