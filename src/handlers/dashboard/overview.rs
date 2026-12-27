use axum::{extract::{State, Query}, Json, http::StatusCode};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use crate::handlers::ingest::{AppState, normalize_browser, normalize_os, normalize_release_version};
use tokio::task;

#[derive(Deserialize, Clone, Default)]
pub struct DashboardParams {
    pub project_id: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub os: Option<String>,
    pub version: Option<String>,
}

fn valid_date(raw: &Option<String>) -> Option<String> {
    let s = raw.as_deref()?.trim();
    if s.is_empty() {
        return None;
    }
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .map(|d| d.format("%Y-%m-%d").to_string())
}

fn event_conditions(
    from: &Option<String>,
    to: &Option<String>,
    os: &Option<String>,
    version: &Option<String>,
) -> (String, Vec<String>) {
    let mut clauses: Vec<&str> = vec!["1=1"];
    let mut params: Vec<String> = Vec::new();
    if let Some(f) = from {
        clauses.push("substr(timestamp,1,10) >= ?");
        params.push(f.clone());
    }
    if let Some(t) = to {
        clauses.push("substr(timestamp,1,10) <= ?");
        params.push(t.clone());
    }
    if let Some(o) = os {
        clauses.push("os = ?");
        params.push(o.clone());
    }
    if let Some(v) = version {
        clauses.push("instr(release_version, ?) > 0");
        params.push(v.clone());
    }
    (clauses.join(" AND "), params)
}

fn session_conditions(
    from: &Option<String>,
    to: &Option<String>,
    version: &Option<String>,
) -> (String, Vec<String>) {
    let mut clauses: Vec<&str> = vec!["1=1"];
    let mut params: Vec<String> = Vec::new();
    if let Some(f) = from {
        clauses.push("substr(timestamp,1,10) >= ?");
        params.push(f.clone());
    }
    if let Some(t) = to {
        clauses.push("substr(timestamp,1,10) <= ?");
        params.push(t.clone());
    }
    if let Some(v) = version {
        clauses.push("instr(release_version, ?) > 0");
        params.push(v.clone());
    }
    (clauses.join(" AND "), params)
}

fn query_pairs(conn: &rusqlite::Connection, sql: &str, params: &[String]) -> Vec<(String, i64)> {
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn.prepare(sql) {
        if let Ok(rows) = stmt.query_map(rusqlite::params_from_iter(params.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        }) {
            for row in rows.filter_map(|r| r.ok()) {
                out.push(row);
            }
        }
    }
    out
}

pub async fn get_dashboard_stats(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<crate::handlers::auth::Claims>,
    Query(params): Query<DashboardParams>,
) -> Result<Json<Value>, StatusCode> {
    let project_id = params.project_id.clone().unwrap_or_else(|| "all".to_string());

    if !crate::handlers::auth::check_project_access(&state, &claims, &project_id).await {
        return Err(StatusCode::FORBIDDEN);
    }

    let mut from = valid_date(&params.from);
    let mut to = valid_date(&params.to);
    if let (Some(f), Some(t)) = (&from, &to) {
        if f > t {
            std::mem::swap(&mut from, &mut to);
        }
    }
    let os_filter = params.os.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| s.to_string());
    let version_filter = params.version.as_deref().map(str::trim).filter(|s| !s.is_empty())
        .map(|s| normalize_release_version(s));

    let cache_key = format!(
        "dashboard:{}:{}:{}:{}:{}",
        project_id,
        from.as_deref().unwrap_or(""),
        to.as_deref().unwrap_or(""),
        os_filter.as_deref().unwrap_or(""),
        version_filter.as_deref().unwrap_or(""),
    );

    if project_id != "all" {
        let cache = state.db_manager.get_project_cache(&project_id);
        if let Some(cached) = cache.get(&cache_key).await {
            return Ok(Json(cached));
        }
    } else if let Some(cached) = state.db_manager.cache.get(&cache_key).await {
        return Ok(Json(cached));
    }

    let db = Arc::clone(&state.db_manager);
    let project_filter = params.project_id.clone();

    let result = task::spawn_blocking(move || {
        let mut projects = Vec::new();
        if let Ok(conn) = db.get_system_conn() {
            let mut stmt = conn.prepare("SELECT id, name, api_key, created_at FROM projects").ok()?;
            projects = stmt.query_map([], |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "name": row.get::<_, String>(1)?,
                    "api_key": row.get::<_, String>(2)?,
                    "created_at": row.get::<_, String>(3)?,
                }))
            }).ok()?.filter_map(|r| r.ok()).collect();
        }

        let mut all_issues = Vec::new();
        let mut os_dist: HashMap<String, i64> = HashMap::new();
        let mut browser_dist: HashMap<String, i64> = HashMap::new();
        let mut region_dist: HashMap<String, i64> = HashMap::new();
        let mut custom_events: HashMap<String, i64> = HashMap::new();
        // normalized release -> (sessions, errors)
        let mut release_sessions: HashMap<(String, String), (i64, i64)> = HashMap::new();
        let mut release_users: HashMap<(String, String), HashSet<String>> = HashMap::new();
        let mut os_options: HashSet<String> = HashSet::new();
        let mut version_options: HashSet<String> = HashSet::new();
        let mut data_min: Option<String> = None;
        let mut data_max: Option<String> = None;

        let filtered_projects: Vec<Value> = match project_filter.as_deref() {
            Some("all") | None => projects.clone(),
            Some(pid) => projects.iter().filter(|p| p["id"].as_str() == Some(pid)).cloned().collect(),
        };

        for p in &filtered_projects {
            let id = p["id"].as_str()?;
            if let Ok(pool) = db.get_project_pool(id) {
                if let Ok(conn) = pool.get() {
                    let mut stmt = conn.prepare(
                        "SELECT id, title, culprit, status, count, users_affected, last_seen, is_suppressed, resolved_in_version \
                         FROM issues ORDER BY last_seen DESC LIMIT 50"
                    ).ok()?;
                    let issues: Vec<Value> = stmt.query_map([], |row| {
                        Ok(json!({
                            "id": row.get::<_, String>(0)?,
                            "project_id": id,
                            "title": row.get::<_, String>(1)?,
                            "culprit": row.get::<_, Option<String>>(2)?,
                            "status": row.get::<_, String>(3)?,
                            "count": row.get::<_, i32>(4)?,
                            "users_affected": row.get::<_, i32>(5)?,
                            "last_seen": row.get::<_, String>(6)?,
                            "is_suppressed": row.get::<_, i32>(7)? == 1,
                            "resolved_in_version": row.get::<_, Option<String>>(8)?,
                        }))
                    }).ok()?.filter_map(|r| r.ok()).collect();
                    all_issues.extend(issues);

                    let (ev_cond, ev_params) = event_conditions(&from, &to, &os_filter, &version_filter);
                    let (sess_cond, sess_params) = session_conditions(&from, &to, &version_filter);

                    let agg = |dist: &mut HashMap<String, i64>, col: &str| {
                        let sql = format!(
                            "SELECT {col}, COUNT(DISTINCT COALESCE(hwid, ip_address)) FROM events \
                             WHERE {col} IS NOT NULL AND {ev_cond} GROUP BY {col}"
                        );
                        for (key, count) in query_pairs(&conn, &sql, &ev_params) {
                            *dist.entry(key).or_insert(0) += count;
                        }
                    };
                    agg(&mut os_dist, "os");
                    agg(&mut browser_dist, "browser");
                    agg(&mut region_dist, "region");

                    // Filter options should stay stable regardless of the current
                    // period/OS/version selection so the user can switch filters.
                    for (key, _) in query_pairs(&conn, "SELECT DISTINCT os, 1 FROM events WHERE os IS NOT NULL", &[]) {
                        if let Some(norm) = normalize_os(Some(key)) {
                            os_options.insert(norm);
                        }
                    }
                    for (key, _) in query_pairs(&conn, "SELECT DISTINCT release_version, 1 FROM events WHERE release_version IS NOT NULL", &[]) {
                        let norm = normalize_release_version(&key);
                        if !norm.is_empty() {
                            version_options.insert(norm);
                        }
                    }
                    for (key, _) in query_pairs(&conn, "SELECT DISTINCT release_version, 1 FROM sessions WHERE release_version IS NOT NULL", &[]) {
                        let norm = normalize_release_version(&key);
                        if !norm.is_empty() {
                            version_options.insert(norm);
                        }
                    }
                    if let Ok(mut s) = conn.prepare(
                        "SELECT MIN(substr(timestamp,1,10)), MAX(substr(timestamp,1,10)) FROM events WHERE timestamp IS NOT NULL"
                    ) {
                        if let Ok((mn, mx)) = s.query_row([], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?))) {
                            if let Some(mn) = mn { data_min = Some(data_min.map_or(mn.clone(), |cur| cur.min(mn))); }
                            if let Some(mx) = mx { data_max = Some(data_max.map_or(mx.clone(), |cur| cur.max(mx))); }
                        }
                    }
                    if let Ok(mut s) = conn.prepare(
                        "SELECT MIN(substr(timestamp,1,10)), MAX(substr(timestamp,1,10)) FROM sessions WHERE timestamp IS NOT NULL"
                    ) {
                        if let Ok((mn, mx)) = s.query_row([], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?))) {
                            if let Some(mn) = mn { data_min = Some(data_min.map_or(mn.clone(), |cur| cur.min(mn))); }
                            if let Some(mx) = mx { data_max = Some(data_max.map_or(mx.clone(), |cur| cur.max(mx))); }
                        }
                    }

                    // Custom event counts are computed from the events table so
                    // period/OS/version filters apply consistently.
                    let ev_count_sql = format!(
                        "SELECT title, COUNT(*) FROM events WHERE event_type = 'posthog' AND title IS NOT NULL AND {ev_cond} GROUP BY title"
                    );
                    for (name, count) in query_pairs(&conn, &ev_count_sql, &ev_params) {
                        *custom_events.entry(name).or_insert(0) += count;
                    }

                    // Releases: stability from Sentry sessions, unique users from
                    // both Sentry and PostHog events, normalized to semver.
                    let mut release_event_seen: HashSet<(String, String)> = HashSet::new();
                    let seen_sql = format!(
                        "SELECT DISTINCT release_version FROM events WHERE release_version IS NOT NULL AND {ev_cond}"
                    );
                    if let Ok(mut s) = conn.prepare(&seen_sql) {
                        if let Ok(rows) = s.query_map(rusqlite::params_from_iter(ev_params.iter()), |row| row.get::<_, String>(0)) {
                            for raw in rows.filter_map(|r| r.ok()) {
                                let norm = normalize_release_version(&raw);
                                if !norm.is_empty() {
                                    release_event_seen.insert((id.to_string(), norm));
                                }
                            }
                        }
                    }
                    let users_sql = format!(
                        "SELECT release_version, COALESCE(hwid, ip_address) FROM events WHERE release_version IS NOT NULL AND COALESCE(hwid, ip_address) IS NOT NULL AND {ev_cond}"
                    );
                    if let Ok(mut s) = conn.prepare(&users_sql) {
                        if let Ok(rows) = s.query_map(rusqlite::params_from_iter(ev_params.iter()), |row| {
                            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                        }) {
                            for (raw, hwid) in rows.filter_map(|r| r.ok()) {
                                let norm = normalize_release_version(&raw);
                                if norm.is_empty() { continue; }
                                release_users.entry((id.to_string(), norm)).or_default().insert(hwid);
                            }
                        }
                    }
                    let sess_sql = format!(
                        "SELECT release_version, COUNT(*), COALESCE(SUM(is_error), 0), COALESCE(hwid, ip_address) FROM sessions \
                         WHERE release_version IS NOT NULL AND {sess_cond} GROUP BY release_version, COALESCE(hwid, ip_address)"
                    );
                    if let Ok(mut s) = conn.prepare(&sess_sql) {
                        if let Ok(rows) = s.query_map(rusqlite::params_from_iter(sess_params.iter()), |row| {
                            Ok((
                                row.get::<_, String>(0)?,
                                row.get::<_, i64>(1)?,
                                row.get::<_, i64>(2)?,
                                row.get::<_, Option<String>>(3)?,
                            ))
                        }) {
                            for (raw, total, errors, hwid) in rows.filter_map(|r| r.ok()) {
                                let norm = normalize_release_version(&raw);
                                if norm.is_empty() { continue; }
                                let entry = release_sessions.entry((id.to_string(), norm.clone())).or_insert((0, 0));
                                entry.0 += total;
                                entry.1 += errors;
                                if let Some(h) = hwid {
                                    release_users.entry((id.to_string(), norm)).or_default().insert(h);
                                }
                            }
                        }
                    }
                    // Ensure event-only releases appear in the table.
                    for (proj_id, version) in &release_event_seen {
                        release_sessions.entry((proj_id.clone(), version.clone())).or_insert((0, 0));
                    }
                    if os_filter.is_some() {
                        // Sessions do not store OS, so with an OS filter only keep
                        // releases that actually have matching events.
                        release_sessions.retain(|(proj_id, version), _| release_event_seen.contains(&(proj_id.clone(), version.clone())));
                    }
                }
            }
        }

        // Re-normalize historical values on read as a safety net for databases
        // written before canonical OS/browser normalization existed.
        let merge_normalized = |raw: HashMap<String, i64>,
                                normalize: fn(Option<String>) -> Option<String>|
         -> HashMap<String, i64> {
            let mut out: HashMap<String, i64> = HashMap::new();
            for (key, count) in raw {
                if let Some(normalized) = normalize(Some(key)) {
                    *out.entry(normalized).or_insert(0) += count;
                }
            }
            out
        };

        let format_dist = |map: HashMap<String, i64>| -> Vec<Value> {
            let mut v: Vec<_> = map.into_iter().map(|(k, c)| json!({ "name": k, "count": c })).collect();
            v.sort_by(|a, b| b["count"].as_i64().cmp(&a["count"].as_i64()));
            v
        };

        let os_dist = format_dist(merge_normalized(os_dist, normalize_os));
        let browser_dist = format_dist(merge_normalized(browser_dist, normalize_browser));
        let region_dist = format_dist(region_dist);

        let mut custom_events: Vec<Value> = custom_events
            .into_iter()
            .map(|(k, v)| json!({ "name": k, "count": v }))
            .collect();
        custom_events.sort_by(|a, b| b["count"].as_i64().cmp(&a["count"].as_i64()));
        custom_events.truncate(12);

        let total_users: i64 = release_users.values().map(|s| s.len() as i64).sum();
        let total_sessions: i64 = release_sessions.values().map(|v| v.0).sum();
        let mut releases_list = Vec::new();
        for ((pid, ver), (total, errors)) in &release_sessions {
            let users = release_users.get(&(pid.clone(), ver.clone())).map(|s| s.len() as i64).unwrap_or(0);
            let stability = if *total > 0 {
                Some(((*total - *errors) as f64 / *total as f64) * 100.0)
            } else {
                None
            };
            let adoption = if total_users > 0 {
                (users as f64 / total_users as f64) * 100.0
            } else if total_sessions > 0 {
                (*total as f64 / total_sessions as f64) * 100.0
            } else {
                0.0
            };
            let pname = projects.iter()
                .find(|proj| proj["id"].as_str() == Some(pid.as_str()))
                .and_then(|proj| proj["name"].as_str())
                .unwrap_or(pid.as_str());
            releases_list.push(json!({
                "project_id": pid,
                "project_name": pname,
                "version": ver,
                "total_sessions": total,
                "error_sessions": errors,
                "unique_users": users,
                "stability": stability,
                "adoption": adoption,
                "adoption_basis": if total_users > 0 { "users" } else { "sessions" },
            }));
        }
        releases_list.sort_by(|a, b| {
            b["unique_users"].as_i64().cmp(&a["unique_users"].as_i64())
                .then_with(|| b["total_sessions"].as_i64().cmp(&a["total_sessions"].as_i64()))
        });

        let mut os_options: Vec<String> = os_options.into_iter().collect();
        os_options.sort();
        let mut version_options: Vec<String> = version_options.into_iter().collect();
        version_options.sort_by(|a, b| b.cmp(a));

        Some(json!({
            "issues": all_issues,
            "total_events": all_issues.iter().map(|i| i["count"].as_i64().unwrap_or(0)).sum::<i64>(),
            "projects_count": projects.len(),
            "os_distribution": os_dist,
            "browser_distribution": browser_dist,
            "region_distribution": region_dist,
            "releases": releases_list,
            "custom_events": custom_events,
            "filter_options": {
                "os": os_options,
                "versions": version_options,
            },
            "data_range": {
                "min": data_min,
                "max": data_max,
            },
        }))
    }).await.unwrap_or(None);

    let value = result.unwrap_or_else(|| json!({
        "issues": [], "total_events": 0, "projects_count": 0,
        "filter_options": { "os": [], "versions": [] }, "data_range": { "min": null, "max": null }
    }));

    if project_id != "all" {
        let cache = state.db_manager.get_project_cache(&project_id);
        cache.insert(cache_key, value.clone()).await;
    } else {
        state.db_manager.cache.insert(cache_key, value.clone()).await;
    }

    Ok(Json(value))
}
