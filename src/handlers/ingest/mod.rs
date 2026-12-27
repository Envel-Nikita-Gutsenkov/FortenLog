use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use tokio::sync::mpsc;
use crate::models::TelemetryEvent;
use crate::db::DbManager;
use moka::future::Cache;
use moka::sync::Cache as SyncCache;

/// Default upper bound for the total compressed payload bytes buffered in the
/// ingestion channel. Prevents a flood of large envelopes from exhausting RAM
/// even when the channel still has free slots.
pub const DEFAULT_MAX_INGEST_QUEUE_BYTES: usize = 128 * 1024 * 1024;

pub struct IngestionPerformanceMetrics {
    pub total_received: AtomicU64,
    pub total_processed: AtomicU64,
    pub total_dropped: AtomicU64,
    pub total_rate_limited: AtomicU64,
    pub last_latency_micros: AtomicU64,
    pub db_flushes_success: AtomicU64,
    pub db_flushes_failed: AtomicU64,
    /// Bytes currently buffered in the ingestion channel (approximate).
    queued_bytes: AtomicUsize,
    /// Hard byte budget for the ingestion channel.
    max_queued_bytes: usize,
}

impl IngestionPerformanceMetrics {
    pub fn new() -> Self {
        Self::with_queue_limit(DEFAULT_MAX_INGEST_QUEUE_BYTES)
    }

    pub fn with_queue_limit(max_queued_bytes: usize) -> Self {
        Self {
            total_received: AtomicU64::new(0),
            total_processed: AtomicU64::new(0),
            total_dropped: AtomicU64::new(0),
            total_rate_limited: AtomicU64::new(0),
            last_latency_micros: AtomicU64::new(0),
            db_flushes_success: AtomicU64::new(0),
            db_flushes_failed: AtomicU64::new(0),
            queued_bytes: AtomicUsize::new(0),
            max_queued_bytes: max_queued_bytes.max(1024 * 1024),
        }
    }

    pub fn max_queued_bytes(&self) -> usize {
        self.max_queued_bytes
    }

    pub fn queued_bytes(&self) -> usize {
        self.queued_bytes.load(Ordering::Relaxed)
    }

    /// Reserve `bytes` in the ingestion channel budget. Returns `false` when
    /// the queue is over budget (caller should shed load with HTTP 429).
    pub fn try_reserve_queue_bytes(&self, bytes: usize) -> bool {
        let limit = self.max_queued_bytes;
        self.queued_bytes
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |cur| {
                cur.checked_add(bytes).filter(|next| *next <= limit)
            })
            .is_ok()
    }

    pub fn release_queue_bytes(&self, bytes: usize) {
        let _ = self.queued_bytes.fetch_update(
            Ordering::AcqRel,
            Ordering::Acquire,
            |cur| Some(cur.saturating_sub(bytes)),
        );
    }
}

impl Default for IngestionPerformanceMetrics {
    fn default() -> Self {
        Self::new()
    }
}

pub struct AppState {
    pub ingest_tx: mpsc::Sender<TelemetryEvent>,
    pub session_tx: mpsc::Sender<crate::models::SessionEvent>,
    /// Bounded dedup cache: prevents a single user from flooding the same fingerprint.
    /// Moka sync cache with TTL ensures memory is always bounded (100k entries, 1h TTL).
    pub stack_cache: SyncCache<String, u32>,
    pub ip_rate_limit: RateLimiter,
    /// Atomic fixed-window counters (login by IP, admin API by user).
    pub login_rate_limits: Arc<dashmap::DashMap<String, (u32, std::time::Instant)>>,
    pub ingest_rate_limit_10m: RateLimiter,
    pub ingest_rate_limit_day: RateLimiter,
    pub issue_rpm_cache: Cache<String, u32>,
    /// API-key rate limiter: 120 requests/min per key prefix (atomic fixed window).
    pub api_key_rate_limit: RateLimiter,
    pub db_manager: Arc<DbManager>,
    pub auth_config: crate::middleware::auth::AuthConfig,
    pub metrics: Arc<IngestionPerformanceMetrics>,
}


pub mod envelope;
pub mod capture;
pub mod worker;
pub mod utils;
pub mod rate_limit;

pub use envelope::*;
pub use capture::*;
pub use worker::*;
pub use utils::*;
pub use rate_limit::RateLimiter;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_byte_budget_reserves_and_releases() {
        let metrics = IngestionPerformanceMetrics::with_queue_limit(1024 * 1024);
        assert!(metrics.try_reserve_queue_bytes(400_000));
        assert!(metrics.try_reserve_queue_bytes(400_000));
        // Exceeds the 1 MiB budget.
        assert!(!metrics.try_reserve_queue_bytes(400_000));
        assert_eq!(metrics.queued_bytes(), 800_000);

        metrics.release_queue_bytes(400_000);
        assert_eq!(metrics.queued_bytes(), 400_000);
        assert!(metrics.try_reserve_queue_bytes(400_000));
        assert_eq!(metrics.queued_bytes(), 800_000);

        // Releasing more than reserved never underflows.
        metrics.release_queue_bytes(usize::MAX);
        assert_eq!(metrics.queued_bytes(), 0);
    }

    #[test]
    fn queue_budget_has_minimum_floor() {
        let metrics = IngestionPerformanceMetrics::with_queue_limit(1);
        assert_eq!(metrics.max_queued_bytes(), 1024 * 1024);
    }
}
