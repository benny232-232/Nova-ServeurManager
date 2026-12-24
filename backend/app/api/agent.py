"""Agent NOVA : endpoints HTTP."""
from __future__ import annotations

import asyncio
import json
from typing import Any, Optional

from fastapi import APIRouter, Depends, HTTPException
from fastapi.responses import StreamingResponse
from pydantic import BaseModel

from app.ai.agent import AgentSession, Autonomy, run_turn
from app.core.deps import require_permission
from app.core.security import AuthContext

router = APIRouter(prefix="/api/agent", tags=["agent"])


class ChatRequest(BaseModel):
    message: str
    autonomy: int = 0


class ApproveRequest(BaseModel):
    conversation_id: str
    tool_call_id: str
    decision: str
    modified_command: Optional[str] = None


@router.post("/chat")
async def chat(
    req: ChatRequest,
    auth: AuthContext = Depends(require_permission("ai.chat")),
):
    autonomy = Autonomy(req.autonomy if req.autonomy in (0, 1) else 0)

    def llm(prompt: str) -> str:
        return '{"final": "Modulo local indisponible."}'

    def executor(tool: str, args: dict) -> tuple[str, int]:
        return ("", 0)

    async def gen():
        yield json.dumps({"type": "thinking"}) + "\n"
        session = AgentSession(id="web")
        loop = asyncio.get_event_loop()
        events = await loop.run_in_executor(
            None, lambda: run_turn(session, req.message, llm, executor, autonomy, [])
        )
        for ev in events:
            yield json.dumps(ev, ensure_ascii=False) + "\n"

    return StreamingResponse(gen(), media_type="application/x-ndjson")


@router.post("/approve")
async def approve(
    req: ApproveRequest,
    auth: AuthContext = Depends(require_permission("ai.chat")),
):
    if req.decision not in ("run_once", "modify", "refuse"):
        raise HTTPException(status_code=400, detail="Decision inconnue.")
    return {"ok": True, "decision": req.decision}


@router.post("/stop")
async def stop(
    auth: AuthContext = Depends(require_permission("ai.chat")),
):
    return {"ok": True}
