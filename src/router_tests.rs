use super::*;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use tower::ServiceExt;

#[tokio::test]
async fn admin_routes_require_active_session() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let db = Arc::new(FortenDb::new(&dir).unwrap());
    let app = build_router(Arc::new(AppState {
        ingest_tx: mpsc::channel(1).0,
        session_tx: mpsc::channel(1).0,
        stack_cache: moka::sync::Cache::new(10),
        ip_rate_limit: moka::future::Cache::new(10),
        ingest_rate_limit_10m: moka::future::Cache::new(10),
        ingest_rate_limit_day: moka::future::Cache::new(10),
        issue_rpm_cache: moka::future::Cache::new(10),
        api_key_rate_limit: moka::future::Cache::new(10),
        db_manager: db.clone(),
        auth_config: middleware::auth::AuthConfig {
            allowed_ips: vec!["*".into()],
            stealth_mode: false,
        },
        metrics: Arc::new(handlers::ingest::IngestionPerformanceMetrics::new()),
    }));
    for (method, path) in [
        ("GET", "/api/system/settings"),
        ("POST", "/api/system/settings"),
        ("GET", "/api/users"),
        ("POST", "/api/users"),
        ("PUT", "/api/users/alice/role"),
        ("POST", "/api/users/alice/reset-password"),
        ("DELETE", "/api/users/alice"),
        ("GET", "/api/settings/projects"),
        ("GET", "/api/settings/audit"),
        ("GET", "/api/system/events"),
        ("GET", "/api/system/sessions"),
        ("GET", "/api/system/backups"),
        ("GET", "/api/system/api-keys"),
        ("POST", "/api/system/api-keys"),
        ("DELETE", "/api/system/api-keys/1"),
    ] {
        // Satisfy the CSRF check so only the session policy can reject the request.
        let req = Request::builder()
            .method(method)
            .uri(path)
            .header("X-FortenLog-Request", "1")
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "{method} {path}"
        );
    }
    for (header, value) in [
        ("Cookie", "__Host-forten_sess=unknown"),
        ("Authorization", "Bearer unknown"),
    ] {
        let req = Request::get("/api/system/me")
            .header(header, value)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(req).await.unwrap().status(),
            StatusCode::UNAUTHORIZED,
            "{header}"
        );
    }
    let health = Request::get("/api/system/health")
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.oneshot(health).await.unwrap().status(), StatusCode::OK);
    drop(db);
    std::fs::remove_dir_all(dir).unwrap();
}
