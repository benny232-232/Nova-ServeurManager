"""Tests de la base de connaissances RAG (bibliothèque standard seule)."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

from app.ai.rag import (
    KnowledgeBase,
    RagError,
    chunk_text,
    cosine_similarity,
)
from app.ai.secrets_exclusion import SecretRefused

DIM = 16


def fake_embedder(texts):
    """Vecteur déterministe : compte des caractères par classe modulo DIM."""
    vectors = []
    for text in texts:
        vector = [0.0] * DIM
        for char in text.lower():
            vector[ord(char) % DIM] += 1.0
        if not any(vector):
            vector[0] = 1.0
        vectors.append(vector)
    return vectors


def one_hot(word: str) -> list[float]:
    vector = [0.0] * DIM
    for char in word:
        vector[ord(char) % DIM] += 1.0
    if not any(vector):
        vector[0] = 1.0
    return vector


class ChunkTests(unittest.TestCase):
    def test_empty_text_gives_no_chunk(self) -> None:
        self.assertEqual(chunk_text("   \n\n  "), [])

    def test_short_text_is_one_chunk(self) -> None:
        chunks = chunk_text("Un paragraphe court sur NOVA.", max_chars=200, overlap=20)
        self.assertEqual(len(chunks), 1)
        self.assertEqual(chunks[0].ordinal, 0)

    def test_long_text_is_split_under_limit(self) -> None:
        text = "\n\n".join(f"Paragraphe {index} " + "x" * 120 for index in range(20))
        chunks = chunk_text(text, max_chars=400, overlap=40)
        self.assertGreater(len(chunks), 1)
        for chunk in chunks:
            self.assertLessEqual(len(chunk.text), 400)
        self.assertEqual([c.ordinal for c in chunks], list(range(len(chunks))))

    def test_chunks_overlap(self) -> None:
        text = "a" * 900
        chunks = chunk_text(text, max_chars=300, overlap=50)
        self.assertGreater(len(chunks), 1)
        for previous, current in zip(chunks, chunks[1:]):
            self.assertLess(current.start, previous.end)

    def test_invalid_size_refused(self) -> None:
        with self.assertRaises(RagError):
            chunk_text("texte", max_chars=10)
        with self.assertRaises(RagError):
            chunk_text("texte", max_chars=500, overlap=500)


class CosineTests(unittest.TestCase):
    def test_identical_vectors(self) -> None:
        self.assertAlmostEqual(cosine_similarity([1, 2, 3], [1, 2, 3]), 1.0, places=6)

    def test_orthogonal_vectors(self) -> None:
        self.assertAlmostEqual(cosine_similarity([1, 0], [0, 1]), 0.0, places=6)

    def test_zero_vector_returns_zero(self) -> None:
        self.assertEqual(cosine_similarity([0, 0], [1, 1]), 0.0)

    def test_dimension_mismatch_refused(self) -> None:
        with self.assertRaises(RagError):
            cosine_similarity([1, 2], [1, 2, 3])


class KnowledgeBaseTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = Path(tempfile.mkdtemp(prefix="nova-rag-"))
        self.root = self.tmp / "docs"
        self.root.mkdir()
        self.kb = KnowledgeBase(":memory:")

    def tearDown(self) -> None:
        self.kb.close()

    def test_add_document_counts_chunks(self) -> None:
        result = self.kb.add_document("docs/guide.md", "Installation de NOVA sur Fedora.\n\nPuis lancez le service.", fake_embedder)
        self.assertEqual(result["chunks"], 1)
        self.assertEqual(self.kb.stats()["documents"], 1)

    def test_secret_document_refused(self) -> None:
        with self.assertRaises(SecretRefused):
            self.kb.add_document("docs/.env", "TOKEN=secret", fake_embedder)
        self.assertEqual(self.kb.stats()["documents"], 0)

    def test_private_key_content_refused(self) -> None:
        with self.assertRaises(SecretRefused):
            self.kb.add_document("docs/notes.md", "-----BEGIN PRIVATE KEY-----\nabc", fake_embedder)

    def test_search_returns_cited_sources(self) -> None:
        self.kb.add_document("docs/minecraft.md", "Minecraft tourne dans celestech.service sur le serveur Fedora.", fake_embedder)
        self.kb.add_document("docs/discord.md", "Le bot discord-bot.service lit son jeton dans un fichier local.", fake_embedder)
        sources = self.kb.search("minecraft celestech service", fake_embedder, limit=2, min_score=0.0)
        self.assertTrue(sources)
        self.assertEqual(sources[0].path, "docs/minecraft.md")
        self.assertEqual(sources[0].ordinal, 0)
        self.assertGreaterEqual(sources[0].score, 0.0)

    def test_search_respects_min_score(self) -> None:
        self.kb.add_document("docs/a.md", "zzz", fake_embedder)
        self.assertEqual(self.kb.search("aaaaaaaa", fake_embedder, min_score=0.99), [])

    def test_search_empty_query_refused(self) -> None:
        with self.assertRaises(RagError):
            self.kb.search("   ", fake_embedder)

    def test_search_limit_bounds(self) -> None:
        with self.assertRaises(RagError):
            self.kb.search("texte", fake_embedder, limit=99)

    def test_answer_context_cites_numbers(self) -> None:
        self.kb.add_document("docs/a.md", "Le service celestech utilise Java 21.", fake_embedder)
        sources = self.kb.search("celestech java", fake_embedder, min_score=0.0)
        context = self.kb.build_answer_context(sources)
        self.assertIn("[1] docs/a.md", context)
        self.assertIn("morceau 1", context)

    def test_replace_and_remove(self) -> None:
        self.kb.add_document("docs/a.md", "version 1", fake_embedder)
        self.kb.add_document("docs/a.md", "version 2 plus longue", fake_embedder)
        self.assertEqual(self.kb.stats()["documents"], 1)
        self.assertTrue(self.kb.remove_document("docs/a.md"))
        self.assertFalse(self.kb.remove_document("docs/a.md"))
        self.assertEqual(self.kb.stats()["documents"], 0)

    def test_clear_removes_everything(self) -> None:
        self.kb.add_document("docs/a.md", "un", fake_embedder)
        self.kb.add_document("docs/b.md", "deux", fake_embedder)
        self.assertEqual(self.kb.clear(), 2)
        self.assertEqual(self.kb.stats(), {"documents": 0, "chunks": 0, "bytes": 0})

    def test_import_file_outside_root_refused(self) -> None:
        outside = self.tmp / "outside.md"
        outside.write_text("texte", encoding="utf-8")
        with self.assertRaises(SecretRefused):
            self.kb.import_file(outside, [self.root], fake_embedder)

    def test_import_pdf_refused_cleanly(self) -> None:
        pdf = self.root / "doc.pdf"
        pdf.write_bytes(b"%PDF-1.4")
        with self.assertRaises(RagError) as ctx:
            self.kb.import_file(pdf, [self.root], fake_embedder)
        self.assertEqual(ctx.exception.code, "pdf_unsupported")

    def test_import_text_file_accepted(self) -> None:
        document = self.root / "guide.md"
        document.write_text("# Guide\n\nLe service celestech se gère depuis NOVA.", encoding="utf-8")
        result = self.kb.import_file(document, [self.root], fake_embedder)
        self.assertEqual(result["chunks"], 1)

    def test_import_denied_extension_refused(self) -> None:
        script = self.root / "run.exe"
        script.write_bytes(b"MZ")
        with self.assertRaises(RagError) as ctx:
            self.kb.import_file(script, [self.root], fake_embedder)
        self.assertEqual(ctx.exception.code, "bad_format")

    def test_import_secret_name_refused_before_read(self) -> None:
        secret = self.root / "credentials.json"
        secret.write_text('{"token": "abc"}', encoding="utf-8")
        with self.assertRaises(SecretRefused):
            self.kb.import_file(secret, [self.root], fake_embedder)

    def test_vectors_are_binary_packed(self) -> None:
        self.kb.add_document("docs/a.md", "texte de test", fake_embedder)
        row = self.kb._conn.execute("SELECT vector FROM chunks").fetchone()  # noqa: SLF001 - test interne
        self.assertIsInstance(row["vector"], bytes)
        self.assertEqual(len(row["vector"]), DIM * 8)

    def test_one_hot_embedding_ranks_document(self) -> None:
        self.kb.add_document("docs/target.md", "alpha", lambda texts: [one_hot("alpha") for _ in texts])
        self.kb.add_document("docs/other.md", "beta", lambda texts: [one_hot("beta") for _ in texts])
        sources = self.kb.search("alpha", lambda texts: [one_hot("alpha") for _ in texts], min_score=0.0)
        self.assertEqual(sources[0].path, "docs/target.md")


if __name__ == "__main__":
    unittest.main()
