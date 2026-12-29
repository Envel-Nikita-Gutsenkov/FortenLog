use super::DbManager;
use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use sha2::{Digest, Sha256};

impl DbManager {
    pub(crate) fn init_system_db(pool: &Pool<SqliteConnectionManager>) -> anyhow::Result<()> {
        let conn = pool.get()?;
        conn.execute_batch(include_str!("sqlite_system.sql"))?;


        // Legacy sessions have no trustworthy issuance time; leave them expired.
        let has_issued_at: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name = 'issued_at')",
            [], |row| row.get(0),
        )?;
        if !has_issued_at {
            conn.execute("ALTER TABLE sessions ADD COLUMN issued_at INTEGER", [])?;
        }

        // System DB Migrations
        let _ = conn.execute("ALTER TABLE projects ADD COLUMN github_repo TEXT", []);
        let _ = conn.execute("ALTER TABLE users ADD COLUMN allowed_projects TEXT", []);
        let _ = conn.execute("ALTER TABLE dashboards ADD COLUMN project_id TEXT", []);
        let _ = conn.execute("ALTER TABLE uptime_monitors ADD COLUMN project_id TEXT", []);
        let _ = conn.execute("ALTER TABLE users ADD COLUMN password_change_required INTEGER DEFAULT 0", []);
        // api_keys migration: table created by DDL above, but ensure it exists for older DBs
        let _ = conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS api_keys (
                id           TEXT PRIMARY KEY,
                name         TEXT NOT NULL,
                key_hash     TEXT NOT NULL UNIQUE,
                key_prefix   TEXT NOT NULL,
                owner        TEXT NOT NULL,
                project_ids  TEXT NOT NULL DEFAULT '[]',
                scopes       TEXT NOT NULL DEFAULT '[]',
                allowed_ips  TEXT,
                expires_at   TEXT,
                last_used_at TEXT,
                created_at   TEXT DEFAULT CURRENT_TIMESTAMP,
                is_revoked   INTEGER DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_api_keys_hash ON api_keys(key_hash);
            CREATE INDEX IF NOT EXISTS idx_api_keys_owner ON api_keys(owner);"
        );

        // 2026 security hardening migrations (additive, preserve existing rows)
        let _ = conn.execute("ALTER TABLE api_keys ADD COLUMN description TEXT", []);
        let _ = conn.execute("ALTER TABLE api_keys ADD COLUMN created_by TEXT", []);
        let _ = conn.execute("ALTER TABLE api_keys ADD COLUMN updated_at TEXT", []);
        // Sessions now store SHA-256 hashes of 256-bit session secrets in `id`.
        // Legacy rows created with raw UUID identifiers cannot be matched anymore
        // and are explicitly invalidated (users must sign in again after upgrade).
        let _ = conn.execute("UPDATE sessions SET is_revoked = 1 WHERE length(id) != 64", []);
        let _ = conn.execute("CREATE INDEX IF NOT EXISTS idx_sessions_username ON sessions(username)", []);
        let _ = conn.execute("CREATE INDEX IF NOT EXISTS idx_sessions_issued_at ON sessions(issued_at)", []);
        let _ = conn.execute("CREATE INDEX IF NOT EXISTS idx_login_history_username ON login_history(username)", []);
        let _ = conn.execute("CREATE INDEX IF NOT EXISTS idx_audit_logs_timestamp ON audit_logs(timestamp)", []);

        // AI assistant storage. Kept in dedicated tables so that AI config and
        // encrypted credentials can never leak through /api/system/settings.
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS ai_config (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                config_json TEXT NOT NULL,
                api_key_enc TEXT,
                github_token_enc TEXT,
                updated_at TEXT,
                updated_by TEXT
            );
            CREATE TABLE IF NOT EXISTS ai_chats (
                id TEXT PRIMARY KEY,
                username TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT 'New chat',
                project_id TEXT,
                summary TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_ai_chats_username ON ai_chats(username, updated_at DESC);
            CREATE TABLE IF NOT EXISTS ai_messages (
                id TEXT PRIMARY KEY,
                chat_id TEXT NOT NULL,
                role TEXT NOT NULL,
                content TEXT NOT NULL DEFAULT '',
                tool_calls_json TEXT,
                tool_call_id TEXT,
                name TEXT,
                tokens_in INTEGER DEFAULT 0,
                tokens_out INTEGER DEFAULT 0,
                cached_tokens INTEGER DEFAULT 0,
                is_compacted INTEGER DEFAULT 0,
                is_summary INTEGER DEFAULT 0,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_ai_messages_chat ON ai_messages(chat_id, created_at);
            CREATE TABLE IF NOT EXISTS ai_usage (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                username TEXT NOT NULL,
                chat_id TEXT,
                provider TEXT NOT NULL,
                model TEXT NOT NULL,
                prompt_tokens INTEGER NOT NULL DEFAULT 0,
                completion_tokens INTEGER NOT NULL DEFAULT 0,
                cached_tokens INTEGER NOT NULL DEFAULT 0,
                cache_creation_tokens INTEGER NOT NULL DEFAULT 0,
                total_tokens INTEGER NOT NULL DEFAULT 0,
                kind TEXT NOT NULL DEFAULT 'chat',
                success INTEGER NOT NULL DEFAULT 1,
                error TEXT,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_ai_usage_created ON ai_usage(created_at);
            CREATE INDEX IF NOT EXISTS idx_ai_usage_user ON ai_usage(username, created_at);
            CREATE TABLE IF NOT EXISTS ai_proposals (
                id TEXT PRIMARY KEY,
                username TEXT NOT NULL,
                chat_id TEXT,
                kind TEXT NOT NULL,
                dashboard_id TEXT,
                dashboard_name TEXT,
                project_id TEXT,
                before_json TEXT,
                after_json TEXT,
                change_summary TEXT,
                status TEXT NOT NULL DEFAULT 'pending',
                created_at TEXT NOT NULL,
                accepted_at TEXT,
                rejected_at TEXT,
                reverted_at TEXT,
                expires_at TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_ai_proposals_user ON ai_proposals(username, created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_ai_proposals_dashboard ON ai_proposals(dashboard_id);
            "
        )?;

        Ok(())
    }


    pub fn log_internal_error(&self, component: &str, error_message: &str, context: Option<&str>) {
        let enabled = if let Ok(conn) = self.get_system_conn() {
            conn.query_row(
                "SELECT value FROM system_settings WHERE key = 'enable_internal_error_logging'",
                [],
                |row| row.get::<_, String>(0)
            ).unwrap_or_else(|_| "true".to_string())
        } else {
            "true".to_string()
        } == "true";

        if !enabled {
            return;
        }

        if let Ok(conn) = self.get_system_conn() {
            let _ = conn.execute(
                "INSERT INTO internal_errors (component, error_message, context) VALUES (?1, ?2, ?3)",
                rusqlite::params![component, error_message, context.unwrap_or("")],
            );
        }

        // Also log the internal error directly into "default-project" (FortenLog Core) issues/events
        if let Ok(pool) = self.get_project_pool("default-project") {
            if let Ok(mut conn) = pool.get() {
                if let Ok(tx) = conn.transaction() {
                    let now_str = chrono::Utc::now().to_rfc3339();

                    // Generate fingerprint based on component and error message
                    let mut hasher = Sha256::new();
                    hasher.update(component.as_bytes());
                    hasher.update(error_message.as_bytes());
                    let error_hash = format!("{:x}", hasher.finalize());
                    let fingerprint = format!("internal-{}-{}", component.replace(' ', "_"), &error_hash[..16]);

                    // Prepare stack trace hash
                    let mut hasher_st = Sha256::new();
                    hasher_st.update(fingerprint.as_bytes());
                    let stack_hash = format!("{:x}", hasher_st.finalize());

                    // Prepare payload JSON
                    let payload_json = serde_json::json!({
                        "exception": {
                            "values": [{
                                "type": format!("InternalError[{}]", component),
                                "value": error_message,
                                "stacktrace": {
                                    "frames": [
                                        {"filename": component, "function": "log_internal_error", "lineno": 0, "colno": 0, "in_app": true}
                                    ]
                                }
                            }]
                        },
                        "extra": {
                            "context": context.unwrap_or("")
                        }
                    });

                    let payload_bytes = serde_json::to_vec(&payload_json).unwrap_or_default();
                    let payload_len = payload_bytes.len() as i64;

                    // Compress with zstd
                    let compressed_payload = zstd::stream::encode_all(&payload_bytes[..], 0).unwrap_or_else(|_| payload_bytes.clone());
                    let compressed_len = compressed_payload.len() as i64;

                    let mut hasher_pl = Sha256::new();
                    hasher_pl.update(&compressed_payload);
                    let payload_hash = format!("{:x}", hasher_pl.finalize());

                    // Insert payload
                    let _ = tx.execute(
                        "INSERT OR IGNORE INTO payloads (hash, data, size_original, size_compressed) VALUES (?1, ?2, ?3, ?4)",
                        rusqlite::params![payload_hash, compressed_payload, payload_len, compressed_len]
                    );

                    // Insert stack trace
                    let _ = tx.execute(
                        "INSERT OR IGNORE INTO stack_traces (hash, normalized) VALUES (?1, ?2)",
                        rusqlite::params![stack_hash, fingerprint]
                    );

                    // Insert or update issue
                    let _ = tx.execute(
                        "INSERT INTO issues (id, title, culprit, status, count, users_affected, last_seen, is_suppressed)
                         VALUES (?1, ?2, ?3, 'unhandled', 1, 1, ?4, 0)
                         ON CONFLICT(id) DO UPDATE SET
                             count = count + 1,
                             last_seen = ?4",
                        rusqlite::params![
                            fingerprint,
                            error_message,
                            component,
                            now_str
                        ]
                    );

                    // Insert event
                    let event_id = uuid::Uuid::new_v4().to_string();
                    let _ = tx.execute(
                        "INSERT INTO events (id, issue_id, timestamp, event_type, hwid, ip_address, os, browser, region, release_version, environment, stack_hash, payload_hash, title)
                         VALUES (?1, ?2, ?3, 'sentry', 'system', '127.0.0.1', 'Server', 'Rust Daemon', 'RU', '1.0.0', 'production', ?4, ?5, ?6)",
                        rusqlite::params![
                            event_id,
                            fingerprint,
                            now_str,
                            stack_hash,
                            payload_hash,
                            error_message
                        ]
                    );

                    if tx.commit().is_ok() {
                        // Invalidate caches in background
                        let cache_opt = self.project_caches.get("default-project").map(|c| c.clone());
                        let global_cache = self.cache.clone();
                        tokio::spawn(async move {
                            if let Some(cache) = cache_opt {
                                cache.invalidate("issues_summary").await;
                                cache.invalidate("event_counts").await;
                                cache.invalidate("dashboard:default-project").await;
                            }
                            global_cache.invalidate("dashboard:all").await;
                        });
                    }
                }
            }
        }
    }

    pub fn get_system_conn(&self) -> anyhow::Result<r2d2::PooledConnection<SqliteConnectionManager>> {
        Ok(self.system_pool.get()?)
    }

    // Support for the stats dashboard (Legacy/Helper)
    pub fn get_stats_pool(&self) -> Pool<SqliteConnectionManager> {
        // For compatibility during refactor
        self.system_pool.clone()
    }

    /// Periodic cleanup of expired/revoked sessions and old security records.
    /// Retention windows are configurable through environment variables.
    pub fn run_housekeeping(&self) {
        let Ok(conn) = self.get_system_conn() else { return };
        let abs_ttl = crate::middleware::auth::SESSION_ABSOLUTE_TTL_SECS;
        let idle_timeout = crate::middleware::auth::session_idle_timeout_secs();
        let _ = conn.execute(
            "DELETE FROM sessions WHERE is_revoked = 1 OR issued_at IS NULL OR issued_at <= unixepoch() - ?1 \
             OR (last_active IS NOT NULL AND CAST(strftime('%s', last_active) AS INTEGER) <= unixepoch() - ?2)",
            rusqlite::params![abs_ttl, idle_timeout],
        );
        let login_retention_days: i64 = std::env::var("FORTENLOG_LOGIN_HISTORY_RETENTION_DAYS")
            .ok().and_then(|v| v.parse().ok()).filter(|v| *v >= 1).unwrap_or(90);
        let _ = conn.execute(
            "DELETE FROM login_history WHERE timestamp < datetime('now', '-' || ?1 || ' days')",
            rusqlite::params![login_retention_days],
        );
        let audit_retention_days: i64 = std::env::var("FORTENLOG_AUDIT_RETENTION_DAYS")
            .ok().and_then(|v| v.parse().ok()).filter(|v| *v >= 1).unwrap_or(365);
        let _ = conn.execute(
            "DELETE FROM audit_logs WHERE timestamp < datetime('now', '-' || ?1 || ' days')",
            rusqlite::params![audit_retention_days],
        );

        // AI history TTL (configurable, default 24h; 0 = keep forever).
        let ai_ttl_hours: i64 = conn
            .query_row("SELECT config_json FROM ai_config WHERE id = 1", [], |row| row.get::<_, String>(0))
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .and_then(|v| v.get("history_ttl_hours").and_then(|h| h.as_u64()))
            .map(|h| h as i64)
            .unwrap_or(24);
        if ai_ttl_hours > 0 {
            let cutoff = (chrono::Utc::now() - chrono::Duration::hours(ai_ttl_hours)).to_rfc3339();
            let _ = conn.execute(
                "DELETE FROM ai_messages WHERE created_at < ?1",
                rusqlite::params![cutoff],
            );
        }
        // Expire stale pending proposals after 24 hours.
        let proposal_cutoff = (chrono::Utc::now() - chrono::Duration::hours(24)).to_rfc3339();
        let _ = conn.execute(
            "UPDATE ai_proposals SET status = 'expired' WHERE status = 'pending' AND created_at < ?1",
            rusqlite::params![proposal_cutoff],
        );
        // Keep usage statistics for over a year.
        let usage_cutoff = (chrono::Utc::now() - chrono::Duration::days(400)).to_rfc3339();
        let _ = conn.execute(
            "DELETE FROM ai_usage WHERE created_at < ?1",
            rusqlite::params![usage_cutoff],
        );
        // Resource consumption history is retained for 30 days.
        let resource_cutoff = chrono::Utc::now().timestamp() - 30 * 86_400;
        let _ = conn.execute(
            "DELETE FROM resource_history WHERE timestamp < ?1",
            rusqlite::params![resource_cutoff],
        );
    }
}
