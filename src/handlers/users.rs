use axum::{
    extract::{State, Path},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use crate::handlers::ingest::AppState;
use crate::security::{hash_password, validate_password_strength, verify_password};
use crate::handlers::auth::Claims;
use crate::handlers::settings_audit::write_audit;

#[derive(Deserialize)]
pub struct UpdatePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

pub async fn update_password(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    Json(payload): Json<UpdatePasswordRequest>,
) -> Result<StatusCode, (StatusCode, String)> {
    if let Err(e) = validate_password_strength(&payload.new_password) {
        return Err((StatusCode::BAD_REQUEST, e));
    }
    if payload.new_password == payload.current_password {
        return Err((StatusCode::BAD_REQUEST, "New password must differ from current password".into()));
    }

    let db = Arc::clone(&state.db_manager);
    let username = claims.sub.clone();
    let current_password = payload.current_password;
    let new_password = payload.new_password;

    tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "DB Error".into()))?;
        let current_hash: String = conn.query_row(
            "SELECT password_hash FROM users WHERE username = ?1",
            [&username],
            |row| row.get(0)
        ).map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "User not found".into()))?;

        if !verify_password(&current_password, &current_hash) {
            return Err((StatusCode::UNAUTHORIZED, "Invalid current password".into()));
        }

        let new_hash = hash_password(&new_password)
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Hashing failed".into()))?;

        conn.execute(
            "UPDATE users SET password_hash = ?1, password_change_required = 0, failed_attempts = 0, locked_until = NULL WHERE username = ?2",
            rusqlite::params![new_hash, username]
        ).map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Update failed".into()))?;

        // Revoke all sessions (the DB trigger also does this on password_hash change).
        let _ = crate::handlers::auth::login::revoke_user_sessions(&conn, &username, None);
        // Single-use bootstrap password file: remove once the account is secured.
        let bootstrap_user = std::env::var("FORTENLOG_ADMIN_USER").unwrap_or_else(|_| "admin".into());
        if username == bootstrap_user {
            let _ = std::fs::remove_file("./data/.initial_admin_password");
        }
        write_audit(&db, &username, "PASSWORD_CHANGE", "user changed password; all sessions revoked");

        Ok(StatusCode::OK)
    }).await.map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Runtime error".into()))?
}

#[derive(Serialize, Deserialize)]
pub struct User {
    pub username: String,
    pub is_admin: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
}

pub async fn list_users(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
) -> Result<Json<Vec<Value>>, StatusCode> {
    if !claims.is_admin {
        return Err(StatusCode::FORBIDDEN);
    }
    let db = Arc::clone(&state.db_manager);
    let users = tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let mut stmt = conn.prepare("SELECT username, is_admin, allowed_projects FROM users").map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let rows = stmt.query_map([], |row| {
            Ok(json!({
                "username": row.get::<_, String>(0)?,
                "is_admin": row.get::<_, i32>(1)? == 1,
                "role": if row.get::<_, i32>(1)? == 1 { "admin" } else { "user" },
                "allowed_projects": row.get::<_, Option<String>>(2)?,
            }))
        }).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        let mut result = Vec::new();
        for row in rows {
            if let Ok(u) = row { result.push(u); }
        }
        Ok::<_, StatusCode>(result)
    }).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;

    Ok(Json(users))
}

#[derive(Deserialize)]
pub struct UpdateProjectsRequest {
    pub allowed_projects: Option<String>,
}

fn canonicalize_allowed_projects(
    conn: &rusqlite::Connection,
    raw: &Option<String>,
) -> Result<Option<String>, (StatusCode, String)> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let mut ids: Vec<String> = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if part == "*" || part == "all" {
            return Err((StatusCode::BAD_REQUEST, "Wildcard project access is not permitted".into()));
        }
        if !crate::db::is_valid_project_id(part) {
            return Err((StatusCode::BAD_REQUEST, "Invalid project identifier".into()));
        }
        let exists: bool = conn
            .query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE id = ?1)", [part], |row| row.get(0))
            .unwrap_or(false);
        if !exists {
            return Err((StatusCode::BAD_REQUEST, "Unknown project identifier".into()));
        }
        if !ids.iter().any(|x| x == part) {
            ids.push(part.to_string());
        }
    }
    if ids.is_empty() {
        Ok(None)
    } else {
        Ok(Some(ids.join(",")))
    }
}

pub async fn update_user_projects(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    Path(username): Path<String>,
    Json(payload): Json<UpdateProjectsRequest>,
) -> Result<StatusCode, (StatusCode, String)> {
    if !claims.is_admin {
        return Err((StatusCode::FORBIDDEN, "Forbidden".into()));
    }
    let db = Arc::clone(&state.db_manager);
    let actor = claims.sub.clone();
    let allowed_projects = payload.allowed_projects;

    tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "DB Error".into()))?;
        let allowed = canonicalize_allowed_projects(&conn, &allowed_projects)?;
        let changed = conn.execute(
            "UPDATE users SET allowed_projects = ?1 WHERE username = ?2",
            rusqlite::params![allowed, username]
        ).map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Update failed".into()))?;
        if changed == 0 {
            return Err((StatusCode::NOT_FOUND, "User not found".into()));
        }
        write_audit(&db, &actor, "UPDATE_USER_PROJECTS", &format!("user={} projects={}", username, allowed.clone().unwrap_or_default()));
        Ok(StatusCode::OK)
    }).await.map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Runtime error".into()))?
}

pub async fn create_user(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    Json(payload): Json<User>,
) -> Result<StatusCode, (StatusCode, String)> {
    if !claims.is_admin {
        return Err((StatusCode::FORBIDDEN, "Forbidden".into()));
    }
    let db = Arc::clone(&state.db_manager);
    let actor = claims.sub.clone();
    let username = payload.username.trim().to_string();
    if username.is_empty() || username.len() > 128 || username.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err((StatusCode::BAD_REQUEST, "Invalid username".into()));
    }
    let password = payload.password.ok_or_else(|| (StatusCode::BAD_REQUEST, "Password is required".to_string()))?;
    if let Err(e) = validate_password_strength(&password) {
        return Err((StatusCode::BAD_REQUEST, e));
    }
    let is_admin = payload.is_admin;

    tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "DB Error".into()))?;
        let password_hash = hash_password(&password)
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Hashing failed".into()))?;

        conn.execute(
            "INSERT INTO users (username, password_hash, is_admin) VALUES (?1, ?2, ?3)",
            rusqlite::params![username, password_hash, if is_admin { 1 } else { 0 }],
        ).map_err(|_| (StatusCode::CONFLICT, "User already exists".into()))?;

        write_audit(&db, &actor, "CREATE_USER", &format!("user={} is_admin={}", username, is_admin));
        Ok(StatusCode::CREATED)
    }).await.map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Runtime error".into()))?
}

pub async fn delete_user(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    Path(username): Path<String>,
) -> Result<StatusCode, StatusCode> {
    if !claims.is_admin {
        return Err(StatusCode::FORBIDDEN);
    }
    if username == claims.sub {
        return Err(StatusCode::BAD_REQUEST);
    }
    let db = Arc::clone(&state.db_manager);
    let actor = claims.sub.clone();
    tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let is_admin: bool = conn
            .query_row("SELECT is_admin FROM users WHERE username = ?1", [&username], |r| r.get::<_, i32>(0))
            .map(|v| v == 1)
            .map_err(|_| StatusCode::NOT_FOUND)?;
        if is_admin {
            let admins: i64 = conn
                .query_row("SELECT COUNT(*) FROM users WHERE is_admin = 1", [], |r| r.get(0))
                .unwrap_or(0);
            if admins <= 1 {
                return Err(StatusCode::BAD_REQUEST);
            }
        }
        let _ = conn.execute("UPDATE sessions SET is_revoked = 1 WHERE username = ?1", [&username]);
        let _ = conn.execute("DELETE FROM sessions WHERE username = ?1", [&username]);
        let _ = conn.execute("DELETE FROM webauthn_credentials WHERE username = ?1", [&username]);
        let _ = conn.execute("DELETE FROM dashboards WHERE username = ?1", [&username]);
        let changed = conn.execute("DELETE FROM users WHERE username = ?1", [&username])
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if changed == 0 {
            return Err(StatusCode::NOT_FOUND);
        }
        write_audit(&db, &actor, "DELETE_USER", &format!("user={}", username));
        Ok(StatusCode::OK)
    }).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
}

#[derive(Deserialize)]
pub struct AdminResetPasswordRequest {
    pub new_password: String,
}

pub async fn admin_reset_password(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    Path(username): Path<String>,
    Json(payload): Json<AdminResetPasswordRequest>,
) -> Result<StatusCode, (StatusCode, String)> {
    if !claims.is_admin {
        return Err((StatusCode::FORBIDDEN, "Forbidden".into()));
    }
    if let Err(e) = validate_password_strength(&payload.new_password) {
        return Err((StatusCode::BAD_REQUEST, e));
    }

    let db = Arc::clone(&state.db_manager);
    let actor = claims.sub.clone();
    let new_password = payload.new_password;

    tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "DB Error".into()))?;
        let new_hash = hash_password(&new_password)
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Hashing failed".into()))?;

        let changed = conn.execute(
            "UPDATE users SET password_hash = ?1, failed_attempts = 0, locked_until = NULL, password_change_required = 1 WHERE username = ?2",
            rusqlite::params![new_hash, username]
        ).map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Update failed".into()))?;
        if changed == 0 {
            return Err((StatusCode::NOT_FOUND, "User not found".into()));
        }
        let _ = crate::handlers::auth::login::revoke_user_sessions(&conn, &username, None);
        write_audit(&db, &actor, "ADMIN_RESET_PASSWORD", &format!("user={} sessions revoked; change required", username));
        Ok(StatusCode::OK)
    }).await.map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Runtime error".into()))?
}

#[derive(Deserialize)]
pub struct UpdateRoleRequest {
    pub role: String,
}

pub async fn update_user_role(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    Path(username): Path<String>,
    Json(payload): Json<UpdateRoleRequest>,
) -> Result<StatusCode, StatusCode> {
    if !claims.is_admin {
        return Err(StatusCode::FORBIDDEN);
    }
    let is_admin = match payload.role.as_str() {
        "admin" => 1,
        "user" => 0,
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    if is_admin == 0 && username == claims.sub {
        return Err(StatusCode::BAD_REQUEST);
    }
    let db = Arc::clone(&state.db_manager);
    let actor = claims.sub.clone();

    tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if is_admin == 0 {
            let admins: i64 = conn
                .query_row("SELECT COUNT(*) FROM users WHERE is_admin = 1", [], |r| r.get(0))
                .unwrap_or(0);
            let target_is_admin: bool = conn
                .query_row("SELECT is_admin FROM users WHERE username = ?1", [&username], |r| r.get::<_, i32>(0))
                .map(|v| v == 1)
                .map_err(|_| StatusCode::NOT_FOUND)?;
            if target_is_admin && admins <= 1 {
                return Err(StatusCode::BAD_REQUEST);
            }
        }
        let changed = conn.execute("UPDATE users SET is_admin = ?1 WHERE username = ?2", rusqlite::params![is_admin, username])
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if changed == 0 {
            return Err(StatusCode::NOT_FOUND);
        }
        // Force re-authentication so stale privilege claims cannot persist.
        let _ = crate::handlers::auth::login::revoke_user_sessions(&conn, &username, None);
        write_audit(&db, &actor, "UPDATE_USER_ROLE", &format!("user={} role={}", username, payload.role));
        Ok(StatusCode::OK)
    }).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
}

pub async fn get_current_user(
    axum::Extension(claims): axum::Extension<Claims>,
) -> Result<Json<Value>, StatusCode> {
    Ok(Json(json!({
        "username": claims.sub,
        "is_admin": claims.is_admin,
        "password_change_required": claims.password_change_required,
    })))
}
