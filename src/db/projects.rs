use super::DbManager;
use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;

impl DbManager {
    pub fn get_project_pool(&self, project_id: &str) -> anyhow::Result<Pool<SqliteConnectionManager>> {
        if !super::is_valid_project_id(project_id) {
            anyhow::bail!("Invalid project identifier");
        }
        if let Some(pool) = self.project_pools.get(project_id) {
            return Ok(pool.clone());
        }

        let projects_dir = self.base_path.join("projects");
        let db_path = projects_dir.join(format!("{}.db", project_id));
        let canonical_dir = std::fs::canonicalize(&projects_dir)
            .unwrap_or_else(|_| projects_dir.clone());
        let canonical_parent = std::fs::canonicalize(db_path.parent().unwrap_or(&projects_dir))
            .unwrap_or_else(|_| projects_dir.clone());
        if canonical_parent != canonical_dir
            || db_path.file_name().and_then(|n| n.to_str()) != Some(&format!("{}.db", project_id))
        {
            anyhow::bail!("Project path escapes data directory");
        }
        // Per-connection PRAGMAs via `with_init`; bounded pool keeps memory use
        // predictable when many projects are active at once.
        let manager = SqliteConnectionManager::file(&db_path).with_init(|conn| {
            conn.execute_batch(
                "PRAGMA journal_mode=WAL;
                 PRAGMA synchronous=NORMAL;
                 PRAGMA cache_size=-8192;
                 PRAGMA mmap_size=33554432;
                 PRAGMA temp_store=MEMORY;
                 PRAGMA threads=2;
                 PRAGMA wal_autocheckpoint=2000;
                 PRAGMA busy_timeout=5000;",
            )
        });
        let pool = Pool::builder().max_size(6).build(manager)?;

        // Initialize project-specific tables with all performance optimizations
        let conn = pool.get()?;
        conn.execute_batch(include_str!("sqlite_project.sql"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = std::fs::metadata(&db_path) {
                let mut perms = meta.permissions();
                perms.set_mode(0o600);
                let _ = std::fs::set_permissions(&db_path, perms);
            }
        }

        // Heavy one-time migrations are gated by `PRAGMA user_version` so they
        // do not rescan tables and decode every payload on each process start.
        let user_version: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap_or(0);
        if user_version < 1 {
            // Dynamically add newer columns to older databases.
            let _ = conn.execute("ALTER TABLE events ADD COLUMN hwid TEXT", []);
            let _ = conn.execute("ALTER TABLE events ADD COLUMN event_type TEXT", []);
            let _ = conn.execute("ALTER TABLE events ADD COLUMN environment TEXT", []);
            let _ = conn.execute("ALTER TABLE events ADD COLUMN stack_hash TEXT", []);
            let _ = conn.execute("ALTER TABLE events ADD COLUMN title TEXT", []);
            let _ = conn.execute("ALTER TABLE payloads ADD COLUMN size_original INTEGER DEFAULT 0", []);
            let _ = conn.execute("ALTER TABLE payloads ADD COLUMN size_compressed INTEGER DEFAULT 0", []);
            let _ = conn.execute("ALTER TABLE issues ADD COLUMN is_suppressed INTEGER DEFAULT 0", []);
            let _ = conn.execute("ALTER TABLE issues ADD COLUMN resolved_in_version TEXT", []);

            // Auto-heal historical data: copy issue titles to events table before separating Sentry and PostHog tables
            let _ = conn.execute("UPDATE events SET title = (SELECT title FROM issues WHERE issues.id = events.issue_id) WHERE title IS NULL AND issue_id IS NOT NULL", []);
            let _ = conn.execute("UPDATE events SET issue_id = NULL, stack_hash = NULL WHERE event_type = 'posthog'", []);
            let _ = conn.execute("DELETE FROM issues WHERE id NOT IN (SELECT DISTINCT issue_id FROM events WHERE issue_id IS NOT NULL)", []);

            // Recover PostHog titles from compressed raw payloads if still NULL
            if let Ok(mut stmt) = conn.prepare("SELECT e.id, p.data FROM events e INNER JOIN payloads p ON e.payload_hash = p.hash WHERE e.event_type = 'posthog' AND e.title IS NULL") {
                struct RawEventPayload {
                    id: String,
                    data: Vec<u8>,
                }
                if let Ok(rows) = stmt.query_map([], |row| {
                    Ok(RawEventPayload {
                        id: row.get(0)?,
                        data: row.get(1)?,
                    })
                }) {
                    let mut updates = Vec::new();
                    for r in rows.filter_map(|x| x.ok()) {
                        if let Ok(decompressed) = zstd::stream::decode_all(r.data.as_slice()) {
                            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&decompressed) {
                                if let Some(event_name) = val.get("event").and_then(|v| v.as_str()) {
                                    updates.push((r.id, event_name.to_string()));
                                }
                            }
                        }
                    }
                    for (id, name) in updates {
                        let _ = conn.execute("UPDATE events SET title = ?1 WHERE id = ?2", rusqlite::params![name, id]);
                    }
                }
            }
            let _ = conn.pragma_update(None, "user_version", 1);
        }
        if user_version < 2 {
            // Heal historical ingest classification:
            // 1) Electron apps report browser=Chrome in Sentry contexts but
            //    runtime.name=Electron; Electron is the real runtime.
            // 2) PostHog events used to store release_version only from the
            //    `$release` property, while SDKs also send version fields like
            //    `version`/`app_version`/`*_version`.
            let mut browser_updates: Vec<String> = Vec::new();
            if let Ok(mut stmt) = conn.prepare(
                "SELECT e.id, p.data FROM events e INNER JOIN payloads p ON e.payload_hash = p.hash \
                 WHERE e.event_type = 'sentry' AND e.browser IS NOT NULL AND e.browser != 'Electron'"
            ) {
                if let Ok(rows) = stmt.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
                }) {
                    for (id, data) in rows.filter_map(|r| r.ok()) {
                        if let Ok(decompressed) = zstd::stream::decode_all(data.as_slice()) {
                            let text = String::from_utf8_lossy(&decompressed);
                            let is_electron = text.lines().any(|line| {
                                serde_json::from_str::<serde_json::Value>(line)
                                    .ok()
                                    .and_then(|v| {
                                        v.get("contexts")
                                            .and_then(|c| c.get("runtime"))
                                            .and_then(|r| r.get("name"))
                                            .and_then(|n| n.as_str())
                                            .map(|n| n.to_ascii_lowercase().contains("electron"))
                                    })
                                    .unwrap_or(false)
                            });
                            if is_electron {
                                browser_updates.push(id);
                            }
                        }
                    }
                }
            }
            for id in browser_updates {
                let _ = conn.execute("UPDATE events SET browser = 'Electron' WHERE id = ?1", rusqlite::params![id]);
            }

            let mut release_updates: Vec<(String, String)> = Vec::new();
            if let Ok(mut stmt) = conn.prepare(
                "SELECT e.id, p.data FROM events e INNER JOIN payloads p ON e.payload_hash = p.hash \
                 WHERE e.event_type = 'posthog' AND (e.release_version IS NULL OR e.release_version = '')"
            ) {
                if let Ok(rows) = stmt.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
                }) {
                    for (id, data) in rows.filter_map(|r| r.ok()) {
                        if let Ok(decompressed) = zstd::stream::decode_all(data.as_slice()) {
                            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&decompressed) {
                                if let Some(release) = crate::handlers::ingest::extract_release(value.get("properties")) {
                                    release_updates.push((id, release));
                                }
                            }
                        }
                    }
                }
            }
            for (id, release) in release_updates {
                let _ = conn.execute(
                    "UPDATE events SET release_version = ?1 WHERE id = ?2",
                    rusqlite::params![release, id],
                );
            }
            let _ = conn.pragma_update(None, "user_version", 2);
        }
        if user_version < 3 {
            // Re-evaluate release extraction for all PostHog events: earlier
            // builds could pick an unrelated content version property (e.g.
            // `mc_version`) as the client release.
            let mut release_reset: Vec<(String, Option<String>)> = Vec::new();
            if let Ok(mut stmt) = conn.prepare(
                "SELECT e.id, p.data FROM events e INNER JOIN payloads p ON e.payload_hash = p.hash \
                 WHERE e.event_type = 'posthog'"
            ) {
                if let Ok(rows) = stmt.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
                }) {
                    for (id, data) in rows.filter_map(|r| r.ok()) {
                        if let Ok(decompressed) = zstd::stream::decode_all(data.as_slice()) {
                            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&decompressed) {
                                let release = crate::handlers::ingest::extract_release(value.get("properties"))
                                    .map(|r| crate::handlers::ingest::normalize_release_version(&r))
                                    .filter(|r| !r.is_empty());
                                release_reset.push((id, release));
                            }
                        }
                    }
                }
            }
            for (id, release) in release_reset {
                let _ = conn.execute(
                    "UPDATE events SET release_version = ?1 WHERE id = ?2",
                    rusqlite::params![release, id],
                );
            }
            let _ = conn.pragma_update(None, "user_version", 3);
        }

        // High-performance cover indexes for dashboard/cleanup queries. Created
        // after column migrations so legacy databases have all referenced columns.
        conn.execute_batch("
            CREATE INDEX IF NOT EXISTS idx_events_os ON events(os) WHERE os IS NOT NULL;
            CREATE INDEX IF NOT EXISTS idx_events_browser ON events(browser) WHERE browser IS NOT NULL;
            CREATE INDEX IF NOT EXISTS idx_events_region ON events(region) WHERE region IS NOT NULL;
            CREATE INDEX IF NOT EXISTS idx_events_release ON events(release_version) WHERE release_version IS NOT NULL;
            CREATE INDEX IF NOT EXISTS idx_events_environment ON events(environment) WHERE environment IS NOT NULL;
            CREATE INDEX IF NOT EXISTS idx_events_type ON events(event_type) WHERE event_type IS NOT NULL;
            CREATE INDEX IF NOT EXISTS idx_events_payload_hash ON events(payload_hash) WHERE payload_hash IS NOT NULL;
            CREATE INDEX IF NOT EXISTS idx_events_stack_hash ON events(stack_hash) WHERE stack_hash IS NOT NULL;
            CREATE INDEX IF NOT EXISTS idx_events_type_timestamp ON events(event_type, timestamp);
            CREATE INDEX IF NOT EXISTS idx_events_timestamp ON events(timestamp);
        ")?;

        self.project_pools.insert(project_id.to_string(), pool.clone());
        Ok(pool)
    }

    pub fn remove_project_resources(&self, project_id: &str) {
        if !super::is_valid_project_id(project_id) {
            return;
        }
        self.project_pools.remove(project_id);
        self.project_caches.remove(project_id);
    }
}
