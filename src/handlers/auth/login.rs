use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::OnceLock;
use crate::handlers::ingest::AppState;
use argon2::{PasswordHash, PasswordVerifier};
use crate::security::{get_login_delay, verify_and_maybe_rehash, MAX_LOGIN_DELAY_SECS};
use sha2::{Digest, Sha256};
use axum as ax_auth; // Alias to avoid confusion with internal modules

#[derive(Deserialize)]
pub struct LoginRequest {
    pub username: Option<String>,
    pub password: String,
}

#[derive(Serialize)]
pub struct LoginResponse {
    pub success: bool,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password_change_required: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Claims {
    pub sub: String,
    pub is_admin: bool,
    /// Identifier stored in the sessions table (hash of the cookie secret,
    /// never the raw session secret itself).
    pub session_id: String,
    pub password_change_required: bool,
}

/// Generate a 256-bit cryptographically secure session secret (64 hex chars).
pub fn generate_session_secret() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Hash a session secret for storage/lookup. The raw secret is only ever sent
/// to the client (cookie) and never stored in the database.
pub fn hash_session_secret(secret: &str) -> String {
    let mut h = Sha256::new();
    h.update(secret.as_bytes());
    format!("{:x}", h.finalize())
}

/// Insert a new session row and return the raw secret to hand to the client.
pub fn create_session(
    conn: &rusqlite::Connection,
    username: &str,
    ip: &str,
    user_agent: &str,
) -> rusqlite::Result<String> {
    let secret = generate_session_secret();
    let id = hash_session_secret(&secret);
    conn.execute(
        "INSERT INTO sessions (id, username, ip, user_agent, issued_at) VALUES (?1, ?2, ?3, ?4, unixepoch())",
        rusqlite::params![id, username, ip, user_agent],
    )?;
    Ok(secret)
}

/// Revoke all sessions for a username, optionally preserving one session id.
pub fn revoke_user_sessions(
    conn: &rusqlite::Connection,
    username: &str,
    except_id: Option<&str>,
) -> rusqlite::Result<usize> {
    match except_id {
        Some(id) => conn.execute(
            "UPDATE sessions SET is_revoked = 1 WHERE username = ?1 AND id != ?2",
            rusqlite::params![username, id],
        ),
        None => conn.execute(
            "UPDATE sessions SET is_revoked = 1 WHERE username = ?1",
            rusqlite::params![username],
        ),
    }
}

/// Build the Set-Cookie value for a freshly created session.
/// Uses the `__Host-` prefix only when the cookie is Secure (required by browsers).
pub fn session_cookie_header(secret: &str, secure: bool) -> String {
    let name = if secure { "__Host-forten_sess" } else { "forten_sess" };
    let max_age = crate::middleware::auth::SESSION_ABSOLUTE_TTL_SECS;
    if secure {
        format!(
            "{}={}; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age={}",
            name, secret, max_age
        )
    } else {
        format!(
            "{}={}; HttpOnly; SameSite=Strict; Path=/; Max-Age={}",
            name, secret, max_age
        )
    }
}

/// All Set-Cookie values for a fresh login: sets the active session cookie and
/// clears the alternate cookie name so a stale cookie from an earlier
/// deployment (Secure vs non-Secure) can never shadow the new session.
pub fn session_cookie_headers(secret: &str, secure: bool) -> Vec<String> {
    let mut values = vec![session_cookie_header(secret, secure)];
    if secure {
        values.push(
            "forten_sess=; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=0".to_string(),
        );
    } else {
        // Over HTTPS browsers accept a Secure cookie deletion even if the app
        // itself did not detect TLS termination (e.g. no trusted proxy config).
        values.push(
            "__Host-forten_sess=; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=0".to_string(),
        );
    }
    values
}

/// Set-Cookie values that remove both the modern and legacy session cookies.
pub fn clear_session_cookies(secure: bool) -> Vec<String> {
    let mut values = Vec::new();
    let sec = if secure { "; Secure" } else { "" };
    values.push(format!(
        "__Host-forten_sess=; HttpOnly{}; SameSite=Strict; Path=/; Max-Age=0",
        sec
    ));
    values.push(format!(
        "forten_sess=; HttpOnly{}; SameSite=Strict; Path=/; Max-Age=0",
        sec
    ));
    values
}

/// Global concurrency limiter for Argon2 hashing/verification.
fn argon2_semaphore() -> &'static Arc<tokio::sync::Semaphore> {
    static SEM: OnceLock<Arc<tokio::sync::Semaphore>> = OnceLock::new();
    SEM.get_or_init(|| {
        let permits = std::env::var("FORTENLOG_ARGON2_MAX_CONCURRENT")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|v| *v >= 1 && *v <= 128)
            .unwrap_or(4);
        Arc::new(tokio::sync::Semaphore::new(permits))
    })
}

const DUMMY_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHRzb21lc2FsdA$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

fn dummy_verify() {
    if let Ok(h) = PasswordHash::new(DUMMY_HASH) {
        let _ = argon2::Argon2::default().verify_password(b"timing-equalizer", &h);
    }
}

pub async fn login(
    State(state): State<Arc<AppState>>,
    client_ctx: crate::handlers::auth::ClientContext,
    Json(payload): Json<LoginRequest>,
) -> impl IntoResponse {
    let ip = client_ctx.ip;
    let user_agent = client_ctx.user_agent;
    let is_https = client_ctx.is_https;

    // Global IP Rate Limit for Login (10 attempts per minute, atomic window).
    {
        let now = std::time::Instant::now();
        let count = {
            let mut entry = state
                .login_rate_limits
                .entry(format!("login:{}", ip))
                .or_insert((0, now));
            if entry.1.elapsed().as_secs() > 60 {
                *entry = (1, now);
            } else {
                entry.0 = entry.0.saturating_add(1);
            }
            entry.0
        };
        if state.login_rate_limits.len() > 20_000 {
            let cutoff = std::time::Duration::from_secs(60);
            state.login_rate_limits.retain(|_, v| v.1.elapsed() < cutoff);
        }

        if count > 10 {
            crate::handlers::settings_audit::write_audit(
                &state.db_manager,
                "anonymous",
                "LOGIN_RATE_LIMITED",
                &format!("ip={}", crate::middleware::client_ip::mask_ip(&ip)),
            );
            return (
                StatusCode::TOO_MANY_REQUESTS,
                Json(LoginResponse {
                    success: false,
                    error: Some("Too many login attempts. Please wait a minute.".to_string()),
                    password_change_required: None,
                }),
            )
                .into_response();
        }
    }

    let username = payload.username.unwrap_or_else(|| "admin".to_string());
    if username.len() > 128 {
        return (
            StatusCode::UNAUTHORIZED,
            Json(LoginResponse {
                success: false,
                error: Some("Invalid username or password".to_string()),
                password_change_required: None,
            }),
        )
            .into_response();
    }
    let password = payload.password;
    let masked_ip = crate::middleware::client_ip::mask_ip(&ip);

    // Bound the number of concurrent Argon2 operations so login attempts cannot
    // exhaust server CPU.
    let permit = match tokio::time::timeout(
        std::time::Duration::from_secs(10),
        argon2_semaphore().clone().acquire_owned(),
    )
    .await
    {
        Ok(Ok(p)) => p,
        _ => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(LoginResponse {
                    success: false,
                    error: Some("Service temporarily unavailable".to_string()),
                    password_change_required: None,
                }),
            )
                .into_response()
        }
    };

    let state_clone = state.clone();
    let username_clone = username.clone();
    let ip_clone = ip.clone();
    let ip_masked_clone = masked_ip.clone();
    let ua_clone = user_agent.clone();

    let auth_result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let conn = state_clone
            .db_manager
            .get_system_conn()
            .map_err(|_| ("Internal Server Error".to_string(), 0u64))?;

        let user_info = conn
            .query_row(
                "SELECT password_hash, is_admin, failed_attempts, locked_until, password_change_required FROM users WHERE username = ?1",
                [username_clone.clone()],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i32>(1)? == 1,
                        row.get::<_, u32>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, i32>(4)? == 1,
                    ))
                },
            )
            .ok();

        if let Some((hash, is_admin, _failed_attempts, _locked_until, password_change_required)) = user_info {
            let verified = verify_and_maybe_rehash(&password, &hash);

            if let Some((true, new_hash)) = verified {
                // Reset counters atomically and record login time. If the hash
                // needed upgrading, persist the new Argon2id hash in the same update.
                let update = match new_hash {
                    Some(new_hash) => conn.execute(
                        "UPDATE users SET password_hash = ?1, failed_attempts = 0, locked_until = NULL, last_login_at = CURRENT_TIMESTAMP WHERE username = ?2",
                        rusqlite::params![new_hash, username_clone],
                    ),
                    None => conn.execute(
                        "UPDATE users SET failed_attempts = 0, locked_until = NULL, last_login_at = CURRENT_TIMESTAMP WHERE username = ?1",
                        rusqlite::params![username_clone],
                    ),
                };
                if update.is_err() {
                    return Err(("Internal Server Error".to_string(), 0u64));
                }

                let secret = match create_session(&conn, &username_clone, &ip_clone, &ua_clone) {
                    Ok(s) => s,
                    Err(_) => return Err(("Internal Server Error".to_string(), 0u64)),
                };
                // Record login history (masked IP only).
                let _ = conn.execute(
                    "INSERT INTO login_history (id, username, ip, status, user_agent) VALUES (?1, ?2, ?3, ?4, ?5)",
                    rusqlite::params![
                        uuid::Uuid::new_v4().to_string(),
                        username_clone,
                        ip_masked_clone,
                        "success",
                        ua_clone
                    ],
                );
                Ok((secret, is_admin, password_change_required))
            } else {
                // Atomic increment of failed attempts; never lock out a correct password.
                let new_failed: u32 = conn
                    .query_row(
                        "UPDATE users SET failed_attempts = failed_attempts + 1 WHERE username = ?1 RETURNING failed_attempts",
                        [&username_clone],
                        |row| row.get(0),
                    )
                    .unwrap_or(1);
                let delay = get_login_delay(new_failed);
                let capped = delay.num_seconds().min(MAX_LOGIN_DELAY_SECS);
                if delay.num_seconds() > 0 {
                    let _ = conn.execute(
                        "UPDATE users SET locked_until = ?1 WHERE username = ?2",
                        rusqlite::params![
                            (chrono::Utc::now() + chrono::Duration::seconds(capped)).to_rfc3339(),
                            username_clone
                        ],
                    );
                }
                let _ = conn.execute(
                    "INSERT INTO login_history (id, username, ip, status, user_agent) VALUES (?1, ?2, ?3, ?4, ?5)",
                    rusqlite::params![
                        uuid::Uuid::new_v4().to_string(),
                        username_clone,
                        ip_masked_clone,
                        "fail",
                        ua_clone
                    ],
                );
                let delay_ms = (capped * 1000).max(0) as u64;
                Err(("Invalid username or password".to_string(), delay_ms))
            }
        } else {
            // Unknown user — run dummy Argon2 verify to equalize response time.
            dummy_verify();
            Err(("Invalid username or password".to_string(), 200u64))
        }
    })
    .await
    .unwrap_or_else(|_| Err(("Internal Server Error".to_string(), 0u64)));

    match auth_result {
        Ok((session_secret, _is_admin, password_change_required)) => {
            tracing::info!("LOGIN_SUCCESS: user={} ip={}", username, masked_ip);
            crate::security::send_security_alert(&username, &ip, "SUCCESSFUL_LOGIN");
            crate::handlers::settings_audit::write_audit(
                &state.db_manager,
                &username,
                "LOGIN_SUCCESS",
                &format!("ip={}", masked_ip),
            );

            let mut headers = ax_auth::http::HeaderMap::new();
            for cookie in session_cookie_headers(&session_secret, is_https) {
                if let Ok(val) = cookie.parse() {
                    headers.append(ax_auth::http::header::SET_COOKIE, val);
                }
            }

            (
                StatusCode::OK,
                headers,
                Json(LoginResponse {
                    success: true,
                    error: None,
                    password_change_required: Some(password_change_required),
                }),
            )
                .into_response()
        }
        Err((msg, delay_ms)) => {
            crate::handlers::settings_audit::write_audit(
                &state.db_manager,
                &username,
                "LOGIN_FAILURE",
                &format!("ip={}", masked_ip),
            );
            let mut delay_ms = delay_ms.min((MAX_LOGIN_DELAY_SECS as u64) * 1000);
            if delay_ms == 0 {
                delay_ms = 200;
            }
            tracing::warn!("LOGIN_FAILURE: user={} ip={} delay={}ms", username, masked_ip, delay_ms);
            tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            let status = if msg == "Internal Server Error" {
                StatusCode::INTERNAL_SERVER_ERROR
            } else {
                StatusCode::UNAUTHORIZED
            };
            (
                status,
                Json(LoginResponse {
                    success: false,
                    error: Some(msg),
                    password_change_required: None,
                }),
            )
                .into_response()
        }
    }
}

pub async fn logout(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    client_ctx: crate::handlers::auth::ClientContext,
) -> impl IntoResponse {
    let is_https = client_ctx.is_https;
    let revoked = state.db_manager.get_system_conn().is_ok_and(|conn| {
        matches!(
            conn.execute(
                "UPDATE sessions SET is_revoked = 1 WHERE id = ?1",
                [&claims.session_id]
            ),
            Ok(1)
        )
    });
    if revoked {
        crate::handlers::settings_audit::write_audit(
            &state.db_manager,
            &claims.sub,
            "LOGOUT",
            "session revoked",
        );
    }

    let mut out_headers = ax_auth::http::HeaderMap::new();
    for cookie in clear_session_cookies(is_https) {
        if let Ok(val) = cookie.parse() {
            out_headers.append(ax_auth::http::header::SET_COOKIE, val);
        }
    }
    let status = if revoked { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    (status, out_headers, Json(serde_json::json!({"success": revoked})))
}
