extern crate rand;
use std::sync::Arc;
use tokio::net::TcpListener;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use crate::db::DbManager as FortenDb;
use crate::handlers::ingest::{AppState, ingestion_worker, sentry_envelope};
use crate::handlers::dashboard::get_dashboard_stats;
use crate::handlers::settings::{list_projects, create_project, get_storage_stats, create_backup};
use crate::handlers::settings_audit::get_audit_logs;
use crate::handlers::issues::{resolve_issue, get_issue_events, get_event_detail, get_all_events};
use crate::handlers::uptime::{uptime_worker, list_monitors, create_monitor, delete_monitor, get_monitor_logs};
use crate::ui::Asset;

use tokio::sync::mpsc;
use axum::{
    routing::{get, post, delete, put},
    Router,
};
use tower_http::trace::TraceLayer;

pub mod db;
pub mod models;
pub mod middleware;
pub mod ui;

pub mod handlers {
    pub mod auth;
    pub mod ingest;
    pub mod dashboard;
    pub mod settings;
    pub mod settings_audit;
    pub mod issues;
    pub mod uptime;
    pub mod seed;
    pub mod explorer;
    pub mod maintenance;
    pub mod users;
    pub mod export;
    pub mod api_keys;
    pub mod ai;
}
pub mod security;
pub mod outbound;

/// Resolve the data directory from explicit configuration, falling back to the
/// parent directory of `FORTENLOG_DATABASE_URL` (e.g. `/app/data/fortenlog.db`
/// -> `/app/data`) and finally `./data`.
fn resolve_data_dir() -> std::path::PathBuf {
    if let Ok(dir) = std::env::var("FORTENLOG_DATA_DIR") {
        let dir = dir.trim();
        if !dir.is_empty() {
            return std::path::PathBuf::from(dir);
        }
    }
    if let Ok(raw) = std::env::var("FORTENLOG_DATABASE_URL") {
        let raw = raw.trim();
        let stripped = raw.strip_prefix("sqlite://").unwrap_or(raw);
        if !stripped.is_empty() {
            let path = std::path::Path::new(stripped);
            if path.extension().and_then(|e| e.to_str()) == Some("db") {
                if let Some(parent) = path.parent() {
                    if !parent.as_os_str().is_empty() {
                        return parent.to_path_buf();
                    }
                }
            } else {
                return path.to_path_buf();
            }
        }
    }
    std::path::PathBuf::from("./data")
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new(
            std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()),
        ))
        .with(tracing_subscriber::fmt::layer())
        .init();

    let data_dir = resolve_data_dir();
    let db_manager = Arc::new(FortenDb::new(&data_dir)?);
    // 50k channel buffer: handles bursts of 1000 traces/sec for ~50 seconds without backpressure
    let channel_cap: usize = std::env::var("INGEST_CHANNEL_SIZE")
        .ok().and_then(|v| v.parse().ok()).unwrap_or(50_000);
    let (ingest_tx, ingest_rx) = mpsc::channel(channel_cap);
    let (session_tx, session_rx) = mpsc::channel(10_000);
    let worker_db = Arc::clone(&db_manager);
    let session_db = Arc::clone(&db_manager);

    // Bootstrap Admin securely if not exists
    if let Ok(conn) = db_manager.get_system_conn() {
        let admin_user = std::env::var("FORTENLOG_ADMIN_USER").unwrap_or_else(|_| "admin".into());
        let admin_exists: bool = conn.query_row(
            "SELECT 1 FROM users WHERE username = ?1 AND is_admin = 1",
            [&admin_user],
            |_| Ok(true)
        ).unwrap_or(false);

        if !admin_exists {
            let generated = std::env::var("FORTENLOG_ADMIN_PASS")
                .ok()
                .filter(|v| !v.is_empty())
                .is_none();
            let admin_pass = match std::env::var("FORTENLOG_ADMIN_PASS") {
                Ok(v) if !v.is_empty() => v,
                _ => {
                    // Generate a strong random password and store it in a root-only file.
                    // It is never printed to stdout/logs by the application itself.
                    use rand::RngCore;
                    let mut raw = [0u8; 24];
                    rand::rngs::OsRng.fill_bytes(&mut raw);
                    let generated = raw.iter().map(|b| format!("{:02x}", b)).collect::<String>();
                    let path = db_manager.base_path.join(".initial_admin_password");
                    let _ = std::fs::create_dir_all(&db_manager.base_path);
                    #[cfg(unix)]
                    let file = {
                        use std::os::unix::fs::OpenOptionsExt;
                        std::fs::OpenOptions::new()
                            .write(true)
                            .create(true)
                            .truncate(true)
                            .mode(0o600)
                            .open(&path)
                    };
                    #[cfg(not(unix))]
                    let file = std::fs::OpenOptions::new()
                        .write(true)
                        .create(true)
                        .truncate(true)
                        .open(&path);
                    if let Ok(mut f) = file {
                        use std::io::Write;
                        let _ = writeln!(f, "{}", generated);
                    }
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
                    }
                    println!("[SECURITY] Generated initial admin password stored in {} (mode 600).", path.display());
                    generated
                }
            };

            if let Ok(password_hash) = crate::security::hash_password(&admin_pass) {
                let _ = conn.execute(
                    "INSERT INTO users (username, password_hash, is_admin, password_change_required) VALUES (?1, ?2, 1, ?3)",
                    rusqlite::params![admin_user.clone(), password_hash, if generated { 1 } else { 0 }]
                );
                println!("[SECURITY] Initial admin account created (password_change_required={}).", generated);
            } else {
                eprintln!("[ERROR] Failed to hash admin password during bootstrap.");
            }
        } else {
            println!("[SECURITY] Admin account '{}' already exists in the database. Bootstrapping skipped.", admin_user);
        }

        // Seed default Analytics dashboard for admin if none exists
        let dash_exists: bool = conn.query_row(
            "SELECT 1 FROM dashboards WHERE id = 'demo-analytics-default' OR name = 'Demo App Analytics'",
            [],
            |_| Ok(true)
        ).unwrap_or(false);

        if !dash_exists {
            let default_config = serde_json::json!([
                {
                    "title": "Selected Version Tracker",
                    "projectId": "default",
                    "table": "events",
                    "metric": "count",
                    "dimension": "title",
                    "filters": [
                        {"column": "event_type", "op": "eq", "value": "posthog"}
                    ],
                    "chartType": "bar",
                    "widthSpan": "2",
                    "heightSpan": "medium",
                    "colorPalette": "neon_grape",
                    "showLegend": true,
                    "showGridlines": true
                },
                {
                    "title": "Custom Telemetry Report",
                    "projectId": "default",
                    "table": "events",
                    "metric": "count",
                    "dimension": "os",
                    "filters": [],
                    "chartType": "bar",
                    "widthSpan": "2",
                    "heightSpan": "medium",
                    "colorPalette": "cyberpunk",
                    "showLegend": true,
                    "showGridlines": true
                }
            ]);
            if let Ok(default_config_str) = serde_json::to_string(&default_config) {
                let _ = conn.execute(
                    "INSERT OR IGNORE INTO dashboards (id, username, name, config) VALUES (?1, ?2, ?3, ?4)",
                    ["demo-analytics-default", &admin_user, "Demo App Analytics", &default_config_str]
                );
                println!("[BOOTSTRAP] Seeded default Demo App Analytics dashboard.");
            }
        }
    }

    // Worker will be spawned after state initialization

    let uptime_db = Arc::clone(&db_manager);
    tokio::spawn(async move {
        uptime_worker(uptime_db).await;
    });

    tokio::spawn(async move {
        crate::handlers::ingest::session_worker(session_rx, session_db).await;
    });


    /*
    let rp_id = std::env::var("RP_ID").unwrap_or_else(|_| "localhost".into());
    let rp_origin_url = std::env::var("RP_ORIGIN").unwrap_or_else(|_| "http://localhost:3000".into());
    let rp_origin = url::Url::parse(&rp_origin_url).expect("Invalid RP_ORIGIN");

    let webauthn = webauthn_rs::WebauthnBuilder::new(&rp_id, &rp_origin)
        .expect("Invalid Webauthn configuration")
        .build()
        .expect("Failed to build Webauthn");
    */

    let state = Arc::new(AppState {
        ingest_tx,
        session_tx,
        // Bounded Moka sync cache: deduplicates repeated fingerprints per user.
        // 100k entries max + 1h TTL prevent unbounded memory growth under flood.
        stack_cache: moka::sync::Cache::builder()
            .max_capacity(100_000)
            .time_to_live(std::time::Duration::from_secs(3600))
            .build(),
        ip_rate_limit: crate::handlers::ingest::RateLimiter::new(
            std::time::Duration::from_secs(60),
            100,
            0,
            10_000,
        ),
        login_rate_limits: Arc::new(dashmap::DashMap::new()),
        ingest_rate_limit_10m: crate::handlers::ingest::RateLimiter::new(
            std::time::Duration::from_secs(600),
            5,
            200 * 1024,
            100_000,
        ),
        ingest_rate_limit_day: crate::handlers::ingest::RateLimiter::new(
            std::time::Duration::from_secs(86_400),
            10,
            0,
            100_000,
        ),
        issue_rpm_cache: moka::future::Cache::builder()
            .max_capacity(50000)
            .time_to_live(std::time::Duration::from_secs(60))
            .build(),
        // 120 req/min per API key prefix (atomic fixed window).
        api_key_rate_limit: crate::handlers::ingest::RateLimiter::new(
            std::time::Duration::from_secs(60),
            120,
            0,
            20_000,
        ),
        db_manager,
        auth_config: crate::middleware::auth::AuthConfig {
            allowed_ips: std::env::var("FORTENLOG_ADMIN_ALLOWED_IPS")
                .map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
                .unwrap_or_else(|_| vec!["*".into()]),
            stealth_mode: crate::middleware::client_ip::stealth_mode_enabled(),
        },
        metrics: Arc::new(crate::handlers::ingest::IngestionPerformanceMetrics::new()),
    });

    let rpm_cache = state.issue_rpm_cache.clone();
    let metrics = state.metrics.clone();
    tokio::spawn(async move {
        // batch_size: flush after N events (default 500, handles 1000/sec with 0.5s latency)
        // batch_interval: flush every N seconds even if batch not full (default 1s)
        let batch_size: usize = std::env::var("INGEST_BATCH_SIZE")
            .ok().and_then(|v| v.parse().ok()).unwrap_or(500);
        let batch_interval: u64 = std::env::var("INGEST_BATCH_INTERVAL_SECS")
            .ok().and_then(|v| v.parse().ok()).unwrap_or(1);
        ingestion_worker(ingest_rx, worker_db, batch_size, batch_interval, rpm_cache, metrics).await;
    });

    // Start background maintenance worker
    tokio::spawn(crate::handlers::maintenance::storage_policy_worker(state.db_manager.clone()));

    // Record 30-day resource usage history for the Diagnostics page.
    tokio::spawn(crate::handlers::settings::resource_sampler_loop(Arc::clone(&state)));

    // Periodically purge expired/revoked sessions and old security records.
    {
        let housekeeping_db = Arc::clone(&state.db_manager);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(3600));
            loop {
                interval.tick().await;
                let db = Arc::clone(&housekeeping_db);
                let _ = tokio::task::spawn_blocking(move || db.run_housekeeping()).await;
            }
        });
    }

    let app = build_router(state);
    let bind_addr = std::env::var("FORTENLOG_BIND_ADDR").unwrap_or_else(|_| "0.0.0.0".to_string());
    let port = std::env::var("FORTENLOG_PORT")
        .or_else(|_| std::env::var("PORT"))
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(3000);
    let addr = format!("{}:{}", bind_addr, port);
    let listener = TcpListener::bind(&addr).await?;
    tracing::info!("FORTENLOG_LISTENING_ON: {}", addr);
    axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).await?;

    Ok(())
}

fn build_router(state: Arc<AppState>) -> Router {
    // Public ingestion router is fully isolated from admin auth middleware and
    // keeps the original 512 KiB body limit and Sentry/PostHog protocol.
    let public_router = Router::new()
        .route("/api/:project_id/envelope/", post(sentry_envelope))
        .route("/capture", post(crate::handlers::ingest::posthog_capture))
        .route("/capture/", post(crate::handlers::ingest::posthog_capture))
        .route("/batch", post(crate::handlers::ingest::posthog_capture))
        .route("/batch/", post(crate::handlers::ingest::posthog_capture))
        .layer(axum::extract::DefaultBodyLimit::max(512 * 1024))
        .layer(axum::middleware::from_fn(crate::middleware::auth::ingest_cors));

    let app = Router::new()
        .route("/api/dashboard/stats", get(get_dashboard_stats))
        .route("/api/dashboard/query", post(crate::handlers::dashboard::execute_custom_query))
        .route("/api/dashboard/metric", post(crate::handlers::dashboard::execute_metric_query))
        .route("/api/dashboard/metrics/catalog", get(crate::handlers::dashboard::get_metrics_catalog))
        .route("/api/dashboard/metrics/config", get(crate::handlers::dashboard::get_metric_config).post(crate::handlers::dashboard::save_metric_config))
        .route("/api/dashboards", get(crate::handlers::dashboard::list_dashboards).post(crate::handlers::dashboard::save_dashboard))
        .route("/api/dashboards/:id", delete(crate::handlers::dashboard::delete_dashboard))
        .route("/api/projects/:project_id/issues/:id/resolve", post(resolve_issue))
        .route("/api/projects/:project_id/issues/:id", get(crate::handlers::issues::get_issue_detail).put(crate::handlers::issues::update_issue).delete(crate::handlers::issues::delete_issue))
        .route("/api/projects/:project_id/issues/:id/users", get(crate::handlers::issues::get_issue_users))
        .route("/api/projects/:project_id/issues/:id/events", get(get_issue_events))
        .route("/api/projects/:project_id/issues/:id/events/:event_id", get(get_event_detail))
        .route("/api/projects/:project_id/issues/:id/export", get(crate::handlers::issues::export_issue_data))
        .route("/api/issues/clear/:id", post(crate::handlers::issues::clear_project_data))
        .route("/api/explorer/query", get(crate::handlers::explorer::query_events))
        .route("/api/projects/:project_id/events/:event_id", delete(crate::handlers::explorer::delete_event))
        .route("/api/explorer/export", get(crate::handlers::explorer::export_explorer))
        .route("/api/system/maintenance/compress", post(crate::handlers::maintenance::run_compression))
        .route("/api/settings/projects", get(list_projects).post(create_project))
        .route("/api/settings/projects/:id", delete(crate::handlers::settings::delete_project).put(crate::handlers::settings::update_project))
        .route("/api/settings/audit", get(get_audit_logs))
        .route("/api/settings/audit/clear", post(crate::handlers::settings_audit::clear_audit_logs))
        .route("/api/settings/storage", get(get_storage_stats))
        .route("/api/settings/storage/:id/backup", post(create_backup))
        .route("/api/settings/storage/:id/vacuum", post(crate::handlers::settings::vacuum_project))

        // System Alias Routes (for Frontend compatibility)
        .route("/api/system/storage", get(get_storage_stats))
        .route("/api/system/backup", post(crate::handlers::settings::create_system_backup))
        .route("/api/system/vacuum", post(crate::handlers::settings::vacuum_all_databases))
        .route("/api/system/backups", get(crate::handlers::settings::list_system_backups))
        .route("/api/system/backups/:filename", delete(crate::handlers::settings::delete_system_backup))
        .route("/api/system/backups/:filename/restore", post(crate::handlers::settings::restore_system_backup))

        .route("/api/uptime", get(list_monitors).post(create_monitor))
        .route("/api/uptime/:id", delete(delete_monitor))
        .route("/api/uptime/:id/logs", get(get_monitor_logs))
        .route("/api/users", get(crate::handlers::users::list_users).post(crate::handlers::users::create_user))
        .route("/api/users/:username", delete(crate::handlers::users::delete_user))
        .route("/api/users/:username/reset-password", post(crate::handlers::users::admin_reset_password))
        .route("/api/users/:username/role", put(crate::handlers::users::update_user_role))
        .route("/api/users/:username/projects", put(crate::handlers::users::update_user_projects))
        .route("/api/system/me", get(crate::handlers::users::get_current_user))
        .route("/api/system/events", get(get_all_events))
        .route("/api/system/settings", get(crate::handlers::settings::get_system_settings))
        .route("/api/system/settings", post(crate::handlers::settings::update_system_settings))
        .route("/api/system/performance", get(crate::handlers::settings::get_system_performance))
        .route("/api/system/performance/history", get(crate::handlers::settings::get_performance_history))
        .route("/api/system/errors/clear", post(crate::handlers::settings::clear_internal_errors))
        .route("/api/system/export/csv", get(crate::handlers::export::export_csv))
        .route("/api/system/2fa/setup", post(crate::handlers::auth::setup_2fa))
        .route("/api/system/2fa/verify", post(crate::handlers::auth::verify_2fa))
        .route("/api/system/webauthn/register/start", post(crate::handlers::auth::webauthn_register_start))
        .route("/api/system/webauthn/register/finish", post(crate::handlers::auth::webauthn_register_finish))
        .route("/api/system/webauthn/login/start", post(crate::handlers::auth::webauthn_login_start).layer(axum::extract::DefaultBodyLimit::max(8 * 1024)))
        .route("/api/system/webauthn/login/finish", post(crate::handlers::auth::webauthn_login_finish).layer(axum::extract::DefaultBodyLimit::max(8 * 1024)))
        .route("/api/system/sessions", get(crate::handlers::auth::list_sessions))
        .route("/api/system/sessions/:id", delete(crate::handlers::auth::revoke_session))
        .route("/api/system/security/history", get(crate::handlers::auth::get_login_history))
        .route("/api/system/security/password", post(crate::handlers::users::update_password))
        .route("/api/system/login", post(crate::handlers::auth::login).layer(axum::extract::DefaultBodyLimit::max(8 * 1024)))
        .route("/api/system/logout", post(crate::handlers::auth::logout))
        .route("/api/system/health", get(|| async { axum::Json(serde_json::json!({ "status": "ok" })) }))
        .route("/api/system/sessions/revoke-others", post(crate::handlers::auth::revoke_other_sessions))
        // API key management (session-authenticated, admin only)
        .route("/api/system/api-keys",
            get(crate::handlers::api_keys::management::list_api_keys)
            .post(crate::handlers::api_keys::management::create_api_key))
        .route("/api/system/api-keys/:id",
            delete(crate::handlers::api_keys::management::revoke_api_key)
            .put(crate::handlers::api_keys::management::update_api_key))
        .route("/api/system/api-keys/:id/rotate",
            post(crate::handlers::api_keys::management::rotate_api_key))
        // AI assistant (admin config + per-user chats/proposals/usage)
        .route("/api/ai/config",
            get(crate::handlers::ai::get_config).post(crate::handlers::ai::update_config))
        .route("/api/ai/providers", get(crate::handlers::ai::get_providers))
        .route("/api/ai/models",
            get(crate::handlers::ai::get_models).post(crate::handlers::ai::list_models_handler))
        .route("/api/ai/test", post(crate::handlers::ai::test_connection))
        .route("/api/ai/status", get(crate::handlers::ai::get_status))
        .route("/api/ai/usage", get(crate::handlers::ai::get_usage))
        .route("/api/ai/chats",
            get(crate::handlers::ai::list_chats).post(crate::handlers::ai::create_chat))
        .route("/api/ai/chats/:id",
            get(crate::handlers::ai::get_chat).delete(crate::handlers::ai::delete_chat))
        .route("/api/ai/chats/:id/clear", post(crate::handlers::ai::clear_chat))
        .route("/api/ai/chats/:id/stop", post(crate::handlers::ai::stop_message))
        .route("/api/ai/chats/:id/messages",
            get(crate::handlers::ai::get_messages).post(crate::handlers::ai::post_message))
        .route("/api/ai/proposals", get(crate::handlers::ai::list_proposals))
        .route("/api/ai/proposals/:id/accept", post(crate::handlers::ai::accept_proposal))
        .route("/api/ai/proposals/:id/reject", post(crate::handlers::ai::reject_proposal))
        .route("/api/ai/proposals/:id/revert", post(crate::handlers::ai::revert_proposal))
        .layer(axum::middleware::from_fn_with_state(state.clone(), crate::middleware::auth::auth_middleware))
        .layer(axum::middleware::from_fn(crate::middleware::auth::security_headers))
        .layer(axum::extract::DefaultBodyLimit::max(4 * 1024 * 1024));

    // Public REST API v1 — authenticated via API key Bearer token
    let v1_router = Router::new()
        .route("/v1/system", get(crate::handlers::api_keys::v1::v1_system_info))
        .route("/v1/projects", get(crate::handlers::api_keys::v1::v1_list_projects))
        .route("/v1/projects/:project_id", get(crate::handlers::api_keys::v1::v1_get_project))
        .route("/v1/projects/:project_id/releases", get(crate::handlers::api_keys::v1::v1_list_releases))
        .route("/v1/projects/:project_id/issues",
            get(crate::handlers::api_keys::v1::v1_list_issues))
        .route("/v1/projects/:project_id/issues/:issue_id",
            get(crate::handlers::api_keys::v1::v1_get_issue)
                            .patch(crate::handlers::api_keys::v1::v1_update_issue_status))
        .route("/v1/projects/:project_id/issues/:issue_id/events",
            get(crate::handlers::api_keys::v1::v1_get_issue_events))
        .route("/v1/projects/:project_id/issues/:issue_id/events/:event_id",
            get(crate::handlers::api_keys::v1::v1_get_event_detail))
        .route("/v1/projects/:project_id/events",
            get(crate::handlers::api_keys::v1::v1_list_events))
        .route("/v1/projects/:project_id/stats",
            get(crate::handlers::api_keys::v1::v1_get_stats))
        .route("/v1/projects/:project_id/analytics",
            get(crate::handlers::api_keys::v1::v1_get_analytics))
        .route("/v1/projects/:project_id/sessions",
            get(crate::handlers::api_keys::v1::v1_get_sessions))
        .route("/v1/projects/:project_id/uptime",
            get(crate::handlers::api_keys::v1::v1_get_uptime))
        .route("/v1/projects/:project_id/uptime/:monitor_id/logs",
            get(crate::handlers::api_keys::v1::v1_get_uptime_logs))
        .layer(axum::middleware::from_fn_with_state(state.clone(), crate::middleware::api_key::api_key_auth_middleware))
        .layer(axum::middleware::from_fn(crate::middleware::auth::security_headers))
        .layer(axum::middleware::from_fn(crate::middleware::auth::v1_cors))
        .with_state(state.clone());

    let app = app.merge(public_router).merge(v1_router);

    let app = app.route("/", get(|| async {
            let index = Asset::get("index.html").expect("index.html not found");
            axum::response::Response::builder()
                .header("content-type", "text/html; charset=utf-8")
                .header("cache-control", "no-cache, no-store, must-revalidate")
                .body(axum::body::Body::from(index.data))
                .unwrap()
        }))
        .fallback(get(|req: axum::http::Request<axum::body::Body>| async move {
            let full_path = req.uri().path();
            let path = full_path.trim_start_matches('/');

            tracing::debug!("FALLBACK_REQUEST: raw='{}', resolved='{}'", full_path, path);

            // Never treat encoded traversal or backslash paths as SPA routes.
            let lower = path.to_ascii_lowercase();
            if path.contains("..")
                || path.contains('\\')
                || path.contains('\0')
                || lower.contains("%2e")
                || lower.contains("%2f")
                || lower.contains("%5c")
            {
                return axum::response::Response::builder()
                    .status(axum::http::StatusCode::NOT_FOUND)
                    .body(axum::body::Body::empty())
                    .unwrap();
            }

            // Unknown API routes must return a JSON 404 instead of the SPA shell.
            if path == "api"
                || path.starts_with("api/")
                || path == "v1"
                || path.starts_with("v1/")
                || path == "capture"
                || path.starts_with("capture/")
                || path == "batch"
                || path.starts_with("batch/")
            {
                return axum::response::Response::builder()
                    .status(axum::http::StatusCode::NOT_FOUND)
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from("{\"error\":\"Not found\"}"))
                    .unwrap();
            }

            if path.is_empty() || path == "index.html" {
                let index = Asset::get("index.html").expect("index.html not found");
                return axum::response::Response::builder()
                    .header("content-type", "text/html; charset=utf-8")
                    .header("cache-control", "no-cache, no-store, must-revalidate")
                    .body(axum::body::Body::from(index.data))
                    .unwrap();
            }

            // Try to find the exact asset
            if let Some(asset) = Asset::get(path) {
                let content_type = match path.split('.').last() {
                    Some("css") => "text/css; charset=utf-8",
                    Some("js") => "application/javascript; charset=utf-8",
                    Some("png") => "image/png",
                    Some("svg") => "image/svg+xml",
                    Some("woff2") => "font/woff2",
                    _ => "application/octet-stream",
                };
                tracing::debug!("SERVING_ASSET: path='{}', type='{}', size={}", path, content_type, asset.data.len());
                let mut builder = axum::response::Response::builder()
                    .header("content-type", content_type);

                // Disable caching for HTML, CSS, and JS to prevent stale UI bundles on client updates
                if path.ends_with(".js") || path.ends_with(".css") || path.ends_with(".html") {
                    builder = builder.header("cache-control", "no-cache, no-store, must-revalidate");
                } else {
                    // Cache assets like images/fonts for up to 1 day
                    builder = builder.header("cache-control", "public, max-age=86400");
                }

                return builder
                    .body(axum::body::Body::from(asset.data))
                    .unwrap();
            }

            // For SPA: if not a file (no extension) or not found, return index.html
            if path.contains('.') {
                tracing::warn!("ASSET_NOT_FOUND: path='{}'", path);
                return axum::response::Response::builder()
                    .status(axum::http::StatusCode::NOT_FOUND)
                    .body(axum::body::Body::empty())
                    .unwrap();
            }

            tracing::debug!("SPA_FALLBACK: path='{}' -> index.html", path);
            let index = Asset::get("index.html").expect("index.html not found");
            axum::response::Response::builder()
                .header("content-type", "text/html; charset=utf-8")
                .header("cache-control", "no-cache, no-store, must-revalidate")
                .body(axum::body::Body::from(index.data))
                .unwrap()
        }))
        .layer(axum::middleware::from_fn(crate::middleware::auth::security_headers))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|request: &axum::http::Request<_>| {
                    let path = request.uri().path();
                    if path == "/api/system/performance" {
                        tracing::Span::none()
                    } else {
                        // Sanitize URI: strip query string from logs to avoid leaking api_key/tokens
                        tracing::info_span!(
                            "request",
                            method = %request.method(),
                            path = %path,
                            version = ?request.version(),
                        )
                    }
                })
                .on_request(|request: &axum::http::Request<_>, span: &tracing::Span| {
                    if !span.is_none() {
                        // Log the path only: query strings may carry Sentry keys/tokens.
                        let path = request.uri().path();
                        tracing::debug!(
                            parent: span,
                            "started processing request: {} {}",
                            request.method(),
                            path
                        );
                    }
                })
                .on_response(|response: &axum::http::Response<_>, latency: std::time::Duration, span: &tracing::Span| {
                    if !span.is_none() {
                        tracing::debug!(
                            parent: span,
                            latency = ?latency,
                            status = %response.status().as_u16(),
                            "finished processing request"
                        );
                    }
                })
        )
        .with_state(state.clone());

    // Seed endpoint only available in debug builds (never shipped to production)
    #[cfg(debug_assertions)]
    let app = app.route("/api/system/seed", post(crate::handlers::seed::seed_test_data)
        .layer(axum::middleware::from_fn_with_state(state.clone(), crate::middleware::auth::auth_middleware))
        .layer(axum::middleware::from_fn(crate::middleware::auth::security_headers)))
        .with_state(state);
    #[cfg(not(debug_assertions))]
    let app = app.with_state(state);
    app
}

#[cfg(test)]
mod router_tests;
