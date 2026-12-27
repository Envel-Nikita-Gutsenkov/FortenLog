use axum::{extract::State, Json, http::StatusCode};
use std::sync::Arc;

use crate::handlers::ingest::AppState;
use crate::handlers::auth::Claims;
use super::{UpdateApiKeyRequest, validate_ip_or_cidr, validate_scopes, validate_description, validate_expiry_rfc3339};

/// PUT /api/system/api-keys/:id — admin only (update metadata, projects, scopes, IP allowlist, expiry)
pub async fn update_api_key(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    axum::extract::Path(key_id): axum::extract::Path<String>,
    Json(payload): Json<UpdateApiKeyRequest>,
) -> StatusCode {
    if !claims.is_admin {
        return StatusCode::FORBIDDEN;
    }

    // Validate payload before touching the database.
    let new_name = match payload.name.as_deref() {
        Some(name) => {
            let trimmed = name.trim();
            if trimmed.is_empty() || trimmed.len() > 128 {
                return StatusCode::UNPROCESSABLE_ENTITY;
            }
            Some(trimmed.to_string())
        }
        None => None,
    };

    let new_description = match payload.description.as_deref() {
        Some(desc) => {
            let trimmed = desc.trim();
            if !validate_description(trimmed) {
                return StatusCode::UNPROCESSABLE_ENTITY;
            }
            Some(if trimmed.is_empty() { None } else { Some(trimmed.to_string()) })
        }
        None => None,
    };

    let new_projects: Option<Vec<String>> = match payload.project_ids {
        Some(ref ids) => {
            let mut out: Vec<String> = Vec::new();
            for pid in ids {
                let pid = pid.trim();
                if pid == "*" || !crate::db::is_valid_project_id(pid) {
                    return StatusCode::UNPROCESSABLE_ENTITY;
                }
                if !out.iter().any(|p| p == pid) {
                    out.push(pid.to_string());
                }
            }
            if out.is_empty() {
                return StatusCode::UNPROCESSABLE_ENTITY;
            }
            Some(out)
        }
        None => None,
    };

    let new_scopes: Option<Vec<String>> = match payload.scopes {
        Some(ref scopes) => {
            if !validate_scopes(scopes) {
                return StatusCode::UNPROCESSABLE_ENTITY;
            }
            let mut out = Vec::new();
            for s in scopes {
                if !out.contains(s) {
                    out.push(s.clone());
                }
            }
            Some(out)
        }
        None => None,
    };

    let new_allowed_ips: Option<Option<Vec<String>>> = match payload.allowed_ips {
        Some(ref ips) => {
            let mut normalized = Vec::new();
            for ip in ips {
                let ip = ip.trim().to_string();
                if ip.is_empty() || !validate_ip_or_cidr(&ip) {
                    return StatusCode::UNPROCESSABLE_ENTITY;
                }
                normalized.push(ip);
            }
            Some(if normalized.is_empty() { None } else { Some(normalized) })
        }
        None => None,
    };

    let new_expires_at: Option<Option<String>> = if payload.permanent == Some(true) {
        if payload.expires_at.is_some() {
            return StatusCode::UNPROCESSABLE_ENTITY;
        }
        Some(None)
    } else if let Some(ref exp) = payload.expires_at {
        match validate_expiry_rfc3339(exp) {
            Ok(dt) if dt > chrono::Utc::now() => Some(Some(dt.to_rfc3339())),
            _ => return StatusCode::UNPROCESSABLE_ENTITY,
        }
    } else {
        None
    };

    let db = Arc::clone(&state.db_manager);
    let actor = claims.sub.clone();
    let key_id_for_audit = key_id.clone();

    let result = tokio::task::spawn_blocking(move || {
        let mut conn = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        let exists: bool = conn
            .query_row("SELECT 1 FROM api_keys WHERE id = ?1", [&key_id], |_| Ok(true))
            .unwrap_or(false);
        if !exists {
            return Err(StatusCode::NOT_FOUND);
        }

        if let Some(ref ids) = new_projects {
            for pid in ids {
                let exists: bool = conn
                    .query_row("SELECT 1 FROM projects WHERE id = ?1", [pid], |_| Ok(true))
                    .unwrap_or(false);
                if !exists {
                    return Err(StatusCode::UNPROCESSABLE_ENTITY);
                }
            }
        }

        let tx = conn.transaction().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let mut changed: Vec<String> = Vec::new();

        if let Some(ref name) = new_name {
            tx.execute(
                "UPDATE api_keys SET name = ?1 WHERE id = ?2",
                rusqlite::params![name, key_id],
            ).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            changed.push("name".into());
        }
        if let Some(desc) = new_description {
            tx.execute(
                "UPDATE api_keys SET description = ?1 WHERE id = ?2",
                rusqlite::params![desc, key_id],
            ).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            changed.push("description".into());
        }
        if let Some(ref projects) = new_projects {
            let json_str = serde_json::to_string(projects).unwrap_or_else(|_| "[]".into());
            tx.execute(
                "UPDATE api_keys SET project_ids = ?1 WHERE id = ?2",
                rusqlite::params![json_str, key_id],
            ).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            changed.push("projects".into());
        }
        if let Some(ref scopes) = new_scopes {
            let json_str = serde_json::to_string(scopes).unwrap_or_else(|_| "[]".into());
            tx.execute(
                "UPDATE api_keys SET scopes = ?1 WHERE id = ?2",
                rusqlite::params![json_str, key_id],
            ).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            changed.push("scopes".into());
        }
        if let Some(ips) = new_allowed_ips {
            let json_str = ips.as_ref().map(|v| serde_json::to_string(v).unwrap_or_default());
            tx.execute(
                "UPDATE api_keys SET allowed_ips = ?1 WHERE id = ?2",
                rusqlite::params![json_str, key_id],
            ).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            changed.push("allowed_ips".into());
        }
        if let Some(exp) = new_expires_at {
            tx.execute(
                "UPDATE api_keys SET expires_at = ?1 WHERE id = ?2",
                rusqlite::params![exp, key_id],
            ).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            changed.push("expiry".into());
        }

        tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        Ok::<_, StatusCode>(changed)
    })
    .await;

    match result {
        Ok(Ok(changed)) => {
            crate::handlers::settings_audit::log_audit(
                state.db_manager.clone(),
                &actor,
                "UPDATE_API_KEY",
                &format!("id={}, fields={}", key_id_for_audit, changed.join(",")),
            ).await;
            StatusCode::OK
        }
        Ok(Err(code)) => code,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}
