"""Point d'entrée Uvicorn (HTTP/HTTPS + WebSocket)."""
from __future__ import annotations

import logging
import os

import uvicorn

from app.core.config import get_settings

logger = logging.getLogger("nova")


def main() -> None:
    settings = get_settings()
    kwargs: dict = {
        "host": settings.host,
        "port": settings.port,
        "log_level": settings.log_level,
        "proxy_headers": True,
        "forwarded_allow_ips": "127.0.0.1",
        "timeout_keep_alive": 30,
        "ws_max_size": 16 * 1024 * 1024,
    }
    cert, key = settings.ssl_certfile, settings.ssl_keyfile
    if cert and key and os.path.isfile(cert) and os.path.isfile(key):
        kwargs.update(ssl_certfile=cert, ssl_keyfile=key)
        logger.info("TLS activé (%s)", cert)
    else:
        logger.warning("TLS non configuré : utilisez HTTPS pour tout accès distant (Tailscale ou certificat).")
    uvicorn.run("app.main:app", **kwargs)


if __name__ == "__main__":
    main()
