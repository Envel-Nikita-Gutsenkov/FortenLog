use axum::{
    extract::{ConnectInfo, Request, State},
    http::{header, StatusCode},
    middleware::Next,
    response::Response,
};
use std::net::SocketAddr;
use std::sync::Arc;
use crate::handlers::ingest::AppState;
use crate::handlers::auth::Claims;
use crate::middleware::client_ip;

#[derive(Clone, serde::Deserialize)]
pub struct AuthConfig {
    pub allowed_ips: Vec<String>,
    pub stealth_mode: bool,
}

/// Default administrative session absolute lifetime (seconds): 24 hours.
pub const SESSION_ABSOLUTE_TTL_SECS: i64 = 86_400;

/// Configured idle timeout (seconds) for administrative sessions.
/// Defaults to 2 hours; configurable via `FORTENLOG_SESSION_IDLE_TIMEOUT_SECS`.
pub fn session_idle_timeout_secs() -> i64 {
    std::env::var("FORTENLOG_SESSION_IDLE_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| *v >= 60 && *v <= SESSION_ABSOLUTE_TTL_SECS)
        .unwrap_or(7200)
}

pub async fn security_headers(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let is_https = req
        .headers()
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(',').next().map(|p| p.trim().eq_ignore_ascii_case("https")).unwrap_or(false))
        .unwrap_or(false)
        || std::env::var("FORTENLOG_COOKIE_SECURE")
            .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false)
        || std::env::var("FORTENLOG_PUBLIC_ORIGIN")
            .map(|v| v.to_ascii_lowercase().starts_with("https://"))
            .unwrap_or(false);

    let mut response = next.run(req).await;
    let headers = response.headers_mut();

    // HSTS only when the deployment actually terminates HTTPS.
    if is_https {
        headers.insert(
            header::STRICT_TRANSPORT_SECURITY,
            "max-age=31536000; includeSubDomains; preload".parse().unwrap(),
        );
    }

    // Prevent MIME-sniffing attacks
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());

    // Anti-clickjacking
    headers.insert(header::X_FRAME_OPTIONS, "DENY".parse().unwrap());

    // Permissions Policy: disable dangerous browser APIs
    headers.insert(
        "Permissions-Policy",
        "camera=(), microphone=(), geolocation=(), payment=(), usb=()".parse().unwrap(),
    );

    // Referrer Policy: don't leak URLs in Referer header
    headers.insert(
        "Referrer-Policy",
        "strict-origin-when-cross-origin".parse().unwrap(),
    );

    // Content Security Policy.
    // All event handlers are bound via addEventListener so inline scripts are not needed.
    // Inline styles are still used by the existing UI components; style-src keeps
    // 'unsafe-inline' only for styles (no script execution risk) and Google Fonts.
    headers.insert(
        "Content-Security-Policy",
        "default-src 'self'; \
         script-src 'self'; \
         style-src 'self' 'unsafe-inline' https://fonts.googleapis.com; \
         font-src 'self' https://fonts.gstatic.com data:; \
         img-src 'self' data:; \
         connect-src 'self'; \
         object-src 'none'; \
         base-uri 'self'; \
         form-action 'self'; \
         frame-ancestors 'none';"
            .parse()
            .unwrap(),
    );

    // Unique request ID for correlation and incident forensics
    let request_id = uuid::Uuid::new_v4().to_string();
    if let Ok(val) = request_id.parse() {
        headers.insert("X-Request-ID", val);
    }

    // Prevent sensitive API data from being cached by proxies/CDNs
    if path.starts_with("/api/") || path.starts_with("/v1/") {
        headers.insert(
            header::CACHE_CONTROL,
            "no-store, no-cache, must-revalidate, private".parse().unwrap(),
        );
        headers.insert("Pragma", "no-cache".parse().unwrap());
    } else {
        headers.insert(
            header::CACHE_CONTROL,
            "no-cache, must-revalidate".parse().unwrap(),
        );
    }

    response
}

fn is_public_path(path: &str) -> bool {
    path == "/api/system/login"
        || path == "/api/system/health"
        // Mock WebAuthn login endpoints (handlers enforce FORTENLOG_ALLOW_MOCK_WEBAUTHN).
        || path == "/api/system/webauthn/login/start"
        || path == "/api/system/webauthn/login/finish"
        || (path.starts_with("/api/") && path.ends_with("/envelope/"))
        || path == "/capture"
        || path == "/capture/"
        || path == "/batch"
        || path == "/batch/"
}

fn is_public_ingest(path: &str) -> bool {
    (path.starts_with("/api/") && path.ends_with("/envelope/"))
        || path == "/capture"
        || path == "/capture/"
        || path == "/batch"
        || path == "/batch/"
}

fn origin_is_allowed(headers: &axum::http::HeaderMap) -> bool {
    let Some(origin) = headers.get("origin").and_then(|v| v.to_str().ok()) else {
        // Non-browser clients do not send Origin; CSRF header check still applies.
        return true;
    };
    let origin = origin.trim();
    if origin.eq_ignore_ascii_case("null") || origin.is_empty() {
        return false;
    }
    // Compare the origin's authority with the Host header (same-origin).
    let authority = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"));
    let Some(authority) = authority else {
        return false;
    };
    let authority = authority.trim_end_matches('/');
    if let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) {
        if authority.eq_ignore_ascii_case(host.trim()) {
            return true;
        }
    }
    if let Ok(public_origin) = std::env::var("FORTENLOG_PUBLIC_ORIGIN") {
        if !public_origin.is_empty() && origin.eq_ignore_ascii_case(public_origin.trim_end_matches('/')) {
            return true;
        }
    }
    false
}

pub async fn auth_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let path = req.uri().path().to_string();
    let method = req.method().clone();
    let headers = req.headers().clone();
    let socket_ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip());
    let client_ip = client_ip::client_ip_from_parts(&headers, socket_ip);

    // Public health endpoint and public ingestion paths bypass admin auth entirely.
    if is_public_path(&path) {
        return Ok(next.run(req).await);
    }

    // Optional administrative panel IP/CIDR allowlist (never affects ingestion).
    let env_allow = client_ip::admin_allowed_ips();
    let fallback_allow: Vec<client_ip::Cidr> = state
        .auth_config
        .allowed_ips
        .iter()
        .filter(|v| v.as_str() != "*")
        .filter_map(|v| client_ip::Cidr::parse(v))
        .collect();
    let admin_allow = if env_allow.is_empty() { fallback_allow } else { env_allow };
    if !admin_allow.is_empty() && !client_ip::ip_in_cidrs(client_ip, &admin_allow) {
        return Err(StatusCode::NOT_FOUND);
    }

    // CSRF protection for all state-changing operations: custom header plus
    // Origin validation for browser requests. Public ingest endpoints are exempt
    // because Sentry/PostHog SDKs cannot set custom headers.
    if method != axum::http::Method::GET
        && method != axum::http::Method::HEAD
        && method != axum::http::Method::OPTIONS
        && !is_public_ingest(&path)
    {
        let login_endpoint = path == "/api/system/login"
            || path == "/api/system/webauthn/login/start"
            || path == "/api/system/webauthn/login/finish";
        if !login_endpoint && headers.get("X-FortenLog-Request").is_none() {
            return Err(StatusCode::FORBIDDEN);
        }
        if !login_endpoint && !origin_is_allowed(&headers) {
            return Err(StatusCode::FORBIDDEN);
        }
    }

    // Session auth: prefer cookie, fall back to Bearer session secret.
    let mut session_secret = req
        .headers()
        .get("Authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(|s| s.trim().to_string());

    // API tokens (flpat_) are never administrative sessions.
    if session_secret
        .as_deref()
        .map(|s| s.starts_with("flpat_"))
        .unwrap_or(false)
    {
        return Err(StatusCode::UNAUTHORIZED);
    }

    if session_secret.is_none() {
        if let Some(cookie_str) = req
            .headers()
            .get(header::COOKIE)
            .and_then(|h| h.to_str().ok())
        {
            let mut fallback = None;
            for cookie in cookie_str.split(';') {
                let cookie = cookie.trim();
                if let Some(val) = cookie.strip_prefix("__Host-forten_sess=") {
                    session_secret = Some(val.to_string());
                    break;
                }
                if let Some(val) = cookie.strip_prefix("forten_sess=") {
                    fallback = Some(val.to_string());
                }
            }
            if session_secret.is_none() {
                session_secret = fallback;
            }
        }
    }

    if let Some(session_secret) = session_secret {
        if session_secret.is_empty() || session_secret.len() > 256 {
            return Err(StatusCode::UNAUTHORIZED);
        }
        let session_id = crate::handlers::auth::hash_session_secret(&session_secret);
        let current_ip = client_ip::normalize_ip(client_ip).to_string();
        let current_ua = headers
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("unknown")
            .to_owned();
        let idle_timeout = session_idle_timeout_secs();
        let state_clone = state.clone();
        let session_id_clone = session_id.clone();

        let session_data = tokio::task::spawn_blocking(move || {
            let conn = state_clone
                .db_manager
                .get_system_conn()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let data = conn
                .query_row(
                    "SELECT s.username, u.is_admin, s.ip, s.user_agent, u.password_change_required \
                     FROM sessions s JOIN users u ON s.username = u.username \
                     WHERE s.id = ?1 AND s.is_revoked = 0 \
                     AND s.issued_at > unixepoch() - ?2 AND s.issued_at <= unixepoch() \
                     AND (s.last_active IS NULL OR CAST(strftime('%s', s.last_active) AS INTEGER) > unixepoch() - ?3)",
                    rusqlite::params![&session_id_clone, SESSION_ABSOLUTE_TTL_SECS, idle_timeout],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, i32>(1)? == 1,
                            row.get::<_, Option<String>>(2)?,
                            row.get::<_, Option<String>>(3)?,
                            row.get::<_, i32>(4)? == 1,
                        ))
                    },
                )
                .ok();

            if let Some((_, _, stored_ip, stored_ua, _)) = &data {
                let stored_ip_norm = stored_ip
                    .as_deref()
                    .and_then(|s| s.parse::<std::net::IpAddr>().ok())
                    .map(client_ip::normalize_ip)
                    .map(|ip| ip.to_string());
                let ip_matches = stored_ip_norm
                    .as_deref()
                    .map(|s| s == current_ip)
                    .unwrap_or(false);
                let ua_matches = stored_ua.as_deref().unwrap_or("unknown") == current_ua;
                if !ip_matches || !ua_matches {
                    tracing::warn!("Session binding violation rejected");
                    return Err(StatusCode::UNAUTHORIZED);
                }
                let _ = conn.execute(
                    "UPDATE sessions SET last_active = CURRENT_TIMESTAMP WHERE id = ?1",
                    [&session_id_clone],
                );
            }
            Ok::<_, StatusCode>(data)
        })
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        if let Some((username, is_admin, _, _, password_change_required)) = session_data? {
            // If password change is required, block all non-essential routes.
            if password_change_required
                && path != "/api/system/security/password"
                && path != "/api/system/logout"
                && path != "/api/system/me"
            {
                tracing::warn!("Blocked request to '{}' - password change required.", path);
                return Err(StatusCode::FORBIDDEN);
            }

            req.extensions_mut().insert(Claims {
                sub: username,
                is_admin,
                session_id,
                password_change_required,
            });
            return Ok(next.run(req).await);
        }
    }

    // Stealth mode: return 404 instead of 401 to hide the admin panel existence
    if state.auth_config.stealth_mode || client_ip::stealth_mode_enabled() {
        Err(StatusCode::NOT_FOUND)
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

pub fn mask_ip(ip: &str) -> String {
    client_ip::mask_ip(ip)
}
