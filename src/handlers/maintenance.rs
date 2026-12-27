use std::sync::Arc;
use std::collections::HashMap;
use crate::db::DbManager;
use crate::handlers::ingest::AppState;
use axum::{extract::State, http::StatusCode, Json};
use serde_json::{json, Value};
use tokio::task;

pub async fn run_compression(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<crate::handlers::auth::Claims>,
) -> Result<Json<Value>, StatusCode> {
    if !claims.is_admin {
        return Err(StatusCode::FORBIDDEN);
    }
    let db = Arc::clone(&state.db_manager);
    task::spawn_blocking(move || {
        perform_compression(&db);
    }).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(json!({ "status": "ok", "message": "Infrastructure compressed" })))
}

fn read_setting_i64(db: &DbManager, key: &str, default: i64) -> i64 {
    db.get_system_conn()
        .ok()
        .and_then(|conn| {
            conn.query_row(
                "SELECT value FROM system_settings WHERE key = ?1",
                [key],
                |row| {
                    let s: String = row.get(0)?;
                    Ok(s.parse::<i64>().unwrap_or(default))
                },
            )
            .ok()
        })
        .unwrap_or(default)
}

/// Approximate disk footprint of a SQLite database including its WAL/SHM sidecars.
pub(crate) fn sqlite_file_footprint(db_path: &std::path::Path) -> u64 {
    let mut total = std::fs::metadata(db_path).map(|m| m.len()).unwrap_or(0);
    let wal = db_path.with_extension("db-wal");
    let shm = db_path.with_extension("db-shm");
    total += std::fs::metadata(wal).map(|m| m.len()).unwrap_or(0);
    total += std::fs::metadata(shm).map(|m| m.len()).unwrap_or(0);
    total
}

pub fn perform_compression(db: &DbManager) {
    let projects = get_all_projects(db);

    // Compression (payload removal / PII masking) threshold in days.
    let gdpr_days: i64 = read_setting_i64(db, "compression_age_days", 30).clamp(1, 3650);
    let global_retention: i64 = read_setting_i64(db, "retention_days", 14).clamp(1, 3650);

    // Per-project retention overrides.
    let project_retention: HashMap<String, i64> = if let Ok(conn) = db.get_system_conn() {
        let mut map = HashMap::new();
        if let Ok(mut stmt) = conn.prepare("SELECT id, retention_days FROM projects") {
            if let Ok(rows) = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            }) {
                for r in rows.flatten() {
                    map.insert(r.0, r.1.clamp(1, 3650));
                }
            }
        }
        map
    } else {
        HashMap::new()
    };

    for pid in projects {
        let retention_days = project_retention.get(&pid).copied().unwrap_or(global_retention);
        if let Ok(pool) = db.get_project_pool(&pid) {
            if let Ok(mut conn) = pool.get() {
                let result = (|| -> rusqlite::Result<()> {
                    let tx = conn.transaction()?;

                    // 1. Storage Optimization: Remove heavy payloads for old PostHog events.
                    // We keep the `events` row so OS/Browser/Region stats don't break,
                    // but we orphan the `payload_hash` so the heavy JSON is deleted below.
                    tx.execute(
                        "UPDATE events
                         SET payload_hash = NULL
                         WHERE event_type = 'posthog'
                         AND payload_hash IS NOT NULL
                         AND timestamp < date('now', '-' || ?1 || ' days')",
                        [gdpr_days],
                    )?;

                    // GDPR: mask HWID in bulk for old events.
                    tx.execute(
                        "UPDATE events SET hwid = 'REDACTED'
                         WHERE timestamp < date('now', '-' || ?1 || ' days')
                         AND hwid IS NOT NULL AND hwid != 'REDACTED'",
                        [gdpr_days],
                    )?;

                    // GDPR: mask IPs using distinct values instead of per-row updates.
                    let distinct_ips: Vec<String> = {
                        let mut stmt = tx.prepare(
                            "SELECT DISTINCT ip_address FROM events
                             WHERE timestamp < date('now', '-' || ?1 || ' days')
                             AND ip_address IS NOT NULL AND ip_address != 'REDACTED'"
                        )?;
                        let rows = stmt.query_map([gdpr_days], |row| row.get::<_, String>(0))?;
                        rows.flatten().collect()
                    };
                    if !distinct_ips.is_empty() {
                        let mut upd = tx.prepare(
                            "UPDATE events SET ip_address = ?1
                             WHERE ip_address = ?2 AND timestamp < date('now', '-' || ?3 || ' days')"
                        )?;
                        for raw_ip in distinct_ips {
                            let masked = if raw_ip == "REDACTED" {
                                raw_ip.clone()
                            } else {
                                crate::middleware::auth::mask_ip(&raw_ip)
                            };
                            if masked != raw_ip {
                                upd.execute(rusqlite::params![masked, raw_ip, gdpr_days])?;
                            }
                        }
                    }

                    // 2. Retention: delete error/telemetry events older than the
                    // project retention window (project setting or global default).
                    tx.execute(
                        "DELETE FROM events
                         WHERE (event_type IS NULL OR event_type != 'posthog')
                         AND timestamp < date('now', '-' || ?1 || ' days')",
                        [retention_days],
                    )?;

                    // 3. PostHog rows are lightweight (stats only) and kept for a
                    // longer cap so dashboards remain stable.
                    let posthog_max_retention = retention_days.max(420);
                    tx.execute(
                        "DELETE FROM events
                         WHERE event_type = 'posthog'
                         AND timestamp < date('now', '-' || ?1 || ' days')",
                        [posthog_max_retention],
                    )?;

                    // 4. Purge old sessions and aggregated analytics buckets.
                    tx.execute(
                        "DELETE FROM sessions WHERE timestamp < date('now', '-' || ?1 || ' days')",
                        [retention_days],
                    )?;
                    tx.execute(
                        "DELETE FROM analytics_rollups WHERE date_bucket < date('now', '-' || ?1 || ' days')",
                        [retention_days],
                    )?;

                    // 5. Cleanup orphaned payloads and stack traces. Use NOT EXISTS
                    // (NOT IN is incorrect when the subquery contains NULLs).
                    tx.execute(
                        "DELETE FROM payloads WHERE NOT EXISTS (
                            SELECT 1 FROM events WHERE events.payload_hash = payloads.hash
                         )",
                        [],
                    )?;
                    tx.execute(
                        "DELETE FROM stack_traces WHERE NOT EXISTS (
                            SELECT 1 FROM events WHERE events.stack_hash = stack_traces.hash
                         )",
                        [],
                    )?;

                    tx.commit()
                })();

                if let Err(e) = result {
                    eprintln!("[MAINTENANCE ERROR] Compression failed for project {}: {}", pid, e);
                }
                // Lightweight query-planner statistics refresh; VACUUM is left
                // to explicit admin actions to avoid hourly full-file rewrites.
                let _ = conn.execute_batch("PRAGMA optimize;");
            }
        }
    }
}

pub async fn storage_policy_worker(db_manager: Arc<DbManager>) {
    let mut last_retention = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(24 * 3600))
        .unwrap_or_else(std::time::Instant::now);

    loop {
        // Enforce automated backups check in a blocking task safely to avoid blocking executor
        let db_clone = Arc::clone(&db_manager);
        let _ = task::spawn_blocking(move || {
            if let Err(e) = enforce_automated_backups(&db_clone) {
                eprintln!("[MAINTENANCE ERROR] Auto-backup failed: {}", e);
            }
        }).await;

        tokio::time::sleep(tokio::time::Duration::from_secs(3600)).await; // Every hour

        // 1. Check total storage
        let (total_used, _, free_space) = match get_storage_metrics(&db_manager).await {
            Ok(m) => m,
            Err(_) => continue,
        };

        let total_capacity = total_used.saturating_add(free_space).max(1);
        let usage_percent = (total_used as f64 / total_capacity as f64) * 100.0;

        // 2. Get threshold and auto_purge setting
        let (max_mb, auto_purge) = if let Ok(conn) = db_manager.get_system_conn() {
            let max_mb: i64 = conn.query_row("SELECT value FROM system_settings WHERE key = 'max_storage_mb'", [], |row| {
                let s: String = row.get(0)?;
                Ok(s.parse::<i64>().unwrap_or(0))
            }).unwrap_or(0);
            let auto_purge: bool = conn.query_row("SELECT value FROM system_settings WHERE key = 'auto_purge_enabled'", [], |row| {
                let s: String = row.get(0)?;
                Ok(s == "true")
            }).unwrap_or(true);
            (max_mb, auto_purge)
        } else { (0, true) };

        // 3. Apply policies: enforce retention daily, plus emergency purge on
        // disk pressure. Run in spawn_blocking to keep the async runtime free.
        let mut should_purge = false;
        if usage_percent > 90.0 && auto_purge {
            should_purge = true;
        }
        if max_mb > 0 && (total_used / 1024 / 1024) > (max_mb as u64) {
            should_purge = true;
        }
        if should_purge || last_retention.elapsed().as_secs() >= 24 * 3600 {
            let db = Arc::clone(&db_manager);
            let _ = task::spawn_blocking(move || perform_compression(&db)).await;
            last_retention = std::time::Instant::now();
        }
    }
}

fn enforce_automated_backups(db: &DbManager) -> Result<(), Box<dyn std::error::Error>> {
    let conn = db.get_system_conn()?;

    // Query backup settings
    let auto_backup_enabled: String = conn.query_row(
        "SELECT value FROM system_settings WHERE key = 'auto_backup_enabled'",
        [],
        |row| row.get(0)
    ).unwrap_or_else(|_| "false".to_string());

    if auto_backup_enabled != "true" {
        return Ok(());
    }

    let retention_limit: usize = conn.query_row(
        "SELECT value FROM system_settings WHERE key = 'backup_retention_limit'",
        [],
        |row| row.get(0)
    ).ok().and_then(|s: String| s.parse().ok()).unwrap_or(2);

    let backup_schedule: String = conn.query_row(
        "SELECT value FROM system_settings WHERE key = 'backup_schedule'",
        [],
        |row| row.get(0)
    ).unwrap_or_else(|_| "daily".to_string());

    let last_backup_timestamp_str: Option<String> = conn.query_row(
        "SELECT value FROM system_settings WHERE key = 'last_backup_timestamp'",
        [],
        |row| row.get(0)
    ).ok();

    // Check if backup is due
    let now = chrono::Utc::now();
    let is_due = match last_backup_timestamp_str {
        None => true,
        Some(ts_str) => {
            if let Ok(last_backup) = chrono::DateTime::parse_from_rfc3339(&ts_str) {
                let diff = now.signed_duration_since(last_backup.with_timezone(&chrono::Utc));
                match backup_schedule.as_str() {
                    "hourly" => diff.num_hours() >= 1,
                    "twice_daily" => diff.num_hours() >= 12,
                    "three_times_weekly" => diff.num_hours() >= 56,
                    "weekly" => diff.num_days() >= 7,
                    "daily" | _ => diff.num_days() >= 1,
                }
            } else {
                true
            }
        }
    };

    if is_due {
        println!("[MAINTENANCE] Auto-backup is due. Creating snapshots...");
        // 1. Create System Backup
        let system_timestamp = chrono::Utc::now().timestamp();
        let backup_dir = db.base_path.join("backups");
        std::fs::create_dir_all(&backup_dir)?;
        let system_backup_path = backup_dir.join(format!("system_{}.db", system_timestamp));

        // Perform SQLite backup for system database safely
        let mut backup_conn = rusqlite::Connection::open(&system_backup_path)?;
        {
            let system_src = db.get_system_conn()?;
            let backup = rusqlite::backup::Backup::new(&system_src, &mut backup_conn)?;
            backup.step(-1)?;
        }

        // 2. Create Project Database Backups for all projects
        if let Ok(mut stmt) = conn.prepare("SELECT id FROM projects") {
            let projects: Vec<String> = stmt.query_map([], |row| row.get(0))?.filter_map(|r| r.ok()).collect();
            for pid in projects {
                if let Ok(pool) = db.get_project_pool(&pid) {
                    if let Ok(proj_conn) = pool.get() {
                        let proj_backup_path = backup_dir.join(format!("{}_{}.db", pid, system_timestamp));
                        if let Ok(mut dest_conn) = rusqlite::Connection::open(&proj_backup_path) {
                            if let Ok(backup) = rusqlite::backup::Backup::new(&proj_conn, &mut dest_conn) {
                                let _ = backup.step(-1);
                            }
                        }
                    }
                }
            }
        }

        // 3. Update last backup timestamp
        let now_rfc = now.to_rfc3339();
        let _ = conn.execute(
            "INSERT OR REPLACE INTO system_settings (key, value) VALUES ('last_backup_timestamp', ?1)",
            [now_rfc]
        );

        // 4. Prune excess old backups to enforce backup_retention_limit
        let mut target_backups: HashMap<String, Vec<(String, u64)>> = HashMap::new();

        if let Ok(entries) = std::fs::read_dir(&backup_dir) {
            for entry in entries.flatten() {
                if let Ok(file_type) = entry.file_type() {
                    if file_type.is_file() {
                        let path = entry.path();
                        if let Some(filename) = path.file_name().and_then(|n| n.to_str()) {
                            if filename.ends_with(".db") {
                                let name_without_ext = filename.replace(".db", "");
                                let parts: Vec<&str> = name_without_ext.split('_').collect();
                                if parts.len() >= 2 {
                                    let target_id = parts[0..parts.len()-1].join("_");
                                    if let Some(timestamp_str) = parts.last() {
                                        if let Ok(ts) = timestamp_str.parse::<u64>() {
                                            target_backups.entry(target_id).or_insert_with(Vec::new).push((filename.to_string(), ts));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Prune older files for each target
        for (target, mut files) in target_backups {
            files.sort_by_key(|f| f.1);
            if files.len() > retention_limit {
                let to_prune_count = files.len() - retention_limit;
                for i in 0..to_prune_count {
                    let file_to_delete = backup_dir.join(&files[i].0);
                    println!("[MAINTENANCE] Pruning old backup snapshot for {}: {:?}", target, file_to_delete);
                    let _ = std::fs::remove_file(file_to_delete);
                }
            }
        }
    }

    Ok(())
}

async fn get_storage_metrics(db: &DbManager) -> anyhow::Result<(u64, Vec<Value>, u64)> {
    let system_pool = db.system_pool.clone();
    let project_pools = db.project_pools.clone();
    let base_path = db.base_path.clone();

    task::spawn_blocking(move || {
        let mut total_size = 0;
        let mut project_stats = Vec::new();

        // 1. System DB size (including WAL/SHM sidecars)
        total_size += sqlite_file_footprint(&base_path.join("system.db"));

        // Get registered projects
        let registered_projects: std::collections::HashMap<String, String> = if let Ok(conn) = system_pool.get() {
            if let Ok(mut stmt) = conn.prepare("SELECT id, name FROM projects") {
                stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
                    .map(|rows| rows.filter_map(|r| r.ok()).collect())
                    .unwrap_or_default()
            } else { std::collections::HashMap::new() }
        } else { std::collections::HashMap::new() };

        // 2. Project DBs sizes
        if let Ok(entries) = std::fs::read_dir(base_path.join("projects")) {
            for entry in entries.filter_map(|e| e.ok()) {
                if let Ok(meta) = entry.metadata() {
                    if meta.is_file() && entry.path().extension().and_then(|s| s.to_str()) == Some("db") {
                        let id = entry.file_name().into_string().unwrap_or_default().replace(".db", "");
                        if !registered_projects.contains_key(&id) {
                            continue;
                        }
                        let size = sqlite_file_footprint(&entry.path());
                        total_size += size;

                        let name = registered_projects.get(&id).cloned().unwrap_or_else(|| id.clone());
                        let mut event_count = 0;
                        if let Some(pool) = project_pools.get(&id) {
                            if let Ok(conn) = pool.get() {
                                event_count = conn.query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0)).unwrap_or(0);
                            }
                        }

                        project_stats.push(json!({
                            "id": id,
                            "name": name,
                            "size_bytes": size,
                            "event_count": event_count
                        }));
                    }
                }
            }
        }

        // 3. System free space
        use sysinfo::Disks;
        let disks = Disks::new_with_refreshed_list();
        let canonical_path = std::fs::canonicalize(&base_path).unwrap_or_else(|_| base_path.clone());
        let free_space = disks.iter()
            .filter(|d| canonical_path.starts_with(d.mount_point()))
            .max_by_key(|d| d.mount_point().as_os_str().len())
            .map(|d| d.available_space())
            .or_else(|| {
                disks.iter()
                    .find(|d| d.mount_point() == std::path::Path::new("/"))
                    .map(|d| d.available_space())
            })
            .unwrap_or(100 * 1024 * 1024 * 1024);

        Ok((total_size, project_stats, free_space))
    }).await?
}

fn get_all_projects(db: &DbManager) -> Vec<String> {
    if let Ok(conn) = db.get_system_conn() {
        if let Ok(mut stmt) = conn.prepare("SELECT id FROM projects") {
            return stmt.query_map([], |row| row.get(0)).ok().map(|rows| rows.filter_map(|r| r.ok()).collect()).unwrap_or_default();
        }
    }
    vec![]
}
