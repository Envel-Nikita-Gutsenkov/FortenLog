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

/// Default administrative session absolute lifetime (seconds): 30 days.
pub const SESSION_ABSOLUTE_TTL_SECS: i64 = 30 * 86_400;

/// Configured idle timeout (seconds) for administrative sessions.
/// Defaults to 7 days so browsers that are closed for a few days stay signed in;
/// configurable via `FORTENLOG_SESSION_IDLE_TIMEOUT_SECS`.
pub fn session_idle_timeout_secs() -> i64 {
    std::env::var("FORTENLOG_SESSION_IDLE_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| *v >= 60 && *v <= SESSION_ABSOLUTE_TTL_SECS)
        .unwrap_or(7 * 86_400)
}

pub async fn security_headers(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let peer_ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip());
    let is_https = client_ip::request_is_https(req.headers(), peer_ip)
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
         style-src 'self' 'unsafe-inline'; \
         font-src 'self'; \
         img-src 'self' data:; \
         connect-src 'self'; \
         object-src 'none'; \
         base-uri 'none'; \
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

/// Resolve the effective admin allowlist. `None` = unrestricted; `Some(empty)`
/// = configured but invalid, which must deny all requests.
fn resolve_admin_allowlist(config: &AuthConfig) -> Option<Vec<client_ip::Cidr>> {
    if let Some(from_env) = client_ip::admin_allowlist_from_env() {
        return Some(from_env);
    }
    let raw: Vec<&str> = config
        .allowed_ips
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if raw.is_empty() || raw.iter().any(|s| *s == "*") {
        return None;
    }
    Some(
        raw.into_iter()
            .filter(|s| *s != "*")
            .filter_map(client_ip::Cidr::parse)
            .collect(),
    )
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

/// CORS policy for public Sentry/PostHog ingestion: permissive origin (SDKs
/// run in browsers) but no credentials. Does not affect authentication and
/// preserves the existing ingestion protocol.
pub async fn ingest_cors(req: Request, next: Next) -> Response {
    use axum::response::IntoResponse;
    let is_preflight = req.method() == axum::http::Method::OPTIONS;
    if is_preflight {
        let mut res = StatusCode::NO_CONTENT.into_response();
        let h = res.headers_mut();
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*".parse().unwrap());
        h.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            "POST, OPTIONS".parse().unwrap(),
        );
        h.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            "content-type, x-sentry-auth, sentry-trace, baggage, authorization"
                .parse()
                .unwrap(),
        );
        h.insert(header::ACCESS_CONTROL_MAX_AGE, "600".parse().unwrap());
        return res;
    }
    let mut response = next.run(req).await;
    response
        .headers_mut()
        .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*".parse().unwrap());
    response
}

/// CORS policy for REST API v1: Bearer-token authenticated browser clients are
/// allowed from any origin, but credentials/cookies are never permitted.
pub async fn v1_cors(req: Request, next: Next) -> Response {
    use axum::response::IntoResponse;
    let is_preflight = req.method() == axum::http::Method::OPTIONS;
    if is_preflight {
        let mut res = StatusCode::NO_CONTENT.into_response();
        let h = res.headers_mut();
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*".parse().unwrap());
        h.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            "GET, POST, PATCH, OPTIONS".parse().unwrap(),
        );
        h.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            "authorization, content-type".parse().unwrap(),
        );
        h.insert(header::ACCESS_CONTROL_MAX_AGE, "600".parse().unwrap());
        return res;
    }
    let mut response = next.run(req).await;
    response
        .headers_mut()
        .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*".parse().unwrap());
    response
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

    // Optional administrative panel IP/CIDR allowlist (never affects ingestion).
    // If the setting is configured but malformed, fail closed and deny access.
    if !is_public_ingest(&path) && path != "/api/system/health" {
        if let Some(admin_allow) = resolve_admin_allowlist(&state.auth_config) {
            if admin_allow.is_empty() || !client_ip::ip_in_cidrs(client_ip, &admin_allow) {
                return Err(StatusCode::NOT_FOUND);
            }
        }
    }

    // CSRF protection for state-changing operations: custom header plus
    // Origin validation for browser requests. Public ingest endpoints are exempt
    // because Sentry/PostHog SDKs cannot set custom headers (and never send cookies).
    // Login endpoints are still subject to Origin validation when a browser
    // supplies an Origin header, which prevents login CSRF.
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
        if !origin_is_allowed(&headers) {
            return Err(StatusCode::FORBIDDEN);
        }
    }

    // Public health endpoint and public ingestion paths bypass admin auth entirely.
    if is_public_path(&path) {
        return Ok(next.run(req).await);
    }

    // Session auth: prefer Bearer session secret, then cookies. Both the
    // `__Host-` prefixed and the legacy cookie name are collected as candidates
    // and tried in order, so a stale cookie of one name never shadows a valid
    // session stored under the other (e.g. after HTTPS settings change).
    let mut candidates: Vec<String> = Vec::new();

    if let Some(bearer) = req
        .headers()
        .get("Authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(|s| s.trim().to_string())
    {
        // API tokens (flpat_) are never administrative sessions.
        if bearer.starts_with("flpat_") {
            return Err(StatusCode::UNAUTHORIZED);
        }
        if !bearer.is_empty() {
            candidates.push(bearer);
        }
    }

    if let Some(cookie_str) = req
        .headers()
        .get(header::COOKIE)
        .and_then(|h| h.to_str().ok())
    {
        let mut host_val: Option<String> = None;
        let mut plain_val: Option<String> = None;
        for cookie in cookie_str.split(';') {
            let cookie = cookie.trim();
            if host_val.is_none() {
                if let Some(val) = cookie.strip_prefix("__Host-forten_sess=") {
                    host_val = Some(val.to_string());
                    continue;
                }
            }
            if plain_val.is_none() {
                if let Some(val) = cookie.strip_prefix("forten_sess=") {
                    plain_val = Some(val.to_string());
                }
            }
        }
        if let Some(v) = host_val {
            candidates.push(v);
        }
        if let Some(v) = plain_val {
            candidates.push(v);
        }
    }

    let current_ip = client_ip::normalize_ip(client_ip).to_string();
    let current_ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("unknown")
        .to_owned();
    let idle_timeout = session_idle_timeout_secs();

    for session_secret in candidates {
        if session_secret.is_empty() || session_secret.len() > 256 {
            continue;
        }
        let session_id = crate::handlers::auth::hash_session_secret(&session_secret);
        let state_clone = state.clone();
        let session_id_clone = session_id.clone();
        let current_ip_clone = current_ip.clone();
        let current_ua_clone = current_ua.clone();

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
                    .map(|s| s == current_ip_clone)
                    .unwrap_or(false);
                let ua_matches = stored_ua.as_deref().unwrap_or("unknown") == current_ua_clone;
                if !ip_matches || !ua_matches {
                    tracing::warn!("Session binding violation rejected");
                    return Ok::<_, StatusCode>(None);
                }
                // Throttle session keep-alive writes to once per minute to avoid
                // turning every authenticated request into a disk write.
                let _ = conn.execute(
                    "UPDATE sessions SET last_active = CURRENT_TIMESTAMP
                     WHERE id = ?1
                     AND (last_active IS NULL OR CAST(strftime('%s', last_active) AS INTEGER) <= unixepoch() - 60)",
                    [&session_id_clone],
                );
            }
            Ok::<_, StatusCode>(data)
        })
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        let Some((username, is_admin, _, _, password_change_required)) = session_data? else {
            continue;
        };

        // If password change is required, block all non-essential routes.
        if password_change_required
            && path != "/api/system/security/password"
            && path != "/api/system/logout"
            && path != "/api/system/me"
        {
            tracing::warn!("Blocked request to '{}' - password change required.", path);
            return Err(StatusCode::FORBIDDEN);
        }

        // General per-user admin API rate limit (atomic fixed window).
        let now = std::time::Instant::now();
        let admin_count = {
            let mut entry = state
                .login_rate_limits
                .entry(format!("admin:{}", username))
                .or_insert((0, now));
            if entry.1.elapsed().as_secs() > 60 {
                *entry = (1, now);
            } else {
                entry.0 = entry.0.saturating_add(1);
            }
            entry.0
        };
        if admin_count > 600 {
            tracing::warn!("Admin API rate limit exceeded for user '{}'", username);
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }

        req.extensions_mut().insert(Claims {
            sub: username,
            is_admin,
            session_id,
            password_change_required,
        });
        return Ok(next.run(req).await);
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
