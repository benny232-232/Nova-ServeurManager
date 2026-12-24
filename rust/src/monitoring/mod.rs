//! Monitoring système : service global de collecte, historique SQLite et diffusion hub.
pub mod collector;

use crate::db::{iso_from_db, now_db, to_db};
use crate::state::SharedState;
use chrono::{Duration, Utc};
use collector::MetricsCollector;
use rusqlite::params;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration as StdDuration;

pub struct MonitoringService {
    collector: Mutex<MetricsCollector>,
    latest: Mutex<Option<Value>>,
    ticks: AtomicU64,
}

impl MonitoringService {
    fn new() -> Self {
        Self {
            collector: Mutex::new(MetricsCollector::new()),
            latest: Mutex::new(None),
            ticks: AtomicU64::new(0),
        }
    }

    /// Dernier instantané disponible (sans collecte).
    pub fn cached_latest(&self) -> Option<Value> {
        self.latest.lock().unwrap().clone()
    }

    /// Force une collecte et mémorise l'instantané.
    pub fn collect_fresh(&self) -> Value {
        let data = {
            let mut collector = self.collector.lock().unwrap();
            collector.collect()
        };
        *self.latest.lock().unwrap() = Some(data.clone());
        data
    }

    /// Dernier instantané, ou collecte à la demande s'il n'y en a pas encore.
    pub async fn get_latest(&self) -> Value {
        if let Some(value) = self.cached_latest() {
            return value;
        }
        self.collect_fresh()
    }

    /// Points d'historique des `hours` dernières heures (sous-échantillonnés à ~600 points).
    pub fn history(&self, state: &SharedState, hours: f64) -> Vec<Value> {
        let hours = hours.clamp(0.05, 168.0);
        let cutoff = to_db(Utc::now() - Duration::seconds((hours * 3600.0) as i64));
        let mut points: Vec<Value> = Vec::new();
        let Ok(conn) = state.db.connect() else { return points };
        {
            let sql = "SELECT ts, cpu, ram_percent, disk_percent, net_in, net_out, temperature, load1 \
                       FROM metric_samples WHERE ts >= ?1 ORDER BY ts ASC";
            let Ok(mut stmt) = conn.prepare(sql) else { return points };
            let rows = stmt.query_map(params![cutoff], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, f64>(1)?,
                    row.get::<_, f64>(2)?,
                    row.get::<_, f64>(3)?,
                    row.get::<_, f64>(4)?,
                    row.get::<_, f64>(5)?,
                    row.get::<_, Option<f64>>(6)?,
                    row.get::<_, f64>(7)?,
                ))
            });
            if let Ok(rows) = rows {
                for row in rows.flatten() {
                    let (ts, cpu, ram, disk, net_in, net_out, temperature, load1) = row;
                    points.push(json!({
                        "ts": iso_from_db(Some(ts)),
                        "cpu": collector::round_to(cpu, 1),
                        "ram": collector::round_to(ram, 1),
                        "disk": collector::round_to(disk, 1),
                        "net_in": collector::round_to(net_in, 1),
                        "net_out": collector::round_to(net_out, 1),
                        "temperature": temperature,
                        "load1": collector::round_to(load1, 2),
                    }));
                }
            }
        }
        if points.len() > 600 {
            let step = (points.len() / 600).max(1);
            points = points.into_iter().step_by(step).collect();
        }
        points
    }

    fn save_sample(&self, state: &SharedState, data: &Value) {
        let Ok(conn) = state.db.connect() else { return };
        let cpu = data["cpu"]["percent"].as_f64().unwrap_or(0.0);
        let ram = &data["ram"];
        let disk = &data["disk"];
        let network = &data["network"];
        let temperature = data["cpu"]["temperature"].as_f64();
        let load1 = data["cpu"]["load"].get(0).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let sql = "INSERT INTO metric_samples \
                   (ts, cpu, ram_percent, ram_used, ram_total, swap_percent, disk_percent, disk_used, disk_total, \
                    net_in, net_out, temperature, load1) \
                   VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)";
        let result = conn.execute(
            sql,
            params![
                now_db(),
                cpu,
                ram["percent"].as_f64().unwrap_or(0.0),
                ram["used"].as_f64().unwrap_or(0.0),
                ram["total"].as_f64().unwrap_or(0.0),
                ram["swap_percent"].as_f64().unwrap_or(0.0),
                disk["percent"].as_f64().unwrap_or(0.0),
                disk["used"].as_f64().unwrap_or(0.0),
                disk["total"].as_f64().unwrap_or(0.0),
                network["in_bps"].as_f64().unwrap_or(0.0),
                network["out_bps"].as_f64().unwrap_or(0.0),
                temperature,
                load1,
            ],
        );
        if let Err(err) = result {
            tracing::debug!("Échantillon de métriques non enregistré : {err}");
        }
    }

    fn prune(&self, state: &SharedState) {
        let Ok(conn) = state.db.connect() else { return };
        let cutoff = to_db(Utc::now() - Duration::hours(state.settings.metrics_retention_hours.max(1)));
        let _ = conn.execute("DELETE FROM metric_samples WHERE ts < ?1", params![cutoff]);
    }

    /// Lance la boucle de collecte en tâche de fond (intervalle, persistance, rétention).
    pub fn start(self: Arc<Self>, state: &SharedState) {
        let state = state.clone();
        tokio::spawn(async move {
            let interval = state.settings.metrics_interval_seconds.max(0.5);
            let persist_every = ((state.settings.metrics_persist_seconds / interval).round() as u64).max(1);
            let mut ticker = tokio::time::interval(StdDuration::from_secs_f64(interval));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                ticker.tick().await;
                let data = self.collect_fresh();
                state.hub.broadcast(json!({ "type": "metrics", "data": &data }));
                let tick = self.ticks.fetch_add(1, Ordering::SeqCst) + 1;
                if tick % persist_every == 0 {
                    self.save_sample(&state, &data);
                    if tick % (persist_every * 30) == 0 {
                        self.prune(&state);
                    }
                }
            }
        });
    }
}

/// Service global de monitoring (instantané courant, historique, collecte).
pub static MONITORING: LazyLock<Arc<MonitoringService>> = LazyLock::new(|| Arc::new(MonitoringService::new()));

/// Démarre la boucle de collecte (appelé par `main` si `metrics_enabled`).
pub fn start(state: &SharedState) {
    MONITORING.clone().start(state);
}

/// Dernier instantané de métriques (collecte à la demande si nécessaire).
pub async fn latest_metrics() -> Value {
    MONITORING.get_latest().await
}
