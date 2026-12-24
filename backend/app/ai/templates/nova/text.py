"""NIVEAU 4 (base) — Traitement du langage : tokenisation, vocabulaire, sac de mots, TF-IDF, n-grammes.

Ce sont les briques classiques pour transformer du texte en nombres utilisables par un MLP.
Un modèle de langage génératif (transformeur) n'est PAS inclus : ces outils en sont la base.

Lancement : python text.py
"""
from __future__ import annotations

import csv
import re
from collections import Counter
from pathlib import Path

import numpy as np

TOKEN_RE = re.compile(r"[a-zàâçéèêëîïôûùüÿœ0-9']+", re.IGNORECASE)


def tokenize(text: str) -> list[str]:
    """Minuscules + découpage en mots."""
    return TOKEN_RE.findall((text or "").lower())


def build_vocab(texts: list[str], min_count: int = 1, max_size: int = 2000) -> dict[str, int]:
    """Vocabulaire : mot → indice, trié par fréquence décroissante."""
    counts: Counter[str] = Counter()
    for text in texts:
        counts.update(tokenize(text))
    words = [(word, count) for word, count in counts.items() if count >= min_count]
    words.sort(key=lambda item: (-item[1], item[0]))
    return {word: index + 1 for index, (word, _) in enumerate(words[:max_size])}


def bag_of_words(texts: list[str], vocab: dict[str, int]) -> np.ndarray:
    """Sac de mots : matrice (documents × vocabulaire) des comptages."""
    matrix = np.zeros((len(texts), len(vocab)), dtype=np.float64)
    for row, text in enumerate(texts):
        for token in tokenize(text):
            if token in vocab:
                matrix[row, vocab[token] - 1] += 1.0
    return matrix


def ngrams(tokens: list[str], n: int) -> list[tuple[str, ...]]:
    """N-grammes : suites de n mots consécutifs (n=2 : bigrammes)."""
    if n < 1:
        raise ValueError("n doit être supérieur ou égal à 1")
    return [tuple(tokens[i : i + n]) for i in range(len(tokens) - n + 1)]


def tfidf(texts: list[str], vocab: dict[str, int]) -> np.ndarray:
    """TF-IDF : un mot fréquent dans un document mais rare dans les autres pèse plus lourd."""
    counts = bag_of_words(texts, vocab)
    n_docs = max(1, len(texts))
    df = np.sum(counts > 0, axis=0)
    idf = np.log((1.0 + n_docs) / (1.0 + df)) + 1.0
    totals = counts.sum(axis=1, keepdims=True)
    tf = counts / np.where(totals == 0, 1.0, totals)
    return tf * idf


def load_phrases(path: str | Path) -> list[tuple[str, str]]:
    """Charge un CSV texte,intent (ignore l'en-tête)."""
    items: list[tuple[str, str]] = []
    with open(path, "r", encoding="utf-8-sig", newline="") as handle:
        reader = csv.reader(handle)
        for index, row in enumerate(reader):
            if index == 0 or len(row) < 2:
                continue
            text, label = row[0].strip(), row[1].strip()
            if text and label:
                items.append((text, label))
    return items


def most_similar_words(vectors: np.ndarray, vocab: dict[str, int], query: str, top: int = 5) -> list[tuple[str, float]]:
    """Similarité cosinus entre un mot et tous les autres du vocabulaire."""
    index = {idx: word for word, idx in vocab.items()}
    query_tokens = tokenize(query)
    if not query_tokens or query_tokens[0] not in vocab:
        return []
    row = vectors[:, vocab[query_tokens[0]] - 1]
    norm_row = np.linalg.norm(row)
    scores: list[tuple[str, float]] = []
    for word, idx in vocab.items():
        if word == query_tokens[0]:
            continue
        column = vectors[:, idx - 1]
        denom = norm_row * np.linalg.norm(column)
        if denom > 1e-12:
            scores.append((word, float(np.dot(row, column) / denom)))
    scores.sort(key=lambda item: item[1], reverse=True)
    return scores[:top]


if __name__ == "__main__":
    base = Path(__file__).resolve().parent
    items = load_phrases(base / "data" / "phrases.csv")
    texts = [text for text, _ in items]
    labels = [label for _, label in items]
    vocab = build_vocab(texts, min_count=1)
    bow = bag_of_words(texts, vocab)
    weights = tfidf(texts, vocab)
    print(f"{len(texts)} phrases, {len(set(labels))} intentions ({', '.join(sorted(set(labels)))}), vocabulaire de {len(vocab)} mots")
    print("Sac de mots :", bow.shape, "| TF-IDF :", weights.shape, "| moyenne TF-IDF par ligne :", np.round(weights.mean(axis=1), 2))
    print("Tokens de « Bonjour NOVA, comment vas-tu ? » :", tokenize("Bonjour NOVA, comment vas-tu ?"))
    print("Bigrammes :", ngrams(tokenize("je veux parler a nova"), 2))
    print("Mots proches de « bonjour » :", [(word, round(score, 3)) for word, score in most_similar_words(weights, vocab, "bonjour", top=4)])
    print("Exemple de vecteur TF-IDF pour :", texts[0], "->", np.round(weights[0], 2))
