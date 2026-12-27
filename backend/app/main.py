"""Application FastAPI NOVA Server Manager."""
from __future__ import annotations

import asyncio
import logging
import time
from contextlib import asynccontextmanager
from datetime import datetime, timezone
from pathlib import Path

from fastapi import FastAPI, HTTPException, Request
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import FileResponse, JSONResponse
from sqlalchemy import select

from app import __version__
from app.ai.errors import AIError
from app.api import ai as ai_api
from app.api import agent as agent_api
from app.api import app_update as app_update_api
from app.api import ai_local as ai_local_api
from app.api import apps, audio as audio_api, auth, backups, diagnostic as diagnostic_api, files, hardware as hardware_api, help as help_api, maintenance as maintenance_api, minecraft, monitoring, music, network, notifications, power, public as public_api, services, system, terminal, updates, users, ws
from app.api import settings as settings_api
from app.core.config import get_settings
from app.core.security import (
    CSRF_HEADER,
    SESSION_COOKIE,
    constant_time_equals,
    origin_is_allowed,
    request_origin,
    resolve_session,
)
from app.database.base import get_session_factory, init_db
from app.database.models import User
from app.monitoring.collector import MonitoringService
from app.security.passwords import hash_password, validate_password_strength
from app.services.notifications import NotificationMonitor
from app.terminal.manager import terminal_manager

logger = logging.getLogger("nova")
logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s [%(name)s] %(message)s")

CSP_POLICY = (
    "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; "
    "img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' ws: wss:; "
    "worker-src 'self' blob:; frame-ancestors 'none'; base-uri 'self'; form-action 'self'"
)


def bootstrap_admin_if_configured() -> None:
    settings = get_settings()
    if not settings.admin_password:
        return
    factory = get_session_factory()
    with factory() as db:
        existing = db.scalar(select(User).limit(1))
        if existing is not None:
            return
        username = settings.admin_username.strip() or "admin"
        issues = validate_password_strength(settings.admin_password, username)
        if issues:
            logger.warning("Création du compte administrateur ignorée : %s", " ".join(issues))
            return
        db.add(User(username=username, password_hash=hash_password(settings.admin_password), role="admin", is_active=True))
        db.commit()
        logger.info("Compte administrateur initial '%s' créé depuis l'environnement.", username)


@asynccontextmanager
async def lifespan(app: FastAPI):
    settings = get_settings()
    for directory in (
        settings.data_dir,
        settings.backups_dir,
        settings.backups_dir / "auto",
        settings.backups_dir / "staging",
    ):
        directory.mkdir(parents=True, exist_ok=True)
    init_db()
    bootstrap_admin_if_configured()
    monitoring = MonitoringService()
    app.state.monitoring = monitoring
    if settings.metrics_enabled:
        await monitoring.start()
    monitor = NotificationMonitor(monitoring)
    app.state.notification_monitor = monitor
    if settings.notifications_enabled:
        await monitor.start()
    terminal_manager.start_cleanup()
    # --- NOVA AI Studio : boucle d'événements, entraînements interrompus, projet NOVA par défaut ---
    from app.ai.projects import ensure_default_project
    from app.ai.runner import runner
    from app.ai.training import training_manager

    training_manager.set_loop(asyncio.get_running_loop())
    try:
        await asyncio.to_thread(training_manager.mark_interrupted)
    except Exception as exc:  # noqa: BLE001
        logger.warning("NOVA AI Studio : marquage des entraînements interrompus ignoré (%s).", exc)
    if settings.ai_enabled:
        try:
            await ensure_default_project()
        except Exception as exc:  # noqa: BLE001
            logger.warning("NOVA AI Studio : création du projet NOVA par défaut impossible (%s).", exc)
    logger.info("NOVA Server Manager %s démarré.", __version__)
    try:
        yield
    finally:
        try:
            await asyncio.to_thread(training_manager.shutdown)
            runner.shutdown()
        except Exception as exc:  # noqa: BLE001
            logger.warning("Arrêt de NOVA AI Studio incomplet : %s", exc)
        await monitor.stop()
        await monitoring.stop()
        await terminal_manager.close_all()


def create_app() -> FastAPI:
    app = FastAPI(
        title="NOVA Server Manager",
        version=__version__,
        docs_url=None,
        redoc_url=None,
        openapi_url=None,
        lifespan=lifespan,
    )
    settings = get_settings()

    @app.middleware("http")
    async def security_middleware(request: Request, call_next):
        current = get_settings()
        path = request.url.path
        method = request.method.upper()
        if path.startswith("/api/") and method not in ("GET", "HEAD", "OPTIONS"):
            if not origin_is_allowed(request_origin(request), request.headers.get("host"), current.cors_origins):
                return JSONResponse({"detail": "Origine non autorisée."}, status_code=403)
            if path != "/api/auth/login":
                raw_token = request.cookies.get(SESSION_COOKIE)
                if raw_token:
                    factory = get_session_factory()
                    db = factory()
                    try:
                        ctx = resolve_session(db, raw_token)
                        if ctx is not None and not constant_time_equals(ctx.session.csrf_token, request.headers.get(CSRF_HEADER)):
                            return JSONResponse({"detail": "Jeton CSRF manquant ou invalide."}, status_code=403)
                    finally:
                        db.close()
        content_length = request.headers.get("content-length")
        if content_length and content_length.isdigit():
            if int(content_length) > current.max_body_mb * 1024 * 1024:
                return JSONResponse({"detail": "Requête trop volumineuse."}, status_code=413)
        response = await call_next(request)
        response.headers.setdefault("X-Content-Type-Options", "nosniff")
        response.headers.setdefault("X-Frame-Options", "DENY")
        response.headers.setdefault("Referrer-Policy", "no-referrer")
        response.headers.setdefault("Permissions-Policy", "camera=(), microphone=(), geolocation=()")
        response.headers.setdefault("Content-Security-Policy", CSP_POLICY)
        response.headers.setdefault("Cross-Origin-Opener-Policy", "same-origin")
        if current.cookie_secure_effective:
            response.headers.setdefault("Strict-Transport-Security", "max-age=31536000; includeSubDomains")
        return response

    app.add_middleware(
        CORSMiddleware,
        allow_origins=settings.cors_origins,
        allow_credentials=True,
        allow_methods=["*"],
        allow_headers=["*"],
        expose_headers=["Content-Disposition"],
    )

    @app.get("/api/health")
    async def health():
        return {
            "status": "ok",
            "app": "NOVA Server Manager",
            "version": __version__,
            "time": datetime.now(timezone.utc).isoformat(),
            "tls": bool(settings.ssl_certfile and settings.ssl_keyfile),
        }

    for router in (
        auth.router,
        users.router,
        system.router,
        services.router,
        terminal.router,
        minecraft.router,
        apps.router,
        monitoring.router,
        files.router,
        music.router,
        audio_api.router,
        app_update_api.router,
        network.router,
        diagnostic_api.router,
        help_api.router,
        maintenance_api.router,
        hardware_api.router,
        public_api.router,
        updates.router,
        backups.router,
        power.router,
        notifications.router,
        settings_api.router,
        ws.router,
        ai_api.router,
        ai_api.ws_router,
        agent_api.router,
        ai_local_api.router,
    ):
        app.include_router(router)

    def _frontend_dist() -> Path | None:
        current = get_settings()
        candidates = []
        if current.frontend_dist:
            candidates.append(Path(current.frontend_dist))
        candidates.append(Path(__file__).resolve().parents[2] / "frontend" / "dist")
        candidates.append(Path("/opt/nova/frontend/dist"))
        for candidate in candidates:
            if (candidate / "index.html").is_file():
                return candidate.resolve()
        return None

    @app.get("/{full_path:path}", include_in_schema=False)
    async def serve_spa(full_path: str):
        dist = _frontend_dist()
        if dist is None:
            raise HTTPException(status_code=404, detail="Interface Web non compilée. Lancez le frontend ou installez NOVA avec install.sh.")
        if full_path.startswith("api/") or full_path == "api":
            raise HTTPException(status_code=404, detail="Ressource introuvable.")
        if full_path:
            candidate = (dist / full_path).resolve()
            if dist in candidate.parents and candidate.is_file():
                return FileResponse(candidate)
        index = dist / "index.html"
        if not index.is_file():
            raise HTTPException(status_code=404, detail="Interface Web introuvable.")
        response = FileResponse(index)
        response.headers["Cache-Control"] = "no-cache"
        return response

    @app.exception_handler(AIError)
    async def ai_error_handler(request: Request, exc: AIError):
        return JSONResponse(status_code=exc.status_code, content={"detail": exc.message})

    @app.exception_handler(Exception)
    async def unhandled_exception(request: Request, exc: Exception):
        logger.exception("Erreur non gérée sur %s %s", request.method, request.url.path)
        return JSONResponse(status_code=500, content={"detail": "Erreur interne du serveur."})

    return app


app = create_app()
