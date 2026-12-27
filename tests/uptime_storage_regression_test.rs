use axum::{
    body::Body,
    http::{Request, StatusCode},
    Extension, Router,
};
use forten_log::db::DbManager;
use forten_log::handlers::auth::Claims;
use forten_log::handlers::ingest::{AppState, IngestionPerformanceMetrics, RateLimiter};
use std::sync::Arc;
use tokio::sync::mpsc;
use tower::ServiceExt;

fn test_state(dir: &str) -> (Arc<AppState>, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!(
        "fortenlog_{}_{}",
        dir,
        format!("{}_{}", std::process::id(), std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos())
    ));
    let _ = std::fs::remove_dir_all(&path);
    let db_manager = Arc::new(DbManager::new(&path).unwrap());
    let (tx, _rx) = mpsc::channel(100);
    let (session_tx, _session_rx) = mpsc::channel(100);
    let state = Arc::new(AppState {
        ingest_tx: tx,
        session_tx,
        stack_cache: moka::sync::Cache::builder().max_capacity(10_000).build(),
        ip_rate_limit: RateLimiter::default(),
        login_rate_limits: Arc::new(dashmap::DashMap::new()),
        ingest_rate_limit_10m: RateLimiter::default(),
        ingest_rate_limit_day: RateLimiter::default(),
        issue_rpm_cache: moka::future::Cache::builder().build(),
        api_key_rate_limit: RateLimiter::default(),
        db_manager,
        auth_config: forten_log::middleware::auth::AuthConfig {
            allowed_ips: vec!["*".into()],
            stealth_mode: false,
        },
        metrics: Arc::new(IngestionPerformanceMetrics::new()),
    });
    (state, path)
}

fn claims(sub: &str, is_admin: bool) -> Claims {
    Claims {
        sub: sub.to_string(),
        is_admin,
        session_id: "test-session".to_string(),
        password_change_required: false,
    }
}

async fn get_json(app: Router, uri: &str) -> (StatusCode, serde_json::Value) {
    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let json = serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
    (status, json)
}

#[tokio::test]
async fn uptime_list_exposes_real_aggregates_and_logs() {
    let (state, path) = test_state("uptime_metrics");
    {
        let conn = state.db_manager.get_system_conn().unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS uptime_monitors (id TEXT PRIMARY KEY, project_id TEXT, name TEXT, url TEXT, interval_secs INTEGER, status TEXT DEFAULT 'unknown')",
            [],
        )
        .unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS uptime_logs (monitor_id TEXT, timestamp TEXT DEFAULT CURRENT_TIMESTAMP, latency_ms INTEGER, status_code INTEGER, is_up INTEGER)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO uptime_monitors (id, project_id, name, url, interval_secs, status) \
             VALUES ('m1', 'proj-a', 'API Health', 'https://example.org/health', 60, 'down')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO uptime_logs (monitor_id, timestamp, latency_ms, status_code, is_up) VALUES \
             ('m1', datetime('now', '-3 hours'), 100, 200, 1), \
             ('m1', datetime('now', '-2 hours'), 200, 503, 0), \
             ('m1', datetime('now', '-1 hour'), 150, 200, 1)",
            [],
        )
        .unwrap();
    }

    let app = Router::new()
        .route(
            "/api/uptime",
            axum::routing::get(forten_log::handlers::uptime::list_monitors),
        )
        .with_state(state.clone())
        .layer(Extension(claims("admin", true)));

    let (status, body) = get_json(app, "/api/uptime?project_id=proj-a").await;
    assert_eq!(status, StatusCode::OK);
    let monitors = body.as_array().expect("array response");
    assert_eq!(monitors.len(), 1);
    let monitor = &monitors[0];
    assert_eq!(monitor["last_status_code"], 200);
    assert!((monitor["avg_latency_ms"].as_f64().unwrap() - 150.0).abs() < 0.01);
    assert!((monitor["uptime_percent_24h"].as_f64().unwrap() - 66.67).abs() < 0.01);
    let logs = monitor["recent_logs"].as_array().unwrap();
    assert_eq!(logs.len(), 3);
    // Chronological order (oldest first) for history rendering.
    assert_eq!(logs[0]["latency_ms"], 100);
    assert_eq!(logs[2]["status_code"], 200);
    assert!(monitor["last_check"].as_str().is_some());

    let _ = std::fs::remove_dir_all(path);
}

#[tokio::test]
async fn uptime_list_hides_unassigned_projects_from_non_admin() {
    let (state, path) = test_state("uptime_authz");
    {
        let conn = state.db_manager.get_system_conn().unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS uptime_monitors (id TEXT PRIMARY KEY, project_id TEXT, name TEXT, url TEXT, interval_secs INTEGER, status TEXT DEFAULT 'unknown')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO uptime_monitors (id, project_id, name, url, interval_secs, status) \
             VALUES ('m1', 'proj-a', 'API Health', 'https://example.org/health', 60, 'up')",
            [],
        )
        .unwrap();
        let _ = conn.execute(
            "INSERT OR IGNORE INTO users (username, password_hash, is_admin, allowed_projects) \
             VALUES ('viewer', 'x', 0, NULL)",
            [],
        );
    }

    let app = Router::new()
        .route(
            "/api/uptime",
            axum::routing::get(forten_log::handlers::uptime::list_monitors),
        )
        .with_state(state.clone())
        .layer(Extension(claims("viewer", false)));

    let (status, body) = get_json(app, "/api/uptime").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 0);

    let _ = std::fs::remove_dir_all(path);
}

#[tokio::test]
async fn storage_stats_reports_persisted_last_vacuum() {
    let (state, path) = test_state("storage_vacuum");
    let app = Router::new()
        .route(
            "/api/settings/storage",
            axum::routing::get(forten_log::handlers::settings::storage::get_storage_stats),
        )
        .with_state(state.clone())
        .layer(Extension(claims("admin", true)));

    let (status, body) = get_json(app.clone(), "/api/settings/storage").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["last_vacuum"], "Never");

    {
        let conn = state.db_manager.get_system_conn().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO system_settings (key, value) VALUES ('last_vacuum_at', '2026-01-02 03:04:05 UTC')",
            [],
        )
        .unwrap();
    }

    let (status, body) = get_json(app, "/api/settings/storage").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["last_vacuum"], "2026-01-02 03:04:05 UTC");

    let _ = std::fs::remove_dir_all(path);
}

#[tokio::test]
async fn storage_stats_is_admin_only() {
    let (state, path) = test_state("storage_authz");
    let app = Router::new()
        .route(
            "/api/settings/storage",
            axum::routing::get(forten_log::handlers::settings::storage::get_storage_stats),
        )
        .with_state(state.clone())
        .layer(Extension(claims("viewer", false)));

    let (status, _) = get_json(app, "/api/settings/storage").await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let _ = std::fs::remove_dir_all(path);
}
