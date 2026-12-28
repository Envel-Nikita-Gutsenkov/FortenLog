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
        ip_rate_limit: handlers::ingest::RateLimiter::default(),
        login_rate_limits: Arc::new(dashmap::DashMap::new()),
        ingest_rate_limit_10m: handlers::ingest::RateLimiter::default(),
        ingest_rate_limit_day: handlers::ingest::RateLimiter::default(),
        issue_rpm_cache: moka::future::Cache::new(10),
        api_key_rate_limit: handlers::ingest::RateLimiter::default(),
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
        ("POST", "/api/settings/projects"),
        ("GET", "/api/settings/audit"),
        ("POST", "/api/settings/audit/clear"),
        ("GET", "/api/settings/storage"),
        ("GET", "/api/system/events"),
        ("GET", "/api/system/sessions"),
        ("POST", "/api/system/sessions/revoke-others"),
        ("GET", "/api/system/backups"),
        ("POST", "/api/system/backups"),
        ("POST", "/api/system/backups/test.db/restore"),
        ("DELETE", "/api/system/backups/test.db"),
        ("GET", "/api/system/api-keys"),
        ("POST", "/api/system/api-keys"),
        ("DELETE", "/api/system/api-keys/1"),
        ("PUT", "/api/system/api-keys/1"),
        ("POST", "/api/system/api-keys/1/rotate"),
        ("GET", "/api/dashboard/stats"),
        ("POST", "/api/dashboard/query"),
        ("POST", "/api/dashboard/metric"),
        ("GET", "/api/dashboard/metrics/catalog"),
        ("GET", "/api/dashboards"),
        ("POST", "/api/dashboards"),
        ("DELETE", "/api/dashboards/x"),
        ("GET", "/api/projects/p1/issues/i1"),
        ("PUT", "/api/projects/p1/issues/i1"),
        ("DELETE", "/api/projects/p1/issues/i1"),
        ("GET", "/api/projects/p1/issues/i1/events"),
        ("GET", "/api/projects/p1/issues/i1/export"),
        ("POST", "/api/issues/clear/p1"),
        ("GET", "/api/explorer/query"),
        ("GET", "/api/explorer/export"),
        ("POST", "/api/system/maintenance/compress"),
        ("GET", "/api/uptime"),
        ("POST", "/api/uptime"),
        ("DELETE", "/api/uptime/m1"),
        ("GET", "/api/uptime/m1/logs"),
        ("GET", "/api/system/performance"),
        ("GET", "/api/system/export/csv"),
        ("POST", "/api/system/seed"),
        ("GET", "/api/ai/config"),
        ("POST", "/api/ai/config"),
        ("GET", "/api/ai/providers"),
        ("GET", "/api/ai/models"),
        ("POST", "/api/ai/models"),
        ("POST", "/api/ai/test"),
        ("GET", "/api/ai/status"),
        ("GET", "/api/ai/usage"),
        ("GET", "/api/ai/chats"),
        ("POST", "/api/ai/chats"),
        ("GET", "/api/ai/chats/x"),
        ("DELETE", "/api/ai/chats/x"),
        ("POST", "/api/ai/chats/x/clear"),
        ("GET", "/api/ai/chats/x/messages"),
        ("POST", "/api/ai/chats/x/messages"),
        ("GET", "/api/ai/proposals"),
        ("POST", "/api/ai/proposals/x/accept"),
        ("POST", "/api/ai/proposals/x/reject"),
        ("POST", "/api/ai/proposals/x/revert"),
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
    let response = app.oneshot(health).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(!response.headers().contains_key("set-cookie"));
    let body = axum::body::to_bytes(response.into_body(), 128).await.unwrap();
    assert_eq!(&body[..], br#"{"status":"ok"}"#);
    drop(db);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn unknown_api_and_traversal_paths_do_not_fall_back_to_spa() {
    let dir = std::env::temp_dir().join(format!("fl_spa_{}", uuid::Uuid::new_v4()));
    let (db, state) = test_state(&dir);
    let app = build_router(state);
    for path in [
        "/api/does-not-exist",
        "/v1/does-not-exist",
        "/api/projects/p/issues",
        "/js/%2e%2e/%2e%2e/etc/passwd",
    ] {
        let req = Request::get(path).body(Body::empty()).unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        if path.starts_with("/api/") || path.starts_with("/v1/") {
            assert_eq!(
                response.headers().get("content-type").and_then(|v| v.to_str().ok()),
                Some("application/json"),
                "{path}"
            );
        }
    }
    // SPA client-side route still serves the shell.
    let req = Request::get("/issues").body(Body::empty()).unwrap();
    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .starts_with("text/html"));
    drop(db);
    let _ = std::fs::remove_dir_all(dir);
}

#[path = "route_policy.rs"]
mod route_policy;

fn test_state(dir: &std::path::Path) -> (Arc<FortenDb>, Arc<AppState>) {
    let db = Arc::new(FortenDb::new(dir).unwrap());
    let state = Arc::new(AppState {
        ingest_tx: mpsc::channel(1).0,
        session_tx: mpsc::channel(1).0,
        stack_cache: moka::sync::Cache::new(10),
        ip_rate_limit: handlers::ingest::RateLimiter::default(),
        login_rate_limits: Arc::new(dashmap::DashMap::new()),
        ingest_rate_limit_10m: handlers::ingest::RateLimiter::default(),
        ingest_rate_limit_day: handlers::ingest::RateLimiter::default(),
        issue_rpm_cache: moka::future::Cache::new(10),
        api_key_rate_limit: handlers::ingest::RateLimiter::default(),
        db_manager: db.clone(),
        auth_config: middleware::auth::AuthConfig {
            allowed_ips: vec!["*".into()],
            stealth_mode: false,
        },
        metrics: Arc::new(handlers::ingest::IngestionPerformanceMetrics::new()),
    });
    (db, state)
}

/// Create a session row directly and return its raw secret.
fn seed_session(
    db: &FortenDb,
    username: &str,
    issued_offset_secs: i64,
    revoked: bool,
    password_change_required: bool,
) -> String {
    let conn = db.get_system_conn().unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO users (username, password_hash, is_admin, password_change_required)
         VALUES (?1, 'x', 1, ?2)",
        rusqlite::params![username, password_change_required as i32],
    )
    .unwrap();
    conn.execute(
        "UPDATE users SET password_change_required = ?2 WHERE username = ?1",
        rusqlite::params![username, password_change_required as i32],
    )
    .unwrap();
    let secret = handlers::auth::generate_session_secret();
    let id = handlers::auth::hash_session_secret(&secret);
    conn.execute(
        "INSERT INTO sessions (id, username, ip, user_agent, issued_at, is_revoked)
         VALUES (?1, ?2, '0.0.0.0', 'unknown', unixepoch() + ?3, ?4)",
        rusqlite::params![id, username, issued_offset_secs, revoked as i32],
    )
    .unwrap();
    secret
}

#[tokio::test]
async fn session_expiry_revocation_and_logout() {
    let dir = std::env::temp_dir().join(format!("fl_sess_{}", uuid::Uuid::new_v4()));
    let (db, state) = test_state(&dir);
    let app = build_router(state);

    // Expired absolute TTL -> 401
    let old = seed_session(
        &db,
        "olduser",
        -(crate::middleware::auth::SESSION_ABSOLUTE_TTL_SECS + 1),
        false,
        false,
    );
    let req = Request::get("/api/system/me")
        .header("Cookie", format!("__Host-forten_sess={old}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::UNAUTHORIZED);

    // Revoked -> 401
    let revoked = seed_session(&db, "revuser", 0, true, false);
    let req = Request::get("/api/system/me")
        .header("Authorization", format!("Bearer {revoked}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::UNAUTHORIZED);

    // Valid -> 200 and security headers present
    let valid = seed_session(&db, "admin", 0, false, false);
    let req = Request::get("/api/system/me")
        .header("Cookie", format!("__Host-forten_sess={valid}"))
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers();
    assert_eq!(headers.get("x-frame-options").unwrap(), "DENY");
    let csp = headers.get("content-security-policy").unwrap().to_str().unwrap();
    assert!(csp.contains("script-src 'self'"));
    assert!(!csp.contains("unsafe-inline;"));
    assert!(!csp.contains("unsafe-eval"));
    assert!(csp.contains("base-uri 'none'"));
    assert!(!csp.contains("fonts.googleapis"));
    assert!(!csp.contains("fonts.gstatic"));
    assert!(headers.get("cache-control").unwrap().to_str().unwrap().contains("no-store"));

    // Logout revokes session in DB; subsequent request rejected
    let req = Request::post("/api/system/logout")
        .header("Cookie", format!("__Host-forten_sess={valid}"))
        .header("X-FortenLog-Request", "1")
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let req = Request::get("/api/system/me")
        .header("Authorization", format!("Bearer {valid}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.oneshot(req).await.unwrap().status(), StatusCode::UNAUTHORIZED);

    drop(db);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn forced_password_change_restricts_admin_access() {
    let dir = std::env::temp_dir().join(format!("fl_pwchg_{}", uuid::Uuid::new_v4()));
    let (db, state) = test_state(&dir);
    let app = build_router(state);
    let secret = seed_session(&db, "forced", 0, false, true);
    let req = Request::get("/api/system/settings")
        .header("Cookie", format!("__Host-forten_sess={secret}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);
    // Health and login still accessible
    let req = Request::get("/api/system/health").body(Body::empty()).unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::OK);
    // Public ingestion/router remains unauthenticated
    let req = Request::builder()
        .method("OPTIONS")
        .uri("/api/anyproject/envelope/")
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(response.headers().get("access-control-allow-origin").unwrap(), "*");
    // API token is never accepted as admin session
    let req = Request::get("/api/system/me")
        .header("Authorization", format!("Bearer flpat_{}", "a".repeat(64)))
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.oneshot(req).await.unwrap().status(), StatusCode::UNAUTHORIZED);
    drop(db);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn login_ip_rate_limit_returns_429() {
    let dir = std::env::temp_dir().join(format!("fl_rl_{}", uuid::Uuid::new_v4()));
    let (db, state) = test_state(&dir);
    state.login_rate_limits.insert("login:127.0.0.1".to_string(), (11, std::time::Instant::now()));
    let app = build_router(state);
    let addr: std::net::SocketAddr = "127.0.0.1:5555".parse().unwrap();
    let req = Request::post("/api/system/login")
        .extension(axum::extract::ConnectInfo(addr))
        .header("Content-Type", "application/json")
        .body(Body::from(r#"{"username":"admin","password":"wrong"}"#))
        .unwrap();
    assert_eq!(app.oneshot(req).await.unwrap().status(), StatusCode::TOO_MANY_REQUESTS);
    drop(db);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn project_access_isolation_for_non_admin() {
    let dir = std::env::temp_dir().join(format!("fl_iso_{}", uuid::Uuid::new_v4()));
    let (db, state) = test_state(&dir);
    use handlers::auth::{Claims, check_project_access};
    let claims = Claims {
        sub: "alice".into(),
        is_admin: false,
        session_id: "nonce".into(),
        password_change_required: false,
    };
    db.get_system_conn()
        .unwrap()
        .execute(
            "INSERT INTO users (username, password_hash, allowed_projects) VALUES ('alice', 'x', 'p1, p2')",
            [],
        )
        .unwrap();
    assert!(check_project_access(&state, &claims, "p1").await);
    assert!(check_project_access(&state, &claims, "p2").await);
    assert!(!check_project_access(&state, &claims, "p3").await);
    assert!(!check_project_access(&state, &claims, "all").await);
    let admin = Claims { is_admin: true, ..claims };
    assert!(check_project_access(&state, &admin, "p3").await);
    drop(db);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn login_origin_and_csrf_protection() {
    let dir = std::env::temp_dir().join(format!("fl_csrf_{}", uuid::Uuid::new_v4()));
    let (db, state) = test_state(&dir);
    let app = build_router(state);

    // Login CSRF: malicious browser Origin is rejected before touching Argon2.
    let req = Request::post("/api/system/login")
        .header("Content-Type", "application/json")
        .header("Origin", "https://evil.example")
        .body(Body::from(r#"{"username":"nobody","password":"wrong"}"#))
        .unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);

    // Null Origin is rejected as well.
    let req = Request::post("/api/system/login")
        .header("Content-Type", "application/json")
        .header("Origin", "null")
        .body(Body::from(r#"{"username":"nobody","password":"wrong"}"#))
        .unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);

    // Same-origin browser login is allowed to reach the handler (invalid creds -> 401).
    let req = Request::post("/api/system/login")
        .header("Content-Type", "application/json")
        .header("Host", "panel.example")
        .header("Origin", "https://panel.example")
        .body(Body::from(r#"{"username":"nobody","password":"wrong"}"#))
        .unwrap();
    let status = app.clone().oneshot(req).await.unwrap().status();
    assert!(status == StatusCode::UNAUTHORIZED || status == StatusCode::TOO_MANY_REQUESTS, "unexpected {status}");

    // Authenticated state-changing requests require the custom CSRF header.
    let secret = seed_session(&db, "admin", 0, false, false);
    let req = Request::post("/api/system/settings")
        .header("Cookie", format!("__Host-forten_sess={secret}"))
        .header("Content-Type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);

    // Header present but cross-origin browser request is still rejected.
    let req = Request::post("/api/system/settings")
        .header("Cookie", format!("__Host-forten_sess={secret}"))
        .header("X-FortenLog-Request", "1")
        .header("Origin", "https://evil.example")
        .header("Content-Type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    assert_eq!(app.oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);

    drop(db);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn malformed_admin_allowlist_fails_closed() {
    let dir = std::env::temp_dir().join(format!("fl_allow_{}", uuid::Uuid::new_v4()));
    let (db, mut state) = test_state(&dir);
    Arc::get_mut(&mut state).unwrap().auth_config = middleware::auth::AuthConfig {
        allowed_ips: vec!["not-an-ip".into()],
        stealth_mode: false,
    };
    let app = build_router(state);

    // Even login is denied when the allowlist is configured but invalid.
    let req = Request::get("/api/system/me").body(Body::empty()).unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::NOT_FOUND);
    let req = Request::post("/api/system/login")
        .header("Content-Type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::NOT_FOUND);
    // Health and public ingestion stay available.
    let req = Request::get("/api/system/health").body(Body::empty()).unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::OK);
    let req = Request::post("/api/p1/envelope/")
        .header("Content-Type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let status = app.oneshot(req).await.unwrap().status();
    assert_ne!(status, StatusCode::NOT_FOUND);

    drop(db);
    let _ = std::fs::remove_dir_all(dir);
}
