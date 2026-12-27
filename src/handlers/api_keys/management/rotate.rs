use axum::{extract::State, Json, http::StatusCode};
use serde_json::{json, Value};
use std::sync::Arc;

use crate::handlers::ingest::AppState;
use crate::handlers::auth::Claims;
use super::{hash_key, validate_expiry_rfc3339};

/// POST /api/system/api-keys/:id/rotate — admin only.
/// Issues a replacement secret for the same token policy, invalidating the old secret immediately.
pub async fn rotate_api_key(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    axum::extract::Path(key_id): axum::extract::Path<String>,
) -> Result<Json<Value>, StatusCode> {
    if !claims.is_admin {
        return Err(StatusCode::FORBIDDEN);
    }

    let raw_bytes: [u8; 32] = rand::random();
    let raw_hex: String = raw_bytes.iter().map(|b| format!("{:02x}", b)).collect();
    let raw_key = format!("flpat_{}", raw_hex);
    let key_hash = hash_key(&raw_key);
    let key_prefix = format!("flpat_{}", &raw_hex[..8]);

    let db = Arc::clone(&state.db_manager);
    let key_id_for_db = key_id.clone();
    let key_hash_for_db = key_hash;
    let key_prefix_for_db = key_prefix.clone();
    let now = chrono::Utc::now();

    tokio::task::spawn_blocking(move || {
        let mut conn = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let tx = conn.transaction().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        let row: Option<(i32, Option<String>)> = tx
            .query_row(
                "SELECT is_revoked, expires_at FROM api_keys WHERE id = ?1",
                [&key_id_for_db],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .ok();

        let (is_revoked, expires_at) = row.ok_or(StatusCode::NOT_FOUND)?;
        if is_revoked == 1 {
            return Err(StatusCode::CONFLICT);
        }
        if let Some(exp) = expires_at {
            match validate_expiry_rfc3339(&exp) {
                Ok(dt) if dt > now => {}
                _ => return Err(StatusCode::CONFLICT),
            }
        }

        tx.execute(
            "UPDATE api_keys SET key_hash = ?1, key_prefix = ?2, last_used_at = NULL WHERE id = ?3",
            rusqlite::params![key_hash_for_db, key_prefix_for_db, key_id_for_db],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        Ok::<_, StatusCode>(())
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;

    crate::handlers::settings_audit::log_audit(
        state.db_manager.clone(),
        &claims.sub,
        "ROTATE_API_KEY",
        &format!("id={}, prefix={}", key_id, key_prefix),
    )
    .await;

    Ok(Json(json!({
        "id": key_id,
        "key": raw_key,
        "key_prefix": key_prefix,
        "message": "Store this key securely — it will not be shown again."
    })))
}
