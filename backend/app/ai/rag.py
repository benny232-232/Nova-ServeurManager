"""Base de connaissances locale de NOVA (RAG, phase 3).

Tout reste sur le serveur : découpage en morceaux, vecteurs stockés dans SQLite,
recherche par similarité cosinus en Python pur, réponses avec sources citées.

Aucun fichier sensible n'entre dans l'index : voir
:mod:`app.ai.secrets_exclusion`. Le module n'importe ni FastAPI ni psutil, ce qui
permet de le tester avec la bibliothèque standard seule.
"""
from __future__ import annotations

import hashlib
import math
import re
import sqlite3
from array import array
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from app.ai.secrets_exclusion import (
    SecretRefused,
    content_exclusion_reason,
    ensure_importable,
    name_exclusion_reason,
)

DEFAULT_CHUNK_CHARS = 1200
DEFAULT_OVERLAP_CHARS = 150
MIN_CHUNK_CHARS = 80
MAX_CHUNK_CHARS = 8000
MAX_DOCUMENT_BYTES = 4 * 1024 * 1024
MAX_SEARCH_RESULTS = 20
DEFAULT_MIN_SCORE = 0.30
TEXT_SUFFIXES = (".txt", ".md", ".markdown", ".rst", ".log", ".csv", ".json", ".yaml", ".yml", ".py", ".sh")
PDF_SUFFIXES = (".pdf",)

Embedder = Callable[[Sequence[str]], list[list[float]]]


class RagError(Exception):
    """Erreur de la base de connaissances, avec un code stable."""

    def __init__(self, message: str, code: str = "rag_error"):
        self.code = code
        super().__init__(message)


@dataclass(frozen=True)
class Chunk:
    ordinal: int
    text: str
    start: int
    end: int


@dataclass(frozen=True)
class Source:
    path: str
    ordinal: int
    score: float
    snippet: str

    def as_dict(self) -> dict[str, Any]:
        return {"path": self.path, "chunk": self.ordinal, "score": round(self.score, 4), "snippet": self.snippet}


# --------------------------------------------------------------------------- découpage
def _clean_text(text: str) -> str:
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    text = re.sub(r"[ \t]+\n", "\n", text)
    return text.strip()


def chunk_text(
    text: str,
    max_chars: int = DEFAULT_CHUNK_CHARS,
    overlap: int = DEFAULT_OVERLAP_CHARS,
) -> list[Chunk]:
    """Découpe un texte en morceaux qui respectent les paragraphes.

    Les morceaux font au plus ``max_chars`` caractères, se recouvrent de ``overlap``
    caractères au plus et ne coupent pas un mot si un paragraphe tient dans la taille.
    """
    if not isinstance(text, str):
        raise RagError("Texte invalide.", "bad_text")
    if not MIN_CHUNK_CHARS <= max_chars <= MAX_CHUNK_CHARS:
        raise RagError(f"Taille de morceau hors limites ({MIN_CHUNK_CHARS}-{MAX_CHUNK_CHARS}).", "bad_size")
    if not 0 <= overlap < max_chars:
        raise RagError("Recouvrement invalide.", "bad_overlap")
    cleaned = _clean_text(text)
    if not cleaned:
        return []

    chunks: list[Chunk] = []
    cursor = 0
    length = len(cleaned)
    while cursor < length:
        end = min(cursor + max_chars, length)
        if end < length:
            # Cherche une frontière de paragraphe, puis de phrase, puis d'espace.
            window = cleaned[cursor:end]
            for separator in ("\n\n", "\n", ". ", " "):
                position = window.rfind(separator)
                if position >= MIN_CHUNK_CHARS // 2:
                    end = cursor + position + len(separator)
                    break
        piece = cleaned[cursor:end].strip()
        if piece:
            chunks.append(Chunk(ordinal=len(chunks), text=piece, start=cursor, end=end))
        if end >= length:
            break
        cursor = max(end - overlap, cursor + 1)
    return chunks


# --------------------------------------------------------------------------- vecteurs
def cosine_similarity(left: Sequence[float], right: Sequence[float]) -> float:
    """Similarité cosinus entre deux vecteurs non vides. Lève ``RagError`` sinon."""
    if not left or not right:
        raise RagError("Vecteur vide.", "bad_vector")
    if len(left) != len(right):
        raise RagError("Vecteurs de tailles différentes.", "bad_vector")
    dot = 0.0
    norm_left = 0.0
    norm_right = 0.0
    for a, b in zip(left, right):
        dot += a * b
        norm_left += a * a
        norm_right += b * b
    if norm_left <= 0.0 or norm_right <= 0.0:
        return 0.0
    return dot / (math.sqrt(norm_left) * math.sqrt(norm_right))


def _pack(vector: Sequence[float]) -> bytes:
    return array("d", [float(value) for value in vector]).tobytes()


def _unpack(blob: bytes) -> list[float]:
    if not blob or len(blob) % 8 != 0:
        raise RagError("Vecteur stocké illisible.", "bad_vector")
    values = array("d")
    values.frombytes(blob)
    return values.tolist()


# --------------------------------------------------------------------------- stockage
SCHEMA = """
CREATE TABLE IF NOT EXISTS documents (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    path TEXT NOT NULL UNIQUE,
    sha256 TEXT NOT NULL,
    bytes INTEGER NOT NULL,
    chunk_count INTEGER NOT NULL,
    model TEXT NOT NULL,
    imported_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS chunks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    document_id INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL,
    text TEXT NOT NULL,
    vector BLOB NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_chunks_document ON chunks(document_id);
"""


class KnowledgeBase:
    """Index local : documents, morceaux et vecteurs dans SQLite."""

    def __init__(self, database_path: str | Path = ":memory:"):
        self.path = str(database_path)
        self._conn = sqlite3.connect(self.path)
        self._conn.row_factory = sqlite3.Row
        self._conn.execute("PRAGMA foreign_keys = ON")
        self._conn.executescript(SCHEMA)
        self._conn.commit()

    def close(self) -> None:
        self._conn.close()

    def __enter__(self) -> KnowledgeBase:
        return self

    def __exit__(self, *exc_info) -> None:  # noqa: ANN002 - protocole contextlib
        self.close()

    # ------------------------------------------------------------------ documents
    def add_document(self, path: str | Path, text: str, embedder: Embedder, model: str = "local") -> dict[str, Any]:
        """Découpe, vectorise et enregistre un document. Remplace une version antérieure."""
        raw_path = str(path)
        reason = name_exclusion_reason(raw_path)
        if reason:
            raise SecretRefused(reason, raw_path)
        reason = content_exclusion_reason(text)
        if reason:
            raise SecretRefused(reason, raw_path)
        data = text.encode("utf-8", "replace")
        if len(data) > MAX_DOCUMENT_BYTES:
            raise RagError(f"Document trop volumineux ({len(data)} octets).", "too_large")
        pieces = chunk_text(text)
        if not pieces:
            raise RagError("Document vide.", "empty_document")
        vectors = embedder([piece.text for piece in pieces])
        if len(vectors) != len(pieces):
            raise RagError("Nombre de vecteurs incohérent.", "bad_embedding")
        digest = hashlib.sha256(data).hexdigest()
        now = datetime.now(timezone.utc).isoformat()
        with self._conn:
            self._conn.execute("DELETE FROM documents WHERE path = ?", (raw_path,))
            cursor = self._conn.execute(
                "INSERT INTO documents (path, sha256, bytes, chunk_count, model, imported_at) VALUES (?,?,?,?,?,?)",
                (raw_path, digest, len(data), len(pieces), model, now),
            )
            document_id = int(cursor.lastrowid)
            self._conn.executemany(
                "INSERT INTO chunks (document_id, ordinal, text, vector) VALUES (?,?,?,?)",
                [(document_id, piece.ordinal, piece.text, _pack(vector)) for piece, vector in zip(pieces, vectors)],
            )
        return {
            "path": raw_path,
            "chunks": len(pieces),
            "bytes": len(data),
            "sha256": digest,
            "imported_at": now,
        }

    def import_file(
        self,
        path: str | Path,
        allowed_roots: Sequence[str | Path],
        embedder: Embedder,
        model: str = "local",
    ) -> dict[str, Any]:
        """Importe un fichier après contrôle du chemin, du nom et du contenu."""
        resolved = ensure_importable(path, allowed_roots)
        suffix = resolved.suffix.lower()
        if suffix in PDF_SUFFIXES:
            raise RagError(
                "Les fichiers PDF ne sont pas acceptés : aucune bibliothèque d'extraction sûre n'est installée. "
                "Exportez le texte ou convertissez le fichier en Markdown.",
                "pdf_unsupported",
            )
        if suffix not in TEXT_SUFFIXES:
            raise RagError(f"Format non pris en charge « {suffix or 'sans extension'} ».", "bad_format")
        try:
            size = resolved.stat().st_size
        except OSError as exc:
            raise RagError(f"Fichier illisible : {exc}", "unreadable") from exc
        if size > MAX_DOCUMENT_BYTES:
            raise RagError(f"Fichier trop volumineux ({size} octets).", "too_large")
        try:
            text = resolved.read_text(encoding="utf-8", errors="replace")
        except OSError as exc:
            raise RagError(f"Fichier illisible : {exc}", "unreadable") from exc
        return self.add_document(resolved, text, embedder, model=model)

    def list_documents(self) -> list[dict[str, Any]]:
        rows = self._conn.execute(
            "SELECT path, bytes, chunk_count, model, imported_at FROM documents ORDER BY path"
        ).fetchall()
        return [dict(row) for row in rows]

    def remove_document(self, path: str | Path) -> bool:
        with self._conn:
            cursor = self._conn.execute("DELETE FROM documents WHERE path = ?", (str(path),))
        return cursor.rowcount > 0

    def clear(self) -> int:
        with self._conn:
            cursor = self._conn.execute("DELETE FROM documents")
            self._conn.execute("DELETE FROM chunks")
        return cursor.rowcount

    def stats(self) -> dict[str, Any]:
        documents = self._conn.execute("SELECT COUNT(*) AS n, COALESCE(SUM(bytes),0) AS b FROM documents").fetchone()
        chunks = self._conn.execute("SELECT COUNT(*) AS n FROM chunks").fetchone()
        return {"documents": int(documents["n"]), "chunks": int(chunks["n"]), "bytes": int(documents["b"])}

    # ------------------------------------------------------------------ recherche
    def search(
        self,
        query: str,
        embedder: Embedder,
        limit: int = 5,
        min_score: float = DEFAULT_MIN_SCORE,
    ) -> list[Source]:
        """Retourne les meilleurs morceaux avec leur source. Jamais de source inventée."""
        if not isinstance(query, str) or not query.strip():
            raise RagError("Question vide.", "empty_query")
        if not 1 <= limit <= MAX_SEARCH_RESULTS:
            raise RagError(f"Nombre de résultats hors limites (1-{MAX_SEARCH_RESULTS}).", "bad_limit")
        vectors = embedder([query.strip()])
        if len(vectors) != 1:
            raise RagError("Vecteur de question manquant.", "bad_embedding")
        query_vector = vectors[0]
        rows = self._conn.execute(
            "SELECT c.ordinal AS ordinal, c.text AS text, c.vector AS vector, d.path AS path "
            "FROM chunks c JOIN documents d ON d.id = c.document_id"
        ).fetchall()
        scored: list[Source] = []
        for row in rows:
            try:
                score = cosine_similarity(query_vector, _unpack(row["vector"]))
            except RagError:
                continue
            if score < min_score:
                continue
            snippet = row["text"][:280].replace("\n", " ").strip()
            scored.append(Source(path=row["path"], ordinal=int(row["ordinal"]), score=score, snippet=snippet))
        scored.sort(key=lambda source: (-source.score, source.path, source.ordinal))
        return scored[:limit]

    def build_answer_context(self, sources: Iterable[Source], max_chars: int = 6000) -> str:
        """Construit le contexte cité envoyé au moteur : chaque extrait a son numéro."""
        parts: list[str] = []
        used = 0
        for index, source in enumerate(sources, start=1):
            header = f"[{index}] {source.path} — morceau {source.ordinal + 1}\n"
            body = source.snippet
            block = header + body + "\n\n"
            if used + len(block) > max_chars:
                break
            parts.append(block)
            used += len(block)
        if not parts:
            return ""
        return "Sources disponibles (cite-les avec [n]) :\n\n" + "".join(parts)


def import_directory(
    directory: str | Path,
    allowed_roots: Sequence[str | Path],
    embedder: Embedder,
    database_path: str | Path = ":memory:",
    model: str = "local",
    max_files: int = 500,
) -> dict[str, Any]:
    """Importe un dossier autorisé. Les fichiers refusés sont comptés, jamais lus."""
    root = ensure_importable(directory, allowed_roots)
    if not root.is_dir():
        raise RagError("Le chemin n'est pas un dossier.", "not_a_directory")
    imported: list[dict[str, Any]] = []
    refused: list[dict[str, str]] = []
    with KnowledgeBase(database_path) as kb:
        for candidate in sorted(root.rglob("*")):
            if len(imported) >= max_files:
                refused.append({"path": str(root), "reason": f"limite de {max_files} fichiers atteinte"})
                break
            if not candidate.is_file():
                continue
            try:
                imported.append(kb.import_file(candidate, allowed_roots, embedder, model=model))
            except (SecretRefused, RagError) as exc:
                reason = getattr(exc, "reason", None) or str(exc)
                refused.append({"path": str(candidate), "reason": reason})
    return {"imported": imported, "refused": refused}
