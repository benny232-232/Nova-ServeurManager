//! Bibliothèque de modèles NOVA AI Studio : enregistrement, import/export, comparaison, évaluation.
use crate::ai::datasets::{compute_split_indices, load_dataset};
use crate::ai::errors::AIError;
use crate::ai::nn;
use crate::ai::paths::{
    atomic_write_bytes, project_dir, read_json, slugify, utcnow_iso, write_json,
};
use crate::ai::projects::append_event;
use crate::ai::training;
use crate::config::Settings;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const MODEL_FORMAT: &str = "nova-ai-model";
const MAX_IMPORT_BYTES: usize = 60 * 1024 * 1024;

static MODEL_ID_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{1,96}$").unwrap());

// --------------------------------------------------------------------------- utilitaires

fn round_to(value: f64, digits: i32) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let factor = 10f64.powi(digits);
    (value * factor).round() / factor
}

/// Formate un nombre comme `f"{value:.{sig}g}"` en Python (6 chiffres significatifs par défaut).
fn format_g(value: f64, sig: usize) -> String {
    if value.is_nan() {
        return "nan".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 {
            "inf".to_string()
        } else {
            "-inf".to_string()
        };
    }
    if value == 0.0 {
        return "0".to_string();
    }
    let sig = sig.max(1);
    let abs = value.abs();
    let exp = abs.log10().floor() as i32;
    if exp < -4 || exp >= sig as i32 {
        let mantissa = value / 10f64.powi(exp);
        let mut s = format!("{:.*}", sig - 1, mantissa);
        if s.contains('.') {
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
        }
        format!("{s}e{:+03}", exp)
    } else {
        let decimals = (sig as i32 - 1 - exp).max(0) as usize;
        let mut s = format!("{:.*}", decimals, value);
        if s.contains('.') {
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
        }
        s
    }
}

fn python_str(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Bool(b) => {
            if *b {
                "True".to_string()
            } else {
                "False".to_string()
            }
        }
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(u) = n.as_u64() {
                u.to_string()
            } else if let Some(f) = n.as_f64() {
                if f.fract() == 0.0 && f.abs() < 1e16 {
                    format!("{}", f as i64)
                } else {
                    format!("{f}")
                }
            } else {
                n.to_string()
            }
        }
        Value::Null => "None".to_string(),
        other => other.to_string(),
    }
}

/// Convertit une valeur JSON en flottant comme `float(val)` en Python (hors booléens).
fn value_to_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                trimmed.parse::<f64>().ok()
            }
        }
        _ => None,
    }
}

fn truncate_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

// --------------------------------------------------------------------------- chemins / métadonnées

fn models_dir(settings: &Settings, project_id: &str) -> Result<PathBuf, AIError> {
    let directory = project_dir(settings, project_id)?.join("models");
    std::fs::create_dir_all(&directory)?;
    Ok(directory)
}

fn model_paths(
    settings: &Settings,
    project_id: &str,
    model_id: &str,
) -> Result<(PathBuf, PathBuf), AIError> {
    if !MODEL_ID_RE.is_match(model_id) {
        return Err(AIError::new("Identifiant de modèle invalide.", 400));
    }
    let base = models_dir(settings, project_id)?;
    Ok((
        base.join(format!("{model_id}.json")),
        base.join(format!("{model_id}.npz")),
    ))
}

fn architecture_label(record: &Value) -> String {
    let arch = record
        .get("architecture")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let sizes = arch
        .get("sizes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let chain = sizes
        .iter()
        .map(python_str)
        .collect::<Vec<String>>()
        .join(" → ");
    let activation = arch
        .get("activation")
        .and_then(|v| v.as_str())
        .unwrap_or("relu");
    let output_activation = arch
        .get("output_activation")
        .and_then(|v| v.as_str())
        .unwrap_or("linear");
    format!("MLP {chain} ({activation} → {output_activation})")
}

fn summarize(record: &Value, weights_path: &Path) -> Value {
    let metrics = record.get("metrics").cloned().unwrap_or_else(|| json!({}));
    let mut summary_metrics = Map::new();
    for key in [
        "test_loss",
        "test_accuracy",
        "val_loss",
        "val_accuracy",
        "test_mse",
        "test_mae",
        "test_r2",
        "epochs_completed",
        "duration_seconds",
    ] {
        if let Some(value) = metrics.get(key) {
            summary_metrics.insert(key.to_string(), value.clone());
        }
    }
    let version_number = record
        .get("version_number")
        .and_then(|v| v.as_i64())
        .unwrap_or(1);
    let size_bytes = if weights_path.is_file() {
        std::fs::metadata(weights_path)
            .map(|m| m.len())
            .unwrap_or(0)
    } else {
        0
    };
    json!({
        "id": record.get("id").cloned().unwrap_or(Value::Null),
        "name": record.get("name").cloned().unwrap_or(Value::Null),
        "version_number": version_number,
        "version": format!("v{version_number}"),
        "created_at": record.get("created_at").cloned().unwrap_or(Value::Null),
        "created_by": record.get("created_by").cloned().unwrap_or(Value::Null),
        "task": record.get("task").cloned().unwrap_or(Value::Null),
        "target": record.get("target").cloned().unwrap_or(Value::Null),
        "architecture": record.get("architecture").cloned().unwrap_or_else(|| json!({})),
        "architecture_label": architecture_label(record),
        "params_count": record.get("params_count").cloned().unwrap_or_else(|| json!(0)),
        "size_bytes": size_bytes,
        "metrics": Value::Object(summary_metrics),
        "notes": record.get("notes").cloned().unwrap_or_else(|| json!("")),
        "source_run_id": record.get("source_run_id").cloned().unwrap_or(Value::Null),
        "features": record.get("features").cloned().unwrap_or_else(|| json!([])),
    })
}

// --------------------------------------------------------------------------- lecture / liste

pub fn list_models(settings: &Settings, project_id: &str) -> Result<Vec<Value>, AIError> {
    let base = models_dir(settings, project_id)?;
    let mut items: Vec<Value> = Vec::new();
    let entries = match std::fs::read_dir(&base) {
        Ok(entries) => entries,
        Err(_) => return Ok(items),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(record) = read_json(&path) else {
            continue;
        };
        if !record.is_object()
            || record.get("format").and_then(|v| v.as_str()) != Some(MODEL_FORMAT)
        {
            continue;
        }
        let fallback_id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let model_id = record
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or(fallback_id);
        let Ok((_, weights_path)) = model_paths(settings, project_id, &model_id) else {
            continue;
        };
        items.push(summarize(&record, &weights_path));
    }
    items.sort_by(|a, b| {
        let ka = a.get("created_at").and_then(|v| v.as_str()).unwrap_or("");
        let kb = b.get("created_at").and_then(|v| v.as_str()).unwrap_or("");
        kb.cmp(ka)
    });
    Ok(items)
}

pub fn load_model_record(
    settings: &Settings,
    project_id: &str,
    model_id: &str,
) -> Result<Value, AIError> {
    let (json_path, _) = model_paths(settings, project_id, model_id)?;
    if !json_path.is_file() {
        return Err(AIError::new("Modèle introuvable.", 404));
    }
    let Some(record) = read_json(&json_path) else {
        return Err(AIError::new("Modèle illisible ou corrompu.", 500));
    };
    if !record.is_object() || record.get("format").and_then(|v| v.as_str()) != Some(MODEL_FORMAT) {
        return Err(AIError::new("Modèle illisible ou corrompu.", 500));
    }
    Ok(record)
}

pub fn get_model(settings: &Settings, project_id: &str, model_id: &str) -> Result<Value, AIError> {
    let record = load_model_record(settings, project_id, model_id)?;
    let (json_path, weights_path) = model_paths(settings, project_id, model_id)?;
    let mut data = record.as_object().cloned().unwrap_or_default();
    if let Value::Object(summary) = summarize(&record, &weights_path) {
        for (key, value) in summary {
            data.insert(key, value);
        }
    }
    let config_name = json_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    let weights_name = weights_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    let weights_present = weights_path.is_file();
    data.insert(
        "files".to_string(),
        json!({ "config": config_name, "weights": weights_name, "weights_present": weights_present }),
    );
    let layer_stats = if weights_present {
        weights_stats(&weights_path)
    } else {
        Vec::new()
    };
    data.insert("layer_stats".to_string(), Value::Array(layer_stats));
    Ok(Value::Object(data))
}

// --------------------------------------------------------------------------- noms / identités

fn clean_model_name(name: &str) -> Result<String, AIError> {
    let clean = name.trim();
    if clean.is_empty() {
        return Err(AIError::new("Le nom du modèle est requis.", 400));
    }
    if clean.chars().count() > 60 {
        return Err(AIError::new(
            "Le nom du modèle ne doit pas dépasser 60 caractères.",
            400,
        ));
    }
    if clean
        .chars()
        .any(|ch| matches!(ch, '/' | '\\' | '\0' | '<' | '>'))
    {
        return Err(AIError::new(
            "Le nom du modèle contient des caractères interdits.",
            400,
        ));
    }
    Ok(clean.to_string())
}

fn next_identity(
    settings: &Settings,
    project_id: &str,
    name: &str,
    version: Option<i64>,
) -> Result<(String, i64, String), AIError> {
    let slug = slugify(name, "modele", 32);
    let base = models_dir(settings, project_id)?;
    let mut existing_versions: Vec<i64> = Vec::new();
    let prefix = format!("{slug}.v");
    if let Ok(entries) = std::fs::read_dir(&base) {
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(file_name) = file_name.to_str() else {
                continue;
            };
            if let Some(rest) = file_name.strip_prefix(&prefix) {
                if let Some(num_text) = rest.strip_suffix(".json") {
                    if !num_text.is_empty() && num_text.chars().all(|c| c.is_ascii_digit()) {
                        if let Ok(num) = num_text.parse::<i64>() {
                            existing_versions.push(num);
                        }
                    }
                }
            }
        }
    }
    let mut next_version = existing_versions
        .iter()
        .copied()
        .max()
        .map(|m| m + 1)
        .unwrap_or(1);
    if let Some(requested) = version {
        if requested > next_version {
            let candidate = format!("{slug}.v{requested}");
            if !base.join(format!("{candidate}.json")).exists() {
                next_version = requested;
            }
        }
    }
    let mut model_id = format!("{slug}.v{next_version}");
    let mut suffix = 2;
    while base.join(format!("{model_id}.json")).exists() {
        model_id = format!("{slug}-{suffix}.v{next_version}");
        suffix += 1;
    }
    Ok((model_id, next_version, slug))
}

fn record_from_run(
    project_id: &str,
    run: &Value,
    name: &str,
    notes: &str,
    created_by: Option<&str>,
) -> Result<Value, AIError> {
    let config = run.get("config").cloned().unwrap_or_else(|| json!({}));
    let sizes_arr: Vec<Value> = run
        .get("sizes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if sizes_arr.len() < 2 {
        return Err(AIError::new(
            "L'entraînement ne contient pas d'architecture exploitable.",
            400,
        ));
    }
    let sizes: Vec<usize> = sizes_arr
        .iter()
        .map(|v| v.as_u64().unwrap_or(0) as usize)
        .collect();
    let norm = run
        .get("normalization")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let now = utcnow_iso();
    let config_get = |key: &str| config.get(key).cloned().unwrap_or(Value::Null);
    let task = run.get("task").cloned().unwrap_or_else(|| {
        config
            .get("task")
            .cloned()
            .unwrap_or_else(|| json!("classification"))
    });
    let target = config.get("target").cloned().unwrap_or(Value::Null);
    let features = run
        .get("features")
        .cloned()
        .unwrap_or_else(|| config.get("features").cloned().unwrap_or_else(|| json!([])));
    let classes = run.get("classes").cloned().unwrap_or(Value::Null);
    let hidden_activation = run.get("hidden_activation").cloned().unwrap_or_else(|| {
        config
            .get("activation")
            .cloned()
            .unwrap_or_else(|| json!("relu"))
    });
    let output_activation = run
        .get("output_activation")
        .cloned()
        .unwrap_or_else(|| json!("linear"));
    let hidden_layers: Vec<Value> = if sizes_arr.len() > 2 {
        sizes_arr[1..sizes_arr.len() - 1].to_vec()
    } else {
        Vec::new()
    };
    let normalize = config
        .get("normalize")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let mean = norm.get("mean").cloned().unwrap_or_else(|| json!([]));
    let std = norm.get("std").cloned().unwrap_or_else(|| json!([]));
    let training = json!({
        "lr": config_get("lr"),
        "epochs": config_get("epochs"),
        "batch_size": config_get("batch_size"),
        "optimizer": config_get("optimizer"),
        "seed": config_get("seed"),
        "hidden_layers": config_get("hidden_layers"),
    });
    Ok(json!({
        "format": MODEL_FORMAT,
        "format_version": 1,
        "id": "",
        "name": name,
        "version_number": 1,
        "slug": "",
        "project_id": project_id,
        "created_at": now,
        "created_by": created_by,
        "notes": truncate_chars(notes.trim(), 500),
        "task": task,
        "target": target,
        "features": features,
        "classes": classes,
        "architecture": {
            "type": "mlp",
            "sizes": sizes_arr,
            "input_size": sizes_arr[0],
            "hidden_layers": hidden_layers,
            "output_size": sizes_arr[sizes_arr.len() - 1],
            "activation": hidden_activation,
            "output_activation": output_activation,
        },
        "normalization": { "enabled": normalize, "mean": mean, "std": std },
        "training": training,
        "metrics": run.get("metrics").cloned().unwrap_or_else(|| json!({})),
        "params_count": nn::parameter_count(&sizes),
        "sample_input": run.get("sample_input").cloned().unwrap_or(Value::Null),
        "sample_target": run.get("sample_target").cloned().unwrap_or(Value::Null),
        "source_run_id": run.get("id").cloned().unwrap_or(Value::Null),
        "weights_file": "",
    }))
}

// --------------------------------------------------------------------------- enregistrement / duplication / suppression

pub fn save_model_from_run(
    settings: &Settings,
    project_id: &str,
    run_id: &str,
    name: Option<&str>,
    notes: &str,
    created_by: Option<&str>,
) -> Result<Value, AIError> {
    let run = training::manager().get_run_meta(settings, project_id, run_id)?;
    let weights_src = training::runs_dir(settings, project_id)?.join(format!("{run_id}.npz"));
    if !weights_src.is_file() {
        return Err(AIError::new(
            "Les poids de cet entraînement ne sont pas encore disponibles (entraînement en cours ou échoué).",
            409,
        ));
    }
    let default_name = format!(
        "{}-{}",
        run.get("dataset_name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("modele"),
        run.get("task").and_then(|v| v.as_str()).unwrap_or("mlp")
    );
    let raw_name = name
        .filter(|n| !n.is_empty())
        .map(|n| n.to_string())
        .unwrap_or(default_name);
    let clean_name = clean_model_name(&raw_name)?;
    let mut record = record_from_run(project_id, &run, &clean_name, notes, created_by)?;
    let (model_id, version_number, slug) = next_identity(settings, project_id, &clean_name, None)?;
    if let Some(obj) = record.as_object_mut() {
        obj.insert("id".to_string(), json!(model_id));
        obj.insert("version_number".to_string(), json!(version_number));
        obj.insert("slug".to_string(), json!(slug));
        obj.insert("weights_file".to_string(), json!(format!("{model_id}.npz")));
    }
    let (json_path, weights_path) = model_paths(settings, project_id, &model_id)?;
    std::fs::copy(&weights_src, &weights_path)?;
    write_json(&json_path, &record)?;
    let params_count = record
        .get("params_count")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    append_event(
        settings,
        project_id,
        "model.saved",
        &format!("Modèle enregistré : {clean_name} v{version_number}"),
        Some(&format!("{params_count} paramètres")),
        created_by,
        Some(json!({ "model_id": model_id, "run_id": run_id })),
    );
    get_model(settings, project_id, &model_id)
}

pub fn duplicate_model(
    settings: &Settings,
    project_id: &str,
    model_id: &str,
    name: Option<&str>,
    created_by: Option<&str>,
) -> Result<Value, AIError> {
    let record = load_model_record(settings, project_id, model_id)?;
    let (_, weights_src) = model_paths(settings, project_id, model_id)?;
    if !weights_src.is_file() {
        return Err(AIError::new(
            "Les poids de ce modèle sont introuvables.",
            404,
        ));
    }
    let default_name = format!(
        "Copie de {}",
        record
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(model_id)
    );
    let raw_name = name
        .filter(|n| !n.is_empty())
        .map(|n| truncate_chars(n, 60))
        .unwrap_or_else(|| truncate_chars(&default_name, 60));
    let clean_name = clean_model_name(&raw_name)?;
    let (new_id, version_number, slug) = next_identity(settings, project_id, &clean_name, None)?;
    let mut new_record = record.as_object().cloned().unwrap_or_default();
    new_record.insert("id".to_string(), json!(new_id));
    new_record.insert("name".to_string(), json!(clean_name));
    new_record.insert("version_number".to_string(), json!(version_number));
    new_record.insert("slug".to_string(), json!(slug));
    new_record.insert("created_at".to_string(), json!(utcnow_iso()));
    new_record.insert("created_by".to_string(), json!(created_by));
    new_record.insert("weights_file".to_string(), json!(format!("{new_id}.npz")));
    new_record.insert("duplicated_from".to_string(), json!(model_id));
    let (json_path, weights_path) = model_paths(settings, project_id, &new_id)?;
    std::fs::copy(&weights_src, &weights_path)?;
    write_json(&json_path, &Value::Object(new_record))?;
    let source_name = record.get("name").cloned().unwrap_or(Value::Null);
    let source_version = record.get("version_number").cloned().unwrap_or(Value::Null);
    let detail = format!(
        "depuis {} v{}",
        python_str(&source_name),
        python_str(&source_version)
    );
    append_event(
        settings,
        project_id,
        "model.duplicated",
        &format!("Modèle dupliqué : {clean_name} v{version_number}"),
        Some(&detail),
        created_by,
        Some(json!({ "model_id": new_id })),
    );
    get_model(settings, project_id, &new_id)
}

pub fn delete_model(
    settings: &Settings,
    project_id: &str,
    model_id: &str,
    created_by: Option<&str>,
) -> Result<(), AIError> {
    let (json_path, weights_path) = model_paths(settings, project_id, model_id)?;
    if !json_path.is_file() {
        return Err(AIError::new("Modèle introuvable.", 404));
    }
    std::fs::remove_file(&json_path)?;
    if weights_path.is_file() {
        std::fs::remove_file(&weights_path)?;
    }
    append_event(
        settings,
        project_id,
        "model.deleted",
        &format!("Modèle supprimé : {model_id}"),
        None,
        created_by,
        None,
    );
    Ok(())
}

// --------------------------------------------------------------------------- export

pub fn export_model(
    settings: &Settings,
    project_id: &str,
    model_id: &str,
) -> Result<(Vec<u8>, String), AIError> {
    let record = load_model_record(settings, project_id, model_id)?;
    let (_, weights_path) = model_paths(settings, project_id, model_id)?;
    if !weights_path.is_file() {
        return Err(AIError::new("Poids du modèle introuvables.", 404));
    }
    let mut exported = record.as_object().cloned().unwrap_or_default();
    exported.insert("weights_file".to_string(), json!("weights.npz"));
    exported.insert("exported_at".to_string(), json!(utcnow_iso()));
    let json_text = serde_json::to_string_pretty(&Value::Object(exported))
        .map_err(|e| AIError::new(format!("Export du modèle impossible : {e}"), 500))?;
    let weights_bytes = std::fs::read(&weights_path)?;
    let zip_err =
        |e: zip::result::ZipError| AIError::new(format!("Export du modèle impossible : {e}"), 500);
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(6));
    writer.start_file("model.json", options).map_err(zip_err)?;
    writer.write_all(json_text.as_bytes())?;
    writer.start_file("weights.npz", options).map_err(zip_err)?;
    writer.write_all(&weights_bytes)?;
    let cursor = writer.finish().map_err(zip_err)?;
    let bytes = cursor.into_inner();
    let slug = record
        .get("slug")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("modele");
    let version_number = record
        .get("version_number")
        .and_then(|v| v.as_i64())
        .unwrap_or(1);
    let filename = format!("{slug}-v{version_number}.novamodel");
    Ok((bytes, filename))
}

// --------------------------------------------------------------------------- validation des poids (.npz)

fn parse_npy_shape(bytes: &[u8]) -> Result<Vec<usize>, String> {
    if bytes.len() < 10 || &bytes[..6] != b"\x93NUMPY" {
        return Err("format .npy invalide".to_string());
    }
    let major = bytes[6];
    let (header_len, header_start) = if major == 1 {
        (u16::from_le_bytes([bytes[8], bytes[9]]) as usize, 10usize)
    } else if major == 2 || major == 3 {
        if bytes.len() < 12 {
            return Err("format .npy invalide".to_string());
        }
        (
            u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize,
            12usize,
        )
    } else {
        return Err("version .npy non prise en charge".to_string());
    };
    let end = header_start
        .checked_add(header_len)
        .ok_or_else(|| "en-tête .npy invalide".to_string())?;
    if bytes.len() < end {
        return Err("en-tête .npy tronqué".to_string());
    }
    let header = std::str::from_utf8(&bytes[header_start..end])
        .map_err(|_| "en-tête .npy invalide".to_string())?;
    let shape_pos = header
        .find("'shape'")
        .or_else(|| header.find("\"shape\""))
        .ok_or_else(|| "en-tête .npy invalide".to_string())?;
    let after = &header[shape_pos..];
    let open = after
        .find('(')
        .ok_or_else(|| "en-tête .npy invalide".to_string())?;
    let close = after[open..]
        .find(')')
        .ok_or_else(|| "en-tête .npy invalide".to_string())?
        + open;
    let inner = &after[open + 1..close];
    let mut shape: Vec<usize> = Vec::new();
    for part in inner.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        shape.push(
            p.parse::<usize>()
                .map_err(|_| "dimensions .npy invalides".to_string())?,
        );
    }
    Ok(shape)
}

fn invalid_npz() -> AIError {
    AIError::new("Fichier de poids invalide : archive .npz illisible.", 400)
}

fn read_npz_entry<R: Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    name: &str,
) -> Result<Vec<u8>, AIError> {
    let mut file = archive.by_name(name).map_err(|_| invalid_npz())?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).map_err(|_| invalid_npz())?;
    Ok(buf)
}

fn read_zip_file<R: Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    name: &str,
) -> Result<Vec<u8>, AIError> {
    let missing = || {
        AIError::new(
            "Archive de modèle invalide : model.json et weights.npz sont requis.",
            400,
        )
    };
    let mut file = archive.by_name(name).map_err(|_| missing())?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).map_err(|_| missing())?;
    Ok(buf)
}

fn validate_weights(record: &Value, weights_bytes: &[u8]) -> Result<(), AIError> {
    let sizes_val = record.get("architecture").and_then(|a| a.get("sizes"));
    let sizes: Vec<usize> = match sizes_val {
        Some(Value::Array(arr)) if arr.len() >= 2 => {
            let mut out: Vec<usize> = Vec::with_capacity(arr.len());
            let mut valid = true;
            for item in arr {
                match item.as_i64() {
                    Some(n) if n > 0 && n <= 100_000 => out.push(n as usize),
                    _ => {
                        valid = false;
                        break;
                    }
                }
            }
            if !valid {
                return Err(AIError::new("Architecture du modèle invalide.", 400));
            }
            out
        }
        _ => return Err(AIError::new("Architecture du modèle invalide.", 400)),
    };
    let mut archive =
        zip::ZipArchive::new(Cursor::new(weights_bytes)).map_err(|_| invalid_npz())?;
    let mut names: HashSet<String> = HashSet::new();
    for i in 0..archive.len() {
        let file = archive.by_index(i).map_err(|_| invalid_npz())?;
        names.insert(file.name().to_string());
    }
    for index in 0..sizes.len() - 1 {
        let w_key = format!("W{index}.npy");
        let b_key = format!("b{index}.npy");
        if !names.contains(&w_key) || !names.contains(&b_key) {
            return Err(AIError::new("Poids du modèle incomplets.", 400));
        }
        let w_bytes = read_npz_entry(&mut archive, &w_key)?;
        let b_bytes = read_npz_entry(&mut archive, &b_key)?;
        let w_shape = parse_npy_shape(&w_bytes)
            .map_err(|msg| AIError::new(format!("Fichier de poids invalide : {msg}"), 400))?;
        let b_shape = parse_npy_shape(&b_bytes)
            .map_err(|msg| AIError::new(format!("Fichier de poids invalide : {msg}"), 400))?;
        let expected_w = vec![sizes[index], sizes[index + 1]];
        let expected_b = vec![sizes[index + 1]];
        if w_shape != expected_w || b_shape != expected_b {
            return Err(AIError::new(
                "Dimensions des poids incompatibles avec l'architecture.",
                400,
            ));
        }
    }
    if names.contains(&format!("W{}.npy", sizes.len() - 1)) {
        return Err(AIError::new(
            "Le fichier de poids contient des couches en trop.",
            400,
        ));
    }
    Ok(())
}

// --------------------------------------------------------------------------- import

pub fn import_model(
    settings: &Settings,
    project_id: &str,
    data: &[u8],
    filename: &str,
    created_by: Option<&str>,
) -> Result<Value, AIError> {
    if data.is_empty() {
        return Err(AIError::new("Fichier vide.", 400));
    }
    if data.len() > MAX_IMPORT_BYTES {
        return Err(AIError::new(
            "Fichier trop volumineux (60 Mio maximum).",
            413,
        ));
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(|_| {
        AIError::new(
            "Format invalide : fichier .novamodel (archive ZIP contenant model.json et weights.npz) attendu.",
            400,
        )
    })?;
    if archive.len() > 20 {
        return Err(AIError::new("Archive de modèle invalide.", 400));
    }
    let mut meta: Vec<(String, u64, bool)> = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let file = archive
            .by_index(i)
            .map_err(|_| AIError::new("Archive de modèle invalide.", 400))?;
        let symlink = file.is_symlink()
            || file
                .unix_mode()
                .map(|mode| (mode & 0o170000) == 0o120000)
                .unwrap_or(false);
        meta.push((file.name().to_string(), file.size(), symlink));
    }
    let mut total: u64 = 0;
    for (name, size, symlink) in &meta {
        if name.starts_with('/') || name.split('/').any(|part| part == "..") || name.contains('\\')
        {
            return Err(AIError::new(
                "Archive de modèle invalide : chemin interdit.",
                400,
            ));
        }
        if *symlink {
            return Err(AIError::new(
                "Archive de modèle invalide : lien symbolique.",
                400,
            ));
        }
        total = total.saturating_add(*size);
        if total > MAX_IMPORT_BYTES as u64 {
            return Err(AIError::new("Archive de modèle trop volumineuse.", 413));
        }
    }
    let model_bytes = read_zip_file(&mut archive, "model.json")?;
    let weights_bytes = read_zip_file(&mut archive, "weights.npz")?;
    drop(archive);
    let record: Value = serde_json::from_slice(&model_bytes).map_err(|_| {
        AIError::new(
            "Archive de modèle invalide : model.json et weights.npz sont requis.",
            400,
        )
    })?;
    if !record.is_object() || record.get("format").and_then(|v| v.as_str()) != Some(MODEL_FORMAT) {
        return Err(AIError::new(
            "Ce fichier n'est pas un modèle NOVA AI Studio.",
            400,
        ));
    }
    let arch = record
        .get("architecture")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let arch_type = arch.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let arch_activation = arch
        .get("activation")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let arch_output = arch
        .get("output_activation")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if arch_type != "mlp"
        || !nn::HIDDEN_ACTIVATIONS.contains(&arch_activation)
        || !nn::OUTPUT_ACTIVATIONS.contains(&arch_output)
    {
        return Err(AIError::new(
            "Architecture du modèle non prise en charge.",
            400,
        ));
    }
    let task = record.get("task").and_then(|v| v.as_str()).unwrap_or("");
    if !nn::TASKS.contains(&task) {
        return Err(AIError::new("Tâche du modèle invalide.", 400));
    }
    validate_weights(&record, &weights_bytes)?;
    let path_obj = Path::new(filename);
    let file_stem = path_obj
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let raw_name = record
        .get("name")
        .map(python_str)
        .filter(|s| !s.is_empty() && s != "None")
        .or_else(|| {
            if file_stem.is_empty() {
                None
            } else {
                Some(file_stem)
            }
        })
        .unwrap_or_else(|| "Modèle importé".to_string());
    let clean_name = clean_model_name(&truncate_chars(&raw_name, 60))?;
    let imported_version = record
        .get("version_number")
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
        })
        .unwrap_or(1);
    let requested_version = if imported_version > 0 {
        Some(imported_version)
    } else {
        None
    };
    let (model_id, version_number, slug) =
        next_identity(settings, project_id, &clean_name, requested_version)?;
    let sizes: Vec<usize> = arch
        .get("sizes")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|v| v.as_u64().unwrap_or(0) as usize)
                .collect()
        })
        .unwrap_or_default();
    let imported_from = truncate_chars(
        &path_obj
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default(),
        120,
    );
    let mut new_record = record.as_object().cloned().unwrap_or_default();
    new_record.insert("id".to_string(), json!(model_id));
    new_record.insert("name".to_string(), json!(clean_name));
    new_record.insert("version_number".to_string(), json!(version_number));
    new_record.insert("slug".to_string(), json!(slug));
    new_record.insert("project_id".to_string(), json!(project_id));
    new_record.insert("created_at".to_string(), json!(utcnow_iso()));
    new_record.insert("created_by".to_string(), json!(created_by));
    new_record.insert("weights_file".to_string(), json!(format!("{model_id}.npz")));
    new_record.insert(
        "params_count".to_string(),
        json!(nn::parameter_count(&sizes)),
    );
    new_record.insert("imported_from".to_string(), json!(imported_from));
    new_record.remove("exported_at");
    let (json_path, weights_path) = model_paths(settings, project_id, &model_id)?;
    atomic_write_bytes(&weights_path, &weights_bytes)?;
    write_json(&json_path, &Value::Object(new_record))?;
    append_event(
        settings,
        project_id,
        "model.imported",
        &format!("Modèle importé : {clean_name} v{version_number}"),
        Some(&imported_from),
        created_by,
        Some(json!({ "model_id": model_id })),
    );
    get_model(settings, project_id, &model_id)
}

// --------------------------------------------------------------------------- statistiques / comparaison

fn weights_stats(weights_path: &Path) -> Vec<Value> {
    let Ok(params) = nn::load_npz(weights_path) else {
        return Vec::new();
    };
    let mut stats: Vec<Value> = Vec::new();
    for (index, layer) in params.iter().enumerate() {
        let fan_in = layer.w.len();
        let fan_out = layer.b.len();
        let mut count: usize = 0;
        let mut sum = 0.0f64;
        let mut min_v = f64::INFINITY;
        let mut max_v = f64::NEG_INFINITY;
        for row in &layer.w {
            for &value in row {
                count += 1;
                sum += value;
                if value < min_v {
                    min_v = value;
                }
                if value > max_v {
                    max_v = value;
                }
            }
        }
        if count == 0 {
            continue;
        }
        let mean = sum / count as f64;
        let mut sq = 0.0f64;
        let mut sumsq = 0.0f64;
        for row in &layer.w {
            for &value in row {
                let diff = value - mean;
                sq += diff * diff;
                sumsq += value * value;
            }
        }
        let std_pop = (sq / count as f64).sqrt();
        let l2 = sumsq.sqrt();
        let bias_count = layer.b.len();
        let bias_mean = if bias_count > 0 {
            layer.b.iter().sum::<f64>() / bias_count as f64
        } else {
            0.0
        };
        let bias_max_abs = layer.b.iter().fold(0.0f64, |acc, &v| acc.max(v.abs()));
        stats.push(json!({
            "layer": index + 1,
            "shape": [fan_in, fan_out],
            "weight_min": round_to(min_v, 5),
            "weight_max": round_to(max_v, 5),
            "weight_mean": round_to(mean, 5),
            "weight_std": round_to(std_pop, 5),
            "weight_l2": round_to(l2, 5),
            "bias_mean": round_to(bias_mean, 5),
            "bias_max_abs": round_to(bias_max_abs, 5),
        }));
    }
    stats
}

pub fn compare_models(
    settings: &Settings,
    project_id: &str,
    ids: &[String],
) -> Result<Value, AIError> {
    if ids.len() < 2 || ids.len() > 4 {
        return Err(AIError::new("Sélectionnez 2 à 4 modèles à comparer.", 400));
    }
    let mut seen: HashSet<&str> = HashSet::new();
    let mut unique_ids: Vec<&str> = Vec::new();
    for id in ids {
        if seen.insert(id.as_str()) {
            unique_ids.push(id.as_str());
        }
    }
    if unique_ids.len() < 2 {
        return Err(AIError::new(
            "Sélectionnez au moins deux modèles différents.",
            400,
        ));
    }
    let mut models: Vec<Value> = Vec::new();
    for id in &unique_ids {
        let mut detail = get_model(settings, project_id, id)?;
        let (_, weights_path) = model_paths(settings, project_id, id)?;
        let stats = weights_stats(&weights_path);
        if let Some(obj) = detail.as_object_mut() {
            obj.insert("layer_stats".to_string(), Value::Array(stats));
        }
        models.push(detail);
    }
    let rank_key = |model: &Value| -> (i32, f64) {
        let metrics = model.get("metrics").cloned().unwrap_or_else(|| json!({}));
        let task = model.get("task").and_then(|v| v.as_str()).unwrap_or("");
        let value = if task == "classification" {
            metrics.get("test_accuracy").and_then(|v| v.as_f64())
        } else {
            let r2 = metrics.get("test_r2").and_then(|v| v.as_f64());
            if r2.is_some() {
                r2
            } else {
                metrics
                    .get("test_mse")
                    .and_then(|v| v.as_f64())
                    .map(|mse| -mse)
            }
        };
        match value {
            Some(v) if v.is_finite() => (0, -v),
            _ => (1, 0.0),
        }
    };
    let mut ranked: Vec<(i32, f64, Value)> = models
        .iter()
        .map(|model| {
            let (a, b) = rank_key(model);
            (a, b, model.clone())
        })
        .collect();
    ranked.sort_by(|x, y| {
        x.0.cmp(&y.0)
            .then(x.1.partial_cmp(&y.1).unwrap_or(std::cmp::Ordering::Equal))
    });
    let best_id = ranked
        .first()
        .and_then(|(_, _, model)| model.get("id").cloned())
        .unwrap_or(Value::Null);
    Ok(json!({ "models": models, "best_id": best_id }))
}

// --------------------------------------------------------------------------- évaluation

fn confidence_from_output(output: &[f64], task: &str, output_activation: &str) -> Option<f64> {
    if task != "classification" {
        return None;
    }
    if output_activation == "softmax" {
        let mut best: Option<f64> = None;
        for &value in output {
            best = Some(match best {
                Some(current) if current >= value => current,
                _ => value,
            });
        }
        return best;
    }
    let prob = output.first().copied().unwrap_or(0.0);
    Some(prob.max(1.0 - prob))
}

fn prediction_label(
    output: &[f64],
    task: &str,
    output_activation: &str,
    classes: Option<&[String]>,
) -> String {
    if task == "regression" {
        return format_g(output.first().copied().unwrap_or(0.0), 6);
    }
    if output_activation == "softmax" {
        if let Some(classes) = classes {
            if !classes.is_empty() {
                let mut best_index = 0usize;
                let mut best_value = f64::NEG_INFINITY;
                for (i, &value) in output.iter().enumerate() {
                    if value > best_value {
                        best_value = value;
                        best_index = i;
                    }
                }
                if let Some(label) = classes.get(best_index) {
                    return label.clone();
                }
            }
        }
    }
    let prob = output.first().copied().unwrap_or(0.0);
    if let Some(classes) = classes {
        if classes.len() >= 2 {
            return if prob >= 0.5 {
                classes[1].clone()
            } else {
                classes[0].clone()
            };
        }
    }
    if prob >= 0.5 {
        "1".to_string()
    } else {
        "0".to_string()
    }
}

fn normalization_vector(
    norm: &Value,
    key: &str,
    default: f64,
    len: usize,
) -> Result<Vec<f64>, AIError> {
    let incomplete = || AIError::new("Statistiques de normalisation du modèle incomplètes.", 400);
    let raw = norm
        .get(key)
        .and_then(|v| v.as_array())
        .filter(|arr| !arr.is_empty());
    let mut values: Vec<f64> = match raw {
        None => vec![default; len],
        Some(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                match item.as_f64() {
                    Some(v) => out.push(v),
                    None => return Err(incomplete()),
                }
            }
            out
        }
    };
    if values.len() < len {
        return Err(incomplete());
    }
    values.truncate(len);
    Ok(values)
}

pub fn evaluate_model(
    settings: &Settings,
    project_id: &str,
    model_id: &str,
    dataset_id: &str,
    split: &str,
) -> Result<Value, AIError> {
    let record = load_model_record(settings, project_id, model_id)?;
    let (_, weights_path) = model_paths(settings, project_id, model_id)?;
    if !weights_path.is_file() {
        return Err(AIError::new("Poids du modèle introuvables.", 404));
    }
    let params = nn::load_npz(&weights_path).map_err(|err| {
        if err.status == 404 {
            err
        } else {
            AIError::new("Poids du modèle illisibles.", 500)
        }
    })?;
    let dataset = load_dataset(settings, project_id, dataset_id)?;
    let arch = record
        .get("architecture")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let features: Vec<String> = record
        .get("features")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().map(python_str).collect())
        .unwrap_or_default();
    let target: Option<String> = record
        .get("target")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let mut normalized_cols: HashMap<String, usize> = HashMap::new();
    if let Some(columns) = dataset.get("columns").and_then(|v| v.as_array()) {
        for (i, column) in columns.iter().enumerate() {
            if let Some(name) = column.get("name").and_then(|v| v.as_str()) {
                normalized_cols.insert(name.to_string(), i);
            }
        }
    }
    let missing: Vec<&str> = features
        .iter()
        .filter(|feature| !normalized_cols.contains_key(feature.as_str()))
        .map(|s| s.as_str())
        .collect();
    if !missing.is_empty() {
        return Err(AIError::new(
            format!(
                "Le dataset ne contient pas les variables d'entrée du modèle : {}.",
                missing.join(", ")
            ),
            400,
        ));
    }
    let task = record
        .get("task")
        .and_then(|v| v.as_str())
        .unwrap_or("classification")
        .to_string();
    let classes: Option<Vec<String>> = record
        .get("classes")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().map(python_str).collect());
    let norm = record
        .get("normalization")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let mean = normalization_vector(&norm, "mean", 0.0, features.len())?;
    let mut std = normalization_vector(&norm, "std", 1.0, features.len())?;
    for value in std.iter_mut() {
        if *value < 1e-8 {
            *value = 1.0;
        }
    }
    let target_idx: Option<usize> = target
        .as_ref()
        .and_then(|t| normalized_cols.get(t).copied());
    let rows: Vec<Value> = dataset
        .get("rows")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let indices: Vec<usize> = if split == "train" || split == "val" || split == "test" {
        let split_cfg = match dataset.get("split") {
            Some(v) if v.is_object() => v.clone(),
            _ => json!({ "train": 0.7, "val": 0.15, "test": 0.15, "seed": 42 }),
        };
        let computed = compute_split_indices(rows.len(), &split_cfg);
        computed.get(split).cloned().unwrap_or_default()
    } else {
        (0..rows.len()).collect()
    };
    if indices.is_empty() {
        return Err(AIError::new(
            "Aucune ligne dans la partie sélectionnée du dataset.",
            400,
        ));
    }
    let f_idx: Vec<usize> = features
        .iter()
        .map(|f| normalized_cols[f.as_str()])
        .collect();
    let mut usable_indices: Vec<usize> = Vec::new();
    let mut x_rows: Vec<Vec<f64>> = Vec::new();
    let mut expected_raw: Vec<Value> = Vec::new();
    for &idx in &indices {
        let Some(row) = rows.get(idx).and_then(|v| v.as_array()) else {
            continue;
        };
        let mut values: Vec<f64> = Vec::with_capacity(f_idx.len());
        let mut ok = true;
        for &ci in &f_idx {
            let Some(val) = row.get(ci) else {
                ok = false;
                break;
            };
            if val.is_null() || val.is_boolean() {
                ok = false;
                break;
            }
            let Some(num) = value_to_f64(val) else {
                ok = false;
                break;
            };
            if !num.is_finite() {
                ok = false;
                break;
            }
            values.push(num);
        }
        if !ok {
            continue;
        }
        usable_indices.push(idx);
        x_rows.push(values);
        let expected = target_idx
            .and_then(|ti| row.get(ti).cloned())
            .unwrap_or(Value::Null);
        expected_raw.push(expected);
    }
    if x_rows.is_empty() {
        return Err(AIError::new(
            "Aucune ligne exploitable dans ce dataset pour les variables d'entrée du modèle.",
            400,
        ));
    }
    let mut x_norm: Vec<Vec<f64>> = Vec::with_capacity(x_rows.len());
    for row in &x_rows {
        let mut normalized = Vec::with_capacity(row.len());
        for (j, value) in row.iter().enumerate() {
            normalized.push((value - mean[j]) / std[j]);
        }
        x_norm.push(normalized);
    }
    let hidden_activation = arch
        .get("activation")
        .and_then(|v| v.as_str())
        .unwrap_or("relu")
        .to_string();
    let output_activation = arch
        .get("output_activation")
        .and_then(|v| v.as_str())
        .unwrap_or("linear")
        .to_string();
    let (activations, _) = nn::forward(&params, &x_norm, &hidden_activation, &output_activation);
    let outputs: Vec<Vec<f64>> = activations.last().cloned().unwrap_or_default();
    let output_size = arch
        .get("output_size")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize)
        .or_else(|| {
            arch.get("sizes")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.last())
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
        })
        .unwrap_or(0);
    let mut predictions: Vec<String> = Vec::with_capacity(x_rows.len());
    let mut confidences: Vec<Option<f64>> = Vec::with_capacity(x_rows.len());
    let mut expected_labels: Vec<Option<String>> = Vec::with_capacity(x_rows.len());
    for i in 0..x_rows.len() {
        let out = outputs.get(i).map(|row| row.as_slice()).unwrap_or(&[]);
        predictions.push(prediction_label(
            out,
            &task,
            &output_activation,
            classes.as_deref(),
        ));
        confidences.push(confidence_from_output(out, &task, &output_activation));
        let exp = &expected_raw[i];
        let label: Option<String> =
            if exp.is_null() || exp.as_str().map(|s| s.trim().is_empty()).unwrap_or(false) {
                None
            } else if task == "classification" {
                match exp {
                    Value::Number(n) => match n.as_f64() {
                        Some(f) if f.fract() == 0.0 && f.abs() < 9.0e15 => {
                            Some(format!("{}", f as i64))
                        }
                        _ => Some(python_str(exp)),
                    },
                    _ => Some(python_str(exp)),
                }
            } else {
                value_to_f64(exp).map(|v| format_g(v, 6))
            };
        expected_labels.push(label);
    }
    let mut metrics = Map::new();
    metrics.insert("rows_evaluated".to_string(), json!(x_rows.len()));
    metrics.insert("split".to_string(), json!(split));
    let mut can_score = target_idx.is_some() && expected_labels.iter().all(|e| e.is_some());
    if can_score && task == "classification" {
        let correct = predictions
            .iter()
            .zip(expected_labels.iter())
            .filter(|(prediction, expected)| expected.as_deref() == Some(prediction.as_str()))
            .count();
        metrics.insert(
            "accuracy".to_string(),
            json!(round_to(correct as f64 / predictions.len() as f64, 6)),
        );
        if output_activation == "softmax" {
            if let Some(classes) = classes.as_ref() {
                if classes.len() == output_size {
                    let mut label_to_index: HashMap<&str, usize> = HashMap::new();
                    for (i, label) in classes.iter().enumerate() {
                        label_to_index.insert(label.as_str(), i);
                    }
                    let mut valid: Vec<(usize, usize)> = Vec::new();
                    for (i, expected) in expected_labels.iter().enumerate() {
                        if let Some(label) = expected.as_deref() {
                            if let Some(&class_index) = label_to_index.get(label) {
                                valid.push((i, class_index));
                            }
                        }
                    }
                    if !valid.is_empty() {
                        let mut targets: Vec<Vec<f64>> =
                            vec![vec![0.0; classes.len()]; x_rows.len()];
                        for (i, class_index) in valid {
                            targets[i][class_index] = 1.0;
                        }
                        let loss = nn::compute_loss(
                            &outputs,
                            &targets,
                            "classification",
                            &output_activation,
                        );
                        metrics.insert("loss".to_string(), json!(round_to(loss, 6)));
                    }
                }
            }
        } else if output_activation == "sigmoid" {
            if let Some(classes) = classes.as_ref() {
                if classes.len() == 2 {
                    let mut label_to_bin: HashMap<&str, f64> = HashMap::new();
                    label_to_bin.insert(classes[0].as_str(), 0.0);
                    label_to_bin.insert(classes[1].as_str(), 1.0);
                    let valid: Vec<f64> = expected_labels
                        .iter()
                        .filter_map(|expected| {
                            expected
                                .as_deref()
                                .and_then(|label| label_to_bin.get(label).copied())
                        })
                        .collect();
                    if valid.len() == predictions.len() {
                        let targets: Vec<Vec<f64>> = valid.into_iter().map(|v| vec![v]).collect();
                        let loss = nn::compute_loss(
                            &outputs,
                            &targets,
                            "classification",
                            &output_activation,
                        );
                        metrics.insert("loss".to_string(), json!(round_to(loss, 6)));
                    }
                }
            }
        }
    } else if can_score && task == "regression" {
        let parsed: Option<Vec<f64>> = expected_labels
            .iter()
            .map(|expected| {
                expected
                    .as_deref()
                    .and_then(|text| text.trim().parse::<f64>().ok())
            })
            .collect();
        match parsed {
            Some(expected_values) => {
                let n = x_rows.len();
                let mut sq_sum = 0.0f64;
                let mut abs_sum = 0.0f64;
                for i in 0..n {
                    let out = outputs
                        .get(i)
                        .and_then(|row| row.first())
                        .copied()
                        .unwrap_or(0.0);
                    let diff = out - expected_values[i];
                    sq_sum += diff * diff;
                    abs_sum += diff.abs();
                }
                let mse = sq_sum / n as f64;
                let mae = abs_sum / n as f64;
                let mean_exp = expected_values.iter().sum::<f64>() / n as f64;
                let denom: f64 = expected_values
                    .iter()
                    .map(|v| (v - mean_exp) * (v - mean_exp))
                    .sum();
                metrics.insert("mse".to_string(), json!(round_to(mse, 6)));
                metrics.insert("mae".to_string(), json!(round_to(mae, 6)));
                if denom > 1e-12 {
                    metrics.insert("r2".to_string(), json!(round_to(1.0 - sq_sum / denom, 6)));
                } else {
                    metrics.insert("r2".to_string(), Value::Null);
                }
            }
            None => {
                can_score = false;
            }
        }
    }
    let mut preview: Vec<Value> = Vec::new();
    let preview_len = x_rows.len().min(25);
    for i in 0..preview_len {
        let mut inputs = Map::new();
        for j in 0..features.len() {
            inputs.insert(features[j].clone(), json!(x_rows[i][j]));
        }
        let expected_value = match &expected_labels[i] {
            Some(expected) => json!(expected),
            None => Value::Null,
        };
        let correct = if task == "classification" {
            match &expected_labels[i] {
                Some(expected) => json!(predictions[i] == *expected),
                None => Value::Null,
            }
        } else {
            Value::Null
        };
        let confidence = match confidences[i] {
            Some(value) => json!(round_to(value, 6)),
            None => Value::Null,
        };
        preview.push(json!({
            "index": usable_indices[i],
            "inputs": Value::Object(inputs),
            "prediction": predictions[i],
            "confidence": confidence,
            "expected": expected_value,
            "correct": correct,
        }));
    }
    let note = if can_score {
        Value::Null
    } else {
        json!("La colonne cible du dataset est absente ou ne correspond pas aux classes du modèle : seules les prédictions sont affichées.")
    };
    Ok(json!({
        "model_id": model_id,
        "model_name": record.get("name").cloned().unwrap_or(Value::Null),
        "dataset_id": dataset_id,
        "dataset_name": dataset.get("name").cloned().unwrap_or(Value::Null),
        "task": task,
        "split": split,
        "rows_total": indices.len(),
        "rows_skipped": indices.len() - x_rows.len(),
        "can_score": can_score,
        "metrics": Value::Object(metrics),
        "preview": preview,
        "note": note,
    }))
}

pub fn model_network(
    settings: &Settings,
    project_id: &str,
    model_id: &str,
) -> Result<Value, AIError> {
    let record = load_model_record(settings, project_id, model_id)?;
    let (_, weights_path) = model_paths(settings, project_id, model_id)?;
    let params = nn::load_npz(&weights_path).map_err(|err| {
        if err.status == 404 {
            AIError::new("Poids du modèle introuvables.", 404)
        } else {
            err
        }
    })?;
    let arch = record
        .get("architecture")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let input_size = arch.get("input_size").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
    let mut sample: Vec<f64> = Vec::new();
    if let Some(arr) = record.get("sample_input").and_then(|v| v.as_array()) {
        if arr.len() == input_size {
            for item in arr {
                match item.as_f64() {
                    Some(value) => sample.push(value),
                    None => {
                        sample.clear();
                        break;
                    }
                }
            }
        }
    }
    if sample.len() != input_size {
        sample = vec![0.0; input_size];
    }
    let hidden_activation = arch
        .get("activation")
        .and_then(|v| v.as_str())
        .unwrap_or("relu");
    let output_activation = arch
        .get("output_activation")
        .and_then(|v| v.as_str())
        .unwrap_or("linear");
    let features: Vec<String> = record
        .get("features")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().map(python_str).collect())
        .unwrap_or_default();
    let feature_names: Option<&[String]> = if features.is_empty() {
        None
    } else {
        Some(features.as_slice())
    };
    let labels: Option<Vec<String>> = record
        .get("classes")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().map(python_str).collect());
    let snapshot = nn::network_snapshot(
        &params,
        &sample,
        hidden_activation,
        output_activation,
        feature_names,
        labels.as_deref(),
        20,
        2400,
    );
    let epoch = record
        .get("metrics")
        .and_then(|m| m.get("epochs_completed"))
        .cloned()
        .unwrap_or(Value::Null);
    let mut result = Map::new();
    result.insert("model_id".to_string(), json!(model_id));
    result.insert("epoch".to_string(), epoch);
    result.insert("status".to_string(), json!("model"));
    result.insert(
        "task".to_string(),
        record.get("task").cloned().unwrap_or(Value::Null),
    );
    result.insert(
        "sizes".to_string(),
        arch.get("sizes").cloned().unwrap_or_else(|| json!([])),
    );
    result.insert(
        "target".to_string(),
        record.get("sample_target").cloned().unwrap_or(Value::Null),
    );
    result.insert("sample_is_normalized".to_string(), json!(true));
    if let Value::Object(snap) = snapshot {
        for (key, value) in snap {
            result.insert(key, value);
        }
    }
    Ok(Value::Object(result))
}
