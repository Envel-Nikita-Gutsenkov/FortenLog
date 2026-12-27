use axum::{extract::State, Json, http::StatusCode};
use serde_json::{json, Value};
use std::sync::Arc;

use crate::handlers::ingest::AppState;
use crate::middleware::api_key::ApiKeyClaims;
use super::{require_scope, require_any_scope, check_project_access};

/// GET /v1/system — metadata about this FortenLog instance
pub async fn v1_system_info(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<ApiKeyClaims>,
) -> Result<Json<Value>, StatusCode> {
    let db = Arc::clone(&state.db_manager);
    let accessible = claims.project_ids.clone();

    let result = tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        // Only reveal the number of projects accessible by this token.
        let all_access = accessible.iter().any(|p| p == "*");
        let project_count: i64 = if all_access {
            conn.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0)).unwrap_or(0)
        } else {
            let mut stmt = conn.prepare("SELECT id FROM projects").map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let ids: Vec<String> = stmt.query_map([], |r| r.get::<_, String>(0))
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
                .flatten()
                .filter(|id| accessible.iter().any(|p| p == id))
                .collect();
            ids.len() as i64
        };

        let version = env!("CARGO_PKG_VERSION");

        Ok::<_, StatusCode>(json!({
            "version":         version,
            "project_count":   project_count,
            "accessible_projects": accessible,
            "api_version":     "v1",
            "server":          "FortenLog",
        }))
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;

    Ok(Json(result))
}

/// GET /v1/projects — list projects accessible by this key
pub async fn v1_list_projects(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<ApiKeyClaims>,
) -> Result<Json<Value>, StatusCode> {
    require_any_scope(&claims, &["projects:read", "stats:read"])?;

    let db = Arc::clone(&state.db_manager);
    let accessible = claims.project_ids.clone();

    let result = tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let mut stmt = conn
            .prepare("SELECT id, name, created_at, retention_days FROM projects ORDER BY name")
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        let all_access = accessible.iter().any(|p| p == "*");
        let items: Vec<Value> = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .flatten()
            .filter(|(id, ..)| all_access || accessible.iter().any(|p| p == id))
            .map(|(id, name, created_at, retention_days)| json!({
                "id": id,
                "name": name,
                "created_at": created_at,
                "retention_days": retention_days,
            }))
            .collect();

        Ok::<_, StatusCode>(json!({ "projects": items, "total": items.len() }))
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;

    Ok(Json(result))
}

/// GET /v1/projects/:project_id — public metadata for an accessible project
pub async fn v1_get_project(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<ApiKeyClaims>,
    axum::extract::Path(project_id): axum::extract::Path<String>,
) -> Result<Json<Value>, StatusCode> {
    require_any_scope(&claims, &["projects:read", "stats:read"])?;
    check_project_access(state.db_manager.clone(), &claims, project_id.clone()).await?;
    let db = Arc::clone(&state.db_manager);
    let result = tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        conn.query_row(
            "SELECT id, name, created_at, retention_days FROM projects WHERE id = ?1",
            [&project_id],
            |row| Ok(json!({
                "id": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "created_at": row.get::<_, String>(2)?,
                "retention_days": row.get::<_, i64>(3)?,
                "project_id": project_id.clone(),
            })),
        ).map_err(|_| StatusCode::NOT_FOUND)
    }).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;
    Ok(Json(result))
}

/// GET /v1/projects/:project_id/releases — release versions observed in project data
pub async fn v1_list_releases(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<ApiKeyClaims>,
    axum::extract::Path(project_id): axum::extract::Path<String>,
) -> Result<Json<Value>, StatusCode> {
    require_scope(&claims, "releases:read")?;
    check_project_access(state.db_manager.clone(), &claims, project_id.clone()).await?;
    let pool = state.db_manager.get_project_pool(&project_id).map_err(|_| StatusCode::NOT_FOUND)?;
    let result = tokio::task::spawn_blocking(move || {
        let conn = pool.get().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let mut releases: Vec<String> = Vec::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT DISTINCT release_version FROM events WHERE release_version IS NOT NULL AND release_version != ''\n             UNION\n             SELECT DISTINCT resolved_in_version FROM issues WHERE resolved_in_version IS NOT NULL AND resolved_in_version != ''\n             LIMIT 500"
        ) {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                for r in rows.flatten() {
                    releases.push(r);
                }
            }
        }
        releases.sort();
        Ok::<_, StatusCode>(json!({
            "project_id": project_id,
            "releases": releases,
            "total": releases.len()
        }))
    }).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;
    Ok(Json(result))
}
