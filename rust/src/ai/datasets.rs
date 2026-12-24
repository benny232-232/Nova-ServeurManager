//! Gestion des datasets NOVA AI Studio : import CSV/JSON/TXT, édition, validation, splits.
use crate::ai::errors::AIError;
use crate::ai::paths::{project_dir, read_json, slugify, utcnow_iso, write_json};
use crate::ai::projects::append_event;
use crate::config::Settings;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const DATASET_SUFFIX: &str = ".dataset.json";
const MAX_COLUMNS: usize = 64;
const MAX_CELL_CHARS: usize = 500;

static DATASET_ID_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9_-]{0,47}$").unwrap());

// --------------------------------------------------------------------------- utilitaires

fn default_split() -> Value {
    json!({"train": 0.7, "val": 0.15, "test": 0.15, "seed": 42})
}

fn round_n(value: f64, digits: i32) -> f64 {
    let factor = 10f64.powi(digits);
    (value * factor).round() / factor
}

/// Arrondi « half to even » comme le `round()` Python.
fn py_round_int(value: f64) -> i64 {
    let floor = value.floor();
    let diff = value - floor;
    if (diff - 0.5).abs() < 1e-12 {
        if (floor as i64) % 2 == 0 {
            floor as i64
        } else {
            (floor + 1.0) as i64
        }
    } else {
        value.round() as i64
    }
}

fn truncate_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn py_str(value: &Value) -> String {
    match value {
        Value::Null => "None".to_string(),
        Value::Bool(b) => {
            if *b {
                "True".to_string()
            } else {
                "False".to_string()
            }
        }
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

fn number_value(value: f64) -> Value {
    if !value.is_finite() {
        return Value::Null;
    }
    if value.fract() == 0.0 && value.abs() < 1e15 && value >= i64::MIN as f64 && value <= i64::MAX as f64 {
        return json!(value as i64);
    }
    serde_json::Number::from_f64(value).map(Value::Number).unwrap_or(Value::Null)
}

fn is_blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        _ => false,
    }
}

fn to_float(value: &Value) -> Option<f64> {
    match value {
        Value::Null | Value::Bool(_) => None,
        Value::Number(n) => n.as_f64().filter(|f| f.is_finite()),
        Value::String(s) => {
            if s.trim().is_empty() {
                return None;
            }
            let mut text: String = s.trim().chars().filter(|c| *c != '\u{00a0}' && *c != ' ').collect();
            if text.is_empty() {
                return None;
            }
            if text.contains(',') && !text.contains('.') {
                text = text.replace(',', ".");
            }
            text.parse::<f64>().ok().filter(|f| f.is_finite())
        }
        _ => None,
    }
}

/// Convertit une cellule en nombre fini, chaîne courte ou None.
fn clean_cell(value: &Value) -> Value {
    match value {
        Value::Null => Value::Null,
        Value::Bool(b) => Value::String(if *b { "true".to_string() } else { "false".to_string() }),
        Value::Number(n) => match n.as_f64() {
            Some(number) if number.is_finite() => number_value(number),
            _ => Value::Null,
        },
        Value::String(s) => {
            let text = s.trim();
            if text.is_empty() {
                return Value::Null;
            }
            Value::String(truncate_chars(text, MAX_CELL_CHARS))
        }
        other => {
            let text = other.to_string();
            let text = text.trim();
            if text.is_empty() {
                return Value::Null;
            }
            Value::String(truncate_chars(text, MAX_CELL_CHARS))
        }
    }
}

fn as_f64_py(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|f| f.is_finite()),
        _ => None,
    }
}

fn as_i64_py(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().filter(|f| f.is_finite()).map(|f| f.trunc() as i64)),
        Value::Bool(b) => Some(if *b { 1 } else { 0 }),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

// --------------------------------------------------------------------------- chargement / sauvegarde

fn datasets_dir(settings: &Settings, project_id: &str) -> Result<PathBuf, AIError> {
    let directory = project_dir(settings, project_id)?.join("data");
    std::fs::create_dir_all(&directory)?;
    Ok(directory)
}

fn dataset_path(settings: &Settings, project_id: &str, dataset_id: &str) -> Result<PathBuf, AIError> {
    if !DATASET_ID_RE.is_match(dataset_id) {
        return Err(AIError::bad_request("Identifiant de dataset invalide."));
    }
    Ok(datasets_dir(settings, project_id)?.join(format!("{dataset_id}{DATASET_SUFFIX}")))
}

pub fn load_dataset(settings: &Settings, project_id: &str, dataset_id: &str) -> Result<Value, AIError> {
    let path = dataset_path(settings, project_id, dataset_id)?;
    if !path.is_file() {
        return Err(AIError::not_found("Dataset introuvable."));
    }
    let Some(data) = read_json(&path) else {
        return Err(AIError::new("Dataset illisible.", 500));
    };
    let valid = data.is_object()
        && data.get("rows").map(|v| v.is_array()).unwrap_or(false)
        && data.get("columns").map(|v| v.is_array()).unwrap_or(false);
    if !valid {
        return Err(AIError::new("Dataset illisible.", 500));
    }
    Ok(data)
}

fn save_dataset(settings: &Settings, project_id: &str, dataset: &mut Value) -> Result<(), AIError> {
    let now = utcnow_iso();
    if let Some(map) = dataset.as_object_mut() {
        map.insert("updated_at".to_string(), json!(now));
    }
    let id = dataset.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let path = dataset_path(settings, project_id, &id)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_json(&path, dataset)?;
    Ok(())
}

// --------------------------------------------------------------------------- normalisation des colonnes / lignes

fn infer_columns(names: &[String], rows: &[Vec<Value>]) -> Vec<Value> {
    let mut columns: Vec<Value> = Vec::with_capacity(names.len());
    for (idx, name) in names.iter().enumerate() {
        let mut numeric = 0usize;
        let mut non_empty = 0usize;
        for row in rows {
            let Some(value) = row.get(idx) else { continue };
            if is_blank(value) {
                continue;
            }
            non_empty += 1;
            if matches!(value, Value::Bool(_)) {
                continue;
            }
            if matches!(value, Value::Number(_)) || to_float(value).is_some() {
                numeric += 1;
            }
        }
        let col_type = if non_empty == 0 || numeric == non_empty { "number" } else { "string" };
        columns.push(json!({"name": name.clone(), "type": col_type}));
    }
    columns
}

fn apply_types(columns: &[Value], rows: &[Vec<Value>]) -> Vec<Vec<Value>> {
    let mut result: Vec<Vec<Value>> = Vec::with_capacity(rows.len());
    for row in rows {
        let mut new_row: Vec<Value> = Vec::with_capacity(columns.len());
        for (idx, col) in columns.iter().enumerate() {
            let value = match row.get(idx) {
                Some(v) => clean_cell(v),
                None => Value::Null,
            };
            let is_number = col.get("type").and_then(|v| v.as_str()) == Some("number");
            if is_number && !value.is_null() {
                match to_float(&value) {
                    Some(number) => new_row.push(number_value(number)),
                    None => new_row.push(value),
                }
            } else {
                new_row.push(value);
            }
        }
        result.push(new_row);
    }
    result
}

fn normalize_columns(raw_columns: &[Value]) -> Result<Vec<Value>, AIError> {
    let mut columns: Vec<Value> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (idx, item) in raw_columns.iter().take(MAX_COLUMNS).enumerate() {
        let (raw_name, col_type) = match item {
            Value::Object(map) => {
                let from_name = match map.get("name") {
                    Some(Value::Null) | None => None,
                    Some(Value::Bool(false)) => None,
                    Some(Value::String(s)) if s.is_empty() => None,
                    Some(Value::Number(n)) if n.as_f64() == Some(0.0) => None,
                    Some(value) => Some(py_str(value)),
                };
                let name_src = from_name.unwrap_or_else(|| format!("col_{}", idx + 1));
                let t = match map.get("type").and_then(|v| v.as_str()) {
                    Some("number") => Some("number"),
                    Some("string") => Some("string"),
                    _ => None,
                };
                (name_src, t)
            }
            other => (py_str(other), None),
        };
        let mut name = truncate_chars(raw_name.trim(), 40);
        if name.is_empty() {
            name = format!("col_{}", idx + 1);
        }
        let base = name.clone();
        let mut suffix = 2usize;
        while seen.contains(&name.to_lowercase()) {
            name = truncate_chars(&format!("{base}_{suffix}"), 40);
            suffix += 1;
        }
        seen.insert(name.to_lowercase());
        columns.push(json!({"name": name, "type": col_type.unwrap_or("number")}));
    }
    if columns.is_empty() {
        return Err(AIError::bad_request("Le dataset doit contenir au moins une colonne."));
    }
    Ok(columns)
}

fn normalize_rows(
    raw_rows: &[Value],
    columns: &[Value],
    keep_types: bool,
    settings: &Settings,
) -> Result<Vec<Vec<Value>>, AIError> {
    if raw_rows.len() > settings.ai_max_dataset_rows {
        return Err(AIError::new(
            format!("Dataset trop volumineux ({} lignes maximum).", settings.ai_max_dataset_rows),
            413,
        ));
    }
    let width = columns.len();
    let mut rows: Vec<Vec<Value>> = Vec::with_capacity(raw_rows.len());
    for row in raw_rows {
        let mut values: Vec<Value> = match row {
            Value::Object(map) => columns
                .iter()
                .map(|col| {
                    let name = col.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    map.get(name).cloned().unwrap_or(Value::Null)
                })
                .collect(),
            Value::Array(items) => items.clone(),
            other => vec![other.clone()],
        };
        if values.len() < width {
            values.resize(width, Value::Null);
        }
        values.truncate(width);
        let cleaned: Vec<Value> = values.iter().map(clean_cell).collect();
        rows.push(cleaned);
    }
    if keep_types {
        Ok(apply_types(columns, &rows))
    } else {
        Ok(rows)
    }
}

fn ratio_from(map: &Map<String, Value>, key: &str) -> Result<Option<f64>, AIError> {
    let Some(raw) = map.get(key) else { return Ok(None) };
    let Some(value) = as_f64_py(raw) else {
        return Err(AIError::bad_request(format!("Ratio {key} invalide.")));
    };
    if !(0.0..=1.0).contains(&value) {
        return Err(AIError::bad_request(format!("Ratio {key} invalide (entre 0 et 1).")));
    }
    Ok(Some(round_n(value, 4)))
}

fn validate_split(split: &Value) -> Result<Value, AIError> {
    let mut train = 0.7f64;
    let mut val = 0.15f64;
    let mut test = 0.15f64;
    let mut seed: i64 = 42;
    if let Some(map) = split.as_object() {
        if let Some(v) = ratio_from(map, "train")? {
            train = v;
        }
        if let Some(v) = ratio_from(map, "val")? {
            val = v;
        }
        if let Some(v) = ratio_from(map, "test")? {
            test = v;
        }
        if let Some(raw) = map.get("seed") {
            let Some(value) = as_i64_py(raw) else {
                return Err(AIError::bad_request("Graine (seed) invalide."));
            };
            seed = value.clamp(0, 2_147_483_647);
        }
    }
    let total = train + val + test;
    if total <= 0.0 {
        return Err(AIError::bad_request(
            "La somme des ratios d'entraînement, validation et test doit être positive.",
        ));
    }
    if train < 0.1 {
        return Err(AIError::bad_request("Le ratio d'entraînement doit être au moins 0,10."));
    }
    if (total - 1.0).abs() > 0.011 {
        train = round_n(train / total, 4);
        val = round_n(val / total, 4);
        test = round_n(1.0 - train - val, 4);
    }
    Ok(json!({"train": train, "val": val, "test": test, "seed": seed}))
}

fn unique_dataset_id(
    settings: &Settings,
    project_id: &str,
    name: &str,
    ignore: Option<&str>,
) -> Result<String, AIError> {
    let base = slugify(name, "dataset", 36);
    let mut candidate = base.clone();
    let mut index = 2usize;
    loop {
        let ignored = ignore.map(|ig| ig == candidate).unwrap_or(false);
        if ignored || !dataset_path(settings, project_id, &candidate)?.exists() {
            return Ok(candidate);
        }
        let prefix = truncate_chars(&base, 32);
        candidate = format!("{prefix}-{index}");
        index += 1;
    }
}

fn clean_dataset_name(name: &str) -> Result<String, AIError> {
    let clean = name.trim();
    if clean.is_empty() {
        return Err(AIError::bad_request("Le nom du dataset est requis."));
    }
    if clean.chars().count() > 60 {
        return Err(AIError::bad_request("Le nom du dataset ne doit pas dépasser 60 caractères."));
    }
    if clean.chars().any(|ch| matches!(ch, '/' | '\\' | '\0' | '<' | '>')) {
        return Err(AIError::bad_request("Le nom du dataset contient des caractères interdits."));
    }
    Ok(clean.to_string())
}

// --------------------------------------------------------------------------- splits

pub fn compute_split_indices(count: usize, split: &Value) -> HashMap<String, Vec<usize>> {
    let seed = split.get("seed").and_then(as_i64_py).unwrap_or(42);
    let mut rng = StdRng::seed_from_u64(seed as u64);
    let mut indices: Vec<usize> = (0..count).collect();
    for i in (1..count).rev() {
        let j = rng.gen_range(0..=i);
        indices.swap(i, j);
    }
    let mut out: HashMap<String, Vec<usize>> = HashMap::new();
    if count == 0 {
        out.insert("train".to_string(), Vec::new());
        out.insert("val".to_string(), Vec::new());
        out.insert("test".to_string(), Vec::new());
        return out;
    }
    if count == 1 {
        out.insert("train".to_string(), indices);
        out.insert("val".to_string(), Vec::new());
        out.insert("test".to_string(), Vec::new());
        return out;
    }
    let train_ratio = split.get("train").and_then(as_f64_py).unwrap_or(0.7);
    let val_ratio = split.get("val").and_then(as_f64_py).unwrap_or(0.15);
    let test_ratio = split.get("test").and_then(as_f64_py).unwrap_or(0.15);
    let n = count as i64;
    let mut n_train = py_round_int(count as f64 * train_ratio).max(1).min(n - 1);
    let mut n_val = py_round_int(count as f64 * val_ratio).max(0).min(n - n_train);
    let mut n_test = n - n_train - n_val;
    if count >= 3 {
        if val_ratio > 0.0 && n_val < 1 {
            n_val = 1;
        }
        if test_ratio > 0.0 && n_test < 1 {
            n_test = 1;
        }
        while n_train + n_val + n_test > n {
            if n_val > if val_ratio > 0.0 { 1 } else { 0 } {
                n_val -= 1;
            } else if n_train > 1 {
                n_train -= 1;
            } else {
                break;
            }
        }
        if test_ratio <= 0.0 {
            n_test = 0;
            n_train = (n - n_val).max(1);
            n_val = n - n_train;
        } else {
            n_val = n_val.max(0).min(n - n_train);
            n_test = n - n_train - n_val;
        }
    }
    let _ = n_test;
    let a = (n_train.max(0) as usize).min(indices.len());
    let b = (n_val.max(0) as usize).min(indices.len().saturating_sub(a));
    let mut train: Vec<usize> = indices[..a].to_vec();
    let mut val: Vec<usize> = indices[a..a + b].to_vec();
    let mut test: Vec<usize> = indices[a + b..].to_vec();
    train.sort_unstable();
    val.sort_unstable();
    test.sort_unstable();
    out.insert("train".to_string(), train);
    out.insert("val".to_string(), val);
    out.insert("test".to_string(), test);
    out
}

// --------------------------------------------------------------------------- statistiques

fn cell<'a>(row: &'a Value, idx: usize) -> Option<&'a Value> {
    row.as_array().and_then(|arr| arr.get(idx))
}

fn column_stats(dataset: &Value) -> (Vec<Value>, Vec<Value>, usize) {
    let empty: Vec<Value> = Vec::new();
    let columns = dataset.get("columns").and_then(|v| v.as_array()).unwrap_or(&empty);
    let rows = dataset.get("rows").and_then(|v| v.as_array()).unwrap_or(&empty);
    let mut stats: Vec<Value> = Vec::new();
    let mut issues: Vec<Value> = Vec::new();
    for (idx, col) in columns.iter().enumerate() {
        let name = col.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let col_type = col.get("type").and_then(|v| v.as_str()).unwrap_or("number").to_string();
        let mut non_empty: Vec<&Value> = Vec::new();
        for row in rows {
            if let Some(value) = cell(row, idx) {
                if !is_blank(value) {
                    non_empty.push(value);
                }
            }
        }
        let missing = rows.len() - non_empty.len();
        let mut uniques: Vec<Value> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for value in &non_empty {
            let key = py_str(value);
            if seen.insert(key) && uniques.len() < 6 {
                uniques.push((*value).clone());
            }
        }
        let mut info = Map::new();
        info.insert("name".to_string(), json!(name.clone()));
        info.insert("type".to_string(), json!(col_type.clone()));
        info.insert("missing".to_string(), json!(missing));
        info.insert("unique".to_string(), json!(seen.len()));
        info.insert("samples".to_string(), Value::Array(uniques));
        if col_type == "number" {
            let mut numbers: Vec<f64> = Vec::new();
            let mut invalid = 0usize;
            for value in &non_empty {
                match to_float(value) {
                    Some(number) => numbers.push(number),
                    None => invalid += 1,
                }
            }
            if !numbers.is_empty() {
                let min_v = numbers.iter().cloned().fold(f64::INFINITY, f64::min);
                let max_v = numbers.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let mean = numbers.iter().sum::<f64>() / numbers.len() as f64;
                info.insert("min".to_string(), json!(round_n(min_v, 6)));
                info.insert("max".to_string(), json!(round_n(max_v, 6)));
                info.insert("mean".to_string(), json!(round_n(mean, 6)));
            }
            if invalid > 0 {
                issues.push(json!({
                    "level": "error",
                    "column": name.clone(),
                    "message": format!("{invalid} valeur(s) non numérique(s) dans la colonne numérique « {name} »."),
                }));
            }
        } else {
            let mut numeric_like = 0usize;
            for value in &non_empty {
                if matches!(value, Value::Number(_)) || to_float(value).is_some() {
                    numeric_like += 1;
                }
            }
            if !non_empty.is_empty() && numeric_like == non_empty.len() {
                issues.push(json!({
                    "level": "warning",
                    "column": name.clone(),
                    "message": format!("La colonne « {name} » est typée texte alors que toutes ses valeurs sont numériques."),
                }));
            } else if numeric_like > 0 && numeric_like < non_empty.len() {
                info.insert("mixed".to_string(), json!(true));
                issues.push(json!({
                    "level": "warning",
                    "column": name.clone(),
                    "message": format!("La colonne « {name} » mélange nombres et texte (traitée comme catégorie)."),
                }));
            }
        }
        if missing > 0 {
            issues.push(json!({
                "level": "warning",
                "column": name.clone(),
                "message": format!("{missing} valeur(s) manquante(s) dans « {name} »."),
            }));
        }
        stats.push(Value::Object(info));
    }
    let mut seen_rows: HashSet<String> = HashSet::new();
    let mut duplicates = 0usize;
    for row in rows {
        let key = serde_json::to_string(row).unwrap_or_default();
        if !seen_rows.insert(key) {
            duplicates += 1;
        }
    }
    if duplicates > 0 {
        issues.push(json!({
            "level": "warning",
            "message": format!("{duplicates} ligne(s) en double détectée(s)."),
        }));
    }
    if rows.is_empty() {
        issues.push(json!({"level": "error", "message": "Le dataset ne contient aucune ligne."}));
    }
    if rows.len() < 10 {
        issues.push(json!({
            "level": "warning",
            "message": "Peu de données (moins de 10 lignes) : les résultats d'entraînement seront limités.",
        }));
    }
    (stats, issues, duplicates)
}

pub fn summarize(dataset: &Value) -> Value {
    let empty: Vec<Value> = Vec::new();
    let columns = dataset.get("columns").and_then(|v| v.as_array()).unwrap_or(&empty);
    let rows = dataset.get("rows").and_then(|v| v.as_array()).unwrap_or(&empty);
    let row_count = rows.len();
    let column_count = columns.len();
    let (stats, issues, duplicates) = column_stats(dataset);
    let split = match dataset.get("split") {
        Some(Value::Object(_)) => dataset.get("split").cloned().unwrap_or_else(default_split),
        _ => default_split(),
    };
    let split_indices = compute_split_indices(row_count, &split);
    let target_candidates: Vec<Value> = stats
        .iter()
        .filter(|c| {
            let col_type = c.get("type").and_then(|v| v.as_str()).unwrap_or("");
            let unique = c.get("unique").and_then(|v| v.as_u64()).unwrap_or(0);
            col_type == "string" || unique <= 20
        })
        .filter_map(|c| c.get("name").cloned())
        .collect();
    let numeric_features: Vec<Value> = stats
        .iter()
        .filter(|c| c.get("type").and_then(|v| v.as_str()) == Some("number"))
        .filter_map(|c| c.get("name").cloned())
        .collect();
    let missing_total: u64 = stats
        .iter()
        .filter_map(|c| c.get("missing").and_then(|v| v.as_u64()))
        .sum();
    let valid = !issues
        .iter()
        .any(|issue| issue.get("level").and_then(|v| v.as_str()) == Some("error"));
    let size_bytes = serde_json::to_string(dataset).map(|text| text.len()).unwrap_or(0);
    let count_of = |key: &str| split_indices.get(key).map(|items| items.len()).unwrap_or(0);
    json!({
        "id": dataset.get("id").cloned().unwrap_or(Value::Null),
        "name": dataset.get("name").cloned().unwrap_or(Value::Null),
        "description": dataset.get("description").cloned().unwrap_or_else(|| json!("")),
        "created_at": dataset.get("created_at").cloned().unwrap_or(Value::Null),
        "updated_at": dataset.get("updated_at").cloned().unwrap_or(Value::Null),
        "source": dataset.get("source").cloned().unwrap_or_else(|| json!("manual")),
        "row_count": row_count,
        "column_count": column_count,
        "columns": stats,
        "numeric_features": numeric_features,
        "target_candidates": target_candidates,
        "duplicates": duplicates,
        "missing_total": missing_total,
        "split": split,
        "split_counts": {
            "train": count_of("train"),
            "val": count_of("val"),
            "test": count_of("test"),
        },
        "issues": issues,
        "valid": valid,
        "size_bytes": size_bytes,
    })
}

pub fn list_datasets(settings: &Settings, project_id: &str) -> Result<Vec<Value>, AIError> {
    let directory = datasets_dir(settings, project_id)?;
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in std::fs::read_dir(&directory)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file() {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.ends_with(DATASET_SUFFIX) {
                    paths.push(path);
                }
            }
        }
    }
    paths.sort();
    let mut items: Vec<Value> = Vec::new();
    for path in paths {
        if let Some(data) = read_json(&path) {
            let valid = data.is_object()
                && data.get("rows").map(|v| v.is_array()).unwrap_or(false)
                && data.get("columns").map(|v| v.is_array()).unwrap_or(false);
            if valid {
                items.push(summarize(&data));
            }
        }
    }
    Ok(items)
}

pub fn get_dataset(settings: &Settings, project_id: &str, dataset_id: &str) -> Result<Value, AIError> {
    let dataset = load_dataset(settings, project_id, dataset_id)?;
    Ok(summarize(&dataset))
}

pub fn preview_dataset(
    settings: &Settings,
    project_id: &str,
    dataset_id: &str,
    split: &str,
    offset: usize,
    limit: usize,
) -> Result<Value, AIError> {
    let dataset = load_dataset(settings, project_id, dataset_id)?;
    let summary = summarize(&dataset);
    let empty: Vec<Value> = Vec::new();
    let rows = dataset.get("rows").and_then(|v| v.as_array()).unwrap_or(&empty);
    let indices: Vec<usize> = if matches!(split, "train" | "val" | "test") {
        let split_value = match dataset.get("split") {
            Some(Value::Object(_)) => dataset.get("split").cloned().unwrap_or_else(default_split),
            _ => default_split(),
        };
        compute_split_indices(rows.len(), &split_value).get(split).cloned().unwrap_or_default()
    } else {
        (0..rows.len()).collect()
    };
    let limit = limit.clamp(1, 1000);
    let mut page: Vec<Value> = Vec::new();
    for idx in indices.iter().skip(offset).take(limit) {
        let values = rows.get(*idx).cloned().unwrap_or_else(|| Value::Array(Vec::new()));
        page.push(json!({"index": *idx, "values": values}));
    }
    Ok(json!({
        "dataset": summary,
        "split": split,
        "offset": offset,
        "limit": limit,
        "total": indices.len(),
        "rows": page,
    }))
}

// --------------------------------------------------------------------------- import : décodage et parseurs

fn decode_text(data: &[u8]) -> Result<String, AIError> {
    if let Ok(text) = std::str::from_utf8(data) {
        return Ok(text.strip_prefix('\u{feff}').unwrap_or(text).to_string());
    }
    // Repli latin-1 (ne peut jamais échouer).
    Ok(data.iter().map(|byte| *byte as char).collect())
}

fn sniff_delimiter(text: &str) -> char {
    let first_line = text.lines().find(|line| !line.trim().is_empty()).unwrap_or("");
    let mut best = (',', 0usize);
    for candidate in [',', ';', '\t', '|'] {
        let mut count = 0usize;
        let mut in_quotes = false;
        for ch in first_line.chars() {
            if ch == '"' {
                in_quotes = !in_quotes;
            } else if !in_quotes && ch == candidate {
                count += 1;
            }
        }
        if count > best.1 {
            best = (candidate, count);
        }
    }
    best.0
}

fn parse_csv_records(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else if ch == '"' && field.is_empty() {
            in_quotes = true;
        } else if ch == delimiter {
            row.push(std::mem::take(&mut field));
        } else if ch == '\n' {
            row.push(std::mem::take(&mut field));
            records.push(std::mem::take(&mut row));
        } else if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                // La fin de ligne sera traitée par le '\n' suivant.
            } else {
                row.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut row));
            }
        } else {
            field.push(ch);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        records.push(row);
    }
    records
}

fn parse_csv(text: &str) -> Result<(Vec<String>, Vec<Vec<Value>>), AIError> {
    let delimiter = sniff_delimiter(text);
    let records = parse_csv_records(text, delimiter);
    let all_rows: Vec<Vec<String>> = records
        .into_iter()
        .filter(|row| row.iter().any(|cell_value| !cell_value.trim().is_empty()))
        .collect();
    if all_rows.is_empty() {
        return Err(AIError::bad_request("Fichier CSV vide."));
    }
    let header: Vec<String> = all_rows[0].iter().map(|cell_value| cell_value.trim().to_string()).collect();
    if header.is_empty() {
        return Err(AIError::bad_request("En-tête CSV invalide."));
    }
    if header.len() > MAX_COLUMNS {
        return Err(AIError::bad_request(format!("Trop de colonnes ({MAX_COLUMNS} maximum).")));
    }
    let width = header.len();
    let mut raw_rows: Vec<Vec<Value>> = Vec::new();
    for row in all_rows.iter().skip(1) {
        let mut values: Vec<Value> = row
            .iter()
            .take(width)
            .map(|cell_value| Value::String(cell_value.clone()))
            .collect();
        while values.len() < width {
            values.push(Value::String(String::new()));
        }
        raw_rows.push(values);
    }
    Ok((header, raw_rows))
}

fn parse_json(text: &str) -> Result<(Vec<String>, Vec<Vec<Value>>), AIError> {
    let payload: Value = serde_json::from_str(text)
        .map_err(|err| AIError::bad_request(format!("JSON invalide : {err}")))?;

    if let Some(map) = payload.as_object() {
        if map.contains_key("columns") && map.contains_key("rows") {
            if let Some(rows_arr) = map.get("rows").and_then(|v| v.as_array()) {
                let raw_columns = map.get("columns").and_then(|v| v.as_array()).cloned().unwrap_or_default();
                let names: Vec<String> = raw_columns
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        let raw = match c {
                            Value::Object(obj) => obj.get("name").map(py_str).unwrap_or_default(),
                            other => py_str(other),
                        };
                        let trimmed = raw.trim().to_string();
                        if trimmed.is_empty() {
                            format!("col_{}", i + 1)
                        } else {
                            trimmed
                        }
                    })
                    .take(MAX_COLUMNS)
                    .collect();
                let mut rows: Vec<Vec<Value>> = Vec::with_capacity(rows_arr.len());
                for row in rows_arr {
                    match row.as_array() {
                        Some(items) => rows.push(items.clone()),
                        None => {
                            return Err(AIError::bad_request(
                                "Format JSON invalide : rows doit être une liste de listes.",
                            ))
                        }
                    }
                }
                return Ok((names, rows));
            }
        }
    }

    let mut payload = payload;
    let data_items: Option<Vec<Value>> = payload
        .as_object()
        .and_then(|map| map.get("data"))
        .and_then(|value| value.as_array())
        .cloned();
    if let Some(items) = data_items {
        payload = Value::Array(items);
    }
    let items: Vec<Value> = match &payload {
        Value::Array(items) => items.clone(),
        _ => {
            return Err(AIError::bad_request(
                "JSON invalide : liste d'objets, liste de listes ou objet {columns, rows} attendu.",
            ))
        }
    };
    if items.is_empty() {
        return Err(AIError::bad_request("Fichier JSON vide."));
    }

    if items.iter().all(|item| item.is_object()) {
        let mut names: Vec<String> = Vec::new();
        for item in &items {
            if let Some(map) = item.as_object() {
                for key in map.keys() {
                    if !names.iter().any(|existing| existing == key) {
                        names.push(key.clone());
                    }
                }
            }
        }
        if names.len() > MAX_COLUMNS {
            return Err(AIError::bad_request(format!("Trop de colonnes ({MAX_COLUMNS} maximum).")));
        }
        let rows: Vec<Vec<Value>> = items
            .iter()
            .map(|item| {
                let map = item.as_object();
                names
                    .iter()
                    .map(|name| map.and_then(|m| m.get(name)).cloned().unwrap_or(Value::Null))
                    .collect()
            })
            .collect();
        return Ok((names, rows));
    }

    if items.iter().all(|item| item.is_array()) {
        let first = items[0].as_array().cloned().unwrap_or_default();
        let first_all_str = first.iter().all(|value| value.is_string());
        let second_unique = if items.len() > 1 {
            let second = items[1].as_array().cloned().unwrap_or_default();
            let unique: HashSet<String> = second.iter().map(py_str).collect();
            unique.len() == second.len()
        } else {
            false
        };
        if first_all_str && items.len() > 1 && second_unique {
            let header: Vec<String> = first
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let text = c.as_str().unwrap_or("").trim().to_string();
                    if text.is_empty() {
                        format!("col_{}", i + 1)
                    } else {
                        text
                    }
                })
                .take(MAX_COLUMNS)
                .collect();
            let rows: Vec<Vec<Value>> = items.iter().skip(1).filter_map(|r| r.as_array().cloned()).collect();
            return Ok((header, rows));
        }
        let width = items
            .iter()
            .filter_map(|r| r.as_array().map(|arr| arr.len()))
            .max()
            .unwrap_or(0);
        let names: Vec<String> = (0..width).map(|i| format!("col_{}", i + 1)).collect();
        let rows: Vec<Vec<Value>> = items.iter().filter_map(|r| r.as_array().cloned()).collect();
        return Ok((names, rows));
    }

    Ok((
        vec!["value".to_string()],
        items.into_iter().map(|item| vec![item]).collect(),
    ))
}

fn parse_txt(text: &str) -> Result<(Vec<String>, Vec<Vec<Value>>), AIError> {
    let lines: Vec<&str> = text.lines().map(|line| line.trim()).filter(|line| !line.is_empty()).collect();
    if lines.is_empty() {
        return Err(AIError::bad_request("Fichier texte vide."));
    }
    let rows: Vec<Vec<Value>> = lines
        .iter()
        .map(|line| vec![Value::String(truncate_chars(line, MAX_CELL_CHARS))])
        .collect();
    Ok((vec!["text".to_string()], rows))
}

// --------------------------------------------------------------------------- import / création / modification

pub fn import_dataset(
    settings: &Settings,
    project_id: &str,
    filename: &str,
    data: &[u8],
    name: Option<&str>,
    description: &str,
    author: Option<&str>,
) -> Result<Value, AIError> {
    if data.len() > settings.ai_max_upload_mb * 1024 * 1024 {
        return Err(AIError::new(
            format!("Fichier trop volumineux ({} Mio maximum).", settings.ai_max_upload_mb),
            413,
        ));
    }
    if data.is_empty() {
        return Err(AIError::bad_request("Fichier vide."));
    }
    let suffix = Path::new(filename)
        .extension()
        .map(|ext| format!(".{}", ext.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    let text = decode_text(data)?;
    let (header, raw_rows): (Vec<String>, Vec<Vec<Value>>) = match suffix.as_str() {
        ".csv" => parse_csv(&text)?,
        ".json" => parse_json(&text)?,
        ".txt" | ".text" => parse_txt(&text)?,
        ".tsv" | ".tab" => {
            let converted = text
                .lines()
                .map(|line| line.replace('\t', ","))
                .collect::<Vec<String>>()
                .join("\n");
            parse_csv(&converted)?
        }
        _ => {
            return Err(AIError::new(
                "Format non pris en charge : importez un fichier CSV, JSON ou TXT.",
                415,
            ))
        }
    };
    if raw_rows.len() > settings.ai_max_dataset_rows {
        return Err(AIError::new(
            format!("Dataset trop volumineux ({} lignes maximum).", settings.ai_max_dataset_rows),
            413,
        ));
    }
    let columns = normalize_columns(&header_values(&header))?;
    let raw_values: Vec<Value> = raw_rows.into_iter().map(Value::Array).collect();
    let rows_clean = normalize_rows(&raw_values, &columns, false, settings)?;
    let names: Vec<String> = columns
        .iter()
        .map(|c| c.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string())
        .collect();
    let inferred = infer_columns(&names, &rows_clean);
    let typed_rows = apply_types(&inferred, &rows_clean);

    let fallback_name = match name.filter(|n| !n.is_empty()) {
        Some(provided) => provided.to_string(),
        None => {
            let source_name = if filename.is_empty() { "dataset" } else { filename };
            let stem = Path::new(source_name)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            if stem.is_empty() {
                "dataset".to_string()
            } else {
                stem
            }
        }
    };
    let clean_name = clean_dataset_name(&fallback_name)?;
    let dataset_id = unique_dataset_id(settings, project_id, &clean_name, None)?;
    let now = utcnow_iso();
    let source_filename = if filename.is_empty() {
        String::new()
    } else {
        Path::new(filename)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    };
    let rows_value: Vec<Value> = typed_rows.iter().cloned().map(Value::Array).collect();
    let row_count = typed_rows.len();
    let col_count = inferred.len();
    let mut dataset = json!({
        "id": dataset_id.clone(),
        "name": clean_name.clone(),
        "description": truncate_chars(description.trim(), 300),
        "columns": inferred,
        "rows": rows_value,
        "split": default_split(),
        "source": format!("import:{}", suffix.trim_start_matches('.')),
        "source_filename": truncate_chars(&source_filename, 120),
        "created_at": now.clone(),
        "updated_at": now,
    });
    save_dataset(settings, project_id, &mut dataset)?;
    let detail = format!("{row_count} lignes, {col_count} colonnes");
    append_event(
        settings,
        project_id,
        "dataset.imported",
        &format!("Dataset importé : {clean_name}"),
        Some(detail.as_str()),
        author,
        Some(json!({"dataset": dataset_id.clone(), "rows": row_count})),
    );
    get_dataset(settings, project_id, &dataset_id)
}

fn header_values(header: &[String]) -> Vec<Value> {
    header.iter().cloned().map(Value::String).collect()
}

pub fn create_manual_dataset(
    settings: &Settings,
    project_id: &str,
    name: &str,
    columns: Value,
    rows: Value,
    description: &str,
    split: Option<Value>,
    author: Option<&str>,
) -> Result<Value, AIError> {
    let clean_name = clean_dataset_name(name)?;
    let rows_arr = rows
        .as_array()
        .cloned()
        .ok_or_else(|| AIError::bad_request("Les lignes doivent être une liste."))?;
    if rows_arr.len() > settings.ai_max_dataset_rows {
        return Err(AIError::new(
            format!("Dataset trop volumineux ({} lignes maximum).", settings.ai_max_dataset_rows),
            413,
        ));
    }
    let cols_arr: Vec<Value> = columns.as_array().cloned().unwrap_or_default();
    let norm_cols = normalize_columns(&cols_arr)?;
    let provided_types: Vec<bool> = cols_arr
        .iter()
        .map(|c| {
            c.as_object()
                .and_then(|m| m.get("type"))
                .and_then(|t| t.as_str())
                .map(|t| t == "number" || t == "string")
                .unwrap_or(false)
        })
        .collect();
    let clean_rows = normalize_rows(&rows_arr, &norm_cols, false, settings)?;
    let names: Vec<String> = norm_cols
        .iter()
        .map(|c| c.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string())
        .collect();
    let mut inferred = infer_columns(&names, &clean_rows);
    for (idx, col) in norm_cols.iter().enumerate() {
        if idx < provided_types.len() && provided_types[idx] {
            let col_type = col.get("type").and_then(|v| v.as_str()).unwrap_or("number").to_string();
            if let Some(target) = inferred.get_mut(idx).and_then(|c| c.as_object_mut()) {
                target.insert("type".to_string(), json!(col_type));
            }
        }
    }
    let typed_rows = apply_types(&inferred, &clean_rows);
    let dataset_id = unique_dataset_id(settings, project_id, &clean_name, None)?;
    let now = utcnow_iso();
    let split_value = validate_split(split.as_ref().unwrap_or(&Value::Null))?;
    let rows_value: Vec<Value> = typed_rows.iter().cloned().map(Value::Array).collect();
    let row_count = typed_rows.len();
    let col_count = inferred.len();
    let mut dataset = json!({
        "id": dataset_id.clone(),
        "name": clean_name.clone(),
        "description": truncate_chars(description.trim(), 300),
        "columns": inferred,
        "rows": rows_value,
        "split": split_value,
        "source": "manual",
        "created_at": now.clone(),
        "updated_at": now,
    });
    save_dataset(settings, project_id, &mut dataset)?;
    let detail = format!("{row_count} lignes, {col_count} colonnes");
    append_event(
        settings,
        project_id,
        "dataset.created",
        &format!("Dataset créé : {clean_name}"),
        Some(detail.as_str()),
        author,
        Some(json!({"dataset": dataset_id.clone()})),
    );
    get_dataset(settings, project_id, &dataset_id)
}

pub fn update_dataset(
    settings: &Settings,
    project_id: &str,
    dataset_id: &str,
    update: &Map<String, Value>,
    author: Option<&str>,
) -> Result<Value, AIError> {
    let mut dataset = load_dataset(settings, project_id, dataset_id)?;
    if let Some(name_value) = update.get("name").filter(|v| !v.is_null()) {
        let clean = clean_dataset_name(name_value.as_str().unwrap_or(""))?;
        if let Some(map) = dataset.as_object_mut() {
            map.insert("name".to_string(), json!(clean));
        }
    }
    if let Some(desc_value) = update.get("description").filter(|v| !v.is_null()) {
        let text = truncate_chars(py_str(desc_value).trim(), 300);
        if let Some(map) = dataset.as_object_mut() {
            map.insert("description".to_string(), json!(text));
        }
    }
    if let Some(split_value) = update.get("split").filter(|v| !v.is_null()) {
        let validated = validate_split(split_value)?;
        if let Some(map) = dataset.as_object_mut() {
            map.insert("split".to_string(), validated);
        }
    }
    if let Some(columns_value) = update.get("columns").filter(|v| !v.is_null()) {
        let raw_cols = columns_value
            .as_array()
            .cloned()
            .ok_or_else(|| AIError::bad_request("Colonnes invalides."))?;
        let columns = normalize_columns(&raw_cols)?;
        let old_rows = dataset.get("rows").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let rows = normalize_rows(&old_rows, &columns, false, settings)?;
        let names: Vec<String> = columns
            .iter()
            .map(|c| c.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string())
            .collect();
        let mut inferred = infer_columns(&names, &rows);
        for (idx, col) in columns.iter().enumerate() {
            if let Some(raw) = raw_cols.get(idx) {
                if let Some(col_type) = raw
                    .as_object()
                    .and_then(|m| m.get("type"))
                    .and_then(|v| v.as_str())
                    .filter(|t| *t == "number" || *t == "string")
                {
                    if let Some(target) = inferred.get_mut(idx).and_then(|c| c.as_object_mut()) {
                        target.insert("type".to_string(), json!(col_type));
                    }
                }
            }
        }
        let typed = apply_types(&inferred, &rows);
        if let Some(map) = dataset.as_object_mut() {
            map.insert("columns".to_string(), Value::Array(inferred));
            map.insert(
                "rows".to_string(),
                Value::Array(typed.into_iter().map(Value::Array).collect()),
            );
        }
    } else if let Some(rows_value) = update.get("rows").filter(|v| !v.is_null()) {
        let raw_rows = rows_value
            .as_array()
            .cloned()
            .ok_or_else(|| AIError::bad_request("Lignes invalides."))?;
        let columns = dataset.get("columns").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let rows = normalize_rows(&raw_rows, &columns, false, settings)?;
        let typed = apply_types(&columns, &rows);
        if let Some(map) = dataset.as_object_mut() {
            map.insert(
                "rows".to_string(),
                Value::Array(typed.into_iter().map(Value::Array).collect()),
            );
        }
    }
    save_dataset(settings, project_id, &mut dataset)?;
    let display_name = dataset
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(dataset_id)
        .to_string();
    append_event(
        settings,
        project_id,
        "dataset.updated",
        &format!("Dataset modifié : {display_name}"),
        None,
        author,
        Some(json!({"dataset": dataset_id})),
    );
    get_dataset(settings, project_id, dataset_id)
}

fn row_values(payload: &Map<String, Value>, width: usize) -> Result<Vec<Value>, AIError> {
    let values: Vec<Value> = if let Some(items) = payload.get("values").and_then(|v| v.as_array()) {
        items.clone()
    } else if let Some(items) = payload.get("row").and_then(|v| v.as_array()) {
        items.clone()
    } else {
        return Err(AIError::bad_request("Ligne invalide : 'values' (liste) attendu."));
    };
    if values.len() != width {
        return Err(AIError::bad_request(format!(
            "La ligne doit contenir exactement {width} valeur(s)."
        )));
    }
    Ok(values)
}

fn typed_row(columns: &[Value], values: &[Value]) -> Vec<Value> {
    let clean: Vec<Value> = values.iter().map(clean_cell).collect();
    apply_types(columns, &[clean]).into_iter().next().unwrap_or_default()
}

pub fn add_rows(
    settings: &Settings,
    project_id: &str,
    dataset_id: &str,
    payload: &Map<String, Value>,
    author: Option<&str>,
) -> Result<Value, AIError> {
    let mut dataset = load_dataset(settings, project_id, dataset_id)?;
    let columns = dataset.get("columns").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let width = columns.len();
    let raw_rows: Vec<Value> = if let Some(rows) = payload.get("rows").and_then(|v| v.as_array()) {
        rows.clone()
    } else {
        vec![Value::Array(row_values(payload, width)?)]
    };
    let existing = dataset.get("rows").and_then(|v| v.as_array()).map(|v| v.len()).unwrap_or(0);
    if existing + raw_rows.len() > settings.ai_max_dataset_rows {
        return Err(AIError::new(
            format!("Dataset trop volumineux ({} lignes maximum).", settings.ai_max_dataset_rows),
            413,
        ));
    }
    let clean_rows = normalize_rows(&raw_rows, &columns, false, settings)?;
    let typed = apply_types(&columns, &clean_rows);
    if let Some(rows) = dataset.get_mut("rows").and_then(|v| v.as_array_mut()) {
        for row in typed {
            rows.push(Value::Array(row));
        }
    }
    save_dataset(settings, project_id, &mut dataset)?;
    let _ = author;
    get_dataset(settings, project_id, dataset_id)
}

pub fn update_row(
    settings: &Settings,
    project_id: &str,
    dataset_id: &str,
    index: i64,
    payload: &Map<String, Value>,
    author: Option<&str>,
) -> Result<Value, AIError> {
    let mut dataset = load_dataset(settings, project_id, dataset_id)?;
    let columns = dataset.get("columns").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let row_count = dataset.get("rows").and_then(|v| v.as_array()).map(|v| v.len()).unwrap_or(0);
    if index < 0 || index as usize >= row_count {
        return Err(AIError::not_found("Index de ligne hors limites."));
    }
    let values = row_values(payload, columns.len())?;
    let typed = typed_row(&columns, &values);
    if let Some(rows) = dataset.get_mut("rows").and_then(|v| v.as_array_mut()) {
        rows[index as usize] = Value::Array(typed);
    }
    save_dataset(settings, project_id, &mut dataset)?;
    let _ = author;
    get_dataset(settings, project_id, dataset_id)
}

pub fn delete_row(
    settings: &Settings,
    project_id: &str,
    dataset_id: &str,
    index: i64,
) -> Result<Value, AIError> {
    let mut dataset = load_dataset(settings, project_id, dataset_id)?;
    let row_count = dataset.get("rows").and_then(|v| v.as_array()).map(|v| v.len()).unwrap_or(0);
    if index < 0 || index as usize >= row_count {
        return Err(AIError::not_found("Index de ligne hors limites."));
    }
    if let Some(rows) = dataset.get_mut("rows").and_then(|v| v.as_array_mut()) {
        rows.remove(index as usize);
    }
    save_dataset(settings, project_id, &mut dataset)?;
    get_dataset(settings, project_id, dataset_id)
}

pub fn delete_dataset(
    settings: &Settings,
    project_id: &str,
    dataset_id: &str,
    author: Option<&str>,
) -> Result<(), AIError> {
    let path = dataset_path(settings, project_id, dataset_id)?;
    if !path.is_file() {
        return Err(AIError::not_found("Dataset introuvable."));
    }
    std::fs::remove_file(&path)?;
    append_event(
        settings,
        project_id,
        "dataset.deleted",
        &format!("Dataset supprimé : {dataset_id}"),
        None,
        author,
        None,
    );
    Ok(())
}

#[allow(dead_code)]
pub fn validate_dataset(settings: &Settings, project_id: &str, dataset_id: &str) -> Result<Value, AIError> {
    get_dataset(settings, project_id, dataset_id)
}
