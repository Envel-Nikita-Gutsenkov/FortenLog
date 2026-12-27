use axum::{extract::State, Json, http::StatusCode};
use serde_json::{json, Value};
use std::sync::Arc;

use crate::handlers::ingest::AppState;
use crate::handlers::auth::Claims;
use super::{CreateApiKeyRequest, hash_key, validate_scopes, validate_ip_or_cidr, validate_description};

/// POST /api/system/api-keys — admin only
pub async fn create_api_key(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    Json(payload): Json<CreateApiKeyRequest>,
) -> Result<Json<Value>, StatusCode> {
    if !claims.is_admin {
        return Err(StatusCode::FORBIDDEN);
    }

    let name = payload.name.trim().to_string();
    if name.is_empty() || name.len() > 128 {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let description = payload
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(String::from);
    if let Some(ref d) = description {
        if !validate_description(d) {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
    }

    // De-duplicate and validate project identifiers; wildcard project access is
    // intentionally not allowed for newly created tokens.
    let mut project_ids: Vec<String> = Vec::new();
    for pid in &payload.project_ids {
        let pid = pid.trim();
        if pid == "*" || !crate::db::is_valid_project_id(pid) {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        if !project_ids.iter().any(|p| p == pid) {
            project_ids.push(pid.to_string());
        }
    }
    if project_ids.is_empty() || !validate_scopes(&payload.scopes) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }

    let scopes: Vec<String> = {
        let mut s = Vec::new();
        for scope in &payload.scopes {
            if !s.contains(scope) {
                s.push(scope.clone());
            }
        }
        s
    };

    let allowed_ips: Option<Vec<String>> = match payload.allowed_ips {
        Some(ips) => {
            let mut normalized = Vec::new();
            for ip in ips {
                let ip = ip.trim().to_string();
                if ip.is_empty() || !validate_ip_or_cidr(&ip) {
                    return Err(StatusCode::UNPROCESSABLE_ENTITY);
                }
                normalized.push(ip);
            }
            if normalized.is_empty() { None } else { Some(normalized) }
        }
        None => None,
    };

    if payload.permanent == Some(true) && payload.expires_in_days.is_some() {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    if let Some(days) = payload.expires_in_days {
        if days < 1 || days > 3650 {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
    }

    // Validate project_ids actually exist
    let db = Arc::clone(&state.db_manager);
    let project_ids_for_check = project_ids.clone();
    let valid_projects = tokio::task::spawn_blocking({
        let db = Arc::clone(&db);
        move || {
            let conn = db.get_system_conn()?;
            for pid in &project_ids_for_check {
                let exists: bool = conn
                    .query_row("SELECT 1 FROM projects WHERE id = ?1", [pid], |_| Ok(true))
                    .unwrap_or(false);
                if !exists {
                    return Ok(false);
                }
            }
            anyhow::Ok(true)
        }
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if !valid_projects {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }

    // Generate raw key: flpat_ + 32 random bytes as hex (256-bit entropy)
    let raw_bytes: [u8; 32] = rand::random();
    let raw_hex: String = raw_bytes.iter().map(|b| format!("{:02x}", b)).collect();
    let raw_key = format!("flpat_{}", raw_hex);
    let key_hash = hash_key(&raw_key);
    let key_prefix = format!("flpat_{}", &raw_hex[..8]);

    let expires_at = if payload.permanent == Some(true) {
        None
    } else {
        payload.expires_in_days.map(|days| {
            (chrono::Utc::now() + chrono::Duration::days(days)).to_rfc3339()
        })
    };

    let id = uuid::Uuid::new_v4().to_string();
    let project_ids_json = serde_json::to_string(&project_ids).unwrap_or_else(|_| "[]".into());
    let scopes_json = serde_json::to_string(&scopes).unwrap_or_else(|_| "[]".into());
    let allowed_ips_json = allowed_ips
        .as_ref()
        .map(|ips| serde_json::to_string(ips).unwrap_or_default());

    let id_for_db = id.clone();
    let key_prefix_for_db = key_prefix.clone();
    let owner = claims.sub.clone();
    let owner_for_db = owner.clone();
    let description_for_db = description.clone();
    let name_for_db = name.clone();
    let expires_at_for_db = expires_at.clone();

    tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        conn.execute(
            "INSERT INTO api_keys
             (id, name, description, key_hash, key_prefix, owner, created_by, project_ids, scopes, allowed_ips, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            rusqlite::params![
                id_for_db,
                name_for_db,
                description_for_db,
                key_hash,
                key_prefix_for_db,
                owner_for_db.clone(),
                owner_for_db,
                project_ids_json,
                scopes_json,
                allowed_ips_json,
                expires_at_for_db,
            ],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        Ok::<_, StatusCode>(())
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;

    crate::handlers::settings_audit::log_audit(
        state.db_manager.clone(),
        &claims.sub,
        "CREATE_API_KEY",
        &format!(
            "id={}, name={}, projects={}, scopes={}, permanent={}",
            id,
            name.trim(),
            project_ids.join(","),
            scopes.join(","),
            expires_at.is_none()
        ),
    )
    .await;

    Ok(Json(json!({
        "id":         id,
        "name":       name.trim(),
        "description": description,
        "key":        raw_key,
        "key_prefix": key_prefix,
        "projects":   project_ids,
        "scopes":     scopes,
        "permanent":  expires_at.is_none(),
        "expires_at": expires_at,
        "message":    "Store this key securely — it will not be shown again."
    })))
}
