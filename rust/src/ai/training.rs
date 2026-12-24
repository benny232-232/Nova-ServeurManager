//! Entraînement des modèles en arrière-plan : pause, reprise, arrêt, persistance, diffusion.
//!
//! Portage de `backend/app/ai/training.py` (moteur NumPy remplacé par `crate::ai::nn`).
use crate::ai::errors::AIError;
use crate::ai::nn;
use crate::ai::paths::{compact_ts, project_dir, read_json, utcnow_iso, write_json};
use crate::ai::projects::{append_event, list_projects};
use crate::ai::runner::runner;
use crate::config::Settings;
use crate::state::SharedState;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

const ACTIVE_STATUSES: [&str; 4] = ["pending", "running", "paused", "stopping"];

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn round_to(value: f64, digits: i32) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let factor = 10f64.powi(digits);
    (value * factor).round() / factor
}

// --------------------------------------------------------------------------- helpers JSON

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn to_float_safe(value: Option<&Value>) -> Option<f64> {
    let value = value?;
    match value {
        Value::Null | Value::Bool(_) => None,
        Value::Number(n) => n.as_f64().filter(|f| f.is_finite()),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|f| f.is_finite()),
        _ => None,
    }
}

fn label_str(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(u) = n.as_u64() {
                u.to_string()
            } else if let Some(f) = n.as_f64() {
                if f.fract() == 0.0 && f.abs() < 1e15 {
                    format!("{}", f as i64)
                } else {
                    format!("{}", f)
                }
            } else {
                n.to_string()
            }
        }
        Value::Bool(b) => {
            if *b {
                "True".to_string()
            } else {
                "False".to_string()
            }
        }
        Value::Null => "None".to_string(),
        other => other.to_string(),
    }
}

fn is_number_text(text: &str) -> bool {
    text.trim().parse::<f64>().is_ok()
}

fn class_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let na = if is_number_text(a) { a.trim().parse::<f64>().ok() } else { None };
    let nb = if is_number_text(b) { b.trim().parse::<f64>().ok() } else { None };
    match (na, nb) {
        (Some(x), Some(y)) => x
            .partial_cmp(&y)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.cmp(b)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.cmp(b),
    }
}

fn fmt_py_float(v: f64) -> String {
    if v == 0.0 {
        return "0.0".to_string();
    }
    let abs = v.abs();
    if !(1e-4..1e16).contains(&abs) {
        let s = format!("{:e}", v);
        if let Some((mantissa, exp)) = s.split_once('e') {
            let exp_val: i32 = exp.parse().unwrap_or(0);
            let sign = if exp_val < 0 { '-' } else { '+' };
            return format!("{mantissa}e{sign}{:02}", exp_val.abs());
        }
        return s;
    }
    if v.fract() == 0.0 {
        format!("{:.1}", v)
    } else {
        format!("{}", v)
    }
}

fn text_or(raw: &Map<String, Value>, name: &str, default: &str) -> String {
    match raw.get(name) {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        Some(Value::Number(n)) => {
            if n.as_f64() == Some(0.0) {
                default.to_string()
            } else {
                n.to_string()
            }
        }
        Some(Value::Bool(true)) => "True".to_string(),
        _ => default.to_string(),
    }
}

// --------------------------------------------------------------------------- validation / préparation

/// Valide la configuration et charge le dataset. Retourne (config normalisée, dataset).
pub fn validate_training_config(settings: &Settings, project_id: &str, raw: &Value) -> Result<(Value, Value), AIError> {
    let Some(raw_map) = raw.as_object() else {
        return Err(AIError::new("Configuration d'entraînement invalide.", 400));
    };

    fn get_number(raw: &Map<String, Value>, name: &str, default: f64, low: f64, high: f64) -> Result<f64, AIError> {
        let Some(value) = raw.get(name) else {
            return Ok(default);
        };
        let Some(number) = value.as_f64() else {
            return Err(AIError::new(format!("Paramètre « {name} » invalide."), 400));
        };
        if !number.is_finite() || number < low || number > high {
            return Err(AIError::new(
                format!("Paramètre « {name} » hors limites ({} à {}).", fmt_py_float(low), fmt_py_float(high)),
                400,
            ));
        }
        Ok(number)
    }

    fn get_integer(raw: &Map<String, Value>, name: &str, default: i64, low: i64, high: i64) -> Result<i64, AIError> {
        let Some(value) = raw.get(name) else {
            return Ok(default);
        };
        let Some(int) = value.as_i64().or_else(|| value.as_u64().and_then(|u| i64::try_from(u).ok())) else {
            return Err(AIError::new(format!("Paramètre « {name} » invalide (entier attendu)."), 400));
        };
        if int < low || int > high {
            return Err(AIError::new(format!("Paramètre « {name} » hors limites ({low} à {high})."), 400));
        }
        Ok(int)
    }

    let dataset_id = raw_map
        .get("dataset")
        .map(|v| match v {
            Value::String(s) => s.trim().to_string(),
            Value::Null => String::new(),
            other if truthy(other) => other.to_string().trim().trim_matches('"').to_string(),
            _ => String::new(),
        })
        .unwrap_or_default();
    if dataset_id.is_empty() {
        return Err(AIError::new("Sélectionnez un dataset.", 400));
    }
    let dataset = crate::ai::datasets::load_dataset(settings, project_id, &dataset_id)?;
    let Some(columns) = dataset.get("columns").and_then(|v| v.as_array()) else {
        return Err(AIError::new("Dataset illisible.", 500));
    };
    let mut col_names: Vec<String> = Vec::new();
    let mut col_types: HashMap<String, String> = HashMap::new();
    for col in columns {
        let name = col.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let ctype = col.get("type").and_then(|v| v.as_str()).unwrap_or("").to_string();
        col_types.insert(name.clone(), ctype);
        col_names.push(name);
    }
    let target = raw_map
        .get("target")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if target.is_empty() {
        return Err(AIError::new(
            "Sélectionnez la colonne cible (ce que le modèle doit apprendre à prédire).",
            400,
        ));
    }
    if !col_names.iter().any(|n| n == &target) {
        return Err(AIError::new("La colonne cible n'existe pas dans ce dataset.", 400));
    }
    let task = text_or(raw_map, "task", "classification");
    if !nn::TASKS.contains(&task.as_str()) {
        return Err(AIError::new("Tâche invalide : classification ou regression.", 400));
    }
    if task == "regression" && col_types.get(&target).map(|t| t.as_str()) != Some("number") {
        return Err(AIError::new("La régression exige une colonne cible numérique.", 400));
    }

    let auto_features = |names: &[String], types: &HashMap<String, String>, target: &str| -> Vec<String> {
        names
            .iter()
            .filter(|name| name.as_str() != target && types.get(name.as_str()).map(|t| t.as_str()) == Some("number"))
            .cloned()
            .collect()
    };
    let features: Vec<String> = match raw_map.get("features") {
        None | Some(Value::Null) => auto_features(&col_names, &col_types, &target),
        Some(Value::Array(items)) if items.is_empty() => auto_features(&col_names, &col_types, &target),
        Some(Value::Array(items)) => {
            let mut deduped: Vec<String> = Vec::new();
            let mut seen: HashSet<String> = HashSet::new();
            for item in items {
                let Some(name) = item.as_str() else {
                    return Err(AIError::new("Liste de variables d'entrée invalide.", 400));
                };
                if !seen.insert(name.to_string()) {
                    continue;
                }
                if !col_names.iter().any(|n| n == name) {
                    return Err(AIError::new(format!("Variable d'entrée inconnue : {name}."), 400));
                }
                if name == target {
                    return Err(AIError::new("La colonne cible ne peut pas être une variable d'entrée.", 400));
                }
                if col_types.get(name).map(|t| t.as_str()) != Some("number") {
                    return Err(AIError::new(
                        format!("La variable d'entrée « {name} » doit être numérique (colonne texte : encodez-la d'abord)."),
                        400,
                    ));
                }
                deduped.push(name.to_string());
            }
            deduped
        }
        Some(_) => return Err(AIError::new("Liste de variables d'entrée invalide.", 400)),
    };
    if features.is_empty() {
        return Err(AIError::new(
            "Aucune variable d'entrée numérique. Le dataset doit contenir au moins une colonne numérique.",
            400,
        ));
    }
    if features.len() > 100 {
        return Err(AIError::new("Trop de variables d'entrée (100 maximum).", 400));
    }

    let hidden_layers: Vec<usize> = match raw_map.get("hidden_layers") {
        None => vec![8],
        Some(Value::Array(items)) => {
            if items.len() > 4 {
                return Err(AIError::new(
                    "Couches cachées invalides (0 à 4 couches, ex. [8] ou [16, 8]).",
                    400,
                ));
            }
            let mut layers: Vec<usize> = Vec::with_capacity(items.len());
            for item in items {
                let Some(value) = item.as_i64().or_else(|| item.as_u64().and_then(|u| i64::try_from(u).ok())) else {
                    return Err(AIError::new("Chaque couche cachée doit contenir entre 1 et 128 neurones.", 400));
                };
                if !(1..=128).contains(&value) {
                    return Err(AIError::new("Chaque couche cachée doit contenir entre 1 et 128 neurones.", 400));
                }
                layers.push(value as usize);
            }
            layers
        }
        Some(_) => {
            return Err(AIError::new(
                "Couches cachées invalides (0 à 4 couches, ex. [8] ou [16, 8]).",
                400,
            ))
        }
    };

    let activation = text_or(raw_map, "activation", "relu");
    if !nn::HIDDEN_ACTIVATIONS.contains(&activation.as_str()) {
        return Err(AIError::new("Activation invalide (relu, tanh ou sigmoid).", 400));
    }
    let optimizer = text_or(raw_map, "optimizer", "adam");
    if !nn::OPTIMIZERS.contains(&optimizer.as_str()) {
        return Err(AIError::new("Optimiseur invalide (adam ou sgd).", 400));
    }
    let max_epochs = settings.ai_max_epochs.max(1) as i64;
    let lr = get_number(raw_map, "lr", 0.01, 1e-5, 1.0)?;
    let epochs = get_integer(raw_map, "epochs", 200.min(max_epochs), 1, max_epochs)?;
    let batch_size = get_integer(raw_map, "batch_size", 16, 1, 4096)?;
    let seed = get_integer(raw_map, "seed", 42, 0, 2_147_483_647)?;
    let normalize = raw_map.get("normalize").map(truthy).unwrap_or(true);
    let dataset_name = dataset.get("name").and_then(|v| v.as_str()).unwrap_or(&dataset_id).to_string();

    let config = json!({
        "dataset": dataset_id,
        "dataset_name": dataset_name,
        "target": target,
        "features": features,
        "task": task,
        "hidden_layers": hidden_layers,
        "activation": activation,
        "optimizer": optimizer,
        "lr": lr,
        "epochs": epochs,
        "batch_size": batch_size,
        "seed": seed,
        "normalize": normalize,
    });
    Ok((config, dataset))
}

struct EvalSet {
    x: Vec<Vec<f64>>,
    y: Vec<Vec<f64>>,
    y_idx: Option<Vec<usize>>,
    split_name: String,
}

struct PreparedData {
    x_train: Vec<Vec<f64>>,
    y_train: Vec<Vec<f64>>,
    y_train_idx: Option<Vec<usize>>,
    x_val: Vec<Vec<f64>>,
    y_val: Vec<Vec<f64>>,
    y_val_idx: Option<Vec<usize>>,
    eval_test: EvalSet,
    classes: Option<Vec<String>>,
    output_activation: String,
    sizes: Vec<usize>,
    params_count: i64,
    sample_input: Vec<f64>,
    sample_target: Value,
    skipped_rows: usize,
    warnings: Vec<String>,
    split_counts: Value,
    mean: Vec<f64>,
    std: Vec<f64>,
}

#[allow(clippy::type_complexity)]
fn subset(
    x: &[Vec<f64>],
    y: &[Vec<f64>],
    y_idx: &Option<Vec<usize>>,
    indices: &[usize],
) -> (Vec<Vec<f64>>, Vec<Vec<f64>>, Option<Vec<usize>>) {
    let xs: Vec<Vec<f64>> = indices.iter().map(|&i| x[i].clone()).collect();
    let ys: Vec<Vec<f64>> = indices.iter().map(|&i| y[i].clone()).collect();
    let idxs = y_idx.as_ref().map(|idx| indices.iter().map(|&i| idx[i]).collect());
    (xs, ys, idxs)
}

fn sample_target_value(classes: &Option<Vec<String>>, y_idx: &Option<Vec<usize>>, y: &[Vec<f64>]) -> Value {
    match (classes, y_idx) {
        (Some(classes), Some(idx)) => json!(classes[idx[0]]),
        _ => json!(round_to(y[0][0], 6)),
    }
}

/// Encode les données (numériques, normalisation, étiquettes) et calcule les splits.
pub fn prepare_training_data(
    _settings: &Settings,
    _project_id: &str,
    config: &Value,
    dataset: &Value,
) -> Result<PreparedData, AIError> {
    let mut col_index: HashMap<String, usize> = HashMap::new();
    if let Some(columns) = dataset.get("columns").and_then(|v| v.as_array()) {
        for (i, col) in columns.iter().enumerate() {
            if let Some(name) = col.get("name").and_then(|v| v.as_str()) {
                col_index.insert(name.to_string(), i);
            }
        }
    }
    let features: Vec<String> = config["features"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    let target = config["target"].as_str().unwrap_or("").to_string();
    let task = config["task"].as_str().unwrap_or("classification").to_string();
    let normalize = config.get("normalize").map(truthy).unwrap_or(true);
    let hidden_layers: Vec<usize> = config["hidden_layers"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_u64().map(|u| u as usize)).collect())
        .unwrap_or_else(|| vec![8]);
    let rows: Vec<Value> = dataset["rows"].as_array().cloned().unwrap_or_default();

    let mut f_idx: Vec<usize> = Vec::with_capacity(features.len());
    for name in &features {
        let Some(idx) = col_index.get(name) else {
            return Err(AIError::new(format!("Variable d'entrée inconnue : {name}."), 400));
        };
        f_idx.push(*idx);
    }
    let Some(t_idx) = col_index.get(&target).cloned() else {
        return Err(AIError::new("La colonne cible n'existe pas dans ce dataset.", 400));
    };

    let mut warnings: Vec<String> = Vec::new();
    let mut skipped = 0usize;
    let mut raw_x: Vec<Vec<f64>> = Vec::new();
    let mut raw_labels: Vec<String> = Vec::new();
    let mut raw_y: Vec<f64> = Vec::new();
    for row_val in rows.iter() {
        let row: &[Value] = match row_val.as_array() {
            Some(arr) => arr.as_slice(),
            None => &[],
        };
        let mut xv: Vec<f64> = Vec::with_capacity(f_idx.len());
        let mut valid = true;
        for &idx in &f_idx {
            match to_float_safe(row.get(idx)) {
                Some(v) => xv.push(v),
                None => {
                    valid = false;
                    break;
                }
            }
        }
        let target_val = row.get(t_idx);
        if valid {
            if task == "classification" {
                match target_val {
                    None | Some(Value::Null) => valid = false,
                    Some(Value::String(s)) if s.trim().is_empty() => valid = false,
                    Some(value) => raw_labels.push(label_str(value)),
                }
            } else {
                match to_float_safe(target_val) {
                    Some(y) => raw_y.push(y),
                    None => valid = false,
                }
            }
        }
        if valid {
            raw_x.push(xv);
        } else {
            skipped += 1;
        }
    }

    if raw_x.len() < 2 {
        return Err(AIError::new(
            "Pas assez de lignes exploitables (2 minimum). Vérifiez les valeurs manquantes ou non numériques.",
            400,
        ));
    }
    if skipped > 0 {
        warnings.push(format!(
            "{skipped} ligne(s) ignorée(s) : valeurs manquantes ou non numériques pour les colonnes choisies."
        ));
    }

    let mut classes: Option<Vec<String>> = None;
    let mut y_index: Option<Vec<usize>> = None;
    let mut output_activation = "linear".to_string();
    let output_size: usize;
    let y: Vec<Vec<f64>>;
    if task == "classification" {
        let mut unique: Vec<String> = raw_labels.clone();
        unique.sort_by(|a, b| class_cmp(a, b));
        unique.dedup();
        if unique.len() < 2 {
            return Err(AIError::new(
                "La classification exige au moins deux classes dans la colonne cible.",
                400,
            ));
        }
        let mut class_map: HashMap<String, usize> = HashMap::new();
        for (i, label) in unique.iter().enumerate() {
            class_map.insert(label.clone(), i);
        }
        let idxs: Vec<usize> = raw_labels
            .iter()
            .map(|label| class_map.get(label).cloned().unwrap_or(0))
            .collect();
        if unique.len() == 2 {
            y = idxs.iter().map(|&i| vec![i as f64]).collect();
            output_activation = "sigmoid".to_string();
            output_size = 1;
        } else {
            let k = unique.len();
            y = idxs
                .iter()
                .map(|&i| {
                    let mut row = vec![0.0f64; k];
                    row[i] = 1.0;
                    row
                })
                .collect();
            output_activation = "softmax".to_string();
            output_size = k;
        }
        classes = Some(unique);
        y_index = Some(idxs);
    } else {
        y = raw_y.iter().map(|v| vec![*v]).collect();
        output_activation = "linear".to_string();
        output_size = 1;
    }

    let split_cfg = match dataset.get("split") {
        Some(Value::Object(map)) if !map.is_empty() => Value::Object(map.clone()),
        _ => json!({"train": 0.7, "val": 0.15, "test": 0.15, "seed": 42}),
    };
    let split = crate::ai::datasets::compute_split_indices(raw_x.len(), &split_cfg);
    let train_idx = split.get("train").cloned().unwrap_or_default();
    let val_idx = split.get("val").cloned().unwrap_or_default();
    let test_idx = split.get("test").cloned().unwrap_or_default();
    if train_idx.is_empty() {
        return Err(AIError::new(
            "Le jeu d'entraînement est vide. Ajustez les ratios du dataset.",
            400,
        ));
    }
    if val_idx.is_empty() {
        warnings.push("Jeu de validation vide : la validation utilise les données d'entraînement.".to_string());
    }
    if test_idx.is_empty() {
        warnings.push("Jeu de test vide : le test final utilise les données d'entraînement.".to_string());
    }

    let p = features.len();
    let (mean, std): (Vec<f64>, Vec<f64>) = if normalize {
        let mut mean = vec![0.0f64; p];
        let mut std = vec![0.0f64; p];
        let nt = train_idx.len().max(1) as f64;
        for &i in &train_idx {
            for j in 0..p {
                mean[j] += raw_x[i][j];
            }
        }
        for j in 0..p {
            mean[j] /= nt;
        }
        for &i in &train_idx {
            for j in 0..p {
                let d = raw_x[i][j] - mean[j];
                std[j] += d * d;
            }
        }
        for j in 0..p {
            std[j] = (std[j] / nt).sqrt();
            if std[j] < 1e-8 {
                std[j] = 1.0;
            }
        }
        (mean, std)
    } else {
        (vec![0.0f64; p], vec![1.0f64; p])
    };
    let x: Vec<Vec<f64>> = raw_x
        .iter()
        .map(|row| row.iter().enumerate().map(|(j, v)| (v - mean[j]) / std[j]).collect())
        .collect();

    let (x_train, y_train, y_train_idx) = subset(&x, &y, &y_index, &train_idx);
    let (x_val_raw, y_val_raw, y_val_idx_raw) = subset(&x, &y, &y_index, &val_idx);
    let (x_test, y_test, y_test_idx) = subset(&x, &y, &y_index, &test_idx);

    let sample_source: Vec<f64> = if !x_test.is_empty() {
        x_test[0].clone()
    } else if !x_val_raw.is_empty() {
        x_val_raw[0].clone()
    } else {
        x_train[0].clone()
    };
    let sample_target = if !x_test.is_empty() {
        sample_target_value(&classes, &y_test_idx, &y_test)
    } else if !x_val_raw.is_empty() {
        sample_target_value(&classes, &y_val_idx_raw, &y_val_raw)
    } else {
        sample_target_value(&classes, &y_train_idx, &y_train)
    };

    let eval_test = if x_test.is_empty() {
        EvalSet {
            x: x_train.clone(),
            y: y_train.clone(),
            y_idx: y_train_idx.clone(),
            split_name: "train(fallback)".to_string(),
        }
    } else {
        EvalSet {
            x: x_test,
            y: y_test,
            y_idx: y_test_idx,
            split_name: "test".to_string(),
        }
    };
    let (x_val, y_val, y_val_idx) = if x_val_raw.is_empty() {
        (x_train.clone(), y_train.clone(), y_train_idx.clone())
    } else {
        (x_val_raw, y_val_raw, y_val_idx_raw)
    };

    let mut sizes: Vec<usize> = Vec::with_capacity(hidden_layers.len() + 2);
    sizes.push(features.len());
    sizes.extend(hidden_layers.iter().cloned());
    sizes.push(output_size);
    let params_count = nn::parameter_count(&sizes);
    if params_count > nn::MAX_PARAMS {
        return Err(AIError::new(
            format!(
                "Modèle trop grand ({params_count} paramètres ; limite {}). Réduisez les couches cachées.",
                nn::MAX_PARAMS
            ),
            400,
        ));
    }

    Ok(PreparedData {
        x_train,
        y_train,
        y_train_idx,
        x_val,
        y_val,
        y_val_idx,
        eval_test,
        classes,
        output_activation,
        sizes,
        params_count,
        sample_input: sample_source,
        sample_target,
        skipped_rows: skipped,
        warnings,
        split_counts: json!({"train": train_idx.len(), "val": val_idx.len(), "test": test_idx.len()}),
        mean,
        std,
    })
}

// --------------------------------------------------------------------------- état d'un entraînement

struct RunState {
    id: String,
    project_id: String,
    config: Value,
    created_by: Option<String>,
    #[allow(dead_code)]
    user_id: Option<i64>,
    created_at: String,
    status: String,
    epoch: usize,
    total_epochs: usize,
    history: Vec<Value>,
    metrics: Value,
    error: Option<String>,
    started_at: Option<String>,
    finished_at: Option<String>,
    duration_seconds: f64,
    dataset_name: String,
    classes: Option<Vec<String>>,
    sizes: Vec<usize>,
    output_activation: String,
    hidden_activation: String,
    task: String,
    features: Vec<String>,
    skipped_rows: usize,
    warnings: Vec<String>,
    split_counts: Value,
    sample_input: Option<Vec<f64>>,
    sample_target: Value,
    normalization: Value,
    best_val_loss: Option<f64>,
    best_epoch: Option<usize>,
    has_weights: bool,
    params: Option<nn::Params>,
}

impl RunState {
    fn meta(&self, include_history: bool) -> Value {
        let latest = self.history.last().cloned().unwrap_or(Value::Null);
        let mut data = json!({
            "id": self.id,
            "project_id": self.project_id,
            "created_by": self.created_by,
            "created_at": self.created_at,
            "status": self.status,
            "epoch": self.epoch,
            "total_epochs": self.total_epochs,
            "config": self.config,
            "task": self.task,
            "dataset_name": self.dataset_name,
            "sizes": self.sizes,
            "classes": self.classes,
            "hidden_activation": self.hidden_activation,
            "output_activation": self.output_activation,
            "features": self.features,
            "skipped_rows": self.skipped_rows,
            "warnings": self.warnings,
            "split_counts": self.split_counts,
            "metrics": self.metrics,
            "error": self.error,
            "started_at": self.started_at,
            "finished_at": self.finished_at,
            "duration_seconds": round_to(self.duration_seconds, 3),
            "best_val_loss": self.best_val_loss,
            "best_epoch": self.best_epoch,
            "sample_input": self.sample_input,
            "sample_target": self.sample_target,
            "normalization": self.normalization,
            "has_weights": self.has_weights,
            "latest": latest,
        });
        if include_history {
            if let Value::Object(map) = &mut data {
                map.insert("history".into(), Value::Array(self.history.clone()));
            }
        }
        data
    }
}

struct RunEntry {
    id: String,
    inner: Mutex<RunState>,
    /// `true` = l'entraînement peut avancer ; `false` = en pause.
    pause: AtomicBool,
    stop: AtomicBool,
    finished: AtomicBool,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

fn entry_is_active(entry: &RunEntry) -> bool {
    let status = lock(&entry.inner).status.clone();
    ACTIVE_STATUSES.contains(&status.as_str()) || !entry.finished.load(Ordering::SeqCst)
}

enum RunRef {
    Live(Arc<RunEntry>),
    Stored(Value),
}

// --------------------------------------------------------------------------- manager

pub struct TrainingManager {
    runs: Mutex<HashMap<String, Arc<RunEntry>>>,
    events: broadcast::Sender<Value>,
    handle: Mutex<Option<tokio::runtime::Handle>>,
    state: Mutex<Option<SharedState>>,
}

static MANAGER: LazyLock<Arc<TrainingManager>> = LazyLock::new(|| Arc::new(TrainingManager::new()));

/// Gestionnaire global des entraînements.
pub fn manager() -> &'static Arc<TrainingManager> {
    &MANAGER
}

/// Dossier des entraînements d'un projet (`<projet>/results/runs`).
pub fn runs_dir(settings: &Settings, project_id: &str) -> Result<PathBuf, AIError> {
    let directory = project_dir(settings, project_id)?.join("results").join("runs");
    std::fs::create_dir_all(&directory)?;
    Ok(directory)
}

fn meta_path(settings: &Settings, project_id: &str, run_id: &str) -> Result<PathBuf, AIError> {
    Ok(runs_dir(settings, project_id)?.join(format!("{run_id}.json")))
}

fn weights_path(settings: &Settings, project_id: &str, run_id: &str) -> Result<PathBuf, AIError> {
    Ok(runs_dir(settings, project_id)?.join(format!("{run_id}.npz")))
}

fn trim_runs(runs: &mut HashMap<String, Arc<RunEntry>>) {
    if runs.len() <= 40 {
        return;
    }
    let mut finished: Vec<(String, String)> = runs
        .values()
        .filter(|entry| !entry_is_active(entry))
        .map(|entry| {
            let inner = lock(&entry.inner);
            (inner.created_at.clone(), inner.id.clone())
        })
        .collect();
    finished.sort();
    let remove_count = runs.len() - 40;
    for (_, id) in finished.into_iter().take(remove_count) {
        runs.remove(&id);
    }
}

fn metrics_sentence(metrics: &Value, task: &str, stopped: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(epochs) = metrics.get("epochs_completed").and_then(|v| v.as_i64()) {
        parts.push(format!("{epochs} époque(s)"));
    }
    if task == "classification" {
        if let Some(acc) = metrics.get("test_accuracy").and_then(|v| v.as_f64()) {
            parts.push(format!("exactitude test {:.1} %", acc * 100.0));
        }
        if let Some(loss) = metrics.get("val_loss").and_then(|v| v.as_f64()) {
            parts.push(format!("perte validation {:.4}", loss));
        }
    } else {
        if let Some(mse) = metrics.get("test_mse").and_then(|v| v.as_f64()) {
            parts.push(format!("MSE test {:.4}", mse));
        }
        if let Some(r2) = metrics.get("test_r2").and_then(|v| v.as_f64()) {
            parts.push(format!("R² test {:.3}", r2));
        }
    }
    let suffix = if stopped { " (arrêté avant la fin)" } else { "" };
    if parts.is_empty() {
        format!("Entraînement terminé{suffix}")
    } else {
        format!("Résultat : {}{suffix}", parts.join(", "))
    }
}

impl TrainingManager {
    fn new() -> Self {
        let (events, _) = broadcast::channel(512);
        Self {
            runs: Mutex::new(HashMap::new()),
            events,
            handle: Mutex::new(None),
            state: Mutex::new(None),
        }
    }

    /// Abonnement aux événements `ai.training` (tous projets confondus).
    pub fn subscribe(&self) -> broadcast::Receiver<Value> {
        self.events.subscribe()
    }

    pub fn active_count(&self) -> usize {
        let runs = lock(&self.runs);
        runs.values().filter(|entry| entry_is_active(entry)).count()
    }

    pub fn has_running(&self, project_id: &str) -> bool {
        let runs = lock(&self.runs);
        runs.values().any(|entry| {
            let matches = lock(&entry.inner).project_id == project_id;
            matches && entry_is_active(entry)
        })
    }

    /// Résumé des entraînements actifs (pour `/api/ai/resources`).
    pub fn active_runs_summary(&self) -> Vec<Value> {
        let runs = lock(&self.runs);
        let mut items: Vec<Value> = Vec::new();
        for entry in runs.values() {
            let inner = lock(&entry.inner);
            if ACTIVE_STATUSES.contains(&inner.status.as_str()) || !entry.finished.load(Ordering::SeqCst) {
                items.push(json!({
                    "id": inner.id,
                    "project_id": inner.project_id,
                    "status": inner.status,
                    "epoch": inner.epoch,
                    "total_epochs": inner.total_epochs,
                }));
            }
        }
        items
    }

    fn publish_run(&self, entry: &RunEntry, event: &str, extra: Value) {
        let (project_id, run_id) = {
            let inner = lock(&entry.inner);
            (inner.project_id.clone(), inner.id.clone())
        };
        let mut data = Map::new();
        data.insert("project_id".into(), json!(project_id));
        data.insert("run_id".into(), json!(run_id));
        data.insert("event".into(), json!(event));
        if let Value::Object(map) = extra {
            for (key, value) in map {
                data.insert(key, value);
            }
        }
        let payload = json!({"type": "ai.training", "data": Value::Object(data)});
        let _ = self.events.send(payload.clone());
        let state = lock(&self.state).clone();
        if let Some(state) = state {
            state.hub.broadcast(payload);
        }
    }

    fn persist_entry(&self, settings: &Settings, entry: &RunEntry) {
        let (project_id, run_id, meta) = {
            let inner = lock(&entry.inner);
            (inner.project_id.clone(), inner.id.clone(), inner.meta(true))
        };
        if let Ok(path) = meta_path(settings, &project_id, &run_id) {
            let _ = write_json(&path, &meta);
        }
    }

    fn notify(&self, project_id: &str, run_id: &str, severity: &str, title: &str, message: &str) {
        let handle = lock(&self.handle).clone();
        let state = lock(&self.state).clone();
        let (Some(handle), Some(state)) = (handle, state) else {
            return;
        };
        let kind = "ai.training".to_string();
        let severity = severity.to_string();
        let title = title.to_string();
        let message = message.to_string();
        let data = json!({"project_id": project_id, "run_id": run_id});
        handle.spawn(async move {
            let _ = crate::services::notifications::create_notification(
                &state,
                &kind,
                &severity,
                &title,
                &message,
                Some(data),
            )
            .await;
        });
    }

    fn capacity_check(&self, settings: &Settings) -> Result<(), AIError> {
        let own = self.active_count();
        let total = own + runner().active_count();
        if total >= settings.ai_max_concurrent_jobs {
            return Err(AIError::new(
                format!(
                    "Limite de tâches simultanées atteinte ({}). Attendez la fin d'un entraînement ou d'un script, ou arrêtez-le.",
                    settings.ai_max_concurrent_jobs
                ),
                429,
            ));
        }
        Ok(())
    }

    fn get_run(&self, settings: &Settings, project_id: &str, run_id: &str) -> Result<RunRef, AIError> {
        if run_id.is_empty() || run_id.contains('/') || run_id.contains('\\') || run_id.contains("..") {
            return Err(AIError::new("Identifiant d'entraînement invalide.", 400));
        }
        {
            let runs = lock(&self.runs);
            if let Some(entry) = runs.get(run_id) {
                if lock(&entry.inner).project_id == project_id {
                    return Ok(RunRef::Live(Arc::clone(entry)));
                }
            }
        }
        let path = meta_path(settings, project_id, run_id)?;
        match read_json(&path) {
            Some(Value::Object(map)) if map.get("project_id").and_then(|v| v.as_str()) == Some(project_id) => {
                Ok(RunRef::Stored(Value::Object(map)))
            }
            _ => Err(AIError::new("Entraînement introuvable.", 404)),
        }
    }

    pub fn list_runs(&self, settings: &Settings, project_id: &str, limit: usize) -> Result<Vec<Value>, AIError> {
        let dir = runs_dir(settings, project_id)?;
        let mut runs: HashMap<String, Value> = HashMap::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            let mut paths: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
                .collect();
            paths.sort();
            for path in paths {
                if let Some(Value::Object(data)) = read_json(&path) {
                    if let Some(id) = data.get("id").and_then(|v| v.as_str()) {
                        runs.insert(id.to_string(), Value::Object(data));
                    }
                }
            }
        }
        {
            let live = lock(&self.runs);
            for entry in live.values() {
                let inner = lock(&entry.inner);
                if inner.project_id == project_id {
                    runs.insert(inner.id.clone(), inner.meta(true));
                }
            }
        }
        let mut items: Vec<Value> = runs.into_values().collect();
        items.sort_by(|a, b| {
            let ka = a.get("created_at").and_then(|v| v.as_str()).unwrap_or("");
            let kb = b.get("created_at").and_then(|v| v.as_str()).unwrap_or("");
            kb.cmp(ka)
        });
        let limit = limit.clamp(1, 100);
        items.truncate(limit);
        Ok(items)
    }

    pub fn get_run_meta(&self, settings: &Settings, project_id: &str, run_id: &str) -> Result<Value, AIError> {
        match self.get_run(settings, project_id, run_id)? {
            RunRef::Live(entry) => Ok(lock(&entry.inner).meta(true)),
            RunRef::Stored(data) => Ok(data),
        }
    }

    pub async fn start_training(
        self: &Arc<Self>,
        state: &SharedState,
        project_id: &str,
        raw_config: Value,
        created_by: Option<&str>,
        user_id: Option<i64>,
    ) -> Result<Value, AIError> {
        let settings = state.settings.clone();
        {
            *lock(&self.handle) = Some(tokio::runtime::Handle::current());
            *lock(&self.state) = Some(state.clone());
        }
        let (config, dataset) = validate_training_config(&settings, project_id, &raw_config)?;
        let prepared = prepare_training_data(&settings, project_id, &config, &dataset)?;
        self.capacity_check(&settings)?;

        let suffix_full = uuid::Uuid::new_v4().simple().to_string();
        let suffix: String = suffix_full.chars().take(6).collect();
        let run_id = format!("train-{}-{}", compact_ts(), suffix);

        let task = config["task"].as_str().unwrap_or("classification").to_string();
        let hidden_activation = config["activation"].as_str().unwrap_or("relu").to_string();
        let total_epochs = config["epochs"].as_u64().unwrap_or(1) as usize;
        let dataset_name = config["dataset_name"].as_str().unwrap_or("").to_string();
        let features: Vec<String> = config["features"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default();
        let sample_input: Vec<f64> = prepared.sample_input.iter().take(128).map(|v| round_to(*v, 6)).collect();
        let mean: Vec<f64> = prepared.mean.iter().map(|v| round_to(*v, 8)).collect();
        let std: Vec<f64> = prepared.std.iter().map(|v| round_to(*v, 8)).collect();
        let normalize = config.get("normalize").map(truthy).unwrap_or(true);
        let normalization = json!({"enabled": normalize, "mean": mean, "std": std});

        let run = RunState {
            id: run_id.clone(),
            project_id: project_id.to_string(),
            config: config.clone(),
            created_by: created_by.map(|s| s.to_string()),
            user_id,
            created_at: utcnow_iso(),
            status: "pending".to_string(),
            epoch: 0,
            total_epochs,
            history: Vec::new(),
            metrics: json!({}),
            error: None,
            started_at: None,
            finished_at: None,
            duration_seconds: 0.0,
            dataset_name,
            classes: prepared.classes.clone(),
            sizes: prepared.sizes.clone(),
            output_activation: prepared.output_activation.clone(),
            hidden_activation,
            task,
            features,
            skipped_rows: prepared.skipped_rows,
            warnings: prepared.warnings.clone(),
            split_counts: prepared.split_counts.clone(),
            sample_input: Some(sample_input),
            sample_target: prepared.sample_target.clone(),
            normalization,
            best_val_loss: None,
            best_epoch: None,
            has_weights: false,
            params: None,
        };
        let entry = Arc::new(RunEntry {
            id: run_id.clone(),
            inner: Mutex::new(run),
            pause: AtomicBool::new(true),
            stop: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            thread: Mutex::new(None),
        });
        {
            let mut runs = lock(&self.runs);
            runs.insert(run_id.clone(), Arc::clone(&entry));
            trim_runs(&mut runs);
        }
        self.persist_entry(&settings, &entry);
        let initial_meta = lock(&entry.inner).meta(true);
        append_event(
            &settings,
            project_id,
            "training.started",
            &format!(
                "Entraînement démarré ({} · cible « {} »)",
                config["task"].as_str().unwrap_or(""),
                config["target"].as_str().unwrap_or("")
            ),
            None,
            created_by,
            Some(json!({"run_id": run_id, "config": config})),
        );

        let manager = Arc::clone(self);
        let entry_thread = Arc::clone(&entry);
        let settings_thread = (*settings).clone();
        let spawn = std::thread::Builder::new()
            .name(format!("nova-train-{run_id}"))
            .spawn(move || {
                execute_run(&manager, &settings_thread, &entry_thread, prepared);
            });
        if let Ok(handle) = spawn {
            *lock(&entry.thread) = Some(handle);
        }
        self.publish_run(&entry, "status", json!({"status": "pending"}));
        Ok(initial_meta)
    }

    pub fn pause(&self, settings: &Settings, project_id: &str, run_id: &str) -> Result<Value, AIError> {
        let entry = match self.get_run(settings, project_id, run_id)? {
            RunRef::Live(entry) => entry,
            RunRef::Stored(_) => return Err(AIError::new("Cet entraînement n'est plus actif.", 409)),
        };
        let (epoch, meta) = {
            let mut inner = lock(&entry.inner);
            if inner.status != "running" {
                return Err(AIError::new("Seul un entraînement en cours peut être mis en pause.", 409));
            }
            entry.pause.store(false, Ordering::SeqCst);
            inner.status = "paused".to_string();
            (inner.epoch, inner.meta(true))
        };
        self.persist_entry(settings, &entry);
        self.publish_run(&entry, "status", json!({"status": "paused"}));
        append_event(
            settings,
            project_id,
            "training.paused",
            &format!("Entraînement mis en pause à l'époque {epoch}"),
            None,
            None,
            Some(json!({"run_id": entry.id})),
        );
        Ok(meta)
    }

    pub fn resume(&self, settings: &Settings, project_id: &str, run_id: &str) -> Result<Value, AIError> {
        let entry = match self.get_run(settings, project_id, run_id)? {
            RunRef::Live(entry) => entry,
            RunRef::Stored(_) => return Err(AIError::new("Cet entraînement n'est plus actif.", 409)),
        };
        let (epoch, meta) = {
            let mut inner = lock(&entry.inner);
            if inner.status != "paused" {
                return Err(AIError::new("Cet entraînement n'est pas en pause.", 409));
            }
            entry.pause.store(true, Ordering::SeqCst);
            inner.status = "running".to_string();
            (inner.epoch, inner.meta(true))
        };
        self.persist_entry(settings, &entry);
        self.publish_run(&entry, "status", json!({"status": "running"}));
        append_event(
            settings,
            project_id,
            "training.resumed",
            &format!("Entraînement repris à l'époque {epoch}"),
            None,
            None,
            Some(json!({"run_id": entry.id})),
        );
        Ok(meta)
    }

    pub fn stop(&self, settings: &Settings, project_id: &str, run_id: &str) -> Result<Value, AIError> {
        let entry = match self.get_run(settings, project_id, run_id)? {
            RunRef::Live(entry) => entry,
            RunRef::Stored(_) => return Err(AIError::new("Cet entraînement n'est plus actif.", 409)),
        };
        let meta = {
            let mut inner = lock(&entry.inner);
            if !ACTIVE_STATUSES.contains(&inner.status.as_str()) {
                return Err(AIError::new("Cet entraînement est déjà terminé.", 409));
            }
            entry.stop.store(true, Ordering::SeqCst);
            entry.pause.store(true, Ordering::SeqCst);
            if inner.status != "stopping" {
                inner.status = "stopping".to_string();
            }
            inner.meta(true)
        };
        self.publish_run(&entry, "status", json!({"status": "stopping"}));
        Ok(meta)
    }

    fn stop_all(&self, project_id: &str, wait_secs: f64) {
        let mut handles: Vec<std::thread::JoinHandle<()>> = Vec::new();
        {
            let runs = lock(&self.runs);
            for entry in runs.values() {
                let mine = lock(&entry.inner).project_id == project_id;
                if mine && entry_is_active(entry) {
                    entry.stop.store(true, Ordering::SeqCst);
                    entry.pause.store(true, Ordering::SeqCst);
                    if let Some(handle) = lock(&entry.thread).take() {
                        handles.push(handle);
                    }
                }
            }
        }
        for handle in handles {
            let deadline = Instant::now() + Duration::from_secs_f64(wait_secs.max(0.0));
            while !handle.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }

    pub fn shutdown(&self) {
        let mut handles: Vec<std::thread::JoinHandle<()>> = Vec::new();
        {
            let runs = lock(&self.runs);
            for entry in runs.values() {
                entry.stop.store(true, Ordering::SeqCst);
                entry.pause.store(true, Ordering::SeqCst);
                if let Some(handle) = lock(&entry.thread).take() {
                    handles.push(handle);
                }
            }
        }
        for handle in handles {
            let deadline = Instant::now() + Duration::from_secs(4);
            while !handle.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }

    pub async fn reset_training(
        self: &Arc<Self>,
        state: &SharedState,
        project_id: &str,
        raw_config: Option<Value>,
        created_by: Option<&str>,
        user_id: Option<i64>,
    ) -> Result<Value, AIError> {
        let config = match raw_config {
            Some(value) if truthy(&value) => value,
            _ => {
                let runs = self.list_runs(&state.settings, project_id, 1)?;
                let first = runs
                    .first()
                    .ok_or_else(|| AIError::new("Aucun entraînement à réinitialiser.", 404))?;
                first
                    .get("config")
                    .cloned()
                    .filter(|c| c.is_object())
                    .ok_or_else(|| AIError::new("Configuration de l'entraînement introuvable.", 400))?
            }
        };
        self.stop_all(project_id, 5.0);
        for _ in 0..30 {
            if !self.has_running(project_id) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        self.start_training(state, project_id, config, created_by, user_id).await
    }

    pub fn delete_run(
        &self,
        settings: &Settings,
        project_id: &str,
        run_id: &str,
        username: Option<&str>,
    ) -> Result<(), AIError> {
        match self.get_run(settings, project_id, run_id)? {
            RunRef::Live(entry) => {
                if entry_is_active(&entry) {
                    return Err(AIError::new(
                        "Impossible de supprimer un entraînement en cours. Arrêtez-le d'abord.",
                        409,
                    ));
                }
                lock(&self.runs).remove(run_id);
            }
            RunRef::Stored(_) => {}
        }
        let dir = runs_dir(settings, project_id)?;
        for suffix in ["json", "npz"] {
            let path = dir.join(format!("{run_id}.{suffix}"));
            if path.is_file() {
                let _ = std::fs::remove_file(path);
            }
        }
        append_event(
            settings,
            project_id,
            "training.deleted",
            &format!("Entraînement supprimé : {run_id}"),
            None,
            username,
            None,
        );
        Ok(())
    }

    /// Marque au démarrage les entraînements restés actifs comme interrompus.
    pub fn mark_interrupted(&self, settings: &Settings) {
        let projects = list_projects(settings, true);
        for summary in projects {
            let Some(project_id) = summary.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            let Ok(dir) = runs_dir(settings, project_id) else {
                continue;
            };
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                if let Some(Value::Object(mut data)) = read_json(&path) {
                    let is_active = data
                        .get("status")
                        .and_then(|v| v.as_str())
                        .map(|s| ACTIVE_STATUSES.contains(&s))
                        .unwrap_or(false);
                    if is_active {
                        data.insert("status".into(), json!("interrupted"));
                        data.insert(
                            "error".into(),
                            json!("Entraînement interrompu par le redémarrage du service NOVA."),
                        );
                        data.insert("finished_at".into(), json!(utcnow_iso()));
                        let _ = write_json(&path, &Value::Object(data));
                    }
                }
            }
        }
    }

    pub fn network(&self, settings: &Settings, project_id: &str, run_id: &str) -> Result<Value, AIError> {
        let (meta, live_params, live_sample) = match self.get_run(settings, project_id, run_id)? {
            RunRef::Live(entry) => {
                let inner = lock(&entry.inner);
                (inner.meta(false), inner.params.clone(), inner.sample_input.clone())
            }
            RunRef::Stored(data) => (data, None, None),
        };
        let params = match live_params {
            Some(params) => params,
            None => {
                let path = weights_path(settings, project_id, run_id)?;
                nn::load_npz(&path).map_err(|_| {
                    AIError::new(
                        "Aucun poids disponible pour cet entraînement (lancez-le ou terminez-le d'abord).",
                        404,
                    )
                })?
            }
        };
        let sample: Vec<f64> = match live_sample {
            Some(values) if !values.is_empty() => values,
            _ => match meta.get("sample_input").and_then(|v| v.as_array()) {
                Some(values) if !values.is_empty() => values.iter().filter_map(|v| v.as_f64()).collect(),
                _ => return Err(AIError::new("Échantillon indisponible pour la visualisation.", 404)),
            },
        };
        if sample.is_empty() {
            return Err(AIError::new("Échantillon indisponible pour la visualisation.", 404));
        }
        let hidden_activation = meta
            .get("hidden_activation")
            .and_then(|v| v.as_str())
            .unwrap_or("relu")
            .to_string();
        let output_activation = meta
            .get("output_activation")
            .and_then(|v| v.as_str())
            .unwrap_or("linear")
            .to_string();
        let feature_names: Option<Vec<String>> = meta
            .get("features")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect());
        let labels: Option<Vec<String>> = meta.get("classes").and_then(|v| v.as_array()).map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect::<Vec<String>>()
        });
        let snapshot = nn::network_snapshot(
            &params,
            &sample,
            &hidden_activation,
            &output_activation,
            feature_names.as_deref(),
            labels.as_deref(),
            20,
            2400,
        );
        let mut result = Map::new();
        result.insert("run_id".into(), json!(run_id));
        result.insert("epoch".into(), meta.get("epoch").cloned().unwrap_or(json!(0)));
        result.insert(
            "total_epochs".into(),
            meta.get("total_epochs").cloned().unwrap_or(Value::Null),
        );
        result.insert("status".into(), meta.get("status").cloned().unwrap_or(Value::Null));
        result.insert("task".into(), meta.get("task").cloned().unwrap_or(Value::Null));
        result.insert("sizes".into(), meta.get("sizes").cloned().unwrap_or_else(|| json!([])));
        result.insert(
            "target".into(),
            meta.get("sample_target").cloned().unwrap_or(Value::Null),
        );
        result.insert(
            "best_val_loss".into(),
            meta.get("best_val_loss").cloned().unwrap_or(Value::Null),
        );
        result.insert("sample_is_normalized".into(), json!(true));
        if let Value::Object(snapshot_map) = snapshot {
            for (key, value) in snapshot_map {
                result.insert(key, value);
            }
        }
        Ok(Value::Object(result))
    }
}

// --------------------------------------------------------------------------- exécution (thread)

fn execute_run(manager: &Arc<TrainingManager>, settings: &Settings, entry: &Arc<RunEntry>, prepared: PreparedData) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_inner(manager, settings, entry, prepared)));
    match outcome {
        Ok(Ok(())) => {}
        Ok(Err(err)) => fail_run(manager, settings, entry, &err.message),
        Err(_) => fail_run(manager, settings, entry, "Erreur interne de l'entraînement."),
    }
}

fn fail_run(manager: &Arc<TrainingManager>, settings: &Settings, entry: &Arc<RunEntry>, message: &str) {
    let truncated: String = message.chars().take(500).collect();
    let (project_id, created_by, epoch, total_epochs, metrics) = {
        let mut inner = lock(&entry.inner);
        inner.status = "error".to_string();
        inner.error = Some(truncated.clone());
        inner.finished_at = Some(utcnow_iso());
        entry.finished.store(true, Ordering::SeqCst);
        (
            inner.project_id.clone(),
            inner.created_by.clone(),
            inner.epoch,
            inner.total_epochs,
            inner.metrics.clone(),
        )
    };
    manager.persist_entry(settings, entry);
    append_event(
        settings,
        &project_id,
        "training.error",
        "Échec de l'entraînement",
        Some(&truncated),
        created_by.as_deref(),
        Some(json!({"run_id": entry.id})),
    );
    manager.publish_run(
        entry,
        "done",
        json!({
            "status": "error",
            "epoch": epoch,
            "total_epochs": total_epochs,
            "error": truncated,
            "metrics": metrics,
        }),
    );
    manager.notify(&project_id, &entry.id, "critical", "Échec de l'entraînement", &truncated);
}

fn run_inner(
    manager: &Arc<TrainingManager>,
    settings: &Settings,
    entry: &Arc<RunEntry>,
    prepared: PreparedData,
) -> Result<(), AIError> {
    // Laisse le temps à la requête HTTP de démarrage de répondre (statut "pending") et
    // aux contrôles de capacité de voir l'entraînement actif avant qu'il ne se termine.
    std::thread::sleep(Duration::from_millis(60));
    unsafe {
        let _ = libc::nice(settings.ai_nice.max(0) as libc::c_int);
    }
    let (hidden_activation, output_activation, task, epochs, batch_size, seed, optimizer_name, lr, project_id, created_by) = {
        let inner = lock(&entry.inner);
        (
            inner.hidden_activation.clone(),
            inner.output_activation.clone(),
            inner.task.clone(),
            inner.config["epochs"].as_u64().unwrap_or(1).max(1) as usize,
            inner.config["batch_size"].as_u64().unwrap_or(16).max(1) as usize,
            inner.config["seed"].as_u64().unwrap_or(42),
            inner.config["optimizer"].as_str().unwrap_or("adam").to_string(),
            inner.config["lr"].as_f64().unwrap_or(0.01),
            inner.project_id.clone(),
            inner.created_by.clone(),
        )
    };

    let mut params = nn::init_mlp(&prepared.sizes, &hidden_activation, seed)?;
    let mut optimizer = nn::Optimizer::new(&params, &optimizer_name, lr)?;
    {
        let mut inner = lock(&entry.inner);
        inner.params = Some(nn::copy_params(&params));
        inner.started_at = Some(utcnow_iso());
        inner.status = "running".to_string();
    }
    manager.persist_entry(settings, entry);
    manager.publish_run(entry, "status", json!({"status": "running"}));

    let started = Instant::now();
    let persist_every = (epochs / 150).max(1);
    let n = prepared.x_train.len();
    let mut rng = StdRng::seed_from_u64(seed.wrapping_add(1));
    let mut stopped = false;

    for epoch in 1..=epochs {
        if entry.stop.load(Ordering::SeqCst) {
            stopped = true;
            break;
        }
        while !entry.pause.load(Ordering::SeqCst) {
            if entry.stop.load(Ordering::SeqCst) {
                stopped = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        if stopped || entry.stop.load(Ordering::SeqCst) {
            stopped = true;
            break;
        }
        let mut permutation: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            let j = rng.gen_range(0..=i);
            permutation.swap(i, j);
        }
        let mut start = 0usize;
        while start < n {
            if entry.stop.load(Ordering::SeqCst) {
                stopped = true;
                break;
            }
            let end = (start + batch_size).min(n);
            let xb: Vec<Vec<f64>> = permutation[start..end]
                .iter()
                .map(|&idx| prepared.x_train[idx].clone())
                .collect();
            let yb: Vec<Vec<f64>> = permutation[start..end]
                .iter()
                .map(|&idx| prepared.y_train[idx].clone())
                .collect();
            let (activations, pre) = nn::forward(&params, &xb, &hidden_activation, &output_activation);
            let grads = nn::backward(
                &params,
                &activations,
                &pre,
                &yb,
                &task,
                &hidden_activation,
                &output_activation,
            );
            optimizer.step(&mut params, &grads);
            start = end;
        }
        if stopped {
            break;
        }
        let train_metrics = nn::evaluate(
            &params,
            &prepared.x_train,
            &prepared.y_train,
            &task,
            &hidden_activation,
            &output_activation,
            prepared.y_train_idx.as_deref(),
        );
        let val_metrics = nn::evaluate(
            &params,
            &prepared.x_val,
            &prepared.y_val,
            &task,
            &hidden_activation,
            &output_activation,
            prepared.y_val_idx.as_deref(),
        );
        let elapsed = round_to(started.elapsed().as_secs_f64(), 3);
        let entry_history = json!({
            "epoch": epoch,
            "loss": train_metrics.get("loss").cloned().unwrap_or(Value::Null),
            "accuracy": train_metrics.get("accuracy").cloned().unwrap_or(Value::Null),
            "val_loss": val_metrics.get("loss").cloned().unwrap_or(Value::Null),
            "val_accuracy": val_metrics.get("accuracy").cloned().unwrap_or(Value::Null),
            "lr": round_to(optimizer.lr, 8),
            "elapsed": elapsed,
        });
        {
            let mut inner = lock(&entry.inner);
            inner.history.push(entry_history.clone());
            inner.epoch = epoch;
            inner.duration_seconds = elapsed;
            if let Some(val_loss) = val_metrics.get("loss").and_then(|v| v.as_f64()) {
                if inner.best_val_loss.map_or(true, |best| val_loss < best) {
                    inner.best_val_loss = Some(val_loss);
                    inner.best_epoch = Some(epoch);
                }
            }
            inner.params = Some(nn::copy_params(&params));
        }
        if epoch == 1 || epoch % persist_every == 0 || epoch == epochs {
            manager.persist_entry(settings, entry);
        }
        manager.publish_run(
            entry,
            "epoch",
            json!({
                "epoch": epoch,
                "total_epochs": epochs,
                "metrics": entry_history.clone(),
                "status": "running",
            }),
        );
    }

    let duration = round_to(started.elapsed().as_secs_f64(), 3);
    let final_metrics = nn::evaluate(
        &params,
        &prepared.eval_test.x,
        &prepared.eval_test.y,
        &task,
        &hidden_activation,
        &output_activation,
        prepared.eval_test.y_idx.as_deref(),
    );
    let train_final = nn::evaluate(
        &params,
        &prepared.x_train,
        &prepared.y_train,
        &task,
        &hidden_activation,
        &output_activation,
        prepared.y_train_idx.as_deref(),
    );
    let val_final = nn::evaluate(
        &params,
        &prepared.x_val,
        &prepared.y_val,
        &task,
        &hidden_activation,
        &output_activation,
        prepared.y_val_idx.as_deref(),
    );
    let (epoch_done, best_val_loss, best_epoch) = {
        let inner = lock(&entry.inner);
        (inner.epoch, inner.best_val_loss, inner.best_epoch)
    };
    let metrics = json!({
        "params_count": prepared.params_count,
        "epochs_completed": epoch_done,
        "duration_seconds": duration,
        "train_loss": train_final.get("loss").cloned().unwrap_or(Value::Null),
        "train_accuracy": train_final.get("accuracy").cloned().unwrap_or(Value::Null),
        "val_loss": val_final.get("loss").cloned().unwrap_or(Value::Null),
        "val_accuracy": val_final.get("accuracy").cloned().unwrap_or(Value::Null),
        "test_loss": final_metrics.get("loss").cloned().unwrap_or(Value::Null),
        "test_accuracy": final_metrics.get("accuracy").cloned().unwrap_or(Value::Null),
        "test_mse": final_metrics.get("mse").cloned().unwrap_or(Value::Null),
        "test_mae": final_metrics.get("mae").cloned().unwrap_or(Value::Null),
        "test_r2": final_metrics.get("r2").cloned().unwrap_or(Value::Null),
        "eval_test_split": prepared.eval_test.split_name.clone(),
        "best_val_loss": best_val_loss,
        "best_epoch": best_epoch,
        "skipped_rows": prepared.skipped_rows,
        "split_counts": prepared.split_counts.clone(),
    });

    match weights_path(settings, &project_id, &entry.id).and_then(|path| nn::save_npz(&path, &params)) {
        Ok(()) => {
            lock(&entry.inner).has_weights = true;
        }
        Err(err) => {
            lock(&entry.inner)
                .warnings
                .push(format!("Poids non enregistrés : {}", err.message));
        }
    }

    let status = if stopped { "stopped" } else { "completed" };
    {
        let mut inner = lock(&entry.inner);
        inner.metrics = metrics.clone();
        inner.duration_seconds = duration;
        inner.finished_at = Some(utcnow_iso());
        inner.status = status.to_string();
        entry.finished.store(true, Ordering::SeqCst);
    }
    manager.persist_entry(settings, entry);
    let title_action = if stopped { "arrêté" } else { "terminé" };
    let sentence = metrics_sentence(&metrics, &task, stopped);
    append_event(
        settings,
        &project_id,
        if stopped { "training.stopped" } else { "training.completed" },
        &format!("Entraînement {title_action} après {epoch_done} époque(s)"),
        Some(&sentence),
        created_by.as_deref(),
        Some(json!({"run_id": entry.id, "status": status, "metrics": metrics})),
    );
    manager.publish_run(
        entry,
        "done",
        json!({
            "status": status,
            "epoch": epoch_done,
            "total_epochs": epochs,
            "metrics": metrics.clone(),
            "duration_seconds": duration,
        }),
    );
    if stopped {
        manager.notify(
            &project_id,
            &entry.id,
            "warning",
            "Entraînement arrêté",
            &format!("L'entraînement a été arrêté à l'époque {epoch_done}/{epochs}."),
        );
    } else {
        manager.notify(&project_id, &entry.id, "success", "Entraînement terminé", &sentence);
    }
    Ok(())
}
