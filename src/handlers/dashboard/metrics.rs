//! Custom dashboard metrics API.
//!
//! * `POST /api/dashboard/metric` — executes one metric from a project's
//!   dashboard config for a project with period, granularity and OS/version
//!   filters.
//! * `GET /api/dashboard/metrics/catalog` — returns the configured metric
//!   definitions (localized titles, descriptions and formulas for `lang=ru|en`)
//!   plus available filter values.
//! * `GET/POST /api/dashboard/metrics/config` — reads and stores the
//!   product-agnostic metric configuration for a project.
//!
//! Nothing in this file knows about a specific product: the metric config is
//! plain JSON stored per project.

use axum::{extract::{Query, State}, http::StatusCode, Json};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::task;

use crate::handlers::ingest::AppState;
use super::metrics_engine::{
    effective_chart, effective_kind, evaluate, localized_metric, normalize_os_name,
    parse_posthog_version, parse_ram_bytes, parse_sentry_version, query_kind, validate_config,
    DashboardConfig, DashboardFilters, Dataset, EventKind, Granularity, Lang, LoadSettings,
    MetricParams, TelemetryEvent,
};

#[derive(Deserialize, Debug, Clone, Default)]
pub struct ApiFilters {
    #[serde(alias = "launcher_version")]
    pub version: Option<String>,
    pub os: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct MetricQueryRequest {
    pub project_id: String,
    pub metric: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub granularity: Option<String>,
    #[serde(default)]
    pub filters: Option<ApiFilters>,
    pub lang: Option<String>,
    /// Optional inline config override (e.g. preview before saving).
    #[serde(default)]
    pub config: Option<Value>,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct CatalogParams {
    pub project_id: Option<String>,
    pub lang: Option<String>,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub struct MetricConfigParams {
    pub project_id: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct SaveMetricConfigRequest {
    pub project_id: String,
    pub config: Value,
}

// ---------------------------------------------------------------------------
// Dataset cache
// ---------------------------------------------------------------------------

struct CacheEntry {
    loaded_at: Instant,
    dataset: Arc<Dataset>,
}

static DATASET_CACHE: OnceLock<Mutex<HashMap<String, CacheEntry>>> = OnceLock::new();
const CACHE_TTL: Duration = Duration::from_secs(20);
const CACHE_MAX_ENTRIES: usize = 32;

fn cache_key(project_id: &str, from: NaiveDate, to: NaiveDate, settings: &LoadSettings) -> String {
    let settings_key = serde_json::to_string(settings).unwrap_or_default();
    format!("{}|{}|{}|{}", project_id, from, to, settings_key)
}

fn cache_get(key: &str) -> Option<Arc<Dataset>> {
    let mutex = DATASET_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let map = mutex.lock().ok()?;
    let entry = map.get(key)?;
    if entry.loaded_at.elapsed() <= CACHE_TTL {
        Some(Arc::clone(&entry.dataset))
    } else {
        None
    }
}

fn cache_put(key: String, dataset: Arc<Dataset>) {
    let mutex = DATASET_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut map) = mutex.lock() {
        if map.len() >= CACHE_MAX_ENTRIES {
            map.clear();
        }
        map.insert(key, CacheEntry { loaded_at: Instant::now(), dataset });
    }
}

// ---------------------------------------------------------------------------
// Config persistence
// ---------------------------------------------------------------------------

fn parse_config_value(value: &Value) -> Result<DashboardConfig, String> {
    let config: DashboardConfig =
        serde_json::from_value(value.clone()).map_err(|e| format!("invalid config: {}", e))?;
    validate_config(&config)?;
    Ok(config)
}

fn load_config_from_conn(conn: &Connection, project_id: &str) -> Result<DashboardConfig, String> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT config FROM project_metric_configs WHERE project_id = ?1",
            [project_id],
            |row| row.get(0),
        )
        .ok();
    let Some(raw) = raw else {
        return Ok(DashboardConfig::default());
    };
    let value: Value = serde_json::from_str(&raw).map_err(|e| format!("invalid stored config: {}", e))?;
    parse_config_value(&value)
}

// ---------------------------------------------------------------------------
// Parsing helpers
// ---------------------------------------------------------------------------

fn parse_date(s: &str) -> Option<NaiveDate> {
    let trimmed = s.trim();
    let head: String = trimmed.chars().take(10).collect();
    NaiveDate::parse_from_str(&head, "%Y-%m-%d").ok()
}

fn parse_timestamp(s: &str) -> Option<DateTime<Utc>> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.with_timezone(&Utc));
    }
    for fmt in ["%Y-%m-%dT%H:%M:%S%.f%z", "%Y-%m-%d %H:%M:%S%.f%z", "%Y-%m-%dT%H:%M:%S%.fZ"] {
        if let Ok(dt) = DateTime::parse_from_str(trimmed, fmt) {
            return Some(dt.with_timezone(&Utc));
        }
    }
    for fmt in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            return Some(ndt.and_utc());
        }
    }
    if let Ok(d) = NaiveDate::parse_from_str(&trimmed.chars().take(10).collect::<String>(), "%Y-%m-%d") {
        return d.and_hms_opt(0, 0, 0).map(|ndt| ndt.and_utc());
    }
    None
}

fn decode_payload(data: &[u8]) -> Option<String> {
    let bytes = zstd::stream::decode_all(data).ok()?;
    Some(String::from_utf8_lossy(&bytes).to_string())
}

fn parse_posthog_payload(text: &str) -> Option<Value> {
    serde_json::from_str::<Value>(text).ok()
}

/// Sentry envelopes are line-delimited: envelope header, item header, event JSON.
fn parse_sentry_payload(text: &str) -> Option<Value> {
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with('{') {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(line) {
            let is_event = v.get("contexts").is_some()
                || v.get("exception").is_some()
                || (v.get("event_id").is_some() && v.get("sdk").is_some())
                || (v.get("event_id").is_some() && v.get("sdk").is_none() && v.get("sent_at").is_none() && v.get("length").is_none() && v.get("message").is_some());
            if is_event && v.get("sent_at").is_none() && v.get("length").is_none() {
                return Some(v);
            }
        }
    }
    None
}

fn string_field(props: &Map<String, Value>, key: &str) -> Option<String> {
    props.get(key).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| s.to_string())
}

fn set_field(props: &Map<String, Value>, key: &str) -> Option<String> {
    props
        .get("$set")
        .and_then(|v| v.as_object())
        .and_then(|m| m.get(key))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

/// First non-empty string property among the configured candidate keys
/// (direct property first, then `$set` person properties).
fn first_string_prop(props: &Map<String, Value>, keys: &[String]) -> Option<String> {
    for key in keys {
        if let Some(v) = string_field(props, key) {
            return Some(v);
        }
    }
    for key in keys {
        if let Some(v) = set_field(props, key) {
            return Some(v);
        }
    }
    None
}

fn first_ram_prop(props: &Map<String, Value>, keys: &[String]) -> Option<i64> {
    keys.iter().find_map(|key| props.get(key).and_then(parse_ram_bytes))
}

// ---------------------------------------------------------------------------
// Loading
// ---------------------------------------------------------------------------

struct RangeInfo {
    min: Option<NaiveDate>,
    max: Option<NaiveDate>,
}

fn query_range(conn: &Connection) -> RangeInfo {
    let row = conn
        .query_row("SELECT MIN(timestamp), MAX(timestamp) FROM events", [], |r| {
            Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?))
        })
        .unwrap_or((None, None));
    RangeInfo {
        min: row.0.as_deref().and_then(parse_date),
        max: row.1.as_deref().and_then(parse_date),
    }
}

fn load_first_seen(conn: &Connection) -> HashMap<String, NaiveDate> {
    let mut out = HashMap::new();
    let mut stmt = match conn.prepare(
        "SELECT hwid, MIN(timestamp) FROM events WHERE hwid IS NOT NULL AND hwid != '' GROUP BY hwid",
    ) {
        Ok(s) => s,
        Err(_) => return out,
    };
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
    });
    if let Ok(rows) = rows {
        for row in rows.flatten() {
            if let Some(d) = row.1.as_deref().and_then(parse_date) {
                out.insert(row.0, d);
            }
        }
    }
    out
}

fn load_dataset(
    conn: &Connection,
    range: &RangeInfo,
    from: NaiveDate,
    to: NaiveDate,
    settings: &LoadSettings,
) -> Result<Dataset, StatusCode> {
    let first_seen = load_first_seen(conn);

    let mut stmt = conn
        .prepare(
            "SELECT e.timestamp, e.event_type, e.hwid, e.os, e.release_version, e.title, e.payload_hash, p.data \
             FROM events e LEFT JOIN payloads p ON e.payload_hash = p.hash \
             WHERE substr(e.timestamp, 1, 10) >= ?1 AND substr(e.timestamp, 1, 10) <= ?2 \
             ORDER BY e.timestamp",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let rows = stmt
        .query_map(rusqlite::params![from.format("%Y-%m-%d").to_string(), to.format("%Y-%m-%d").to_string()], |row| {
            Ok(RawRow {
                timestamp: row.get(0)?,
                event_type: row.get(1)?,
                hwid: row.get(2)?,
                os: row.get(3)?,
                release_version: row.get(4)?,
                title: row.get(5)?,
                payload_hash: row.get(6)?,
                data: row.get(7)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut parsed: Vec<TelemetryEvent> = Vec::new();

    for row in rows {
        let row = row.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let Some(ts) = row.timestamp.as_deref().and_then(parse_timestamp) else {
            continue;
        };
        let date = ts.date_naive();

        let is_sentry = row.event_type.as_deref() == Some("sentry");
        let decoded = row.data.as_deref().and_then(decode_payload);
        let payload: Option<Value> = decoded.as_deref().and_then(|text| {
            if is_sentry {
                parse_sentry_payload(text)
            } else {
                parse_posthog_payload(text)
            }
        });

        let (kind, name, props, os, version, arch, ram_bytes, os_version) = if is_sentry {
            let (os_ver, sentry_arch, sentry_ram) = payload
                .as_ref()
                .map(extract_sentry_context)
                .unwrap_or((None, None, None));
            let title = row.title.clone().unwrap_or_else(|| "unknown".to_string());
            let name = title.lines().next().unwrap_or("unknown").trim().to_string();
            (
                EventKind::Sentry,
                if name.is_empty() { "unknown".to_string() } else { name },
                Map::new(),
                normalize_os_name(row.os.as_deref()),
                parse_sentry_version(row.release_version.as_deref()),
                sentry_arch,
                sentry_ram,
                os_ver,
            )
        } else {
            let props = payload
                .as_ref()
                .and_then(|p| p.get("properties"))
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            let name = payload
                .as_ref()
                .and_then(|p| p.get("event"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .or_else(|| row.title.clone())
                .unwrap_or_else(|| "unknown".to_string());

            let os_raw = first_string_prop(&props, &settings.os_props).or_else(|| row.os.clone());
            let version = parse_posthog_version(&props, &settings.version_props);
            let arch = first_string_prop(&props, &settings.arch_props);
            let ram_bytes = first_ram_prop(&props, &settings.ram_props);
            let os_version = first_string_prop(&props, &settings.os_version_props);
            (
                EventKind::Posthog,
                name,
                props,
                normalize_os_name(os_raw.as_deref()),
                version,
                arch,
                ram_bytes,
                os_version,
            )
        };

        // Stable deduplication: identical payloads are repeated deliveries.
        let dedupe_key = match row.payload_hash.as_deref() {
            Some(h) if !h.is_empty() => format!("h:{}", h),
            _ => format!(
                "f:{}|{}|{}|{}",
                ts.timestamp_millis(),
                if is_sentry { "sentry" } else { "posthog" },
                name,
                row.hwid.as_deref().unwrap_or("")
            ),
        };
        if !seen_keys.insert(dedupe_key) {
            continue;
        }

        parsed.push(TelemetryEvent {
            ts,
            date,
            kind,
            name,
            user: row.hwid.filter(|s| !s.is_empty()),
            os,
            version,
            arch,
            ram_bytes,
            os_version,
            props,
        });
    }

    // Build per-user version timeline from all loaded version-carrying events.
    let mut version_timeline: HashMap<String, Vec<(DateTime<Utc>, String)>> = HashMap::new();
    for ev in &parsed {
        if let (Some(user), Some(ver)) = (ev.user.as_ref(), ev.version.as_ref()) {
            version_timeline
                .entry(user.clone())
                .or_default()
                .push((ev.ts, ver.clone()));
        }
    }
    for list in version_timeline.values_mut() {
        list.sort_by_key(|(t, _)| *t);
    }

    let mut events: Vec<TelemetryEvent> = Vec::new();
    for mut ev in parsed {
        if ev.version.is_none() {
            if let Some(user) = ev.user.as_deref() {
                ev.version = timeline_version_at(&version_timeline, user, ev.ts);
            }
        }
        if ev.date >= from && ev.date <= to {
            events.push(ev);
        }
    }
    events.sort_by_key(|e| e.ts);

    Ok(Dataset {
        events,
        first_seen,
        version_timeline,
        data_min_date: range.min,
        data_max_date: range.max,
        from,
        to,
    })
}

fn timeline_version_at(
    timeline: &HashMap<String, Vec<(DateTime<Utc>, String)>>,
    user: &str,
    ts: DateTime<Utc>,
) -> Option<String> {
    let list = timeline.get(user)?;
    let mut found = None;
    for (t, v) in list {
        if *t <= ts {
            found = Some(v.clone());
        } else {
            break;
        }
    }
    found
}

fn extract_sentry_context(payload: &Value) -> (Option<String>, Option<String>, Option<i64>) {
    let contexts = payload.get("contexts");
    let os_version = contexts
        .and_then(|c| c.get("os"))
        .and_then(|o| o.get("version"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let device = contexts.and_then(|c| c.get("device"));
    let arch = device
        .and_then(|d| d.get("arch"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let ram = device.and_then(|d| d.get("memory_size")).and_then(parse_ram_bytes);
    (os_version, arch, ram)
}

struct RawRow {
    timestamp: Option<String>,
    event_type: Option<String>,
    hwid: Option<String>,
    os: Option<String>,
    release_version: Option<String>,
    title: Option<String>,
    payload_hash: Option<String>,
    data: Option<Vec<u8>>,
}

/// Loads a cached dataset for the given period and metric settings.
fn load_cached_dataset(
    conn: &Connection,
    project_id: &str,
    range: &RangeInfo,
    from: NaiveDate,
    to: NaiveDate,
    settings: &LoadSettings,
) -> Result<Arc<Dataset>, StatusCode> {
    let key = cache_key(project_id, from, to, settings);
    if let Some(ds) = cache_get(&key) {
        return Ok(ds);
    }
    let ds = Arc::new(load_dataset(conn, range, from, to, settings)?);
    cache_put(key, Arc::clone(&ds));
    Ok(ds)
}

pub(crate) fn project_exists(db: &Arc<crate::db::DbManager>, project_id: &str) -> Result<(), StatusCode> {
    let conn = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let exists: bool = conn
        .query_row("SELECT 1 FROM projects WHERE id = ?1", [project_id], |_| Ok(true))
        .unwrap_or(false);
    if exists {
        Ok(())
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

pub async fn execute_metric_query(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<crate::handlers::auth::Claims>,
    Json(payload): Json<MetricQueryRequest>,
) -> Result<Json<Value>, StatusCode> {
    if !crate::handlers::auth::check_project_access(&state, &claims, &payload.project_id).await {
        return Err(StatusCode::FORBIDDEN);
    }

    let project_id = payload.project_id.clone();
    let db = Arc::clone(&state.db_manager);

    let result = task::spawn_blocking(move || {
        project_exists(&db, &project_id)?;

        let config = match payload.config.clone() {
            Some(value) => parse_config_value(&value).map_err(|e| {
                tracing::warn!("Rejected inline metric config: {}", e);
                StatusCode::BAD_REQUEST
            })?,
            None => {
                let sys = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                load_config_from_conn(&sys, &project_id).map_err(|e| {
                    tracing::warn!("Invalid stored metric config for {}: {}", project_id, e);
                    StatusCode::BAD_REQUEST
                })?
            }
        };
        if config.find_metric(&payload.metric).is_none() {
            return Err(StatusCode::BAD_REQUEST);
        }

        let pool = db.get_project_pool(&project_id).map_err(|_| StatusCode::NOT_FOUND)?;
        let conn = pool.get().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let range = query_range(&conn);

        let from = payload
            .from
            .as_deref()
            .and_then(parse_date)
            .or(range.min)
            .unwrap_or_else(|| Utc::now().date_naive());
        let to = payload
            .to
            .as_deref()
            .and_then(parse_date)
            .or(range.max)
            .unwrap_or_else(|| Utc::now().date_naive());
        if from > to {
            return Err(StatusCode::BAD_REQUEST);
        }

        let dataset = load_cached_dataset(&conn, &project_id, &range, from, to, &config.settings)?;

        let filters = payload.filters.unwrap_or_default();
        let params = MetricParams {
            from,
            to,
            granularity: Granularity::parse(payload.granularity.as_deref()),
            filters: DashboardFilters {
                version: filters.version.filter(|s| !s.trim().is_empty()),
                os: filters.os.filter(|s| !s.trim().is_empty()),
            },
            lang: Lang::parse(payload.lang.as_deref()),
        };

        let mut result = evaluate(&dataset, &config, &payload.metric, &params)
            .ok_or(StatusCode::BAD_REQUEST)?;
        if let Some(obj) = result.as_object_mut() {
            obj.insert("project_id".to_string(), json!(project_id));
            obj.insert("data_min_date".to_string(), json!(range.min.map(|d| d.to_string())));
            obj.insert("data_max_date".to_string(), json!(range.max.map(|d| d.to_string())));
        }
        Ok::<Value, StatusCode>(result)
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;

    Ok(Json(result))
}

/// Executes an inline metric config for the AI assistant without going through
/// HTTP extraction. Access control is the caller's responsibility.
pub async fn run_metric_for_ai(
    db: Arc<crate::db::DbManager>,
    project_id: String,
    config_value: Value,
    metric_id: String,
    from: Option<String>,
    to: Option<String>,
    granularity: Option<String>,
    filters: ApiFilters,
    lang: Option<String>,
) -> Result<Value, String> {
    task::spawn_blocking(move || -> Result<Value, String> {
        project_exists(&db, &project_id).map_err(|_| "project not found".to_string())?;
        let config = parse_config_value(&config_value)?;
        if config.find_metric(&metric_id).is_none() {
            return Err(format!("metric '{}' not found in config", metric_id));
        }
        let pool = db
            .get_project_pool(&project_id)
            .map_err(|e| format!("project database unavailable: {}", e))?;
        let conn = pool.get().map_err(|e| format!("project database error: {}", e))?;
        let range = query_range(&conn);
        let from_date = from
            .as_deref()
            .and_then(parse_date)
            .or(range.min)
            .unwrap_or_else(|| Utc::now().date_naive());
        let to_date = to
            .as_deref()
            .and_then(parse_date)
            .or(range.max)
            .unwrap_or_else(|| Utc::now().date_naive());
        if from_date > to_date {
            return Err("from date is after to date".to_string());
        }
        let dataset = load_cached_dataset(&conn, &project_id, &range, from_date, to_date, &config.settings)
            .map_err(|_| "failed to load dataset".to_string())?;
        let params = MetricParams {
            from: from_date,
            to: to_date,
            granularity: Granularity::parse(granularity.as_deref()),
            filters: DashboardFilters {
                version: filters.version.filter(|s| !s.trim().is_empty()),
                os: filters.os.filter(|s| !s.trim().is_empty()),
            },
            lang: Lang::parse(lang.as_deref()),
        };
        let mut result = evaluate(&dataset, &config, &metric_id, &params)
            .ok_or_else(|| "metric evaluation failed".to_string())?;
        if let Some(obj) = result.as_object_mut() {
            obj.insert("project_id".to_string(), json!(project_id));
            obj.insert("data_min_date".to_string(), json!(range.min.map(|d| d.to_string())));
            obj.insert("data_max_date".to_string(), json!(range.max.map(|d| d.to_string())));
        }
        Ok(result)
    })
    .await
    .map_err(|e| format!("metric task failed: {}", e))?
}

pub async fn get_metrics_catalog(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<crate::handlers::auth::Claims>,
    Query(params): Query<CatalogParams>,
) -> Result<Json<Value>, StatusCode> {
    let project_id = params.project_id.unwrap_or_default();
    if project_id.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let lang = Lang::parse(params.lang.as_deref());
    if !crate::handlers::auth::check_project_access(&state, &claims, &project_id).await {
        return Err(StatusCode::FORBIDDEN);
    }

    let db = Arc::clone(&state.db_manager);
    let result = task::spawn_blocking(move || {
        project_exists(&db, &project_id)?;

        let (config, config_valid, config_error) = {
            let sys = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            match load_config_from_conn(&sys, &project_id) {
                Ok(cfg) => (cfg, true, None),
                Err(err) => {
                    tracing::warn!("Stored metric config for {} is invalid: {}", project_id, err);
                    (DashboardConfig::default(), false, Some(err))
                }
            }
        };

        let pool = db.get_project_pool(&project_id).map_err(|_| StatusCode::NOT_FOUND)?;
        let conn = pool.get().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let range = query_range(&conn);
        let today = Utc::now().date_naive();
        let from = range.min.unwrap_or(today);
        let to = range.max.unwrap_or(today);

        let dataset = load_cached_dataset(&conn, &project_id, &range, from, to, &config.settings)?;

        let metrics: Vec<Value> = config
            .metrics
            .iter()
            .map(|m| {
                let (title, description, formula, section_title) =
                    localized_metric(m, &config, lang);
                let implied_kind = query_kind(&m.query);
                let kind = effective_kind(m, implied_kind);
                let chart = effective_chart(m, kind);
                json!({
                    "id": m.id,
                    "section": section_title,
                    "section_id": m.section,
                    "title": title,
                    "description": description,
                    "formula": formula,
                    "unit": m.unit,
                    "kind": kind,
                    "chart": chart,
                    "query_kind": implied_kind,
                })
            })
            .collect();

        let mut sections: Vec<Value> = Vec::new();
        let mut seen_sections: HashSet<String> = HashSet::new();
        for sec in &config.sections {
            if seen_sections.insert(sec.id.clone()) {
                sections.push(json!({
                    "id": sec.id,
                    "title": config.section_title(&sec.id, lang),
                }));
            }
        }
        for m in &config.metrics {
            if seen_sections.insert(m.section.clone()) {
                sections.push(json!({
                    "id": m.section,
                    "title": config.section_title(&m.section, lang),
                }));
            }
        }

        Ok::<Value, StatusCode>(json!({
            "lang": lang.as_str(),
            "metrics": metrics,
            "sections": sections,
            "config_valid": config_valid,
            "config_error": config_error,
            "filters": {
                "versions": dataset.available_versions(),
                "os": dataset.available_os(),
            },
            "data_range": {
                "min": range.min.map(|d| d.to_string()),
                "max": range.max.map(|d| d.to_string()),
            },
        }))
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;

    Ok(Json(result))
}

pub async fn get_metric_config(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<crate::handlers::auth::Claims>,
    Query(params): Query<MetricConfigParams>,
) -> Result<Json<Value>, StatusCode> {
    let project_id = params.project_id.unwrap_or_default();
    if project_id.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    if !crate::handlers::auth::check_project_access(&state, &claims, &project_id).await {
        return Err(StatusCode::FORBIDDEN);
    }
    let db = Arc::clone(&state.db_manager);
    let result = task::spawn_blocking(move || {
        project_exists(&db, &project_id)?;
        let sys = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let raw: Option<String> = sys
            .query_row(
                "SELECT config FROM project_metric_configs WHERE project_id = ?1",
                [&project_id],
                |row| row.get(0),
            )
            .ok();
        let (config, valid, error) = match raw {
            Some(text) => match serde_json::from_str::<Value>(&text) {
                Ok(value) => match parse_config_value(&value) {
                    Ok(_cfg) => (value, true, None),
                    Err(err) => (value, false, Some(err)),
                },
                Err(err) => (Value::Null, false, Some(format!("invalid stored config: {}", err))),
            },
            None => (json!({ "settings": {}, "sections": [], "metrics": [] }), true, None),
        };
        Ok::<Value, StatusCode>(json!({
            "project_id": project_id,
            "config": config,
            "valid": valid,
            "error": error,
        }))
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;
    Ok(Json(result))
}

pub async fn save_metric_config(
    State(state): State<Arc<AppState>>,
    axum::Extension(claims): axum::Extension<crate::handlers::auth::Claims>,
    Json(payload): Json<SaveMetricConfigRequest>,
) -> Result<Json<Value>, StatusCode> {
    if !claims.is_admin {
        return Err(StatusCode::FORBIDDEN);
    }
    let project_id = payload.project_id.clone();
    if project_id.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    if !crate::handlers::auth::check_project_access(&state, &claims, &project_id).await {
        return Err(StatusCode::FORBIDDEN);
    }
    let config = match parse_config_value(&payload.config) {
        Ok(cfg) => cfg,
        Err(err) => {
            return Ok(Json(json!({ "success": false, "error": err })));
        }
    };
    let config_value = match serde_json::to_value(&config) {
        Ok(v) => v,
        Err(_) => return Err(StatusCode::INTERNAL_SERVER_ERROR),
    };
    let config_str = match serde_json::to_string(&config_value) {
        Ok(s) => s,
        Err(_) => return Err(StatusCode::INTERNAL_SERVER_ERROR),
    };

    let db = Arc::clone(&state.db_manager);
    let project_id_for_closure = project_id.clone();
    task::spawn_blocking(move || {
        let project_id = project_id_for_closure;
        project_exists(&db, &project_id)?;
        let sys = db.get_system_conn().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        sys.execute(
            "INSERT INTO project_metric_configs (project_id, config, updated_at) \
             VALUES (?1, ?2, CURRENT_TIMESTAMP) \
             ON CONFLICT(project_id) DO UPDATE SET config = excluded.config, updated_at = CURRENT_TIMESTAMP",
            rusqlite::params![&project_id, &config_str],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        Ok::<StatusCode, StatusCode>(StatusCode::OK)
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;

    Ok(Json(json!({
        "success": true,
        "project_id": project_id,
        "metrics": config.metrics.len(),
    })))
}
