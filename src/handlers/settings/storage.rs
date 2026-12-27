use axum::{extract::State, Json, http::StatusCode};
use serde_json::{json, Value};
use std::sync::Arc;
use crate::handlers::ingest::AppState;
use crate::handlers::auth::Claims;

pub async fn get_storage_stats(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
) -> Result<Json<Value>, StatusCode> {
    if !claims.is_admin {
        return Err(StatusCode::FORBIDDEN);
    }
    let db = Arc::clone(&state.db_manager);
    let base_path = db.base_path.clone();
    let result = tokio::task::spawn_blocking(move || {
        let mut total_size = 0;
        let mut project_stats = Vec::new();

        // 1. System DB size (including WAL/SHM sidecars)
        total_size += crate::handlers::maintenance::sqlite_file_footprint(&base_path.join("system.db"));

        // Get registered projects
        let registered_projects: std::collections::HashMap<String, String> = if let Ok(conn) = db.get_system_conn() {
            if let Ok(mut stmt) = conn.prepare("SELECT id, name FROM projects") {
                stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
                    .map(|rows| rows.filter_map(|r| r.ok()).collect())
                    .unwrap_or_default()
            } else { std::collections::HashMap::new() }
        } else { std::collections::HashMap::new() };

        let last_vacuum: String = if let Ok(conn) = db.get_system_conn() {
            conn.query_row(
                "SELECT value FROM system_settings WHERE key = 'last_vacuum_at'",
                [],
                |row| row.get::<_, String>(0),
            ).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "Never".to_string())
        } else {
            "Never".to_string()
        };

        // 2. Project DBs sizes
        if let Ok(entries) = std::fs::read_dir(base_path.join("projects")) {
            for entry in entries.filter_map(|e| e.ok()) {
                if let Ok(meta) = entry.metadata() {
                    if meta.is_file() && entry.path().extension().and_then(|s| s.to_str()) == Some("db") {
                        let id = entry.file_name().into_string().unwrap_or_default().replace(".db", "");
                        if !registered_projects.contains_key(&id) {
                            continue;
                        }

                        let size = crate::handlers::maintenance::sqlite_file_footprint(&entry.path());
                        total_size += size;

                        let name = registered_projects.get(&id).cloned().unwrap_or_else(|| id.clone());
                        let mut event_count = 0;
                        if let Ok(pool) = db.get_project_pool(&id) {
                            if let Ok(conn) = pool.get() {
                                event_count = conn.query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0)).unwrap_or(0);
                            }
                        }

                        project_stats.push(json!({
                            "id": id,
                            "name": name,
                            "size_bytes": size,
                            "event_count": event_count
                        }));
                    }
                }
            }
        }

        // 3. System free space
        use sysinfo::Disks;
        let disks = Disks::new_with_refreshed_list();
        let canonical_path = std::fs::canonicalize(&base_path).unwrap_or_else(|_| base_path.clone());
        let free_space = disks.iter()
            .filter(|d| canonical_path.starts_with(d.mount_point()))
            .max_by_key(|d| d.mount_point().as_os_str().len())
            .map(|d| d.available_space())
            .or_else(|| {
                disks.iter()
                    .find(|d| d.mount_point() == std::path::Path::new("/"))
                    .map(|d| d.available_space())
            })
            .unwrap_or(100 * 1024 * 1024 * 1024);

        (total_size, project_stats, free_space, last_vacuum)
    }).await.unwrap_or((0, Vec::new(), 100 * 1024 * 1024 * 1024, "Never".to_string()));

    Ok(Json(json!({
        "total_size_bytes": result.0,
        "projects": result.1,
        "free_space_bytes": result.2,
        "last_vacuum": result.3
    })))
}

#[cfg(unix)]
fn set_private_mode(path: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
}

#[cfg(not(unix))]
fn set_private_mode(_path: &std::path::Path, _mode: u32) {}

fn valid_backup_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && name.ends_with(".db")
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
}

pub async fn create_backup(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> StatusCode {
    if !claims.is_admin {
        return StatusCode::FORBIDDEN;
    }
    let actor = claims.sub.clone();
    let db = Arc::clone(&state.db_manager);
    let id_for_task = id.clone();
    let result = tokio::task::spawn_blocking(move || {
        let conn = db.get_project_pool(&id_for_task).map_err(|_| StatusCode::NOT_FOUND)?.get().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let backups_dir = db.base_path.join("backups");
        let backup_path = backups_dir.join(format!("{}_{}.db", id_for_task, chrono::Utc::now().timestamp()));
        std::fs::create_dir_all(&backups_dir).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        set_private_mode(&backups_dir, 0o700);
        conn.execute("VACUUM INTO ?1", [backup_path.to_string_lossy().to_string()]).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        set_private_mode(&backup_path, 0o600);
        Ok::<_, StatusCode>(StatusCode::OK)
    }).await;

    let status = result.unwrap_or(Err(StatusCode::INTERNAL_SERVER_ERROR)).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    if status == StatusCode::OK {
        crate::handlers::settings_audit::log_audit(state.db_manager.clone(), &actor, "CREATE_BACKUP", &format!("project={}", id)).await;
    }
    status
}

pub async fn create_system_backup(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
) -> StatusCode {
    if !claims.is_admin {
        return StatusCode::FORBIDDEN;
    }
    let actor = claims.sub.clone();
    let db = Arc::clone(&state.db_manager);
    let result = tokio::task::spawn_blocking(move || {
        let conn = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let backups_dir = db.base_path.join("backups");
        let backup_path = backups_dir.join(format!("system_{}.db", chrono::Utc::now().timestamp()));
        std::fs::create_dir_all(&backups_dir).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        set_private_mode(&backups_dir, 0o700);
        conn.execute("VACUUM INTO ?1", [backup_path.to_string_lossy().to_string()]).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        set_private_mode(&backup_path, 0o600);
        Ok::<_, StatusCode>(StatusCode::OK)
    }).await;

    let status = result.unwrap_or(Err(StatusCode::INTERNAL_SERVER_ERROR)).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    if status == StatusCode::OK {
        crate::handlers::settings_audit::log_audit(state.db_manager.clone(), &actor, "CREATE_SYSTEM_BACKUP", "system").await;
    }
    status
}

pub async fn vacuum_project(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> StatusCode {
    if !claims.is_admin {
        return StatusCode::FORBIDDEN;
    }
    let db = Arc::clone(&state.db_manager);
    let result = tokio::task::spawn_blocking(move || {
        let conn = db.get_project_pool(&id).map_err(|_| StatusCode::NOT_FOUND)?.get().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        conn.execute("VACUUM", []).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        drop(conn);
        if let Ok(sys_conn) = db.get_system_conn() {
            let now = chrono::Utc::now().format("%Y-%m-%d %H:%M:%S UTC").to_string();
            let _ = sys_conn.execute(
                "INSERT OR REPLACE INTO system_settings (key, value) VALUES ('last_vacuum_at', ?1)",
                [&now],
            );
        }
        Ok(StatusCode::OK)
    }).await;

    result.unwrap_or(Err(StatusCode::INTERNAL_SERVER_ERROR)).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
}

pub async fn vacuum_all_databases(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
) -> StatusCode {
    if !claims.is_admin {
        return StatusCode::FORBIDDEN;
    }
    let db = Arc::clone(&state.db_manager);
    let result = tokio::task::spawn_blocking(move || {
        // 1. Vacuum system DB
        if let Ok(conn) = db.get_system_conn() {
            let _ = conn.execute("VACUUM", []);
        }

        // 2. Vacuum project DBs
        let projects = if let Ok(conn) = db.get_system_conn() {
            if let Ok(mut stmt) = conn.prepare("SELECT id FROM projects") {
                stmt.query_map([], |row| row.get::<_, String>(0)).unwrap().filter_map(|r| r.ok()).collect::<Vec<_>>()
            } else { vec![] }
        } else { vec![] };

        for pid in projects {
            if let Ok(pool) = db.get_project_pool(&pid) {
                if let Ok(conn) = pool.get() {
                    let _ = conn.execute("VACUUM", []);
                }
            }
        }
        if let Ok(conn) = db.get_system_conn() {
            let now = chrono::Utc::now().format("%Y-%m-%d %H:%M:%S UTC").to_string();
            let _ = conn.execute(
                "INSERT OR REPLACE INTO system_settings (key, value) VALUES ('last_vacuum_at', ?1)",
                [&now],
            );
        }
        Ok::<_, StatusCode>(StatusCode::OK)
    }).await;

    if let Ok(Ok(code)) = result {
        crate::handlers::settings_audit::log_audit(state.db_manager.clone(), "admin", "SYSTEM_VACUUM", "Optimized system and all project databases").await;
        code
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    }
}

pub async fn list_system_backups(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
) -> Result<Json<Value>, StatusCode> {
    if !claims.is_admin {
        return Err(StatusCode::FORBIDDEN);
    }
    let backups_dir = state.db_manager.base_path.join("backups");
    let result = tokio::task::spawn_blocking(move || {
        let mut list = Vec::new();
        let _ = std::fs::create_dir_all(&backups_dir);

        if let Ok(entries) = std::fs::read_dir(&backups_dir) {
            for entry in entries.filter_map(|e| e.ok()) {
                if let Ok(meta) = entry.metadata() {
                    if meta.is_file() {
                        let filename = entry.file_name().into_string().unwrap_or_default();
                        if filename.ends_with(".db") {
                            let size_bytes = meta.len();

                            let (backup_type, id_part, timestamp_part) = if filename.starts_with("system_") {
                                let ts_str = filename.replace("system_", "").replace(".db", "");
                                ("system".to_string(), "system".to_string(), ts_str)
                            } else {
                                let name_without_ext = filename.replace(".db", "");
                                let parts: Vec<&str> = name_without_ext.split('_').collect();
                                if parts.len() >= 2 {
                                    let id = parts[0..parts.len()-1].join("_");
                                    let ts = parts[parts.len()-1].to_string();
                                    ("project".to_string(), id, ts)
                                } else {
                                    ("unknown".to_string(), filename.clone(), "0".to_string())
                                }
                            };

                            let timestamp = timestamp_part.parse::<i64>().unwrap_or(0);
                            let created_at = if timestamp > 0 {
                                if let Some(dt) = chrono::DateTime::from_timestamp(timestamp, 0) {
                                    dt.format("%Y-%m-%d %H:%M:%S").to_string()
                                } else {
                                    "Unknown".to_string()
                                }
                            } else {
                                "Unknown".to_string()
                            };

                            list.push(json!({
                                "filename": filename,
                                "size_bytes": size_bytes,
                                "created_at": created_at,
                                "type": backup_type,
                                "id": id_part
                            }));
                        }
                    }
                }
            }
        }
        list.sort_by(|a, b| {
            let a_filename = a["filename"].as_str().unwrap_or("");
            let b_filename = b["filename"].as_str().unwrap_or("");
            b_filename.cmp(a_filename)
        });
        list
    }).await.unwrap_or(Vec::new());

    Ok(Json(json!(result)))
}

pub async fn delete_system_backup(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    axum::extract::Path(filename): axum::extract::Path<String>,
) -> StatusCode {
    if !claims.is_admin {
        return StatusCode::FORBIDDEN;
    }
    if !valid_backup_filename(&filename) {
        return StatusCode::BAD_REQUEST;
    }
    let path = state.db_manager.base_path.join("backups").join(&filename);
    let result = std::fs::remove_file(&path);
    if result.is_ok() {
        let action_details = format!("Deleted backup snapshot: {}", filename);
        let db_manager_clone = Arc::clone(&state.db_manager);
        let actor = claims.sub.clone();
        tokio::spawn(async move {
            crate::handlers::settings_audit::log_audit(db_manager_clone, &actor, "DELETE_BACKUP", &action_details).await;
        });
        StatusCode::OK
    } else {
        StatusCode::NOT_FOUND
    }
}

pub async fn restore_system_backup(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    axum::extract::Path(filename): axum::extract::Path<String>,
) -> StatusCode {
    if !claims.is_admin {
        return StatusCode::FORBIDDEN;
    }
    if !valid_backup_filename(&filename) {
        return StatusCode::BAD_REQUEST;
    }

    let actor = claims.sub.clone();
    let db = Arc::clone(&state.db_manager);
    let filename_for_task = filename.clone();
    let result = tokio::task::spawn_blocking(move || {
        let backup_path = db.base_path.join("backups").join(&filename_for_task);
        if !backup_path.exists() {
            return Err(StatusCode::NOT_FOUND);
        }

        if filename_for_task.starts_with("system_") {
            let src = rusqlite::Connection::open(&backup_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let mut dest = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

            let backup = rusqlite::backup::Backup::new(&src, &mut dest)
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

            backup.step(-1).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            Ok(StatusCode::OK)
        } else {
            let name_without_ext = filename_for_task.replace(".db", "");
            let parts: Vec<&str> = name_without_ext.split('_').collect();
            if parts.len() < 2 {
                return Err(StatusCode::BAD_REQUEST);
            }
            let project_id = parts[0..parts.len()-1].join("_");
            if !crate::db::is_valid_project_id(&project_id) {
                return Err(StatusCode::BAD_REQUEST);
            }

            // Validate the snapshot before replacing the live database.
            {
                let src = rusqlite::Connection::open_with_flags(
                    &backup_path,
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                ).map_err(|_| StatusCode::BAD_REQUEST)?;
                let integrity: String = src.query_row("PRAGMA integrity_check", [], |r| r.get(0))
                    .map_err(|_| StatusCode::BAD_REQUEST)?;
                if integrity != "ok" {
                    return Err(StatusCode::BAD_REQUEST);
                }
            }

            db.remove_project_resources(&project_id);

            let project_db_path = db.base_path.join("projects").join(format!("{}.db", project_id));
            // Replace atomically via a temporary file and drop stale WAL/SHM
            // sidecars from the previous database so they are not replayed
            // against the restored snapshot.
            let tmp_path = project_db_path.with_extension("db.restore.tmp");
            let _ = std::fs::remove_file(&tmp_path);
            if std::fs::copy(&backup_path, &tmp_path).is_err() {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(StatusCode::INTERNAL_SERVER_ERROR);
            }
            for suffix in ["-wal", "-shm"] {
                let mut sidecar = project_db_path.as_os_str().to_os_string();
                sidecar.push(suffix);
                let _ = std::fs::remove_file(std::path::PathBuf::from(sidecar));
            }
            if std::fs::rename(&tmp_path, &project_db_path).is_err() {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(StatusCode::INTERNAL_SERVER_ERROR);
            }
            set_private_mode(&project_db_path, 0o600);
            Ok(StatusCode::OK)
        }
    }).await;

    if let Ok(Ok(code)) = result {
        let action_details = format!("Restored backup snapshot: {}", filename);
        let db_manager_clone = Arc::clone(&state.db_manager);
        tokio::spawn(async move {
            crate::handlers::settings_audit::log_audit(db_manager_clone, &actor, "RESTORE_BACKUP", &action_details).await;
        });
        code
    } else {
        result.unwrap_or(Err(StatusCode::INTERNAL_SERVER_ERROR)).unwrap_err()
    }
}
