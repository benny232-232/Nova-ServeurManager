"""Limitation des tentatives de connexion (en mémoire, par IP + utilisateur)."""
from __future__ import annotations

import threading
import time
from dataclasses import dataclass, field


@dataclass
class _Bucket:
    failures: list[float] = field(default_factory=list)
    locked_until: float = 0.0


class LoginRateLimiter:
    def __init__(self) -> None:
        self._buckets: dict[str, _Bucket] = {}
        self._lock = threading.Lock()

    def _prune(self, now: float) -> None:
        stale = [
            key
            for key, bucket in self._buckets.items()
            if bucket.locked_until < now and (not bucket.failures or now - bucket.failures[-1] > 3600)
        ]
        for key in stale:
            del self._buckets[key]

    def retry_after(self, key: str, window_seconds: int, now: float | None = None) -> int:
        now = now if now is not None else time.monotonic()
        with self._lock:
            self._prune(now)
            bucket = self._buckets.get(key)
            if bucket is None:
                return 0
            if bucket.locked_until > now:
                return max(1, int(bucket.locked_until - now) + 1)
            bucket.failures = [t for t in bucket.failures if now - t < window_seconds]
            return 0

    def record_failure(
        self,
        key: str,
        max_attempts: int,
        window_seconds: int,
        lockout_seconds: int,
        now: float | None = None,
    ) -> int:
        """Enregistre un échec. Retourne le nombre de secondes de blocage restantes (0 sinon)."""
        now = now if now is not None else time.monotonic()
        with self._lock:
            bucket = self._buckets.setdefault(key, _Bucket())
            bucket.failures = [t for t in bucket.failures if now - t < window_seconds]
            bucket.failures.append(now)
            if len(bucket.failures) >= max_attempts:
                bucket.locked_until = now + lockout_seconds
                bucket.failures.clear()
                return lockout_seconds
            return 0

    def reset(self, key: str) -> None:
        with self._lock:
            self._buckets.pop(key, None)

    def clear(self) -> None:
        with self._lock:
            self._buckets.clear()


login_limiter = LoginRateLimiter()
