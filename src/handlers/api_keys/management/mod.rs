pub mod list;
pub mod create;
pub mod update;
pub mod revoke;
pub mod rotate;

pub use list::*;
pub use create::*;
pub use update::*;
pub use revoke::*;
pub use rotate::*;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Serialize, Deserialize)]
pub struct CreateApiKeyRequest {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub project_ids: Vec<String>,
    pub scopes: Vec<String>,
    #[serde(default)]
    pub allowed_ips: Option<Vec<String>>,
    #[serde(default)]
    pub expires_in_days: Option<i64>,
    /// Explicit permanent-token opt-in. When true and expires_in_days is absent
    /// the token never expires. Omitting both fields is also permanent for
    /// backward compatibility with existing clients.
    #[serde(default)]
    pub permanent: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UpdateApiKeyRequest {
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub project_ids: Option<Vec<String>>,
    #[serde(default)]
    pub scopes: Option<Vec<String>>,
    pub allowed_ips: Option<Vec<String>>,
    pub expires_at: Option<String>,
    /// When true, removes any expiry (makes the token permanent) and ignores `expires_at`.
    #[serde(default)]
    pub permanent: Option<bool>,
}

pub(crate) fn hash_key(raw: &str) -> String {
    let mut h = Sha256::new();
    h.update(raw.as_bytes());
    format!("{:x}", h.finalize())
}

pub(crate) fn validate_scopes(scopes: &[String]) -> bool {
    const VALID: &[&str] = &[
        "projects:read",
        "issues:read",
        "issues:write",
        "events:read",
        "stats:read",
        "analytics:read",
        "sessions:read",
        "uptime:read",
        "releases:read",
    ];
    !scopes.is_empty() && scopes.iter().all(|s| VALID.contains(&s.as_str()))
}

pub(crate) fn validate_description(description: &str) -> bool {
    description.len() <= 500 && !description.chars().any(|c| c.is_control())
}

pub(crate) fn validate_expiry_rfc3339(value: &str) -> Result<chrono::DateTime<chrono::Utc>, ()> {
    chrono::DateTime::parse_from_rfc3339(value)
        .map(|d| d.with_timezone(&chrono::Utc))
        .map_err(|_| ())
}

pub(crate) fn key_status(is_revoked: i32, expires_at: Option<&str>, now: chrono::DateTime<chrono::Utc>) -> &'static str {
    if is_revoked == 1 {
        "revoked"
    } else if let Some(exp) = expires_at {
        match validate_expiry_rfc3339(exp) {
            Ok(dt) if dt <= now => "expired",
            _ => "active",
        }
    } else {
        "active"
    }
}

pub(crate) fn validate_ip_or_cidr(ip: &str) -> bool {
    if let Some((addr, mask_str)) = ip.split_once('/') {
        if let Ok(ip_addr) = addr.parse::<std::net::IpAddr>() {
            if let Ok(mask) = mask_str.parse::<u8>() {
                match ip_addr {
                    std::net::IpAddr::V4(_) => mask <= 32,
                    std::net::IpAddr::V6(_) => mask <= 128,
                }
            } else {
                false
            }
        } else {
            false
        }
    } else {
        ip.parse::<std::net::IpAddr>().is_ok()
    }
}
