use axum::{
    extract::{State, Path as AxumPath, Query},
    http::{header, StatusCode},
    response::IntoResponse,
};
use std::sync::Arc;
use crate::handlers::ingest::AppState;
use crate::handlers::auth::Claims;

struct ReceiverStream {
    rx: tokio::sync::mpsc::Receiver<Result<axum::body::Bytes, std::io::Error>>,
}

impl futures_util::stream::Stream for ReceiverStream {
    type Item = Result<axum::body::Bytes, std::io::Error>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx)
    }
}

// GET /api/projects/:project_id/issues/:id/export
pub async fn export_issue_data(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<Claims>,
    AxumPath((project_id, issue_id)): AxumPath<(String, String)>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<impl IntoResponse, StatusCode> {
    if !crate::handlers::auth::check_project_access(&state, &claims, &project_id).await {
        return Err(StatusCode::FORBIDDEN);
    }
    let format = match params.get("format").map(|s| s.as_str()).unwrap_or("json") {
        "csv" => "csv",
        "json" => "json",
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    let db = Arc::clone(&state.db_manager);

    let pool = db.get_project_pool(&project_id).map_err(|_| StatusCode::NOT_FOUND)?;

    let (tx, rx) = tokio::sync::mpsc::channel::<Result<axum::body::Bytes, std::io::Error>>(100);

    let iid = issue_id.clone();
    let format_clone = format;

    // 1. Spawn blocking DB worker
    tokio::task::spawn_blocking(move || {
        if let Ok(conn) = pool.get() {
            if let Ok(mut stmt) = conn.prepare(
                "SELECT id, timestamp, event_type, os, browser, region, payload_hash \
                 FROM events \
                 WHERE issue_id = ? ORDER BY timestamp DESC LIMIT 10000"
            ) {
                let rows = stmt.query_map([&iid], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                        row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                        row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                        row.get::<_, String>(6)?,
                    ))
                });

                if let Ok(rows) = rows {
                    if format_clone == "csv" {
                        // Stream CSV header
                        if tx.blocking_send(Ok(axum::body::Bytes::from("ID,Timestamp,Type,OS,Browser,Region,PayloadHash\n"))).is_err() {
                            return;
                        }

                        for r in rows.filter_map(|r| r.ok()) {
                            fn csv_escape(v: &str) -> String {
                                let mut s = v.replace('"', "\"\"");
                                if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
                                    s.insert(0, '\'');
                                }
                                format!("\"{}\"", s)
                            }
                            let csv_row = format!("{},{},{},{},{},{},{}\n",
                                csv_escape(&r.0), csv_escape(&r.1), csv_escape(&r.2),
                                csv_escape(&r.3), csv_escape(&r.4), csv_escape(&r.5), csv_escape(&r.6)
                            );
                            if tx.blocking_send(Ok(axum::body::Bytes::from(csv_row))).is_err() {
                                return; // receiver dropped
                            }
                        }
                    } else {
                        // Stream JSON Array chunk-by-chunk
                        if tx.blocking_send(Ok(axum::body::Bytes::from("[\n"))).is_err() {
                            return;
                        }

                        let mut first = true;
                        for r in rows.filter_map(|r| r.ok()) {
                            let comma = if first { first = false; "" } else { ",\n" };
                            let value = serde_json::json!({
                                "id": r.0, "timestamp": r.1, "event_type": r.2,
                                "os": r.3, "browser": r.4, "region": r.5, "payload_hash": r.6
                            });
                            let json_chunk = format!("{}{}", comma, value);
                            if tx.blocking_send(Ok(axum::body::Bytes::from(json_chunk))).is_err() {
                                return; // receiver dropped
                            }
                        }

                        let _ = tx.blocking_send(Ok(axum::body::Bytes::from("\n]")));
                    }
                }
            }
        }
    });

    let safe_filename_id: String = issue_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(128).collect();
    let body = axum::body::Body::from_stream(ReceiverStream { rx });

    if format == "csv" {
        let headers = [
            (header::CONTENT_TYPE, "text/csv".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"issue_{}.csv\"", safe_filename_id)),
        ];
        Ok((StatusCode::OK, headers, body))
    } else {
        let headers = [
            (header::CONTENT_TYPE, "application/json".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"issue_{}.json\"", safe_filename_id)),
        ];
        Ok((StatusCode::OK, headers, body))
    }
}
