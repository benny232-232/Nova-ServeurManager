"""Client HTTP local du moteur de langage Ollama (phase 3).

Le moteur écoute uniquement sur la boucle locale. Ce module refuse tout hôte qui
n'est pas ``127.0.0.1`` ou ``::1``, refuse les redirections et n'ajoute aucun
réessai automatique sur une action modifiante (téléchargement, création,
suppression). Bibliothèque standard uniquement : ``urllib`` et ``json``.
"""
from __future__ import annotations

import json
import socket
from collections.abc import Iterator
from dataclasses import dataclass
from typing import Any
from urllib.error import HTTPError, URLError
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, ProxyHandler, Request, build_opener

DEFAULT_BASE_URL = "http://127.0.0.1:11434"
ALLOWED_HOSTS = {"127.0.0.1", "::1"}
DEFAULT_TIMEOUT = 30.0
STREAM_TIMEOUT = 300.0
MAX_RESPONSE_BYTES = 8 * 1024 * 1024
MAX_PROMPT_CHARS = 32_000


class OllamaError(Exception):
    """Erreur du moteur local, avec un code stable pour l'interface."""

    def __init__(self, message: str, code: str = "ollama_error", status: int | None = None):
        self.code = code
        self.status = status
        super().__init__(message)


class ModelMissingError(OllamaError):
    def __init__(self, model: str):
        super().__init__(f"Le modèle « {model} » n'est pas installé.", "model_missing", 404)
        self.model = model


def validate_local_base_url(base_url: str) -> str:
    """Vérifie que l'adresse du moteur est strictement locale. Lève ``OllamaError``."""
    if not isinstance(base_url, str) or not base_url.strip():
        raise OllamaError("Adresse du moteur vide.", "bad_base_url")
    parts = urlsplit(base_url.strip())
    if parts.scheme not in ("http", "https"):
        raise OllamaError("Seul http(s) est accepté pour le moteur local.", "bad_base_url")
    if parts.username or parts.password:
        raise OllamaError("Identifiants interdits dans l'adresse du moteur.", "bad_base_url")
    if parts.query or parts.fragment or parts.path not in ("", "/"):
        raise OllamaError("Chemin, requête ou fragment interdits dans l'adresse du moteur.", "bad_base_url")
    host = (parts.hostname or "").strip("[]").lower()
    if host not in ALLOWED_HOSTS:
        raise OllamaError(
            f"Hôte « {host or '?'} » refusé : le moteur doit rester sur 127.0.0.1 ou ::1.",
            "remote_engine_forbidden",
        )
    try:
        port = parts.port or 11434
    except ValueError as exc:
        raise OllamaError("Port du moteur invalide.", "bad_base_url") from exc
    if not 1 <= port <= 65535:
        raise OllamaError("Port du moteur hors limites.", "bad_base_url")
    display_host = "127.0.0.1" if host == "127.0.0.1" else "[::1]"
    return f"{parts.scheme}://{display_host}:{port}"


class _NoRedirect(HTTPRedirectHandler):
    """Toute redirection est une erreur : le moteur ne doit jamais sortir de la machine."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):  # noqa: D401, ANN001 - signature urllib
        raise HTTPError(req.full_url, code, f"Redirection refusée vers {newurl}", headers, fp)


def _opener():
    # ProxyHandler({}) : aucun proxy d'environnement, jamais.
    return build_opener(ProxyHandler({}), _NoRedirect())


def _decode_json(payload: bytes) -> Any:
    try:
        return json.loads(payload.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise OllamaError("Réponse illisible du moteur local.", "bad_response") from exc


def iter_ndjson(response) -> Iterator[dict[str, Any]]:
    """Lit un flux NDJSON ligne par ligne. Les lignes vides sont ignorées."""
    for raw in response:
        line = raw.decode("utf-8", "replace").strip()
        if not line:
            continue
        try:
            item = json.loads(line)
        except json.JSONDecodeError as exc:
            raise OllamaError("Flux du moteur local invalide.", "bad_stream") from exc
        if not isinstance(item, dict):
            raise OllamaError("Flux du moteur local invalide.", "bad_stream")
        yield item


@dataclass(frozen=True)
class ChatMessage:
    role: str
    content: str

    def as_dict(self) -> dict[str, str]:
        if self.role not in ("system", "user", "assistant"):
            raise OllamaError("Rôle de message invalide.", "bad_role")
        return {"role": self.role, "content": self.content}


@dataclass(frozen=True)
class ChatOptions:
    temperature: float = 0.7
    num_ctx: int = 4096
    num_thread: int | None = None
    keep_alive: str = "5m"

    def as_payload(self) -> dict[str, Any]:
        if not 0.0 <= self.temperature <= 2.0:
            raise OllamaError("Température hors limites (0 à 2).", "bad_options")
        if not 128 <= self.num_ctx <= 131_072:
            raise OllamaError("Contexte hors limites (128 à 131072).", "bad_options")
        payload: dict[str, Any] = {"temperature": self.temperature, "num_ctx": self.num_ctx}
        if self.num_thread is not None:
            if not 1 <= self.num_thread <= 256:
                raise OllamaError("Nombre de threads hors limites.", "bad_options")
            payload["num_thread"] = self.num_thread
        return payload


class OllamaClient:
    """Client minimal et strict du moteur local."""

    def __init__(self, base_url: str = DEFAULT_BASE_URL, timeout: float = DEFAULT_TIMEOUT):
        self.base_url = validate_local_base_url(base_url)
        self.timeout = float(timeout)
        self._opener = _opener()

    # ------------------------------------------------------------------ interne
    def _request(
        self,
        method: str,
        path: str,
        payload: dict[str, Any] | None = None,
        timeout: float | None = None,
        stream: bool = False,
        model: str | None = None,
    ):
        if not path.startswith("/"):
            raise OllamaError("Chemin interne invalide.", "bad_path")
        data = None
        headers = {"Accept": "application/x-ndjson" if stream else "application/json"}
        if payload is not None:
            data = json.dumps(payload).encode("utf-8")
            headers["Content-Type"] = "application/json"
        request = Request(self.base_url + path, data=data, method=method, headers=headers)
        try:
            return self._opener.open(request, timeout=timeout or self.timeout)
        except HTTPError as exc:
            if exc.code == 404 and model:
                raise ModelMissingError(model) from exc
            if exc.code == 404:
                raise OllamaError(f"Endpoint absent du moteur ({path}).", "not_found", 404) from exc
            raise OllamaError(f"Le moteur a répondu {exc.code}.", "http_error", exc.code) from exc
        except (URLError, socket.timeout, TimeoutError) as exc:
            raise OllamaError("Le moteur local ne répond pas.", "unreachable") from exc

    def _json(
        self,
        method: str,
        path: str,
        payload: dict[str, Any] | None = None,
        timeout: float | None = None,
        model: str | None = None,
    ) -> Any:
        response = self._request(method, path, payload, timeout=timeout, model=model)
        try:
            with response:
                body = response.read(MAX_RESPONSE_BYTES + 1)
        except (TimeoutError, socket.timeout) as exc:
            raise OllamaError("Le moteur local ne répond pas (délai dépassé).", "unreachable") from exc
        except OSError as exc:
            raise OllamaError("Connexion au moteur local interrompue.", "unreachable") from exc
        if len(body) > MAX_RESPONSE_BYTES:
            raise OllamaError("Réponse du moteur trop volumineuse.", "too_large")
        return _decode_json(body)

    # ------------------------------------------------------------------ lecture
    def version(self) -> str:
        data = self._json("GET", "/api/version")
        version = data.get("version") if isinstance(data, dict) else None
        if not isinstance(version, str) or not version:
            raise OllamaError("Version du moteur absente.", "bad_response")
        return version

    def is_available(self) -> bool:
        try:
            self.version()
        except OllamaError:
            return False
        return True

    def list_models(self) -> list[dict[str, Any]]:
        data = self._json("GET", "/api/tags")
        models = data.get("models") if isinstance(data, dict) else None
        if not isinstance(models, list):
            raise OllamaError("Liste des modèles illisible.", "bad_response")
        result: list[dict[str, Any]] = []
        for item in models:
            if not isinstance(item, dict):
                continue
            name = item.get("name") or item.get("model")
            if not isinstance(name, str) or not name:
                continue
            size = item.get("size")
            result.append(
                {
                    "name": name,
                    "size_bytes": int(size) if isinstance(size, (int, float)) else None,
                    "modified_at": item.get("modified_at") if isinstance(item.get("modified_at"), str) else None,
                    "families": item.get("details", {}).get("families") if isinstance(item.get("details"), dict) else None,
                }
            )
        return result

    def show(self, model: str) -> dict[str, Any]:
        name = _require_model(model)
        data = self._json("POST", "/api/show", {"model": name}, model=name)
        if not isinstance(data, dict):
            raise OllamaError("Détails du modèle illisibles.", "bad_response")
        return data

    def embeddings(self, model: str, inputs: list[str]) -> list[list[float]]:
        if not inputs:
            return []
        if len(inputs) > 256:
            raise OllamaError("Trop de textes envoyés au moteur (256 maximum).", "too_many_inputs")
        name = _require_model(model)
        data = self._json("POST", "/api/embed", {"model": name, "input": inputs}, model=name)
        vectors = data.get("embeddings") if isinstance(data, dict) else None
        if not isinstance(vectors, list) or len(vectors) != len(inputs):
            raise OllamaError("Vecteurs illisibles.", "bad_response")
        result: list[list[float]] = []
        for vector in vectors:
            if not isinstance(vector, list) or not vector:
                raise OllamaError("Vecteur vide.", "bad_response")
            result.append([float(value) for value in vector])
        return result

    # ------------------------------------------------------------------ chat
    def chat(
        self,
        model: str,
        messages: list[ChatMessage],
        options: ChatOptions | None = None,
        keep_alive: str | None = None,
    ) -> Iterator[dict[str, Any]]:
        """Réponse en flux. Chaque élément contient ``token`` ou ``done``."""
        if not messages:
            raise OllamaError("Aucun message à envoyer.", "empty_request")
        payload: dict[str, Any] = {
            "model": _require_model(model),
            "messages": [message.as_dict() for message in messages],
            "stream": True,
            "options": (options or ChatOptions()).as_payload(),
        }
        if keep_alive:
            payload["keep_alive"] = keep_alive
        total = sum(len(message.content) for message in messages)
        if total > MAX_PROMPT_CHARS:
            raise OllamaError(f"Requête trop longue ({total} caractères, {MAX_PROMPT_CHARS} maximum).", "too_long")
        response = self._request("POST", "/api/chat", payload, timeout=STREAM_TIMEOUT, stream=True, model=payload["model"])
        with response:
            for item in iter_ndjson(response):
                if item.get("error"):
                    raise OllamaError(str(item["error"]), "engine_error")
                message = item.get("message") if isinstance(item.get("message"), dict) else {}
                token = message.get("content")
                done = bool(item.get("done"))
                if isinstance(token, str) and token:
                    yield {"token": token}
                if done:
                    yield {"done": True, "eval_count": item.get("eval_count")}
                    return

    # ------------------------------------------------------------------ actions
    def pull(self, model: str) -> Iterator[dict[str, Any]]:
        """Télécharge un modèle. Aucun réessai automatique."""
        payload = {"model": _require_model(model), "stream": True}
        response = self._request("POST", "/api/pull", payload, timeout=STREAM_TIMEOUT, stream=True, model=payload["model"])
        with response:
            for item in iter_ndjson(response):
                if item.get("error"):
                    raise OllamaError(str(item["error"]), "pull_failed")
                yield item

    def delete(self, model: str) -> None:
        name = _require_model(model)
        response = self._request("DELETE", "/api/delete", {"model": name}, model=name)
        response.close()

    def create_model(self, name: str, modelfile: str, from_model: str | None = None) -> Iterator[dict[str, Any]]:
        """Crée un assistant personnalisé (``ollama create``). Aucun réessai."""
        payload: dict[str, Any] = {"model": _require_model(name), "modelfile": modelfile, "stream": True}
        if from_model:
            payload["from"] = _require_model(from_model)
        response = self._request("POST", "/api/create", payload, timeout=STREAM_TIMEOUT, stream=True)
        with response:
            for item in iter_ndjson(response):
                if item.get("error"):
                    raise OllamaError(str(item["error"]), "create_failed")
                yield item


def _require_model(model: str) -> str:
    if not isinstance(model, str) or not model.strip():
        raise OllamaError("Nom de modèle vide.", "bad_model")
    name = model.strip()
    if len(name) > 128 or any(ch in name for ch in "\r\n\t /\\"):
        raise OllamaError("Nom de modèle invalide.", "bad_model")
    allowed = set("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._:-")
    if not set(name) <= allowed:
        raise OllamaError("Nom de modèle invalide.", "bad_model")
    return name


def _model_from_path(path: str) -> str:
    parts = [part for part in path.split("/") if part]
    return parts[-1] if parts else "?"
