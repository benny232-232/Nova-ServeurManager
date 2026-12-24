"""Client RCON (protocole Source) pour la console Minecraft.

Les commandes de la console Minecraft passent uniquement par RCON, jamais par
le shell Linux.
"""
from __future__ import annotations

import socket
import struct

SERVERDATA_AUTH = 3
SERVERDATA_AUTH_RESPONSE = 2
SERVERDATA_EXECCOMMAND = 2
SERVERDATA_RESPONSE_VALUE = 0


class RconError(Exception):
    pass


def _encode(request_id: int, packet_type: int, body: str) -> bytes:
    payload = struct.pack("<ii", request_id, packet_type) + body.encode("utf-8") + b"\x00\x00"
    return struct.pack("<i", len(payload)) + payload


def _recv_exact(sock: socket.socket, length: int) -> bytes:
    data = bytearray()
    while len(data) < length:
        chunk = sock.recv(length - len(data))
        if not chunk:
            raise RconError("Connexion RCON fermée par le serveur.")
        data.extend(chunk)
    return bytes(data)


def _read_packet(sock: socket.socket) -> tuple[int, int, str]:
    raw_length = _recv_exact(sock, 4)
    (length,) = struct.unpack("<i", raw_length)
    if length < 10 or length > 1024 * 1024:
        raise RconError("Paquet RCON invalide.")
    payload = _recv_exact(sock, length)
    request_id, packet_type = struct.unpack("<ii", payload[:8])
    body = payload[8:-2].decode("utf-8", "replace")
    return request_id, packet_type, body


def _parse_address(address: tuple) -> tuple[str, int, bool]:
    return str(address[0]), int(address[1]), len(address) == 4


class RconClient:
    def __init__(self, host: str, port: int, password: str, timeout: float = 5.0) -> None:
        self.host = host
        self.port = int(port)
        self.password = password
        self.timeout = float(timeout)

    def execute(self, command: str) -> str:
        if not command or "\x00" in command:
            raise RconError("Commande RCON invalide.")
        try:
            sock = socket.create_connection((self.host, self.port), timeout=self.timeout)
        except OSError as exc:
            raise RconError(f"Impossible de joindre RCON sur {self.host}:{self.port} ({exc}).") from exc
        try:
            sock.settimeout(self.timeout)
            # --- Authentification ---
            auth_id = 1
            sock.sendall(_encode(auth_id, SERVERDATA_AUTH, self.password))
            authenticated = False
            for _ in range(3):
                rid, rtype, _body = _read_packet(sock)
                if rid == -1:
                    raise RconError("Authentification RCON refusée (mot de passe incorrect).")
                if rid == auth_id and rtype in (SERVERDATA_AUTH_RESPONSE, SERVERDATA_RESPONSE_VALUE):
                    authenticated = True
                    break
            if not authenticated:
                raise RconError("Réponse d'authentification RCON invalide.")
            # --- Commande ---
            cmd_id = 2
            sock.sendall(_encode(cmd_id, SERVERDATA_EXECCOMMAND, command))
            chunks: list[str] = []
            sock.settimeout(self.timeout)
            try:
                rid, rtype, body = _read_packet(sock)
                if rid == -1:
                    raise RconError("Commande RCON refusée.")
                chunks.append(body)
                # Certains serveurs envoient la réponse en plusieurs paquets.
                sock.settimeout(0.15)
                while True:
                    try:
                        rid, rtype, body = _read_packet(sock)
                    except (socket.timeout, TimeoutError):
                        break
                    if rid != cmd_id:
                        break
                    chunks.append(body)
            except (socket.timeout, TimeoutError):
                chunks.append("")
            return "".join(chunks)
        except RconError:
            raise
        except (socket.timeout, TimeoutError) as exc:
            raise RconError("Délai d'attente RCON dépassé.") from exc
        except OSError as exc:
            raise RconError(f"Erreur de communication RCON : {exc}") from exc
        finally:
            try:
                sock.close()
            except OSError:
                pass


async def rcon_execute(host: str, port: int, password: str, command: str, timeout: float = 5.0) -> str:
    import asyncio

    return await asyncio.to_thread(RconClient(host, port, password, timeout).execute, command)
