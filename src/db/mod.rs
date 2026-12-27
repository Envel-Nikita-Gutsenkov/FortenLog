use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use dashmap::DashMap;
use moka::future::Cache;
use std::time::Duration;

pub mod system;
pub mod projects;
pub mod cache;

const DEFAULT_CACHE_MB: u64 = 256;

/// Validate a project identifier before it is used in SQL, paths or caches.
/// Permits existing IDs (alphanumeric, dash, underscore) while rejecting path
/// separators, traversal and control characters.
pub fn is_valid_project_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id != "."
        && id != ".."
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub struct DbManager {
    pub(crate) base_path: PathBuf,
    pub(crate) system_pool: Pool<SqliteConnectionManager>,
    pub(crate) project_pools: Arc<DashMap<String, Pool<SqliteConnectionManager>>>,
    /// Global stats/dashboard cache (small, shared)
    pub cache: Cache<String, serde_json::Value>,
    /// Per-project caches — each project gets its own configurable Moka cache.
    /// Key: project_id, Value: (Cache, size_mb)
    pub(crate) project_caches: Arc<DashMap<String, Cache<String, serde_json::Value>>>,
}

impl DbManager {
    pub fn new<P: AsRef<Path>>(base_path: P) -> anyhow::Result<Self> {
        let base_path = base_path.as_ref().to_path_buf();
        std::fs::create_dir_all(&base_path)?;
        std::fs::create_dir_all(base_path.join("projects"))?;

        // System DB for projects, users, global settings.
        // PRAGMAs are applied via `with_init` so every pooled connection gets
        // them, not only the first one created at startup.
        let system_manager = SqliteConnectionManager::file(base_path.join("system.db"))
            .with_init(|conn| {
                conn.execute_batch(
                    "PRAGMA journal_mode=WAL;
                     PRAGMA synchronous=NORMAL;
                     PRAGMA cache_size=-8192;
                     PRAGMA mmap_size=33554432;
                     PRAGMA temp_store=MEMORY;
                     PRAGMA threads=2;
                     PRAGMA wal_autocheckpoint=1000;
                     PRAGMA busy_timeout=5000;",
                )
            });
        let system_pool = Pool::builder().max_size(8).build(system_manager)?;

        Self::init_system_db(&system_pool)?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let db_path = base_path.join("system.db");
            if let Ok(meta) = std::fs::metadata(&db_path) {
                let mut perms = meta.permissions();
                perms.set_mode(0o600);
                let _ = std::fs::set_permissions(&db_path, perms);
            }
        }

        let cache = Cache::builder()
            .max_capacity(256 * 1024 * 1024) // 256MB
            .time_to_live(Duration::from_secs(600))
            .build();

        Ok(Self {
            base_path,
            system_pool,
            project_pools: Arc::new(DashMap::new()),
            cache,
            project_caches: Arc::new(DashMap::new()),
        })
    }
}
