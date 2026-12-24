"""Gestion des datasets NOVA AI Studio : import CSV/JSON/TXT, édition, validation, splits."""
from __future__ import annotations

import csv
import io
import json
import math
import random
import re
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from app.ai.errors import AIError
from app.ai.paths import compact_ts, project_dir, read_json, slugify, utcnow_iso, write_json
from app.ai.projects import append_event
from app.core.config import get_settings

DATASET_SUFFIX = ".dataset.json"
DATASET_ID_RE = re.compile(r"^[a-z0-9][a-z0-9_-]{0,47}$")
MAX_COLUMNS = 64
MAX_CELL_CHARS = 500
DEFAULT_SPLIT = {"train": 0.7, "val": 0.15, "test": 0.15, "seed": 42}


# --------------------------------------------------------------------------- chargement / sauvegarde
def _datasets_dir(project_id: str) -> Path:
    directory = project_dir(project_id) / "data"
    directory.mkdir(exist_ok=True)
    return directory


def _dataset_path(project_id: str, dataset_id: str) -> Path:
    if not DATASET_ID_RE.match(dataset_id or ""):
        raise AIError("Identifiant de dataset invalide.", 400)
    return _datasets_dir(project_id) / f"{dataset_id}{DATASET_SUFFIX}"


def dataset_file_path_for_training(project_id: str, dataset_id: str) -> Path:
    return _dataset_path(project_id, dataset_id)


def load_dataset(project_id: str, dataset_id: str) -> dict[str, Any]:
    path = _dataset_path(project_id, dataset_id)
    if not path.is_file():
        raise AIError("Dataset introuvable.", 404)
    data = read_json(path)
    if not isinstance(data, dict) or not isinstance(data.get("rows"), list) or not isinstance(data.get("columns"), list):
        raise AIError("Dataset illisible.", 500)
    return data


def _save_dataset(project_id: str, dataset: dict[str, Any]) -> None:
    dataset["updated_at"] = utcnow_iso()
    _dataset_path(project_id, dataset["id"]).parent.mkdir(parents=True, exist_ok=True)
    write_json(_dataset_path(project_id, dataset["id"]), dataset)


# --------------------------------------------------------------------------- normalisation des cellules
def _is_blank(value: Any) -> bool:
    return value is None or (isinstance(value, str) and value.strip() == "")


def _to_float(value: Any) -> float | None:
    if _is_blank(value) or isinstance(value, bool):
        return None
    if isinstance(value, (int, float)):
        result = float(value)
        return result if math.isfinite(result) else None
    if isinstance(value, str):
        text = value.strip().replace("\u00a0", "").replace(" ", "")
        if not text:
            return None
        if "," in text and "." not in text:
            text = text.replace(",", ".")
        try:
            result = float(text)
        except ValueError:
            return None
        return result if math.isfinite(result) else None
    return None


def _clean_cell(value: Any) -> Any:
    """Convertit une cellule en nombre fini, chaîne courte ou None."""
    if value is None:
        return None
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (int, float)):
        number = float(value)
        if not math.isfinite(number):
            return None
        return int(number) if number.is_integer() and abs(number) < 1e15 else number
    text = str(value).strip()
    if text == "":
        return None
    if len(text) > MAX_CELL_CHARS:
        text = text[:MAX_CELL_CHARS]
    return text


def _infer_columns(names: list[str], rows: list[list[Any]]) -> list[dict[str, Any]]:
    columns: list[dict[str, Any]] = []
    for idx, name in enumerate(names):
        numeric = 0
        non_empty = 0
        for row in rows:
            value = row[idx] if idx < len(row) else None
            if _is_blank(value):
                continue
            non_empty += 1
            if isinstance(value, bool):
                continue
            if isinstance(value, (int, float)) or _to_float(value) is not None:
                numeric += 1
        col_type = "number" if non_empty > 0 and numeric == non_empty else "string"
        # Colonnes entièrement vides : numériques par défaut (l'utilisateur pourra saisir des nombres).
        if non_empty == 0:
            col_type = "number"
        columns.append({"name": name, "type": col_type})
    return columns


def _apply_types(columns: list[dict[str, Any]], rows: list[list[Any]]) -> list[list[Any]]:
    """Convertit les cellules des colonnes numériques en nombres (None si invalide)."""
    result: list[list[Any]] = []
    for row in rows:
        new_row: list[Any] = []
        for idx, col in enumerate(columns):
            value = _clean_cell(row[idx] if idx < len(row) else None)
            if col["type"] == "number" and value is not None:
                number = _to_float(value)
                if number is None:
                    new_row.append(value)  # valeur invalide conservée pour être signalée
                    continue
                new_row.append(int(number) if number.is_integer() and abs(number) < 1e15 else number)
            else:
                new_row.append(value)
        result.append(new_row)
    return result


def _normalize_columns(raw_columns: list[Any]) -> list[dict[str, Any]]:
    columns: list[dict[str, Any]] = []
    seen: set[str] = set()
    for idx, item in enumerate(raw_columns[:MAX_COLUMNS]):
        if isinstance(item, dict):
            name = str(item.get("name") or f"col_{idx + 1}").strip()[:40]
            col_type = item.get("type") if item.get("type") in ("number", "string") else None
        else:
            name = str(item).strip()[:40] or f"col_{idx + 1}"
            col_type = None
        base = name
        suffix = 2
        while name.lower() in seen:
            name = f"{base}_{suffix}"[:40]
            suffix += 1
        seen.add(name.lower())
        columns.append({"name": name, "type": col_type or "number"})
    if not columns:
        raise AIError("Le dataset doit contenir au moins une colonne.", 400)
    return columns


def _normalize_rows(raw_rows: list[Any], columns: list[dict[str, Any]], *, keep_types: bool = False) -> list[list[Any]]:
    settings = get_settings()
    if len(raw_rows) > settings.ai_max_dataset_rows:
        raise AIError(f"Dataset trop volumineux ({settings.ai_max_dataset_rows} lignes maximum).", 413)
    width = len(columns)
    rows: list[list[Any]] = []
    for row in raw_rows:
        if isinstance(row, dict):
            values = [row.get(col["name"]) for col in columns]
        elif isinstance(row, (list, tuple)):
            values = list(row)
        else:
            values = [row]
        if len(values) < width:
            values.extend([None] * (width - len(values)))
        values = [_clean_cell(v) for v in values[:width]]
        rows.append(values)
    if keep_types:
        return _apply_types(columns, rows)
    return rows


def _validate_split(split: Any) -> dict[str, Any]:
    base = dict(DEFAULT_SPLIT)
    if not isinstance(split, dict):
        return base
    for key in ("train", "val", "test"):
        if key in split:
            try:
                value = float(split[key])
            except (TypeError, ValueError) as exc:
                raise AIError(f"Ratio {key} invalide.", 400) from exc
            if not (0.0 <= value <= 1.0):
                raise AIError(f"Ratio {key} invalide (entre 0 et 1).", 400)
            base[key] = round(value, 4)
    if "seed" in split:
        try:
            base["seed"] = max(0, min(2**31 - 1, int(split["seed"])))
        except (TypeError, ValueError) as exc:
            raise AIError("Graine (seed) invalide.", 400) from exc
    total = base["train"] + base["val"] + base["test"]
    if total <= 0:
        raise AIError("La somme des ratios d'entraînement, validation et test doit être positive.", 400)
    if base["train"] < 0.1:
        raise AIError("Le ratio d'entraînement doit être au moins 0,10.", 400)
    if abs(total - 1.0) > 0.011:
        # Normalisation automatique pour rester pratique.
        base["train"] = round(base["train"] / total, 4)
        base["val"] = round(base["val"] / total, 4)
        base["test"] = round(1.0 - base["train"] - base["val"], 4)
    return base


def _unique_dataset_id(project_id: str, name: str, *, ignore: str | None = None) -> str:
    base = slugify(name, fallback="dataset", max_len=36)
    candidate = base
    index = 2
    while _dataset_path(project_id, candidate).exists() and candidate != ignore:
        candidate = f"{base[:32]}-{index}"
        index += 1
    return candidate


def _clean_dataset_name(name: str) -> str:
    clean = (name or "").strip()
    if not clean:
        raise AIError("Le nom du dataset est requis.", 400)
    if len(clean) > 60:
        raise AIError("Le nom du dataset ne doit pas dépasser 60 caractères.", 400)
    if any(ch in clean for ch in "/\\\x00<>"):
        raise AIError("Le nom du dataset contient des caractères interdits.", 400)
    return clean


# --------------------------------------------------------------------------- statistiques
def compute_split_indices(count: int, split: dict[str, Any]) -> dict[str, list[int]]:
    rng = random.Random(int(split.get("seed", 42)))
    indices = list(range(count))
    rng.shuffle(indices)
    if count == 0:
        return {"train": [], "val": [], "test": []}
    if count == 1:
        return {"train": indices, "val": [], "test": []}
    train_ratio = float(split.get("train", 0.7))
    val_ratio = float(split.get("val", 0.15))
    test_ratio = float(split.get("test", 0.15))
    n_train = int(round(count * train_ratio))
    n_val = int(round(count * val_ratio))
    n_train = max(1, min(n_train, count - 1))
    n_val = max(0, min(n_val, count - n_train))
    n_test = count - n_train - n_val
    # Les petits datasets (ex. XOR à 4 lignes) gardent au moins un exemple dans
    # chaque partie demandée (ratio > 0) pour permettre une validation et un test réels.
    if count >= 3:
        if val_ratio > 0 and n_val < 1:
            n_val = 1
        if test_ratio > 0 and n_test < 1:
            n_test = 1
        while n_train + n_val + n_test > count:
            if n_val > (1 if val_ratio > 0 else 0):
                n_val -= 1
            elif n_train > 1:
                n_train -= 1
            else:
                break
        if test_ratio <= 0:
            n_test = 0
            n_train = max(1, count - n_val)
            n_val = count - n_train
        else:
            n_val = max(0, min(n_val, count - n_train))
            n_test = count - n_train - n_val
    return {
        "train": sorted(indices[:n_train]),
        "val": sorted(indices[n_train : n_train + n_val]),
        "test": sorted(indices[n_train + n_val :]),
    }


def _column_stats(dataset: dict[str, Any]) -> tuple[list[dict[str, Any]], list[dict[str, Any]], int]:
    columns = dataset["columns"]
    rows = dataset["rows"]
    stats: list[dict[str, Any]] = []
    issues: list[dict[str, Any]] = []
    for idx, col in enumerate(columns):
        values = [row[idx] if idx < len(row) else None for row in rows]
        non_empty = [v for v in values if not _is_blank(v)]
        missing = len(values) - len(non_empty)
        uniques: list[str] = []
        seen: set[str] = set()
        for v in non_empty:
            key = str(v)
            if key not in seen:
                seen.add(key)
                if len(uniques) < 6:
                    uniques.append(v)
        info: dict[str, Any] = {
            "name": col["name"],
            "type": col["type"],
            "missing": missing,
            "unique": len(seen),
            "samples": uniques,
        }
        if col["type"] == "number":
            numbers: list[float] = []
            invalid = 0
            for v in non_empty:
                n = _to_float(v)
                if n is None:
                    invalid += 1
                else:
                    numbers.append(n)
            if numbers:
                info.update(
                    {
                        "min": round(min(numbers), 6),
                        "max": round(max(numbers), 6),
                        "mean": round(sum(numbers) / len(numbers), 6),
                    }
                )
            if invalid:
                issues.append({"level": "error", "column": col["name"], "message": f"{invalid} valeur(s) non numérique(s) dans la colonne numérique « {col['name']} »."})
        else:
            numeric_like = sum(1 for v in non_empty if isinstance(v, (int, float)) or _to_float(v) is not None)
            if non_empty and numeric_like == len(non_empty):
                issues.append({"level": "warning", "column": col["name"], "message": f"La colonne « {col['name']} » est typée texte alors que toutes ses valeurs sont numériques."})
            elif 0 < numeric_like < len(non_empty):
                info["mixed"] = True
                issues.append({"level": "warning", "column": col["name"], "message": f"La colonne « {col['name']} » mélange nombres et texte (traitée comme catégorie)."})
        if missing:
            issues.append({"level": "warning", "column": col["name"], "message": f"{missing} valeur(s) manquante(s) dans « {col['name']} »."})
        stats.append(info)
    # Doublons de lignes
    seen_rows: set[str] = set()
    duplicates = 0
    for row in rows:
        key = json.dumps(row, ensure_ascii=False, sort_keys=True, default=str)
        if key in seen_rows:
            duplicates += 1
        else:
            seen_rows.add(key)
    if duplicates:
        issues.append({"level": "warning", "message": f"{duplicates} ligne(s) en double détectée(s)."})
    if not rows:
        issues.append({"level": "error", "message": "Le dataset ne contient aucune ligne."})
    if len(rows) < 10:
        issues.append({"level": "warning", "message": "Peu de données (moins de 10 lignes) : les résultats d'entraînement seront limités."})
    return stats, issues, duplicates


def summarize(dataset: dict[str, Any]) -> dict[str, Any]:
    columns = dataset["columns"]
    rows = dataset["rows"]
    stats, issues, duplicates = _column_stats(dataset)
    split = dataset.get("split", DEFAULT_SPLIT)
    split_indices = compute_split_indices(len(rows), split)
    target_candidates = [c["name"] for c in stats if c["type"] == "string" or c["unique"] <= 20]
    numeric_features = [c["name"] for c in stats if c["type"] == "number"]
    return {
        "id": dataset["id"],
        "name": dataset["name"],
        "description": dataset.get("description", ""),
        "created_at": dataset.get("created_at"),
        "updated_at": dataset.get("updated_at"),
        "source": dataset.get("source", "manual"),
        "row_count": len(rows),
        "column_count": len(columns),
        "columns": stats,
        "numeric_features": numeric_features,
        "target_candidates": target_candidates,
        "duplicates": duplicates,
        "missing_total": sum(c["missing"] for c in stats),
        "split": split,
        "split_counts": {k: len(v) for k, v in split_indices.items()},
        "issues": issues,
        "valid": not any(i["level"] == "error" for i in issues),
        "size_bytes": len(json.dumps(dataset, ensure_ascii=False).encode("utf-8")),
    }


def list_datasets(project_id: str) -> list[dict[str, Any]]:
    directory = _datasets_dir(project_id)
    items: list[dict[str, Any]] = []
    for path in sorted(directory.glob(f"*{DATASET_SUFFIX}")):
        data = read_json(path)
        if isinstance(data, dict) and isinstance(data.get("rows"), list) and isinstance(data.get("columns"), list):
            items.append(summarize(data))
    return items


def get_dataset(project_id: str, dataset_id: str) -> dict[str, Any]:
    return summarize(load_dataset(project_id, dataset_id))


def preview_dataset(project_id: str, dataset_id: str, *, split: str = "all", offset: int = 0, limit: int = 100) -> dict[str, Any]:
    dataset = load_dataset(project_id, dataset_id)
    summary = summarize(dataset)
    rows = dataset["rows"]
    if split in ("train", "val", "test"):
        indices = compute_split_indices(len(rows), dataset.get("split", DEFAULT_SPLIT))[split]
    else:
        indices = list(range(len(rows)))
    offset = max(0, int(offset))
    limit = max(1, min(int(limit), 1000))
    page = [{"index": idx, "values": rows[idx]} for idx in indices[offset : offset + limit]]
    return {"dataset": summary, "split": split, "offset": offset, "limit": limit, "total": len(indices), "rows": page}


# --------------------------------------------------------------------------- import
def _decode_text(data: bytes) -> str:
    for encoding in ("utf-8-sig", "utf-8", "latin-1"):
        try:
            return data.decode(encoding)
        except UnicodeDecodeError:
            continue
    raise AIError("Fichier illisible : encodage non reconnu (UTF-8 attendu).", 400)


def _parse_csv(text: str) -> tuple[list[str], list[list[Any]]]:
    sample = text[:8192]
    delimiter = ","
    try:
        dialect = csv.Sniffer().sniff(sample, delimiters=",;\t|")
        delimiter = dialect.delimiter
    except csv.Error:
        for candidate in (";", "\t", "|"):
            first_line = sample.splitlines()[0] if sample.splitlines() else ""
            if candidate in first_line and "," not in first_line:
                delimiter = candidate
                break
    reader = csv.reader(io.StringIO(text), delimiter=delimiter)
    all_rows = [row for row in reader if any(str(c).strip() for c in row)]
    if not all_rows:
        raise AIError("Fichier CSV vide.", 400)
    header = [str(c).strip() for c in all_rows[0]]
    if len(header) < 1:
        raise AIError("En-tête CSV invalide.", 400)
    if len(header) > MAX_COLUMNS:
        raise AIError(f"Trop de colonnes ({MAX_COLUMNS} maximum).", 400)
    width = len(header)
    raw_rows: list[list[Any]] = []
    for row in all_rows[1:]:
        values = list(row)
        if len(values) < width:
            values += [""] * (width - len(values))
        raw_rows.append(values[:width])
    return header, raw_rows


def _parse_json(text: str) -> tuple[list[str], list[list[Any]]]:
    try:
        payload = json.loads(text)
    except ValueError as exc:
        raise AIError(f"JSON invalide : {exc}", 400) from exc
    if isinstance(payload, dict) and "columns" in payload and "rows" in payload and isinstance(payload["rows"], list):
        raw_columns = payload["columns"]
        names = [str(c.get("name") if isinstance(c, dict) else c).strip() or f"col_{i + 1}" for i, c in enumerate(raw_columns)]
        rows = payload["rows"]
        if not all(isinstance(r, (list, tuple)) for r in rows):
            raise AIError("Format JSON invalide : rows doit être une liste de listes.", 400)
        return names[:MAX_COLUMNS], [list(r) for r in rows]
    if isinstance(payload, dict) and isinstance(payload.get("data"), list):
        payload = payload["data"]
    if not isinstance(payload, list):
        raise AIError("JSON invalide : liste d'objets, liste de listes ou objet {columns, rows} attendu.", 400)
    if not payload:
        raise AIError("Fichier JSON vide.", 400)
    if all(isinstance(item, dict) for item in payload):
        names: list[str] = []
        for item in payload:
            for key in item.keys():
                if str(key) not in names:
                    names.append(str(key))
        if len(names) > MAX_COLUMNS:
            raise AIError(f"Trop de colonnes ({MAX_COLUMNS} maximum).", 400)
        rows = [[item.get(name) for name in names] for item in payload]
        return names, rows
    if all(isinstance(item, (list, tuple)) for item in payload):
        first = list(payload[0])
        if payload and all(isinstance(item, str) for item in first) and len(payload) > 1 and len(set(map(str, payload[1]))) == len(payload[1]):
            header = [str(c).strip() or f"col_{i + 1}" for i, c in enumerate(first)]
            return header[:MAX_COLUMNS], [list(r) for r in payload[1:]]
        width = max(len(r) for r in payload)
        return [f"col_{i + 1}" for i in range(width)], [list(r) for r in payload]
    return ["value"], [[item] for item in payload]


def _parse_txt(text: str) -> tuple[list[str], list[list[Any]]]:
    lines = [line.strip() for line in text.splitlines() if line.strip()]
    if not lines:
        raise AIError("Fichier texte vide.", 400)
    return ["text"], [[line[:MAX_CELL_CHARS]] for line in lines]


def import_dataset(
    project_id: str,
    filename: str,
    data: bytes,
    *,
    name: str | None = None,
    description: str = "",
    author: str | None = None,
) -> dict[str, Any]:
    settings = get_settings()
    if len(data) > settings.ai_max_upload_mb * 1024 * 1024:
        raise AIError(f"Fichier trop volumineux ({settings.ai_max_upload_mb} Mio maximum).", 413)
    if not data:
        raise AIError("Fichier vide.", 400)
    suffix = Path(filename or "").suffix.lower()
    text = _decode_text(data)
    if suffix == ".csv":
        header, raw_rows = _parse_csv(text)
    elif suffix == ".json":
        header, raw_rows = _parse_json(text)
    elif suffix in (".txt", ".text"):
        header, raw_rows = _parse_txt(text)
    elif suffix in (".tsv", ".tab"):
        text = "\n".join(line.replace("\t", ",") for line in text.splitlines())
        header, raw_rows = _parse_csv(text)
    else:
        raise AIError("Format non pris en charge : importez un fichier CSV, JSON ou TXT.", 415)
    if len(raw_rows) > settings.ai_max_dataset_rows:
        raise AIError(f"Dataset trop volumineux ({settings.ai_max_dataset_rows} lignes maximum).", 413)
    columns = _normalize_columns(header)
    rows_clean = _normalize_rows(raw_rows, columns, keep_types=False)
    inferred = _infer_columns([c["name"] for c in columns], rows_clean)
    rows = _apply_types(inferred, rows_clean)
    clean_name = _clean_dataset_name(name or Path(filename or "dataset").stem or "dataset")
    dataset_id = _unique_dataset_id(project_id, clean_name)
    now = utcnow_iso()
    dataset = {
        "id": dataset_id,
        "name": clean_name,
        "description": (description or "").strip()[:300],
        "columns": inferred,
        "rows": rows,
        "split": dict(DEFAULT_SPLIT),
        "source": f"import:{suffix.lstrip('.')}",
        "source_filename": Path(filename or "").name[:120],
        "created_at": now,
        "updated_at": now,
    }
    _save_dataset(project_id, dataset)
    append_event(project_id, "dataset.imported", f"Dataset importé : {clean_name}", detail=f"{len(rows)} lignes, {len(inferred)} colonnes", username=author, data={"dataset": dataset_id, "rows": len(rows)})
    return get_dataset(project_id, dataset_id)


# --------------------------------------------------------------------------- création / modification
def create_manual_dataset(
    project_id: str,
    name: str,
    columns: list[Any],
    rows: list[Any],
    *,
    description: str = "",
    split: dict[str, Any] | None = None,
    author: str | None = None,
) -> dict[str, Any]:
    settings = get_settings()
    clean_name = _clean_dataset_name(name)
    if not isinstance(rows, list):
        raise AIError("Les lignes doivent être une liste.", 400)
    if len(rows) > settings.ai_max_dataset_rows:
        raise AIError(f"Dataset trop volumineux ({settings.ai_max_dataset_rows} lignes maximum).", 413)
    norm_cols = _normalize_columns(columns if isinstance(columns, list) else [])
    provided_types = [isinstance(c, dict) and c.get("type") in ("number", "string") for c in (columns if isinstance(columns, list) else [])]
    clean_rows = _normalize_rows(rows, norm_cols, keep_types=False)
    inferred = _infer_columns([c["name"] for c in norm_cols], clean_rows)
    for idx, col in enumerate(norm_cols):
        if idx < len(provided_types) and provided_types[idx]:
            inferred[idx]["type"] = col["type"]
    typed_rows = _apply_types(inferred, clean_rows)
    dataset_id = _unique_dataset_id(project_id, clean_name)
    now = utcnow_iso()
    dataset = {
        "id": dataset_id,
        "name": clean_name,
        "description": (description or "").strip()[:300],
        "columns": inferred,
        "rows": typed_rows,
        "split": _validate_split(split),
        "source": "manual",
        "created_at": now,
        "updated_at": now,
    }
    _save_dataset(project_id, dataset)
    append_event(project_id, "dataset.created", f"Dataset créé : {clean_name}", detail=f"{len(typed_rows)} lignes, {len(inferred)} colonnes", username=author, data={"dataset": dataset_id})
    return get_dataset(project_id, dataset_id)


def update_dataset(project_id: str, dataset_id: str, payload: dict[str, Any], *, author: str | None = None) -> dict[str, Any]:
    dataset = load_dataset(project_id, dataset_id)
    if "name" in payload and payload["name"] is not None:
        dataset["name"] = _clean_dataset_name(payload["name"])
    if "description" in payload and payload["description"] is not None:
        dataset["description"] = str(payload["description"]).strip()[:300]
    if "split" in payload and payload["split"] is not None:
        dataset["split"] = _validate_split(payload["split"])
    if "columns" in payload and payload["columns"] is not None:
        if not isinstance(payload["columns"], list):
            raise AIError("Colonnes invalides.", 400)
        columns = _normalize_columns(payload["columns"])
        rows = _normalize_rows(dataset["rows"], columns, keep_types=False)
        inferred = _infer_columns([c["name"] for c in columns], rows)
        for idx, col in enumerate(columns):
            raw = payload["columns"][idx] if idx < len(payload["columns"]) else None
            if isinstance(raw, dict) and raw.get("type") in ("number", "string"):
                inferred[idx]["type"] = raw["type"]
        dataset["columns"] = inferred
        dataset["rows"] = _apply_types(inferred, rows)
    elif "rows" in payload and payload["rows"] is not None:
        if not isinstance(payload["rows"], list):
            raise AIError("Lignes invalides.", 400)
        rows = _normalize_rows(payload["rows"], dataset["columns"], keep_types=False)
        dataset["rows"] = _apply_types(dataset["columns"], rows)
    _save_dataset(project_id, dataset)
    append_event(project_id, "dataset.updated", f"Dataset modifié : {dataset['name']}", username=author, data={"dataset": dataset_id})
    return get_dataset(project_id, dataset_id)


def _row_values(payload: dict[str, Any], width: int) -> list[Any]:
    if "values" in payload and isinstance(payload["values"], list):
        values = list(payload["values"])
    elif "row" in payload and isinstance(payload["row"], list):
        values = list(payload["row"])
    else:
        raise AIError("Ligne invalide : 'values' (liste) attendu.", 400)
    if len(values) != width:
        raise AIError(f"La ligne doit contenir exactement {width} valeur(s).", 400)
    return values


def _typed_row(dataset: dict[str, Any], values: list[Any]) -> list[Any]:
    clean = [_clean_cell(v) for v in values]
    return _apply_types(dataset["columns"], [clean])[0]


def add_rows(project_id: str, dataset_id: str, payload: dict[str, Any], *, author: str | None = None) -> dict[str, Any]:
    dataset = load_dataset(project_id, dataset_id)
    settings = get_settings()
    width = len(dataset["columns"])
    raw_rows: list[Any]
    if "rows" in payload and isinstance(payload["rows"], list):
        raw_rows = payload["rows"]
    else:
        raw_rows = [_row_values(payload, width)]
    if len(dataset["rows"]) + len(raw_rows) > settings.ai_max_dataset_rows:
        raise AIError(f"Dataset trop volumineux ({settings.ai_max_dataset_rows} lignes maximum).", 413)
    new_rows = _normalize_rows(raw_rows, dataset["columns"], keep_types=False)
    new_rows = _apply_types(dataset["columns"], new_rows)
    dataset["rows"].extend(new_rows)
    _save_dataset(project_id, dataset)
    return get_dataset(project_id, dataset_id)


def update_row(project_id: str, dataset_id: str, index: int, payload: dict[str, Any], *, author: str | None = None) -> dict[str, Any]:
    dataset = load_dataset(project_id, dataset_id)
    if index < 0 or index >= len(dataset["rows"]):
        raise AIError("Index de ligne hors limites.", 404)
    values = _typed_row(dataset, _row_values(payload, len(dataset["columns"])))
    dataset["rows"][index] = values
    _save_dataset(project_id, dataset)
    return get_dataset(project_id, dataset_id)


def delete_row(project_id: str, dataset_id: str, index: int) -> dict[str, Any]:
    dataset = load_dataset(project_id, dataset_id)
    if index < 0 or index >= len(dataset["rows"]):
        raise AIError("Index de ligne hors limites.", 404)
    del dataset["rows"][index]
    _save_dataset(project_id, dataset)
    return get_dataset(project_id, dataset_id)


def delete_dataset(project_id: str, dataset_id: str, *, author: str | None = None) -> None:
    path = _dataset_path(project_id, dataset_id)
    if not path.is_file():
        raise AIError("Dataset introuvable.", 404)
    path.unlink()
    append_event(project_id, "dataset.deleted", f"Dataset supprimé : {dataset_id}", username=author)


def validate_dataset(project_id: str, dataset_id: str) -> dict[str, Any]:
    return get_dataset(project_id, dataset_id)


__all__ = [
    "add_rows",
    "compute_split_indices",
    "create_manual_dataset",
    "dataset_file_path_for_training",
    "delete_dataset",
    "delete_row",
    "get_dataset",
    "import_dataset",
    "list_datasets",
    "load_dataset",
    "preview_dataset",
    "summarize",
    "update_dataset",
    "update_row",
    "validate_dataset",
]
