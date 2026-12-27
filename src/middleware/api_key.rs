use axum::{
    extract::{Request, State},
    middleware::Next,
    response::Response,
    http::StatusCode,
};
use std::sync::Arc;
use sha2::{Digest, Sha256};

use crate::handlers::ingest::AppState;

/// Claims injected into request extensions for API-key authenticated routes.
#[derive(Clone, Debug)]
pub struct ApiKeyClaims {
    pub key_id: String,
    pub owner: String,
    pub project_ids: Vec<String>,
    pub scopes: Vec<String>,
}

/// Checks whether the client IP matches any entry in the allowlist.
/// Supports plain IPs and CIDR notation (IPv4 only for CIDR).
fn ip_allowed(client_ip: &str, allowlist: &[String]) -> bool {
    if allowlist.is_empty() {
        return true;
    }
    crate::middleware::client_ip::ip_str_in_list(client_ip, allowlist)
}

pub async fn api_key_auth_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    // Extract Bearer token from Authorization header
    let raw_key = req
        .headers()
        .get("Authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(|s| s.trim().to_string());

    let raw_key = match raw_key {
        Some(k) if k.starts_with("flpat_") && k.len() == 70 => k,
        _ => return Err(StatusCode::UNAUTHORIZED),
    };

    // Compute hash — constant-time-safe since attacker can't observe timing from hash comparison
    let mut hasher = Sha256::new();
    hasher.update(raw_key.as_bytes());
    let key_hash = format!("{:x}", hasher.finalize());

    // Rate-limit by key prefix (first 14 chars = "flpat_" + 8 hex)
    let key_prefix = &raw_key[..14];
    let rate_key = format!("apikey:{}", key_prefix);
    let count = state
        .api_key_rate_limit
        .get(&rate_key)
        .await
        .unwrap_or(0u32);

    if count >= 120 {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    state
        .api_key_rate_limit
        .insert(rate_key.clone(), count + 1)
        .await;

    // Extract client IP using centralized trusted-proxy-aware policy
    let peer = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0);
    let client_ip = crate::middleware::client_ip::client_ip_from_parts(req.headers(), peer.map(|p| p.ip()))
        .to_string();

    // Lookup key in DB
    let db = Arc::clone(&state.db_manager);
    let now_dt = chrono::Utc::now();
    let now = now_dt.to_rfc3339();

    let claims = tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        let row = conn.query_row(
            "SELECT id, owner, project_ids, scopes, allowed_ips, expires_at, is_revoked
             FROM api_keys WHERE key_hash = ?1",
            [&key_hash],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, i32>(6)?,
                ))
            },
        );

        let (key_id, owner, project_ids_json, scopes_json, allowed_ips_json, expires_at, is_revoked) =
            row.map_err(|_| StatusCode::UNAUTHORIZED)?;

        if is_revoked == 1 {
            return Err(StatusCode::UNAUTHORIZED);
        }

        if let Some(ref exp) = expires_at {
            match chrono::DateTime::parse_from_rfc3339(exp) {
                Ok(expiry) => {
                    if expiry.with_timezone(&chrono::Utc) <= now_dt {
                        return Err(StatusCode::UNAUTHORIZED);
                    }
                }
                Err(_) => return Err(StatusCode::UNAUTHORIZED),
            }
        }

        // IP allowlist check — malformed stored policy fails closed
        if let Some(ref ips_json) = allowed_ips_json {
            let allowlist: Vec<String> = match serde_json::from_str(ips_json) {
                Ok(list) => list,
                Err(_) => return Err(StatusCode::FORBIDDEN),
            };
            if !allowlist.is_empty() && !ip_allowed(&client_ip, &allowlist) {
                return Err(StatusCode::FORBIDDEN);
            }
        }

        let project_ids: Vec<String> = match serde_json::from_str(&project_ids_json) {
            Ok(v) => v,
            Err(_) => return Err(StatusCode::UNAUTHORIZED),
        };
        let scopes: Vec<String> = match serde_json::from_str(&scopes_json) {
            Ok(v) => v,
            Err(_) => return Err(StatusCode::UNAUTHORIZED),
        };

        // Update last_used_at asynchronously (fire-and-forget, failure is non-critical)
        let _ = conn.execute(
            "UPDATE api_keys SET last_used_at = ?1 WHERE id = ?2",
            rusqlite::params![now, key_id],
        );

        Ok::<_, StatusCode>(ApiKeyClaims { key_id, owner, project_ids, scopes })
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;

    req.extensions_mut().insert(claims);
    Ok(next.run(req).await)
}
