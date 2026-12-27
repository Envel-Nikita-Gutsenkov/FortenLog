use axum::{extract::State, Json, http::StatusCode};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

use crate::handlers::ingest::AppState;
use crate::middleware::api_key::ApiKeyClaims;
use super::{require_scope, check_project_access, clamp_limit};

#[derive(Debug, Deserialize)]
pub struct IssueListParams {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub status: Option<String>,
    pub q: Option<String>,
    pub sort: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IssueStatusUpdate {
    pub status: Option<String>,
    pub resolved_in_version: Option<String>,
    pub is_suppressed: Option<bool>,
}

pub async fn v1_update_issue_status(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<ApiKeyClaims>,
    axum::extract::Path((project_id, issue_id)): axum::extract::Path<(String, String)>,
    Json(update): Json<IssueStatusUpdate>,
) -> Result<StatusCode, StatusCode> {
    require_scope(&claims, "issues:write")?;
    let db = state.db_manager.clone();
    check_project_access(db.clone(), &claims, project_id.clone()).await?;

    if update.status.is_none() && update.resolved_in_version.is_none() && update.is_suppressed.is_none() {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    if let Some(ref status) = update.status {
        if !matches!(status.as_str(), "resolved" | "unhandled") {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
    }
    let resolved_version = update.resolved_in_version.as_deref().map(str::trim).map(String::from);
    if let Some(ref version) = resolved_version {
        if version.is_empty() || version.len() > 128 || version.chars().any(|c| c.is_control()) {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
    }

    let pool = db.get_project_pool(&project_id).map_err(|_| StatusCode::NOT_FOUND)?;
    let mut actions: Vec<String> = Vec::new();
    if let Some(ref status) = update.status { actions.push(format!("status={}", status)); }
    if let Some(ref version) = resolved_version { actions.push(format!("resolved_in_version={}", version)); }
    if let Some(suppressed) = update.is_suppressed { actions.push(format!("is_suppressed={}", suppressed)); }
    let audit_actions = actions.join(";");
    let issue_id_for_db = issue_id.clone();

    let changed = tokio::task::spawn_blocking(move || {
        let conn = pool.get().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        // Only whitelisted columns are ever constructed into SQL; values are parameterized.
        let mut set_clauses: Vec<&str> = Vec::new();
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(status) = update.status {
            set_clauses.push("status = ?");
            params.push(Box::new(status));
        }
        if let Some(version) = resolved_version {
            set_clauses.push("resolved_in_version = ?");
            params.push(Box::new(version));
        }
        if let Some(suppressed) = update.is_suppressed {
            set_clauses.push("is_suppressed = ?");
            params.push(Box::new(if suppressed { 1i64 } else { 0i64 }));
        }
        let sql = format!("UPDATE issues SET {} WHERE id = ?", set_clauses.join(", "));
        params.push(Box::new(issue_id_for_db));
        let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|p| p.as_ref()).collect();
        conn.execute(&sql, refs.as_slice()).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
    }).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;

    if changed == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    db.invalidate_dashboard_cache(&project_id).await;

    crate::handlers::settings_audit::log_audit(
        state.db_manager.clone(),
        &format!("apikey:{}", claims.key_id),
        "API_UPDATE_ISSUE",
        &format!("project={}, issue={}, {}", project_id, issue_id, audit_actions),
    ).await;

    Ok(StatusCode::NO_CONTENT)
}

/// GET /v1/projects/:project_id/issues
pub async fn v1_list_issues(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<ApiKeyClaims>,
    axum::extract::Path(project_id): axum::extract::Path<String>,
    axum::extract::Query(params): axum::extract::Query<IssueListParams>,
) -> Result<Json<Value>, StatusCode> {
    require_scope(&claims, "issues:read")?;
    check_project_access(state.db_manager.clone(), &claims, project_id.clone()).await?;

    let limit = clamp_limit(params.limit);
    let offset = params.offset.unwrap_or(0).max(0);
    let status_filter = params.status.clone();
    let q_filter = params.q.clone();
    let sort_col = match params.sort.as_deref() {
        Some("count") => "count",
        Some("first_seen") => "first_seen",
        Some("users_affected") => "users_affected",
        _ => "last_seen",
    };

    let pool = state.db_manager.get_project_pool(&project_id).map_err(|_| StatusCode::NOT_FOUND)?;

    let result = tokio::task::spawn_blocking(move || {
        let conn = pool.get().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        let mut where_clauses = Vec::new();
        let mut sql_params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        if let Some(ref st) = status_filter {
            where_clauses.push("status = ?");
            sql_params.push(Box::new(st.clone()));
        }
        if let Some(ref q) = q_filter {
            where_clauses.push("(title LIKE ? ESCAPE '\\' OR culprit LIKE ? ESCAPE '\\')");
            let escaped = q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            let pattern = format!("%{}%", escaped);
            sql_params.push(Box::new(pattern.clone()));
            sql_params.push(Box::new(pattern));
        }

        let where_sql = if where_clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", where_clauses.join(" AND "))
        };

        let count_sql = format!("SELECT COUNT(*) FROM issues {}", where_sql);
        let params_refs: Vec<&dyn rusqlite::ToSql> = sql_params.iter().map(|p| p.as_ref()).collect();
        let total: i64 = conn.query_row(&count_sql, params_refs.as_slice(), |row| row.get(0)).unwrap_or(0);

        let list_sql = format!(
            "SELECT id, title, culprit, status, count, users_affected, first_seen, last_seen, is_suppressed, resolved_in_version
             FROM issues {} ORDER BY {} DESC LIMIT ? OFFSET ?",
            where_sql, sort_col
        );
        let mut all_params: Vec<Box<dyn rusqlite::ToSql>> = sql_params;
        all_params.push(Box::new(limit));
        all_params.push(Box::new(offset));
        let params_refs2: Vec<&dyn rusqlite::ToSql> = all_params.iter().map(|p| p.as_ref()).collect();

        let mut stmt = conn.prepare(&list_sql).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let issues: Vec<Value> = stmt
            .query_map(params_refs2.as_slice(), |row| {
                Ok(json!({
                    "id":                  row.get::<_, String>(0)?,
                    "title":               row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    "culprit":             row.get::<_, Option<String>>(2)?,
                    "status":              row.get::<_, Option<String>>(3)?.unwrap_or_else(|| "unhandled".into()),
                    "count":               row.get::<_, Option<i64>>(4)?.unwrap_or(0),
                    "users_affected":      row.get::<_, Option<i64>>(5)?.unwrap_or(0),
                    "first_seen":          row.get::<_, Option<String>>(6)?.unwrap_or_default(),
                    "last_seen":           row.get::<_, Option<String>>(7)?.unwrap_or_default(),
                    "is_suppressed":       row.get::<_, Option<i32>>(8)?.unwrap_or(0) == 1,
                    "resolved_in_version": row.get::<_, Option<String>>(9)?,
                    "project_id":          project_id.clone(),
                }))
            })
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            .flatten()
            .collect();

        Ok::<_, StatusCode>(json!({ "total": total, "limit": limit, "offset": offset, "items": issues }))
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;

    Ok(Json(result))
}

/// GET /v1/projects/:project_id/issues/:issue_id
pub async fn v1_get_issue(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<ApiKeyClaims>,
    axum::extract::Path((project_id, issue_id)): axum::extract::Path<(String, String)>,
) -> Result<Json<Value>, StatusCode> {
    require_scope(&claims, "issues:read")?;
    check_project_access(state.db_manager.clone(), &claims, project_id.clone()).await?;

    let pool = state.db_manager.get_project_pool(&project_id).map_err(|_| StatusCode::NOT_FOUND)?;

    let result = tokio::task::spawn_blocking(move || {
        let conn = pool.get().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        conn.query_row(
            "SELECT id, title, culprit, status, count, users_affected, first_seen, last_seen, is_suppressed, resolved_in_version
             FROM issues WHERE id = ?1",
            [&issue_id],
            |row| Ok(json!({
                "id":                  row.get::<_, String>(0)?,
                "title":               row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                "culprit":             row.get::<_, Option<String>>(2)?,
                "status":              row.get::<_, Option<String>>(3)?.unwrap_or_else(|| "unhandled".into()),
                "count":               row.get::<_, Option<i64>>(4)?.unwrap_or(0),
                "users_affected":      row.get::<_, Option<i64>>(5)?.unwrap_or(0),
                "first_seen":          row.get::<_, Option<String>>(6)?.unwrap_or_default(),
                "last_seen":           row.get::<_, Option<String>>(7)?.unwrap_or_default(),
                "is_suppressed":       row.get::<_, Option<i32>>(8)?.unwrap_or(0) == 1,
                "resolved_in_version": row.get::<_, Option<String>>(9)?,
                "project_id":          project_id.clone(),
            })),
        )
        .map_err(|_| StatusCode::NOT_FOUND)
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;

    Ok(Json(result))
}
