"""Tests du matériel et de la recommandation de modèles (stdlib seule)."""
from __future__ import annotations

import unittest

from app.ai import hardware as hw

GB = 1024**3


class MemoryTests(unittest.TestCase):
    def test_usable_memory_keeps_reserve(self) -> None:
        self.assertEqual(hw.usable_memory_mb(8192, reserve_mb=2048), 6144)
        # 75 % de la RAM libre au plus.
        self.assertEqual(hw.usable_memory_mb(4096, reserve_mb=256), 3072)

    def test_usable_memory_never_negative(self) -> None:
        self.assertEqual(hw.usable_memory_mb(1024, reserve_mb=2048), 0.0)
        self.assertEqual(hw.usable_memory_mb(0, reserve_mb=2048), 0.0)

    def test_memory_snapshot_shape(self) -> None:
        memory = hw.memory_snapshot()
        self.assertIn("total_mb", memory)
        self.assertIn("available_mb", memory)
        self.assertIn("source", memory)

    def test_cpu_snapshot_shape(self) -> None:
        cpu = hw.cpu_snapshot()
        self.assertGreaterEqual(cpu["cores"], 0)
        self.assertIn("avx2", cpu)
        self.assertIsInstance(cpu["avx2"], bool)

    def test_gpu_never_invented(self) -> None:
        gpu = hw.gpu_snapshot()
        self.assertIn(gpu["vendor"], {"cpu", "nvidia", "amd-rocm"})
        if gpu["vendor"] == "cpu":
            self.assertEqual(gpu["name"], "CPU seul")

    def test_disk_snapshot_shape(self) -> None:
        disk = hw.disk_snapshot("/")
        self.assertGreater(disk["total_gb"], 0)
        self.assertGreaterEqual(disk["free_gb"], 0)


class RecommendationTests(unittest.TestCase):
    def test_model_fitting_in_ram(self) -> None:
        catalog = [{"name": "petit:1b", "size_bytes": 1 * GB}]
        result = hw.recommend_models(catalog, available_mb=8192)
        self.assertEqual(len(result), 1)
        self.assertTrue(result[0].fits)

    def test_model_too_big_is_blocked_with_reason(self) -> None:
        catalog = [{"name": "gros:70b", "size_bytes": 40 * GB}]
        result = hw.recommend_models(catalog, available_mb=8192)
        self.assertFalse(result[0].fits)
        self.assertIn("budget", result[0].reason)

    def test_minecraft_reserve_counts(self) -> None:
        # 6 Go libres, réserve 2 Go → budget 4 Go ; un modèle de 3,5 Go (x1,25 ≈ 4,4 Go) ne tient pas.
        catalog = [{"name": "moyen:8b", "size_bytes": int(3.5 * GB)}]
        self.assertFalse(hw.recommend_models(catalog, available_mb=6144, reserve_mb=2048)[0].fits)
        self.assertTrue(hw.recommend_models(catalog, available_mb=6144, reserve_mb=512)[0].fits)

    def test_unknown_ram_is_not_a_positive_answer(self) -> None:
        catalog = [{"name": "petit:1b", "size_bytes": 1 * GB}]
        result = hw.recommend_models(catalog, available_mb=0)
        self.assertFalse(result[0].fits)
        self.assertIn("RAM", result[0].reason)

    def test_unknown_size_is_flagged(self) -> None:
        catalog = [{"name": "mystere", "size_bytes": 0}]
        result = hw.recommend_models(catalog, available_mb=8192)
        self.assertFalse(result[0].fits)
        self.assertIn("taille inconnue", result[0].reason)

    def test_fitting_models_come_first(self) -> None:
        catalog = [
            {"name": "gros:13b", "size_bytes": 8 * GB},
            {"name": "petit:1b", "size_bytes": 1 * GB},
        ]
        result = hw.recommend_models(catalog, available_mb=8192)
        self.assertEqual(result[0].name, "petit:1b")
        self.assertFalse(result[-1].fits)

    def test_installed_models_are_labelled(self) -> None:
        catalog = [{"name": "petit:1b", "size_bytes": 1 * GB}]
        result = hw.recommend_models(catalog, available_mb=8192, installed={"petit:1b"})
        self.assertTrue(result[0].reason.startswith("déjà installé"))

    def test_empty_catalog_gives_empty_list(self) -> None:
        self.assertEqual(hw.recommend_models([], available_mb=8192), [])

    def test_unnamed_and_invalid_entries_ignored(self) -> None:
        catalog = [{}, {"size_bytes": 1 * GB}, {"name": "", "size_bytes": 1 * GB}, {"name": "ok", "size_bytes": 1 * GB}]
        result = hw.recommend_models(catalog, available_mb=8192)
        self.assertEqual([item.name for item in result], ["ok"])


if __name__ == "__main__":
    unittest.main()
