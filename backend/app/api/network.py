"""Page réseau : état, connexions, diagnostics et outils."""
from __future__ import annotations

from fastapi import APIRouter, Depends, HTTPException, Query, Request
from pydantic import BaseModel, Field
from sqlalchemy.orm import Session

from app.core.deps import require_permission
from app.core.security import AuthContext, client_ip, write_audit
from app.database.base import get_db
from app.services.network import (
    NetworkToolError,
    active_connections,
    get_network_overview,
    run_diagnostic,
    run_tool,
)

router = APIRouter(prefix="/api/network", tags=["network"])


class ToolRequest(BaseModel):
    tool: str = Field(pattern="^(ping|dns|http|tcp)$")
    target: str = Field(default="", max_length=512)
    port: int | None = Field(default=None, ge=1, le=65535)


@router.get("/overview")
async def overview(auth: AuthContext = Depends(require_permission("network.view"))):
    return await get_network_overview()


@router.get("/connections")
async def connections(auth: AuthContext = Depends(require_permission("network.view"))):
    items = await active_connections()
    return {"connections": items[:500], "total": len(items)}


@router.get("/diagnostics/{key}")
async def diagnostics(
    key: str,
    auth: AuthContext = Depends(require_permission("network.view")),
):
    try:
        return await run_diagnostic(key)
    except NetworkToolError as exc:
        raise HTTPException(status_code=exc.status_code, detail=exc.message)


@router.post("/tools")
async def tools(
    payload: ToolRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("network.tools")),
    db: Session = Depends(get_db),
):
    try:
        result = await run_tool(payload.tool, payload.target, payload.port)
    except NetworkToolError as exc:
        raise HTTPException(status_code=exc.status_code, detail=exc.message)
    write_audit(
        db, "network.tool", user=auth.user, target=payload.target[:120] or payload.tool,
        detail={"tool": payload.tool, "port": payload.port, "ok": result.get("ok")}, ip_address=client_ip(request),
    )
    return result
