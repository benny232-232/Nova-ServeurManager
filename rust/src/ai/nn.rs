//! Moteur de réseaux de neurones en Rust pur pour NOVA AI Studio.
//!
//! Équivalent de `backend/app/ai/nn.py` : perceptron multicouche, propagation avant,
//! rétropropagation, SGD/Adam, pertes (MSE, BCE, entropie croisée), exactitude,
//! sérialisation `.npz` compatible NumPy et instantané pour la visualisation.
use crate::ai::errors::AIError;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde_json::{json, Value};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

pub const HIDDEN_ACTIVATIONS: [&str; 3] = ["relu", "tanh", "sigmoid"];
pub const OUTPUT_ACTIVATIONS: [&str; 3] = ["linear", "sigmoid", "softmax"];
pub const OPTIMIZERS: [&str; 2] = ["adam", "sgd"];
pub const TASKS: [&str; 2] = ["classification", "regression"];
pub const MAX_PARAMS: i64 = 500_000;
pub const EPS: f64 = 1e-12;

/// Une couche dense : `w[fan_in][fan_out]` et `b[fan_out]`.
#[derive(Clone, Debug)]
pub struct Layer {
    pub w: Vec<Vec<f64>>,
    pub b: Vec<f64>,
}

pub type Params = Vec<Layer>;

fn invalid_weights() -> AIError {
    AIError::new("Fichier de poids vide ou invalide.", 500)
}

fn round_to(value: f64, digits: i32) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let factor = 10f64.powi(digits);
    (value * factor).round() / factor
}

fn argmax(values: &[f64]) -> usize {
    let mut best = 0usize;
    let mut best_val = f64::NEG_INFINITY;
    for (i, v) in values.iter().enumerate() {
        if *v > best_val {
            best_val = *v;
            best = i;
        }
    }
    best
}

// --------------------------------------------------------------------------- activations

fn sigmoid_scalar(z: f64) -> f64 {
    if z >= 0.0 {
        1.0 / (1.0 + (-z).exp())
    } else {
        let e = z.exp();
        e / (1.0 + e)
    }
}

fn apply_activation(name: &str, z: &[f64]) -> Vec<f64> {
    match name {
        "relu" => z.iter().map(|v| v.max(0.0)).collect(),
        "tanh" => z.iter().map(|v| v.tanh()).collect(),
        "sigmoid" => z.iter().map(|v| sigmoid_scalar(*v)).collect(),
        _ => z.to_vec(),
    }
}

fn softmax_vec(z: &[f64]) -> Vec<f64> {
    let max = z.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let exps: Vec<f64> = z.iter().map(|v| (v - max).exp()).collect();
    let sum: f64 = exps.iter().sum();
    if sum <= 0.0 {
        return vec![0.0; z.len()];
    }
    exps.iter().map(|e| e / sum).collect()
}

fn activation_derivative(name: &str, z: f64, a: f64) -> f64 {
    match name {
        "relu" => {
            if z > 0.0 {
                1.0
            } else {
                0.0
            }
        }
        "sigmoid" => a * (1.0 - a),
        "tanh" => 1.0 - a * a,
        _ => 1.0,
    }
}

// --------------------------------------------------------------------------- initialisation

pub fn parameter_count(sizes: &[usize]) -> i64 {
    let mut total: i64 = 0;
    for i in 0..sizes.len().saturating_sub(1) {
        total += (sizes[i] as i64) * (sizes[i + 1] as i64) + sizes[i + 1] as i64;
    }
    total
}

fn normal_sample(rng: &mut StdRng, mean: f64, std: f64) -> f64 {
    let u1: f64 = rng.gen_range(f64::MIN_POSITIVE..1.0);
    let u2: f64 = rng.gen::<f64>();
    mean + std * (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
}

/// Initialisation Glorot/He : W ~ N(0, sqrt(2/fan_in)) pour ReLU, sqrt(1/fan_in) sinon.
pub fn init_mlp(sizes: &[usize], activation: &str, seed: u64) -> Result<Params, AIError> {
    if sizes.len() < 2 {
        return Err(AIError::new("Tailles de couches invalides.", 400));
    }
    let mut rng = StdRng::seed_from_u64(seed);
    let mut params: Params = Vec::with_capacity(sizes.len() - 1);
    for i in 0..sizes.len() - 1 {
        let fan_in = sizes[i];
        let fan_out = sizes[i + 1];
        if fan_in == 0 || fan_out == 0 {
            return Err(AIError::new("Tailles de couches invalides.", 400));
        }
        let scale = if activation == "relu" {
            (2.0 / fan_in as f64).sqrt()
        } else {
            (1.0 / fan_in as f64).sqrt()
        };
        let mut w = vec![vec![0.0f64; fan_out]; fan_in];
        for row in w.iter_mut() {
            for value in row.iter_mut() {
                *value = normal_sample(&mut rng, 0.0, scale);
            }
        }
        params.push(Layer { w, b: vec![0.0; fan_out] });
    }
    Ok(params)
}

pub fn copy_params(params: &Params) -> Params {
    params
        .iter()
        .map(|layer| Layer { w: layer.w.clone(), b: layer.b.clone() })
        .collect()
}

#[allow(dead_code)]
pub fn count_parameters(params: &Params) -> i64 {
    params
        .iter()
        .map(|layer| (layer.w.len() * layer.b.len() + layer.b.len()) as i64)
        .sum()
}

fn zeros_like(params: &Params) -> Params {
    params
        .iter()
        .map(|layer| Layer {
            w: vec![vec![0.0; layer.b.len()]; layer.w.len()],
            b: vec![0.0; layer.b.len()],
        })
        .collect()
}

// --------------------------------------------------------------------------- propagation

/// Propagation avant. Retourne `(activations, pré_activations)` indexées par couche :
/// `activations[0]` = entrée, `activations[l+1]` = sortie de la couche `l`.
pub fn forward(
    params: &Params,
    x: &[Vec<f64>],
    hidden_activation: &str,
    output_activation: &str,
) -> (Vec<Vec<Vec<f64>>>, Vec<Vec<Vec<f64>>>) {
    let mut activations: Vec<Vec<Vec<f64>>> = vec![x.to_vec()];
    let mut pre_activations: Vec<Vec<Vec<f64>>> = Vec::with_capacity(params.len());
    let last = params.len().saturating_sub(1);
    for (index, layer) in params.iter().enumerate() {
        let fan_out = layer.b.len();
        let z_batch: Vec<Vec<f64>> = {
            let prev = &activations[activations.len() - 1];
            let mut batch: Vec<Vec<f64>> = Vec::with_capacity(prev.len());
            for sample in prev.iter() {
                let mut z = vec![0.0f64; fan_out];
                for (j, bj) in layer.b.iter().enumerate() {
                    z[j] = *bj;
                }
                for (i, &a) in sample.iter().enumerate() {
                    if a == 0.0 {
                        continue;
                    }
                    if let Some(row) = layer.w.get(i) {
                        for j in 0..fan_out {
                            z[j] += a * row[j];
                        }
                    }
                }
                batch.push(z);
            }
            batch
        };
        let act_batch: Vec<Vec<f64>> = if index == last {
            if output_activation == "softmax" {
                z_batch.iter().map(|z| softmax_vec(z)).collect()
            } else {
                z_batch.iter().map(|z| apply_activation(output_activation, z)).collect()
            }
        } else {
            z_batch.iter().map(|z| apply_activation(hidden_activation, z)).collect()
        };
        pre_activations.push(z_batch);
        activations.push(act_batch);
    }
    (activations, pre_activations)
}

/// Perte moyenne (MSE en régression, BCE ou entropie croisée en classification).
pub fn compute_loss(output: &[Vec<f64>], targets: &[Vec<f64>], task: &str, output_activation: &str) -> f64 {
    let n = output.len().max(1) as f64;
    if task == "regression" {
        let mut sum = 0.0;
        let mut count = 0usize;
        for (o, t) in output.iter().zip(targets.iter()) {
            for (a, b) in o.iter().zip(t.iter()) {
                let d = a - b;
                sum += d * d;
                count += 1;
            }
        }
        return if count > 0 { sum / count as f64 } else { 0.0 };
    }
    let mut sum = 0.0;
    for (o, t) in output.iter().zip(targets.iter()) {
        for (a, b) in o.iter().zip(t.iter()) {
            if output_activation == "softmax" {
                let c = a.clamp(EPS, 1.0);
                sum += -b * c.ln();
            } else {
                let c = a.clamp(EPS, 1.0 - EPS);
                sum += -(b * c.ln() + (1.0 - b) * (1.0 - c).ln());
            }
        }
    }
    sum / n
}

/// Rétropropagation : retourne les gradients dW, db de chaque couche.
#[allow(clippy::too_many_arguments)]
pub fn backward(
    params: &Params,
    activations: &[Vec<Vec<f64>>],
    pre_activations: &[Vec<Vec<f64>>],
    targets: &[Vec<f64>],
    task: &str,
    hidden_activation: &str,
    output_activation: &str,
) -> Params {
    let _ = (task, output_activation);
    if params.is_empty() {
        return Vec::new();
    }
    let last = params.len() - 1;
    let out = &activations[activations.len() - 1];
    let n = out.len().max(1) as f64;
    let mut delta: Vec<Vec<f64>> = out
        .iter()
        .enumerate()
        .map(|(s, row)| {
            row.iter()
                .enumerate()
                .map(|(j, v)| {
                    let t = targets.get(s).and_then(|r| r.get(j)).cloned().unwrap_or(0.0);
                    (v - t) / n
                })
                .collect()
        })
        .collect();
    let mut grads = zeros_like(params);
    for index in (0..=last).rev() {
        let fan_in = params[index].w.len();
        let fan_out = params[index].b.len();
        let a_prev = &activations[index];
        for (s, d) in delta.iter().enumerate() {
            let a_row = a_prev.get(s);
            for i in 0..fan_in {
                let a = a_row.and_then(|r| r.get(i)).cloned().unwrap_or(0.0);
                if a != 0.0 {
                    for j in 0..fan_out {
                        grads[index].w[i][j] += a * d[j];
                    }
                }
            }
            for j in 0..fan_out {
                grads[index].b[j] += d[j];
            }
        }
        if index > 0 {
            let mut new_delta: Vec<Vec<f64>> = Vec::with_capacity(delta.len());
            for (s, d) in delta.iter().enumerate() {
                let mut nd = vec![0.0f64; fan_in];
                for i in 0..fan_in {
                    let mut acc = 0.0;
                    for j in 0..fan_out {
                        acc += d[j] * params[index].w[i][j];
                    }
                    let z = pre_activations[index - 1]
                        .get(s)
                        .and_then(|r| r.get(i))
                        .cloned()
                        .unwrap_or(0.0);
                    let a = activations[index]
                        .get(s)
                        .and_then(|r| r.get(i))
                        .cloned()
                        .unwrap_or(0.0);
                    nd[i] = acc * activation_derivative(hidden_activation, z, a);
                }
                new_delta.push(nd);
            }
            delta = new_delta;
        }
    }
    grads
}

/// Évalue un jeu de données : perte et métriques adaptées à la tâche.
pub fn evaluate(
    params: &Params,
    x: &[Vec<f64>],
    targets: &[Vec<f64>],
    task: &str,
    hidden_activation: &str,
    output_activation: &str,
    y_index: Option<&[usize]>,
) -> Value {
    if x.is_empty() {
        return json!({"loss": null, "accuracy": null, "mse": null, "mae": null, "r2": null});
    }
    let (activations, _) = forward(params, x, hidden_activation, output_activation);
    let out = activations.last().unwrap();
    let loss = compute_loss(out, targets, task, output_activation);
    let mut metrics = serde_json::Map::new();
    metrics.insert("loss".into(), json!(round_to(loss, 6)));
    metrics.insert("accuracy".into(), Value::Null);
    metrics.insert("mse".into(), Value::Null);
    metrics.insert("mae".into(), Value::Null);
    metrics.insert("r2".into(), Value::Null);
    if task == "classification" {
        let n = out.len();
        let mut correct = 0usize;
        for s in 0..n {
            let same: bool;
            if output_activation == "softmax" {
                let pred = argmax(&out[s]);
                let truth = match y_index {
                    Some(idx) => idx.get(s).cloned().unwrap_or(usize::MAX),
                    None => argmax(targets.get(s).map(|r| r.as_slice()).unwrap_or(&[])),
                };
                same = pred == truth;
            } else {
                let o = out[s].first().cloned().unwrap_or(0.0);
                let t = targets.get(s).and_then(|r| r.first()).cloned().unwrap_or(0.0);
                let pred_val = if o >= 0.5 { 1.0 } else { 0.0 };
                same = (pred_val - t).abs() == 0.0;
            }
            if same {
                correct += 1;
            }
        }
        metrics.insert("accuracy".into(), json!(round_to(correct as f64 / n.max(1) as f64, 6)));
    } else {
        let mut sum_sq = 0.0;
        let mut sum_abs = 0.0;
        let mut count = 0usize;
        for (o, t) in out.iter().zip(targets.iter()) {
            for (a, b) in o.iter().zip(t.iter()) {
                let d = a - b;
                sum_sq += d * d;
                sum_abs += d.abs();
                count += 1;
            }
        }
        let mut sum_y = 0.0;
        let mut count_y = 0usize;
        for t in targets.iter() {
            for b in t.iter() {
                sum_y += b;
                count_y += 1;
            }
        }
        let mean_y = if count_y > 0 { sum_y / count_y as f64 } else { 0.0 };
        let mut denom = 0.0;
        for t in targets.iter() {
            for b in t.iter() {
                let d = b - mean_y;
                denom += d * d;
            }
        }
        let cnt = count.max(1) as f64;
        metrics.insert("mse".into(), json!(round_to(sum_sq / cnt, 6)));
        metrics.insert("mae".into(), json!(round_to(sum_abs / cnt, 6)));
        if denom > EPS {
            metrics.insert("r2".into(), json!(round_to(1.0 - sum_sq / denom, 6)));
        }
    }
    Value::Object(metrics)
}

// --------------------------------------------------------------------------- optimiseur

/// Descente de gradient stochastique ou Adam.
pub struct Optimizer {
    pub name: String,
    pub lr: f64,
    beta1: f64,
    beta2: f64,
    epsilon: f64,
    t: u64,
    m: Params,
    v: Params,
}

impl Optimizer {
    pub fn new(params: &Params, name: &str, lr: f64) -> Result<Self, AIError> {
        if !OPTIMIZERS.contains(&name) {
            return Err(AIError::new("Optimiseur inconnu.", 400));
        }
        Ok(Self {
            name: name.to_string(),
            lr,
            beta1: 0.9,
            beta2: 0.999,
            epsilon: 1e-8,
            t: 0,
            m: zeros_like(params),
            v: zeros_like(params),
        })
    }

    pub fn step(&mut self, params: &mut Params, grads: &Params) {
        self.t += 1;
        if self.name == "sgd" {
            for (layer, grad) in params.iter_mut().zip(grads.iter()) {
                for (row, grad_row) in layer.w.iter_mut().zip(grad.w.iter()) {
                    for (weight, g) in row.iter_mut().zip(grad_row.iter()) {
                        *weight -= self.lr * g;
                    }
                }
                for (bias, g) in layer.b.iter_mut().zip(grad.b.iter()) {
                    *bias -= self.lr * g;
                }
            }
            return;
        }
        let correction1 = 1.0 - self.beta1.powi(self.t as i32);
        let correction2 = 1.0 - self.beta2.powi(self.t as i32);
        for index in 0..params.len().min(grads.len()) {
            let fan_in = params[index].w.len();
            let fan_out = params[index].b.len();
            for i in 0..fan_in {
                if i >= self.m[index].w.len() || i >= self.v[index].w.len() {
                    continue;
                }
                for j in 0..fan_out {
                    let g = grads[index].w[i][j];
                    let m = self.beta1 * self.m[index].w[i][j] + (1.0 - self.beta1) * g;
                    let v = self.beta2 * self.v[index].w[i][j] + (1.0 - self.beta2) * g * g;
                    self.m[index].w[i][j] = m;
                    self.v[index].w[i][j] = v;
                    let m_hat = m / correction1;
                    let v_hat = v / correction2;
                    params[index].w[i][j] -= self.lr * m_hat / (v_hat.sqrt() + self.epsilon);
                }
            }
            for j in 0..fan_out {
                let g = grads[index].b[j];
                let m = self.beta1 * self.m[index].b[j] + (1.0 - self.beta1) * g;
                let v = self.beta2 * self.v[index].b[j] + (1.0 - self.beta2) * g * g;
                self.m[index].b[j] = m;
                self.v[index].b[j] = v;
                let m_hat = m / correction1;
                let v_hat = v / correction2;
                params[index].b[j] -= self.lr * m_hat / (v_hat.sqrt() + self.epsilon);
            }
        }
    }
}

// --------------------------------------------------------------------------- sérialisation NPZ

fn encode_npy(shape: &[usize], values: &[f64]) -> Vec<u8> {
    let shape_text = if shape.len() == 1 {
        format!("({},)", shape[0])
    } else {
        format!(
            "({})",
            shape.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(", ")
        )
    };
    let dict = format!("{{'descr': '<f8', 'fortran_order': False, 'shape': {shape_text}, }}");
    let preamble = 10usize;
    let mut header = dict.into_bytes();
    let total = preamble + header.len() + 1;
    let pad = (64 - (total % 64)) % 64;
    header.extend(std::iter::repeat(b' ').take(pad));
    header.push(b'\n');
    let mut out = Vec::with_capacity(preamble + header.len() + values.len() * 8);
    out.extend_from_slice(b"\x93NUMPY");
    out.push(1);
    out.push(0);
    out.extend_from_slice(&(header.len() as u16).to_le_bytes());
    out.extend_from_slice(&header);
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn extract_header_string(header: &str, key: &str) -> Option<String> {
    let pos = header.find(key)?;
    let rest = &header[pos + key.len()..];
    let colon = rest.find(':')?;
    let rest = &rest[colon + 1..];
    let quote_pos = rest.find(|c| c == '\'' || c == '"')?;
    let quote = rest.as_bytes()[quote_pos] as char;
    let rest = &rest[quote_pos + 1..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_string())
}

fn parse_npy(data: &[u8]) -> Result<(Vec<usize>, Vec<f64>), AIError> {
    if data.len() < 10 || &data[0..6] != b"\x93NUMPY" {
        return Err(invalid_weights());
    }
    let major = data[6];
    let (header_len, header_start) = if major == 1 {
        (u16::from_le_bytes([data[8], data[9]]) as usize, 10usize)
    } else if major == 2 || major == 3 {
        if data.len() < 12 {
            return Err(invalid_weights());
        }
        let mut len_bytes = [0u8; 4];
        len_bytes.copy_from_slice(&data[8..12]);
        (u32::from_le_bytes(len_bytes) as usize, 12usize)
    } else {
        return Err(invalid_weights());
    };
    let header_end = header_start
        .checked_add(header_len)
        .filter(|end| *end <= data.len())
        .ok_or_else(invalid_weights)?;
    let header = std::str::from_utf8(&data[header_start..header_end]).map_err(|_| invalid_weights())?;
    let descr = extract_header_string(header, "descr").ok_or_else(invalid_weights)?;
    let little = !descr.starts_with('>');
    let size = if descr.ends_with("f8") {
        8usize
    } else if descr.ends_with("f4") {
        4usize
    } else {
        return Err(invalid_weights());
    };
    if header.contains("'fortran_order': True") || header.contains("\"fortran_order\": True") {
        return Err(invalid_weights());
    }
    let shape_part = header
        .split("'shape':")
        .nth(1)
        .or_else(|| header.split("\"shape\":").nth(1))
        .ok_or_else(invalid_weights)?;
    let open = shape_part.find('(').ok_or_else(invalid_weights)?;
    let close = shape_part[open..].find(')').ok_or_else(invalid_weights)? + open;
    let inner = &shape_part[open + 1..close];
    let mut shape: Vec<usize> = Vec::new();
    for part in inner.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        shape.push(p.parse::<usize>().map_err(|_| invalid_weights())?);
    }
    if shape.is_empty() {
        return Err(invalid_weights());
    }
    let mut count: usize = 1;
    for dim in &shape {
        count = count.checked_mul(*dim).ok_or_else(invalid_weights)?;
    }
    let payload = &data[header_end..];
    let needed = count.checked_mul(size).ok_or_else(invalid_weights)?;
    if payload.len() < needed {
        return Err(invalid_weights());
    }
    let mut values: Vec<f64> = Vec::with_capacity(count);
    for i in 0..count {
        let off = i * size;
        let v = if size == 8 {
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(&payload[off..off + 8]);
            if little {
                f64::from_le_bytes(bytes)
            } else {
                f64::from_be_bytes(bytes)
            }
        } else {
            let mut bytes = [0u8; 4];
            bytes.copy_from_slice(&payload[off..off + 4]);
            if little {
                f32::from_le_bytes(bytes) as f64
            } else {
                f32::from_be_bytes(bytes) as f64
            }
        };
        values.push(v);
    }
    Ok((shape, values))
}

/// Écrit les poids au format `.npz` compatible NumPy (`W{i}.npy`, `b{i}.npy`, float64 LE).
pub fn save_npz(path: &Path, params: &Params) -> Result<(), AIError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("weights.npz");
    let tmp = path.with_file_name(format!("{file_name}.tmp.npz"));
    let zip_err = |e: zip::result::ZipError| AIError::new(format!("Poids non enregistrés : {e}"), 500);
    let write_result: Result<(), AIError> = (|| {
        let file = File::create(&tmp)?;
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (index, layer) in params.iter().enumerate() {
            let fan_in = layer.w.len();
            let fan_out = layer.b.len();
            let mut w_flat: Vec<f64> = Vec::with_capacity(fan_in * fan_out);
            for row in &layer.w {
                if row.len() != fan_out {
                    return Err(invalid_weights());
                }
                w_flat.extend_from_slice(row);
            }
            let w_bytes = encode_npy(&[fan_in, fan_out], &w_flat);
            let b_bytes = encode_npy(&[fan_out], &layer.b);
            writer.start_file(format!("W{index}.npy"), options).map_err(zip_err)?;
            writer.write_all(&w_bytes)?;
            writer.start_file(format!("b{index}.npy"), options).map_err(zip_err)?;
            writer.write_all(&b_bytes)?;
        }
        let _ = writer.finish().map_err(zip_err)?;
        Ok(())
    })();
    match write_result {
        Ok(()) => {
            std::fs::rename(&tmp, path)?;
            Ok(())
        }
        Err(err) => {
            let _ = std::fs::remove_file(&tmp);
            Err(err)
        }
    }
}

/// Charge des poids `.npz` (produits par Rust ou par NumPy).
pub fn load_npz(path: &Path) -> Result<Params, AIError> {
    if !path.is_file() {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("poids.npz");
        return Err(AIError::new(format!("Poids introuvables : {name}"), 404));
    }
    let file = File::open(path)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| invalid_weights())?;
    let mut params: Params = Vec::new();
    let mut index = 0usize;
    loop {
        let w_name = format!("W{index}.npy");
        let w_buf = {
            let mut w_file = match archive.by_name(&w_name) {
                Ok(f) => f,
                Err(_) => break,
            };
            let mut buf = Vec::new();
            w_file.read_to_end(&mut buf).map_err(|_| invalid_weights())?;
            buf
        };
        let (w_shape, w_vals) = parse_npy(&w_buf)?;
        let b_name = format!("b{index}.npy");
        let b_buf = {
            let mut b_file = archive.by_name(&b_name).map_err(|_| invalid_weights())?;
            let mut buf = Vec::new();
            b_file.read_to_end(&mut buf).map_err(|_| invalid_weights())?;
            buf
        };
        let (b_shape, b_vals) = parse_npy(&b_buf)?;
        if w_shape.len() != 2 {
            return Err(invalid_weights());
        }
        let (fan_in, fan_out) = (w_shape[0], w_shape[1]);
        if b_vals.len() != fan_out || !(b_shape.len() == 1 || (b_shape.len() == 2 && b_shape[1] == 1)) {
            return Err(invalid_weights());
        }
        let mut w: Vec<Vec<f64>> = Vec::with_capacity(fan_in);
        for i in 0..fan_in {
            w.push(w_vals[i * fan_out..(i + 1) * fan_out].to_vec());
        }
        params.push(Layer { w, b: b_vals });
        index += 1;
    }
    if params.is_empty() {
        return Err(invalid_weights());
    }
    Ok(params)
}

// --------------------------------------------------------------------------- visualisation

fn pick_indices(count: usize, limit: usize) -> Vec<usize> {
    if count <= limit {
        return (0..count).collect();
    }
    if limit <= 1 {
        return vec![0];
    }
    let mut picked: Vec<usize> = (0..limit)
        .map(|i| {
            let value = (i as f64) * ((count - 1) as f64) / ((limit - 1) as f64);
            (value.round() as usize).min(count - 1)
        })
        .collect();
    picked.sort_unstable();
    picked.dedup();
    picked
}

/// Construit un instantané JSON du réseau (neurones, biais, activations, poids).
#[allow(clippy::too_many_arguments)]
pub fn network_snapshot(
    params: &Params,
    sample_input: &[f64],
    hidden_activation: &str,
    output_activation: &str,
    feature_names: Option<&[String]>,
    labels: Option<&[String]>,
    max_neurons: usize,
    max_connections: usize,
) -> Value {
    let x = vec![sample_input.to_vec()];
    let (activations, _) = forward(params, &x, hidden_activation, output_activation);
    let layer_count = params.len() + 1;
    let mut selected: Vec<Vec<usize>> = Vec::with_capacity(layer_count);
    for layer_index in 0..layer_count {
        let size = activations[layer_index].first().map(|r| r.len()).unwrap_or(0);
        selected.push(pick_indices(size, max_neurons));
    }
    let truncated_layers = (0..layer_count).any(|i| {
        activations[i].first().map(|r| r.len()).unwrap_or(0) > max_neurons
    });

    let mut layers: Vec<Value> = Vec::with_capacity(layer_count);
    for layer_index in 0..layer_count {
        let is_input = layer_index == 0;
        let is_output = layer_index == layer_count - 1;
        let kind = if is_input {
            "input"
        } else if is_output {
            "output"
        } else {
            "hidden"
        };
        let size = activations[layer_index].first().map(|r| r.len()).unwrap_or(0);
        let mut neurons: Vec<Value> = Vec::new();
        for &neuron_index in &selected[layer_index] {
            let value = activations[layer_index][0].get(neuron_index).cloned().unwrap_or(0.0);
            let bias = if is_input {
                0.0
            } else {
                params[layer_index - 1].b.get(neuron_index).cloned().unwrap_or(0.0)
            };
            let custom_label: Option<String> = if is_input {
                feature_names
                    .and_then(|names| names.get(neuron_index))
                    .cloned()
            } else if is_output {
                labels.and_then(|names| names.get(neuron_index)).cloned()
            } else {
                None
            };
            let label = custom_label.unwrap_or_else(|| {
                if is_input {
                    format!("x{}", neuron_index + 1)
                } else if is_output {
                    format!("s{}", neuron_index + 1)
                } else {
                    format!("h{}", neuron_index + 1)
                }
            });
            let activation_name = if is_input {
                "entrée"
            } else if is_output {
                "sortie"
            } else {
                hidden_activation
            };
            neurons.push(json!({
                "index": neuron_index,
                "label": label,
                "value": round_to(value, 6),
                "bias": round_to(bias, 6),
                "activation": activation_name,
            }));
        }
        layers.push(json!({
            "index": layer_index,
            "kind": kind,
            "size": size,
            "neurons": neurons,
        }));
    }

    let mut connections: Vec<Value> = Vec::new();
    let mut weights_truncated = false;
    'outer: for (layer_index, layer) in params.iter().enumerate() {
        let src_selected = &selected[layer_index];
        let dst_selected = &selected[layer_index + 1];
        for (i_pos, &src) in src_selected.iter().enumerate() {
            for (j_pos, &dst) in dst_selected.iter().enumerate() {
                if connections.len() >= max_connections {
                    weights_truncated = true;
                    break 'outer;
                }
                let weight = layer.w.get(src).and_then(|r| r.get(dst)).cloned().unwrap_or(0.0);
                let src_activation = activations[layer_index][0].get(src).cloned().unwrap_or(0.0);
                connections.push(json!({
                    "layer": layer_index,
                    "from": i_pos,
                    "to": j_pos,
                    "from_index": src,
                    "to_index": dst,
                    "weight": round_to(weight, 6),
                    "contribution": round_to(weight * src_activation, 6),
                }));
            }
        }
    }

    let output_values: Vec<f64> = activations[activations.len() - 1][0]
        .iter()
        .map(|v| round_to(*v, 6))
        .collect();
    let input_values: Vec<f64> = activations[0][0].iter().map(|v| round_to(*v, 6)).collect();
    let mut result = serde_json::Map::new();
    result.insert("layers".into(), Value::Array(layers));
    result.insert("connections".into(), Value::Array(connections));
    result.insert("outputs".into(), json!(output_values));
    result.insert("input_values".into(), json!(input_values));
    result.insert("truncated".into(), json!(truncated_layers || weights_truncated));
    result.insert("max_neurons".into(), json!(max_neurons));
    result.insert("max_connections".into(), json!(max_connections));
    if let Some(labels) = labels {
        if output_values.len() == labels.len() && !labels.is_empty() {
            let best = argmax(&output_values);
            result.insert(
                "prediction".into(),
                json!({"label": labels[best], "confidence": output_values[best]}),
            );
        } else if labels.len() == 2 && output_values.len() == 1 {
            let prob = output_values[0];
            let label = if prob >= 0.5 { &labels[1] } else { &labels[0] };
            result.insert(
                "prediction".into(),
                json!({"label": label, "confidence": prob.max(1.0 - prob)}),
            );
        } else if output_values.len() == 1 {
            result.insert(
                "prediction".into(),
                json!({"label": format!("{:.4}", output_values[0]), "confidence": Value::Null}),
            );
        }
    } else if output_values.len() == 1 {
        result.insert(
            "prediction".into(),
            json!({"label": format!("{:.4}", output_values[0]), "confidence": Value::Null}),
        );
    }
    Value::Object(result)
}
