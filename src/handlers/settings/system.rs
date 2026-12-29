use axum::{extract::{Query, State}, Json, http::StatusCode};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use chrono::Utc;
use sysinfo::System;
use crate::handlers::ingest::AppState;
use crate::handlers::auth::Claims;

pub async fn get_system_settings(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
) -> Result<Json<Value>, StatusCode> {
    if !claims.is_admin {
        return Err(StatusCode::FORBIDDEN);
    }
    let db = Arc::clone(&state.db_manager);
    let result = tokio::task::spawn_blocking(move || {
        let mut settings = json!({
            "auto_vacuum": "true",
            "pii_anonymization": "true",
            "retention_days": "14"
        });

        if let Ok(conn) = db.get_system_conn() {
            if let Ok(mut stmt) = conn.prepare("SELECT key, value FROM system_settings") {
                if let Ok(rows) = stmt.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                }) {
                    for row in rows.filter_map(|r| r.ok()) {
                        settings[row.0] = json!(row.1);
                    }
                }
            }
        }

        // Build metadata is embedded at compile time; keep it authoritative
        // and never let stale values in system_settings override it.
        settings["_software_version"] = json!(env!("CARGO_PKG_VERSION"));
        settings["_build_commit"] = json!(env!("FORTENLOG_BUILD_COMMIT"));
        settings["_build_date"] = json!(env!("FORTENLOG_BUILD_DATE"));
        settings
    }).await.unwrap_or_else(|_| json!({}));

    Ok(Json(result))
}

pub async fn update_system_settings(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    Json(payload): Json<Value>,
) -> StatusCode {
    if !claims.is_admin {
        return StatusCode::FORBIDDEN;
    }
    let db = Arc::clone(&state.db_manager);
    let result = tokio::task::spawn_blocking(move || {
        if let Ok(conn) = db.get_system_conn() {
            if let Some(obj) = payload.as_object() {
                for (k, v) in obj {
                    let val_str = match v {
                        Value::String(s) => s.clone(),
                        Value::Bool(b) => b.to_string(),
                        _ => v.to_string(),
                    };
                    let _ = conn.execute("INSERT OR REPLACE INTO system_settings (key, value) VALUES (?1, ?2)", [k, &val_str]);
                }
                return Ok(StatusCode::OK);
            }
        }
        Err(StatusCode::INTERNAL_SERVER_ERROR)
    }).await;

    result.unwrap_or(Err(StatusCode::INTERNAL_SERVER_ERROR)).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
}

pub async fn get_system_performance(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
) -> Result<Json<Value>, StatusCode> {
    if !claims.is_admin {
        return Err(StatusCode::FORBIDDEN);
    }

    use std::sync::atomic::Ordering;
    use sysinfo::System;

    let metrics = &state.metrics;

    // 1. Gather System Metrics (using 100ms sample window for perfect CPU calculation)
    let (total_mem, used_mem, process_cpu, process_mem, system_cpu) = tokio::task::spawn_blocking(move || {
        let mut sys = System::new_all();
        sys.refresh_all();
        std::thread::sleep(std::time::Duration::from_millis(100));
        sys.refresh_cpu();
        sys.refresh_processes();

        let total_mem = sys.total_memory();
        let used_mem = sys.used_memory();

        let mut proc_cpu = 0.0;
        let mut proc_mem = 0;
        if let Some(pid) = sysinfo::get_current_pid().ok() {
            if let Some(proc) = sys.process(pid) {
                proc_cpu = proc.cpu_usage();
                proc_mem = proc.memory();
            }
        }

        let sys_cpu = if !sys.cpus().is_empty() {
            sys.cpus().iter().map(|c| c.cpu_usage()).sum::<f32>() / sys.cpus().len() as f32
        } else {
            0.0
        };

        (total_mem, used_mem, proc_cpu, proc_mem, sys_cpu)
    }).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // 2. Query latest internal errors
    let db = Arc::clone(&state.db_manager);
    let errors = tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let mut stmt = conn.prepare("SELECT id, timestamp, component, error_message, context FROM internal_errors ORDER BY id DESC LIMIT 50")
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt.query_map([], |row| {
            Ok(json!({
                "id": row.get::<_, i64>(0)?,
                "timestamp": row.get::<_, String>(1)?,
                "component": row.get::<_, String>(2)?,
                "error_message": row.get::<_, String>(3)?,
                "context": row.get::<_, String>(4)?,
            }))
        }).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        let mut list = Vec::new();
        for row in rows {
            if let Ok(r) = row { list.push(r); }
        }
        Ok::<_, StatusCode>(list)
    }).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;

    // 3. Query project performance.
    let db_for_perf = Arc::clone(&state.db_manager);

    let pool_stats = tokio::task::spawn_blocking(move || {
        let mut limits = std::collections::HashMap::new();
        if let Ok(sys_conn) = db_for_perf.get_system_conn() {
            if let Ok(mut stmt) = sys_conn.prepare("SELECT id, cache_size_mb FROM projects") {
                if let Ok(rows) = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, u64>(1)?))) {
                    for row in rows.filter_map(|r| r.ok()) {
                        limits.insert(row.0, row.1);
                    }
                }
            }
        }

        let mut entries = Vec::new();
        for item in db_for_perf.project_pools.iter() {
            let pid = item.key().clone();
            let s = item.value().state();
            let limit_mb = limits.get(&pid).copied().unwrap_or(256);
            entries.push((pid, s.connections, s.idle_connections, limit_mb));
        }
        entries
    }).await.unwrap_or_default();

    let mut project_perf = Vec::with_capacity(pool_stats.len());
    for (pid, connections, idle_connections, limit_mb) in pool_stats {
        let cache_bytes = if let Some(cache) = state.db_manager.project_caches.get(&pid) {
            cache.run_pending_tasks().await;
            cache.weighted_size()
        } else {
            0
        };
        project_perf.push(json!({
            "project_id": pid,
            "connections": connections,
            "idle_connections": idle_connections,
            "cache_used_bytes": cache_bytes,
            "cache_limit_mb": limit_mb
        }));
    }

    Ok(Json(json!({
        "metrics": {
            "total_received": metrics.total_received.load(Ordering::Relaxed),
            "total_processed": metrics.total_processed.load(Ordering::Relaxed),
            "total_dropped": metrics.total_dropped.load(Ordering::Relaxed),
            "total_rate_limited": metrics.total_rate_limited.load(Ordering::Relaxed),
            "last_latency_micros": metrics.last_latency_micros.load(Ordering::Relaxed),
            "db_flushes_success": metrics.db_flushes_success.load(Ordering::Relaxed),
            "db_flushes_failed": metrics.db_flushes_failed.load(Ordering::Relaxed),
            "ingest_channel_remaining": state.ingest_tx.capacity(),
            "session_channel_remaining": state.session_tx.capacity(),
            "system_total_mem_bytes": total_mem,
            "system_used_mem_bytes": used_mem,
            "process_cpu_percent": process_cpu,
            "process_mem_bytes": process_mem,
            "system_cpu_percent": system_cpu,
        },
        "errors": errors,
        "projects_performance": project_perf,
    })))
}

pub const RESOURCE_SAMPLE_RETENTION_DAYS: i64 = 30;

const INGEST_QUEUE_UI_CAPACITY: u64 = 50_000;
const SESSION_QUEUE_UI_CAPACITY: u64 = 10_000;

/// Background sampler that records resource usage every minute for the
/// 30-day performance history shown on the Diagnostics page.
pub async fn resource_sampler_loop(state: Arc<AppState>) {
    let interval_secs = std::env::var("FORTENLOG_RESOURCE_SAMPLE_INTERVAL_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|v| *v >= 10)
        .unwrap_or(60);
    let mut ticker = tokio::time::interval(std::time::Duration::from_secs(interval_secs));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        ticker.tick().await;
        if let Err(e) = collect_resource_sample(&state).await {
            tracing::debug!("resource sample skipped: {e}");
        }
    }
}

async fn collect_resource_sample(state: &Arc<AppState>) -> Result<(), String> {
    let (total_mem, used_mem, proc_cpu, proc_mem, sys_cpu) = tokio::task::spawn_blocking(move || {
        let mut sys = System::new_all();
        // sysinfo CPU usage is computed from deltas between refreshes.
        std::thread::sleep(std::time::Duration::from_millis(250));
        sys.refresh_cpu();
        sys.refresh_processes();
        let total_mem = sys.total_memory();
        let used_mem = sys.used_memory();
        let mut proc_cpu = 0.0;
        let mut proc_mem = 0;
        if let Ok(pid) = sysinfo::get_current_pid() {
            if let Some(proc) = sys.process(pid) {
                proc_cpu = proc.cpu_usage();
                proc_mem = proc.memory();
            }
        }
        let sys_cpu = if !sys.cpus().is_empty() {
            sys.cpus().iter().map(|c| c.cpu_usage()).sum::<f32>() / sys.cpus().len() as f32
        } else {
            0.0
        };
        (total_mem, used_mem, proc_cpu, proc_mem, sys_cpu)
    })
    .await
    .map_err(|e| e.to_string())?;

    let ingest_used = INGEST_QUEUE_UI_CAPACITY.saturating_sub(state.ingest_tx.capacity() as u64);
    let session_used = SESSION_QUEUE_UI_CAPACITY.saturating_sub(state.session_tx.capacity() as u64);

    let mut cache_used = 0u64;
    for item in state.db_manager.project_caches.iter() {
        let cache = item.value();
        cache.run_pending_tasks().await;
        cache_used = cache_used.saturating_add(cache.weighted_size());
    }
    let mut active_connections = 0i64;
    let mut idle_connections = 0i64;
    for item in state.db_manager.project_pools.iter() {
        let s = item.value().state();
        active_connections += s.connections.saturating_sub(s.idle_connections) as i64;
        idle_connections += s.idle_connections as i64;
    }

    let db = Arc::clone(&state.db_manager);
    tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|e| e.to_string())?;
        let now = Utc::now().timestamp();
        conn.execute(
            "INSERT INTO resource_history (timestamp, process_mem_bytes, system_total_mem_bytes, \
             system_used_mem_bytes, process_cpu_percent, system_cpu_percent, ingest_queue_used, \
             session_queue_used, active_connections, idle_connections, cache_used_bytes) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            rusqlite::params![
                now,
                proc_mem as i64,
                total_mem as i64,
                used_mem as i64,
                proc_cpu as f64,
                sys_cpu as f64,
                ingest_used as i64,
                session_used as i64,
                active_connections,
                idle_connections,
                cache_used as i64
            ],
        )
        .map_err(|e| e.to_string())?;
        let cutoff = now - RESOURCE_SAMPLE_RETENTION_DAYS * 86_400;
        let _ = conn.execute(
            "DELETE FROM resource_history WHERE timestamp < ?1",
            rusqlite::params![cutoff],
        );
        Ok::<_, String>(())
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(())
}

#[derive(Clone, Copy)]
struct HistoryRow {
    timestamp: i64,
    process_mem_bytes: i64,
    system_total_mem_bytes: i64,
    system_used_mem_bytes: i64,
    process_cpu_percent: f64,
    system_cpu_percent: f64,
    ingest_queue_used: i64,
    session_queue_used: i64,
    active_connections: i64,
    idle_connections: i64,
    cache_used_bytes: i64,
}

#[derive(Clone, Copy, Default)]
struct HistoryBucket {
    count: u64,
    time_sum: i64,
    process_mem_sum: f64,
    process_mem_peak: i64,
    system_total_mem_peak: i64,
    system_used_mem_sum: f64,
    system_used_mem_peak: i64,
    process_cpu_sum: f64,
    process_cpu_peak: f64,
    system_cpu_sum: f64,
    system_cpu_peak: f64,
    ingest_queue_sum: f64,
    ingest_queue_peak: i64,
    session_queue_sum: f64,
    session_queue_peak: i64,
    connections_peak: i64,
    cache_sum: f64,
    cache_peak: i64,
}

pub async fn get_performance_history(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    if !claims.is_admin {
        return Err(StatusCode::FORBIDDEN);
    }
    let days = params
        .get("days")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(RESOURCE_SAMPLE_RETENTION_DAYS)
        .clamp(1, RESOURCE_SAMPLE_RETENTION_DAYS);

    let db = Arc::clone(&state.db_manager);
    let rows = tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let cutoff = Utc::now().timestamp() - days * 86_400;
        let mut stmt = conn
            .prepare(
                "SELECT timestamp, process_mem_bytes, system_total_mem_bytes, \
                 system_used_mem_bytes, process_cpu_percent, system_cpu_percent, \
                 ingest_queue_used, session_queue_used, active_connections, \
                 idle_connections, cache_used_bytes \
                 FROM resource_history WHERE timestamp >= ?1 ORDER BY timestamp ASC",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let mapped = stmt
            .query_map(rusqlite::params![cutoff], |row| {
                Ok(HistoryRow {
                    timestamp: row.get(0)?,
                    process_mem_bytes: row.get(1)?,
                    system_total_mem_bytes: row.get(2)?,
                    system_used_mem_bytes: row.get(3)?,
                    process_cpu_percent: row.get(4)?,
                    system_cpu_percent: row.get(5)?,
                    ingest_queue_used: row.get(6)?,
                    session_queue_used: row.get(7)?,
                    active_connections: row.get(8)?,
                    idle_connections: row.get(9)?,
                    cache_used_bytes: row.get(10)?,
                })
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let mut out = Vec::new();
        for row in mapped.flatten() {
            out.push(row);
        }
        Ok::<_, StatusCode>(out)
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;

    let mut bucket = HistoryBucket::default();
    for row in &rows {
        bucket.count += 1;
        bucket.time_sum += row.timestamp;
        bucket.process_mem_sum += row.process_mem_bytes as f64;
        bucket.process_mem_peak = bucket.process_mem_peak.max(row.process_mem_bytes);
        bucket.system_total_mem_peak = bucket.system_total_mem_peak.max(row.system_total_mem_bytes);
        bucket.system_used_mem_sum += row.system_used_mem_bytes as f64;
        bucket.system_used_mem_peak = bucket.system_used_mem_peak.max(row.system_used_mem_bytes);
        bucket.process_cpu_sum += row.process_cpu_percent;
        bucket.process_cpu_peak = bucket.process_cpu_peak.max(row.process_cpu_percent);
        bucket.system_cpu_sum += row.system_cpu_percent;
        bucket.system_cpu_peak = bucket.system_cpu_peak.max(row.system_cpu_percent);
        bucket.ingest_queue_sum += row.ingest_queue_used as f64;
        bucket.ingest_queue_peak = bucket.ingest_queue_peak.max(row.ingest_queue_used);
        bucket.session_queue_sum += row.session_queue_used as f64;
        bucket.session_queue_peak = bucket.session_queue_peak.max(row.session_queue_used);
        bucket.connections_peak = bucket
            .connections_peak
            .max(row.active_connections + row.idle_connections);
        bucket.cache_sum += row.cache_used_bytes as f64;
        bucket.cache_peak = bucket.cache_peak.max(row.cache_used_bytes);
    }

    let first_ts = rows.first().map(|r| r.timestamp);
    let last_ts = rows.last().map(|r| r.timestamp);
    let count = bucket.count.max(1) as f64;
    let summary = json!({
        "samples": rows.len(),
        "first_sample": first_ts,
        "last_sample": last_ts,
        "process_mem_avg_bytes": (bucket.process_mem_sum / count) as u64,
        "process_mem_peak_bytes": bucket.process_mem_peak,
        "system_total_mem_bytes": bucket.system_total_mem_peak,
        "system_used_mem_avg_bytes": (bucket.system_used_mem_sum / count) as u64,
        "system_used_mem_peak_bytes": bucket.system_used_mem_peak,
        "process_cpu_avg_percent": bucket.process_cpu_sum / count,
        "process_cpu_peak_percent": bucket.process_cpu_peak,
        "system_cpu_avg_percent": bucket.system_cpu_sum / count,
        "system_cpu_peak_percent": bucket.system_cpu_peak,
        "ingest_queue_avg": bucket.ingest_queue_sum / count,
        "ingest_queue_peak": bucket.ingest_queue_peak,
        "session_queue_avg": bucket.session_queue_sum / count,
        "session_queue_peak": bucket.session_queue_peak,
        "connections_peak": bucket.connections_peak,
        "cache_avg_bytes": (bucket.cache_sum / count) as u64,
        "cache_peak_bytes": bucket.cache_peak,
    });

    const MAX_POINTS: usize = 240;
    let samples = if rows.len() <= MAX_POINTS {
        rows.iter()
            .map(|r| {
                json!({
                    "timestamp": r.timestamp,
                    "bucketed": false,
                    "process_mem_bytes": r.process_mem_bytes,
                    "process_mem_peak_bytes": r.process_mem_bytes,
                    "system_total_mem_bytes": r.system_total_mem_bytes,
                    "system_used_mem_bytes": r.system_used_mem_bytes,
                    "system_used_mem_peak_bytes": r.system_used_mem_bytes,
                    "process_cpu_percent": r.process_cpu_percent,
                    "process_cpu_peak_percent": r.process_cpu_percent,
                    "system_cpu_percent": r.system_cpu_percent,
                    "system_cpu_peak_percent": r.system_cpu_percent,
                    "ingest_queue_used": r.ingest_queue_used,
                    "ingest_queue_peak": r.ingest_queue_used,
                    "session_queue_used": r.session_queue_used,
                    "session_queue_peak": r.session_queue_used,
                    "connections": r.active_connections + r.idle_connections,
                    "connections_peak": r.active_connections + r.idle_connections,
                    "cache_used_bytes": r.cache_used_bytes,
                    "cache_peak_bytes": r.cache_used_bytes,
                })
            })
            .collect::<Vec<_>>()
    } else {
        let span = (last_ts.unwrap_or(0) - first_ts.unwrap_or(0)).max(1);
        let bucket_secs = ((span as f64 / MAX_POINTS as f64).ceil() as i64).max(1);
        let origin = first_ts.unwrap_or(0);
        let mut buckets: std::collections::BTreeMap<i64, HistoryBucket> =
            std::collections::BTreeMap::new();
        for r in &rows {
            let key = (r.timestamp - origin) / bucket_secs;
            let b = buckets.entry(key).or_default();
            b.count += 1;
            b.time_sum += r.timestamp;
            b.process_mem_sum += r.process_mem_bytes as f64;
            b.process_mem_peak = b.process_mem_peak.max(r.process_mem_bytes);
            b.system_total_mem_peak = b.system_total_mem_peak.max(r.system_total_mem_bytes);
            b.system_used_mem_sum += r.system_used_mem_bytes as f64;
            b.system_used_mem_peak = b.system_used_mem_peak.max(r.system_used_mem_bytes);
            b.process_cpu_sum += r.process_cpu_percent;
            b.process_cpu_peak = b.process_cpu_peak.max(r.process_cpu_percent);
            b.system_cpu_sum += r.system_cpu_percent;
            b.system_cpu_peak = b.system_cpu_peak.max(r.system_cpu_percent);
            b.ingest_queue_sum += r.ingest_queue_used as f64;
            b.ingest_queue_peak = b.ingest_queue_peak.max(r.ingest_queue_used);
            b.session_queue_sum += r.session_queue_used as f64;
            b.session_queue_peak = b.session_queue_peak.max(r.session_queue_used);
            b.connections_peak = b
                .connections_peak
                .max(r.active_connections + r.idle_connections);
            b.cache_sum += r.cache_used_bytes as f64;
            b.cache_peak = b.cache_peak.max(r.cache_used_bytes);
        }
        buckets
            .values()
            .map(|b| {
                let c = b.count.max(1) as f64;
                json!({
                    "timestamp": (b.time_sum as f64 / c) as i64,
                    "bucketed": true,
                    "process_mem_bytes": (b.process_mem_sum / c) as i64,
                    "process_mem_peak_bytes": b.process_mem_peak,
                    "system_total_mem_bytes": b.system_total_mem_peak,
                    "system_used_mem_bytes": (b.system_used_mem_sum / c) as i64,
                    "system_used_mem_peak_bytes": b.system_used_mem_peak,
                    "process_cpu_percent": b.process_cpu_sum / c,
                    "process_cpu_peak_percent": b.process_cpu_peak,
                    "system_cpu_percent": b.system_cpu_sum / c,
                    "system_cpu_peak_percent": b.system_cpu_peak,
                    "ingest_queue_used": (b.ingest_queue_sum / c) as i64,
                    "ingest_queue_peak": b.ingest_queue_peak,
                    "session_queue_used": (b.session_queue_sum / c) as i64,
                    "session_queue_peak": b.session_queue_peak,
                    "connections": b.connections_peak,
                    "connections_peak": b.connections_peak,
                    "cache_used_bytes": (b.cache_sum / c) as i64,
                    "cache_peak_bytes": b.cache_peak,
                })
            })
            .collect()
    };

    Ok(Json(json!({
        "days": days,
        "retention_days": RESOURCE_SAMPLE_RETENTION_DAYS,
        "summary": summary,
        "samples": samples,
    })))
}

pub async fn clear_internal_errors(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
) -> StatusCode {
    if !claims.is_admin {
        return StatusCode::FORBIDDEN;
    }
    let db = Arc::clone(&state.db_manager);
    let result = tokio::task::spawn_blocking(move || {
        if let Ok(conn) = db.get_system_conn() {
            let _ = conn.execute("DELETE FROM internal_errors", []);
            Ok(StatusCode::OK)
        } else {
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }).await;

    if let Ok(Ok(code)) = result {
        code
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    }
}
