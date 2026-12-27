use axum::{extract::{State, Path}, http::StatusCode, Json};
use serde_json::{json, Value};
use std::sync::Arc;
use crate::handlers::ingest::AppState;
use crate::handlers::auth::login::Claims;

pub async fn list_sessions(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
) -> Result<Json<Vec<Value>>, StatusCode> {
    let state_clone = state.clone();
    let sub = claims.sub.clone();
    let session_id = claims.session_id.clone();
    let idle_timeout = crate::middleware::auth::session_idle_timeout_secs();

    let sessions = tokio::task::spawn_blocking(move || {
        let conn = state_clone.db_manager.get_system_conn().map_err(|e| {
            tracing::error!("Database Connection Error in list_sessions: {:?}", e);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

        // Only return active, non-expired sessions. The `id` column contains the
        // SHA-256 hash of the session secret (not a reusable credential).
        let mut stmt = conn.prepare(
            "SELECT id, ip, user_agent, last_active, id = ?1 as is_current \
             FROM sessions \
             WHERE username = ?2 AND is_revoked = 0 \
               AND issued_at > unixepoch() - ?3 AND issued_at <= unixepoch() \
               AND (last_active IS NULL OR CAST(strftime('%s', last_active) AS INTEGER) > unixepoch() - ?4) \
             ORDER BY last_active DESC LIMIT 50"
        ).map_err(|e| {
            tracing::error!("Database Prepare Statement Error in list_sessions: {:?}", e);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

        let rows = stmt.query_map(rusqlite::params![session_id, sub, crate::middleware::auth::SESSION_ABSOLUTE_TTL_SECS, idle_timeout], |row| {
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "ip": row.get::<_, Option<String>>(1)?,
                "user_agent": row.get::<_, Option<String>>(2)?,
                "last_active": row.get::<_, Option<String>>(3)?,
                "is_current": row.get::<_, bool>(4)?
            }))
        }).map_err(|e| {
            tracing::error!("Database Query Map Error in list_sessions: {:?}", e);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

        let mut list = Vec::new();
        for r in rows {
            if let Ok(val) = r {
                list.push(val);
            }
        }
        Ok(list)
    }).await.unwrap_or(Err(StatusCode::INTERNAL_SERVER_ERROR))?;

    Ok(Json(sessions))
}

pub async fn revoke_session(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    Path(id): Path<String>,
) -> Result<StatusCode, StatusCode> {
    let state_clone = state.clone();
    let sub = claims.sub.clone();

    let changed = tokio::task::spawn_blocking(move || {
        let conn = state_clone.db_manager.get_system_conn().map_err(|e| {
            tracing::error!("Database Connection Error in revoke_session: {:?}", e);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

        let changed = conn.execute(
            "UPDATE sessions SET is_revoked = 1 WHERE id = ?1 AND username = ?2",
            rusqlite::params![id, sub]
        ).map_err(|e| {
            tracing::error!("Database Update Error in revoke_session: {:?}", e);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;
        if changed == 0 {
            return Err(StatusCode::NOT_FOUND);
        }
        crate::handlers::settings_audit::write_audit(
            &state_clone.db_manager,
            &sub,
            "SESSION_REVOKE",
            "user revoked a session",
        );
        Ok(changed)
    }).await.unwrap_or(Err(StatusCode::INTERNAL_SERVER_ERROR))?;

    let _ = changed;
    Ok(StatusCode::OK)
}

/// Revoke every other active session of the current user (keeps the current one).
pub async fn revoke_other_sessions(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
) -> Result<Json<Value>, StatusCode> {
    let state_clone = state.clone();
    let sub = claims.sub.clone();
    let current = claims.session_id.clone();

    let revoked = tokio::task::spawn_blocking(move || {
        let conn = state_clone.db_manager.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let n = crate::handlers::auth::login::revoke_user_sessions(&conn, &sub, Some(&current))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        crate::handlers::settings_audit::write_audit(
            &state_clone.db_manager,
            &sub,
            "SESSION_REVOKE_OTHERS",
            &format!("revoked {n} other sessions"),
        );
        Ok::<_, StatusCode>(n)
    }).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;

    Ok(Json(json!({ "success": true, "revoked": revoked })))
}
