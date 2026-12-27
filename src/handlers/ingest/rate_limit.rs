//! Atomic, memory-bounded fixed-window rate limiter.
//!
//! Replaces the previous read-modify-write pattern on `moka::future::Cache`
//! (`get` then `insert`), which allowed concurrent requests to race past the
//! configured limits. All updates happen under the `DashMap` entry lock so a
//! burst of parallel requests is counted exactly.

use dashmap::DashMap;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
struct WindowEntry {
    count: u64,
    bytes: u64,
    started: Instant,
}

pub struct RateLimiter {
    windows: DashMap<String, WindowEntry>,
    max_entries: usize,
    window: Duration,
    max_count: u64,
    max_bytes: u64,
}

impl RateLimiter {
    /// `max_bytes == 0` disables byte accounting.
    pub fn new(window: Duration, max_count: u64, max_bytes: u64, max_entries: usize) -> Self {
        Self {
            windows: DashMap::new(),
            max_entries: max_entries.max(1),
            window,
            max_count: max_count.max(1),
            max_bytes,
        }
    }

    /// Atomically accounts one request (and optional payload bytes) for `key`.
    /// Returns `true` when the request is within the configured limits.
    pub fn allow(&self, key: &str, bytes: u64) -> bool {
        let now = Instant::now();
        self.prune_if_needed(now);

        let mut entry = self
            .windows
            .entry(key.to_string())
            .or_insert(WindowEntry { count: 0, bytes: 0, started: now });

        if now.duration_since(entry.started) >= self.window {
            entry.count = 0;
            entry.bytes = 0;
            entry.started = now;
        }

        let next_count = entry.count.saturating_add(1);
        let next_bytes = entry.bytes.saturating_add(bytes);
        let over_bytes = self.max_bytes > 0 && next_bytes > self.max_bytes;
        if next_count > self.max_count || over_bytes {
            return false;
        }
        entry.count = next_count;
        entry.bytes = next_bytes;
        true
    }

    /// Returns `true` at most once per `interval` for `key` (used to throttle
    /// non-critical per-request database writes such as `last_active`).
    pub fn should_act(&self, key: &str, interval: Duration) -> bool {
        use dashmap::mapref::entry::Entry;
        let now = Instant::now();
        self.prune_if_needed(now);
        match self.windows.entry(key.to_string()) {
            Entry::Occupied(mut e) => {
                if now.duration_since(e.get().started) >= interval {
                    e.get_mut().started = now;
                    true
                } else {
                    false
                }
            }
            Entry::Vacant(v) => {
                v.insert(WindowEntry { count: 0, bytes: 0, started: now });
                true
            }
        }
    }

    pub fn clear(&self) {
        self.windows.clear();
    }

    pub fn len(&self) -> usize {
        self.windows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    fn prune_if_needed(&self, now: Instant) {
        if self.windows.len() <= self.max_entries {
            return;
        }
        // Drop windows that have already expired.
        self.windows
            .retain(|_, e| now.duration_since(e.started) < self.window);
        if self.windows.len() <= self.max_entries {
            return;
        }
        // Still over budget (e.g. spoofed/rotating IPs): keep a bounded number
        // of the newest entries and drop the rest. Extract first to avoid
        // holding DashMap shard locks while removing entries.
        let mut keys: Vec<(Instant, String)> = self
            .windows
            .iter()
            .map(|e| (e.value().started, e.key().clone()))
            .collect();
        keys.sort_by_key(|(started, _)| *started);
        let excess = keys.len().saturating_sub(self.max_entries);
        for (_, key) in keys.into_iter().take(excess) {
            self.windows.remove(&key);
        }
    }
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new(Duration::from_secs(60), 120, 0, 20_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_count_limit_without_races() {
        let limiter = std::sync::Arc::new(RateLimiter::new(
            Duration::from_secs(60),
            100,
            0,
            1000,
        ));
        let mut handles = Vec::new();
        for _ in 0..8 {
            let l = limiter.clone();
            handles.push(std::thread::spawn(move || {
                let mut allowed = 0;
                for _ in 0..50 {
                    if l.allow("ip:1.2.3.4", 0) {
                        allowed += 1;
                    }
                }
                allowed
            }));
        }
        let total: u64 = handles.into_iter().map(|h| h.join().unwrap()).sum();
        assert_eq!(total, 100, "concurrent requests must not bypass the limit");
    }

    #[test]
    fn enforces_byte_limit() {
        let limiter = RateLimiter::new(Duration::from_secs(600), 100, 1000, 10);
        assert!(limiter.allow("k", 600));
        assert!(limiter.allow("k", 400));
        assert!(!limiter.allow("k", 1));
        // Different key has an independent budget.
        assert!(limiter.allow("other", 1000));
    }

    #[test]
    fn bounds_memory_under_key_rotation() {
        let limiter = RateLimiter::new(Duration::from_secs(60), 10, 0, 16);
        for i in 0..1000 {
            limiter.allow(&format!("ip:{}", i), 0);
        }
        assert!(limiter.len() <= 32, "len={}", limiter.len());
    }

    #[test]
    fn should_act_throttles_interval() {
        let limiter = RateLimiter::new(Duration::from_secs(60), 120, 0, 100);
        assert!(limiter.should_act("touch:1", Duration::from_secs(3600)));
        assert!(!limiter.should_act("touch:1", Duration::from_secs(3600)));
        assert!(limiter.should_act("touch:1", Duration::from_millis(0)));
    }
}
