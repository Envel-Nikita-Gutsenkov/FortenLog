//! HTTP routes for the AI assistant: configuration, models, usage statistics,
//! chats/messages and dashboard change proposals.
//!
//! Everything that touches SQLite runs in `spawn_blocking`. Secrets (API key,
//! GitHub token) are only ever decrypted in memory right before an outbound
//! request; they are never returned to the frontend, written to audit logs or
//! included in error messages.

pub mod agent;
pub mod config;
pub mod context;
pub mod docs;
pub mod crypto;
pub mod github;
pub mod proposals;
pub mod provider;
pub mod tools;

use agent::{AgentError, SendRequest};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Extension, Json,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, SecondsFormat, TimeZone, Utc};
use config::{AiConfig, SecretUpdate};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::db::DbManager;
use crate::handlers::auth::{check_project_access, Claims};
use crate::handlers::ingest::AppState;
use crate::handlers::settings_audit::write_audit;

type ApiError = (StatusCode, Json<Value>);

fn api_error(status: u16, message: impl Into<String>) -> ApiError {
    let code = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (code, Json(json!({ "error": message.into() })))
}

fn internal_error(message: impl Into<String>) -> ApiError {
    api_error(500, message)
}

async fn blocking_value<F>(db: Arc<DbManager>, f: F) -> Result<Value, ApiError>
where
    F: FnOnce(&DbManager) -> Result<Value, (u16, String)> + Send + 'static,
{
    tokio::task::spawn_blocking(move || f(&db))
        .await
        .map_err(|e| internal_error(format!("background task failed: {}", e)))?
        .map_err(|(code, message)| api_error(code, message))
}

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

pub async fn get_config(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Value>, ApiError> {
    if !claims.is_admin {
        return Err(api_error(403, "Admin role required"));
    }
    let db = Arc::clone(&state.db_manager);
    let value = blocking_value(db, move |db| {
        let cfg = {
            let conn = db
                .get_system_conn()
                .map_err(|e| (500u16, format!("database error: {}", e)))?;
            config::load_config_row(&conn)
        };
        Ok(config::public_config_json(db, &cfg))
    })
    .await?;
    Ok(Json(value))
}

fn secret_update_from_patch(
    payload: &Value,
    key_field: &str,
    clear_field: &str,
) -> Result<SecretUpdate, String> {
    if let Some(clear) = payload.get(clear_field) {
        if clear.as_bool() == Some(true) {
            return Ok(SecretUpdate::Clear);
        }
        if !clear.is_null() && !clear.is_boolean() {
            return Err(format!("{} must be a boolean", clear_field));
        }
    }
    match payload.get(key_field) {
        None | Some(Value::Null) => Ok(SecretUpdate::Keep),
        Some(v) => {
            let s = v
                .as_str()
                .ok_or_else(|| format!("{} must be a string", key_field))?;
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Ok(SecretUpdate::Keep)
            } else {
                Ok(SecretUpdate::Set(trimmed.to_string()))
            }
        }
    }
}

pub async fn update_config(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
    Json(payload): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    if !claims.is_admin {
        return Err(api_error(403, "Admin role required"));
    }
    if !payload.is_object() {
        return Err(api_error(400, "request body must be a JSON object"));
    }
    let api_key_update =
        secret_update_from_patch(&payload, "api_key", "clear_api_key").map_err(|e| api_error(400, e))?;
    let github_update = secret_update_from_patch(&payload, "github_token", "clear_github_token")
        .map_err(|e| api_error(400, e))?;
    let key_changed = matches!(&api_key_update, SecretUpdate::Set(v) if !v.trim().is_empty());
    let key_cleared = matches!(&api_key_update, SecretUpdate::Clear);
    let gh_changed = matches!(&github_update, SecretUpdate::Set(v) if !v.trim().is_empty());
    let gh_cleared = matches!(&github_update, SecretUpdate::Clear);
    let username = claims.sub.clone();
    let db = Arc::clone(&state.db_manager);

    let value = blocking_value(db, move |db| {
        let conn = db
            .get_system_conn()
            .map_err(|e| (500u16, format!("database error: {}", e)))?;
        let mut cfg = config::load_config_row(&conn);
        config::apply_config_patch(&mut cfg, &payload).map_err(|e| (400u16, e))?;
        let has_key = match &api_key_update {
            SecretUpdate::Set(v) => !v.trim().is_empty(),
            SecretUpdate::Clear => false,
            SecretUpdate::Keep => config::has_api_key(&conn),
        };
        config::validate_config(&cfg, has_key).map_err(|e| (400u16, e))?;
        // Release the pooled connection before save_config opens its own.
        drop(conn);
        config::save_config(db, &cfg, api_key_update, github_update, &username)
            .map_err(|e| (500u16, e))?;
        write_audit(
            db,
            &username,
            "AI_CONFIG_UPDATE",
            &format!(
                "provider={} model={} enabled={} api_key_changed={} api_key_cleared={} github_token_changed={} github_token_cleared={}",
                cfg.provider,
                cfg.model,
                cfg.enabled,
                key_changed,
                key_cleared,
                gh_changed,
                gh_cleared
            ),
        );
        Ok(config::public_config_json(db, &cfg))
    })
    .await?;
    Ok(Json(value))
}

pub async fn get_providers(
    Extension(claims): Extension<Claims>,
) -> Result<Json<Value>, ApiError> {
    if !claims.is_admin {
        return Err(api_error(403, "Admin role required"));
    }
    Ok(Json(json!({ "providers": config::provider_presets() })))
}

async fn load_effective_runtime(
    db: Arc<DbManager>,
    patch: Option<Value>,
) -> Result<(AiConfig, Option<String>), ApiError> {
    let out = tokio::task::spawn_blocking(move || -> Result<(AiConfig, Option<String>), (u16, String)> {
        let conn = db
            .get_system_conn()
            .map_err(|e| (500u16, format!("database error: {}", e)))?;
        let (mut cfg, saved_key, _) = config::load_runtime(&conn, &db.base_path);
        let mut ephemeral_key: Option<String> = None;
        if let Some(patch) = patch {
            if !patch.is_object() {
                return Err((400u16, "request body must be a JSON object".to_string()));
            }
            if let Some(k) = patch.get("api_key").and_then(|v| v.as_str()) {
                let k = k.trim();
                if !k.is_empty() {
                    ephemeral_key = Some(k.to_string());
                }
            }
            config::apply_config_patch(&mut cfg, &patch).map_err(|e| (400u16, e))?;
        }
        config::validate_base_url(&cfg.base_url).map_err(|e| (400u16, e))?;
        Ok((cfg, ephemeral_key.or(saved_key)))
    })
    .await
    .map_err(|e| internal_error(format!("background task failed: {}", e)))?
    .map_err(|(code, message)| api_error(code, message))?;
    Ok(out)
}

async fn fetch_models(
    db: Arc<DbManager>,
    patch: Option<Value>,
    username: String,
) -> Result<Json<Value>, ApiError> {
    let (cfg, key) = load_effective_runtime(db, patch).await?;
    let Some(key) = key.filter(|k| !k.trim().is_empty()) else {
        return Err(api_error(
            400,
            "API key is not configured. Enter an API key or save one in AI Settings.",
        ));
    };
    match provider::list_models(&cfg, &key, &username).await {
        Ok(models) => {
            let count = models.len();
            Ok(Json(json!({ "ok": true, "models": models, "count": count })))
        }
        Err(e) => Err(api_error(502, e)),
    }
}

pub async fn get_models(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Value>, ApiError> {
    if !claims.is_admin {
        return Err(api_error(403, "Admin role required"));
    }
    fetch_models(Arc::clone(&state.db_manager), None, claims.sub).await
}

pub async fn list_models_handler(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
    Json(payload): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    if !claims.is_admin {
        return Err(api_error(403, "Admin role required"));
    }
    if !payload.is_object() {
        return Err(api_error(400, "request body must be a JSON object"));
    }
    fetch_models(Arc::clone(&state.db_manager), Some(payload), claims.sub).await
}

pub async fn test_connection(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
    Json(payload): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    if !claims.is_admin {
        return Err(api_error(403, "Admin role required"));
    }
    if !payload.is_object() {
        return Err(api_error(400, "request body must be a JSON object"));
    }
    let (cfg, key) = load_effective_runtime(Arc::clone(&state.db_manager), Some(payload)).await?;
    let key = key.unwrap_or_default();
    let result = provider::test_connection(&cfg, &key, &claims.sub).await;
    Ok(Json(result))
}

// ---------------------------------------------------------------------------
// Status and usage statistics
// ---------------------------------------------------------------------------

pub async fn get_status(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Value>, ApiError> {
    let db = Arc::clone(&state.db_manager);
    let is_admin = claims.is_admin;
    let value = blocking_value(db, move |db| {
        let conn = db
            .get_system_conn()
            .map_err(|e| (500u16, format!("database error: {}", e)))?;
        let cfg = config::load_config_row(&conn);
        let has_key = config::has_api_key(&conn);
        let used = agent::month_total_tokens(&conn);
        let budget = agent::budget_json(used, cfg.monthly_token_limit, Utc::now());
        let configured = !cfg.model.trim().is_empty() && has_key;
        Ok(json!({
            "enabled": cfg.enabled,
            "configured": configured,
            "provider": cfg.provider,
            "provider_label": config::provider_label(&cfg.provider),
            "model": cfg.model,
            "can_manage": is_admin,
            "budget": budget,
            "defaults": {
                "context_token_limit": cfg.context_token_limit,
                "history_ttl_hours": cfg.history_ttl_hours,
                "rollback_window_minutes": cfg.rollback_window_minutes,
                "monthly_token_limit": cfg.monthly_token_limit,
                "compact_threshold_percent": cfg.compact_threshold_percent,
                "max_history_messages": cfg.max_history_messages,
                "max_tool_rounds": cfg.max_tool_rounds,
            },
        }))
    })
    .await?;
    Ok(Json(value))
}

#[derive(Deserialize, Default)]
pub struct UsageQuery {
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub period: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct UsageAgg {
    calls: i64,
    success: i64,
    errors: i64,
    prompt_tokens: i64,
    completion_tokens: i64,
    cached_tokens: i64,
    cache_creation_tokens: i64,
    total_tokens: i64,
}

impl UsageAgg {
    fn add(&mut self, other: &UsageAgg) {
        self.calls = self.calls.saturating_add(other.calls);
        self.success = self.success.saturating_add(other.success);
        self.errors = self.errors.saturating_add(other.errors);
        self.prompt_tokens = self.prompt_tokens.saturating_add(other.prompt_tokens);
        self.completion_tokens = self.completion_tokens.saturating_add(other.completion_tokens);
        self.cached_tokens = self.cached_tokens.saturating_add(other.cached_tokens);
        self.cache_creation_tokens = self
            .cache_creation_tokens
            .saturating_add(other.cache_creation_tokens);
        self.total_tokens = self.total_tokens.saturating_add(other.total_tokens);
    }
}

struct UsageRow {
    username: String,
    provider: String,
    model: String,
    kind: String,
    day: String,
    agg: UsageAgg,
}

fn cache_hit_percent(prompt_tokens: i64, cached_tokens: i64) -> f64 {
    if prompt_tokens <= 0 {
        return 0.0;
    }
    let cached = cached_tokens.clamp(0, prompt_tokens) as f64;
    ((cached / prompt_tokens as f64) * 10000.0).round() / 100.0
}

fn usage_totals_json(a: &UsageAgg) -> Value {
    json!({
        "calls": a.calls,
        "success": a.success,
        "errors": a.errors,
        "prompt_tokens": a.prompt_tokens,
        "completion_tokens": a.completion_tokens,
        "cached_tokens": a.cached_tokens,
        "cache_creation_tokens": a.cache_creation_tokens,
        "total_tokens": a.total_tokens,
        "cache_hit_percent": cache_hit_percent(a.prompt_tokens, a.cached_tokens),
    })
}

fn usage_entry(key_name: &str, key: &str, a: &UsageAgg) -> Value {
    let mut v = usage_totals_json(a);
    if let Some(obj) = v.as_object_mut() {
        obj.insert(key_name.to_string(), json!(key));
    }
    v
}

fn usage_map_to_list(map: &BTreeMap<String, UsageAgg>, key_name: &str, keep_sorted: bool) -> Vec<Value> {
    let mut items: Vec<(String, UsageAgg)> =
        map.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    if !keep_sorted {
        items.sort_by(|a, b| {
            b.1.total_tokens
                .cmp(&a.1.total_tokens)
                .then_with(|| b.1.calls.cmp(&a.1.calls))
                .then_with(|| a.0.cmp(&b.0))
        });
    }
    items
        .into_iter()
        .map(|(k, a)| usage_entry(key_name, &k, &a))
        .collect()
}

fn start_of_utc_day(dt: DateTime<Utc>) -> DateTime<Utc> {
    let naive = dt.date_naive().and_hms_opt(0, 0, 0).unwrap();
    Utc.from_utc_datetime(&naive)
}

/// Parses a date (`YYYY-MM-DD`) or timestamp for the usage query. The returned
/// bound is exclusive; date-only end bounds include the whole day and timestamp
/// end bounds include the exact millisecond.
fn parse_usage_bound(raw: &str, is_end: bool) -> Result<DateTime<Utc>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("date value is empty".to_string());
    }
    if let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        let date = if is_end {
            date.succ_opt()
                .ok_or_else(|| "date is out of range".to_string())?
        } else {
            date
        };
        let naive = date.and_hms_opt(0, 0, 0).unwrap();
        return Ok(Utc.from_utc_datetime(&naive));
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        let dt = dt.with_timezone(&Utc);
        return Ok(if is_end { dt + Duration::milliseconds(1) } else { dt });
    }
    for fmt in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M"] {
        if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(raw, fmt) {
            let dt = Utc.from_utc_datetime(&naive);
            return Ok(if is_end { dt + Duration::milliseconds(1) } else { dt });
        }
    }
    Err(format!(
        "invalid date/time '{}'; use YYYY-MM-DD or an RFC3339 timestamp",
        raw
    ))
}

pub async fn get_usage(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
    Query(q): Query<UsageQuery>,
) -> Result<Json<Value>, ApiError> {
    let now = Utc::now();
    let today_start = start_of_utc_day(now);
    let tomorrow_start = today_start + Duration::days(1);
    let date = now.date_naive();
    let month_start = Utc.from_utc_datetime(
        &NaiveDate::from_ymd_opt(date.year(), date.month(), 1)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap(),
    );
    let next_month_start = {
        let (year, month) = if date.month() == 12 {
            (date.year() + 1, 1)
        } else {
            (date.year(), date.month() + 1)
        };
        Utc.from_utc_datetime(
            &NaiveDate::from_ymd_opt(year, month, 1)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap(),
        )
    };

    let period_param = q.period.unwrap_or_default().trim().to_lowercase();
    let period_key = if period_param.is_empty() {
        if q.from.is_some() || q.to.is_some() {
            "custom".to_string()
        } else {
            "month".to_string()
        }
    } else {
        period_param
    };

    let (from, to, label) = match period_key.as_str() {
        "day" | "today" => (today_start, tomorrow_start, "Today (UTC)".to_string()),
        "7d" => (
            today_start - Duration::days(6),
            tomorrow_start,
            "Last 7 days (UTC)".to_string(),
        ),
        "30d" => (
            today_start - Duration::days(29),
            tomorrow_start,
            "Last 30 days (UTC)".to_string(),
        ),
        "month" => (month_start, next_month_start, "This month (UTC)".to_string()),
        "custom" => {
            let from_raw = q
                .from
                .as_deref()
                .ok_or_else(|| api_error(400, "missing 'from' for custom period"))?;
            let to_raw = q
                .to
                .as_deref()
                .ok_or_else(|| api_error(400, "missing 'to' for custom period"))?;
            let from = parse_usage_bound(from_raw, false).map_err(|e| api_error(400, e))?;
            let to = parse_usage_bound(to_raw, true).map_err(|e| api_error(400, e))?;
            if to <= from {
                return Err(api_error(400, "'to' must be after 'from'"));
            }
            (
                from,
                to,
                format!("{} .. {}", from_raw.trim(), to_raw.trim()),
            )
        }
        other => {
            return Err(api_error(
                400,
                format!("unsupported period '{}'", other),
            ));
        }
    };

    let scope_all = claims.is_admin
        && q.scope
            .as_deref()
            .map(|s| s.trim().eq_ignore_ascii_case("all"))
            .unwrap_or(false);
    let username = claims.sub.clone();
    let from_s = from.to_rfc3339_opts(SecondsFormat::Millis, true);
    let to_s = to.to_rfc3339_opts(SecondsFormat::Millis, true);
    let db = Arc::clone(&state.db_manager);

    let value = blocking_value(db, move |db| {
        let conn = db
            .get_system_conn()
            .map_err(|e| (500u16, format!("database error: {}", e)))?;
        let mut stmt = conn
            .prepare(
                "SELECT username, provider, model, kind, substr(created_at, 1, 10) AS day,
                        COUNT(*) AS calls,
                        COALESCE(SUM(CASE WHEN success = 1 THEN 1 ELSE 0 END), 0) AS ok_calls,
                        COALESCE(SUM(CASE WHEN success = 0 THEN 1 ELSE 0 END), 0) AS errors,
                        COALESCE(SUM(prompt_tokens), 0),
                        COALESCE(SUM(completion_tokens), 0),
                        COALESCE(SUM(cached_tokens), 0),
                        COALESCE(SUM(cache_creation_tokens), 0),
                        COALESCE(SUM(total_tokens), 0)
                 FROM ai_usage
                 WHERE created_at >= ?1 AND created_at < ?2
                   AND (?3 IS NULL OR username = ?3)
                 GROUP BY username, provider, model, kind, day",
            )
            .map_err(|e| (500u16, format!("failed to prepare usage query: {}", e)))?;

        let user_filter: Option<String> = if scope_all {
            None
        } else {
            Some(username.clone())
        };
        let rows = stmt
            .query_map(params![from_s, to_s, user_filter], |row| {
                Ok(UsageRow {
                    username: row.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    provider: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    model: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    kind: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    day: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                    agg: UsageAgg {
                        calls: row.get::<_, Option<i64>>(5)?.unwrap_or(0),
                        success: row.get::<_, Option<i64>>(6)?.unwrap_or(0),
                        errors: row.get::<_, Option<i64>>(7)?.unwrap_or(0),
                        prompt_tokens: row.get::<_, Option<i64>>(8)?.unwrap_or(0),
                        completion_tokens: row.get::<_, Option<i64>>(9)?.unwrap_or(0),
                        cached_tokens: row.get::<_, Option<i64>>(10)?.unwrap_or(0),
                        cache_creation_tokens: row.get::<_, Option<i64>>(11)?.unwrap_or(0),
                        total_tokens: row.get::<_, Option<i64>>(12)?.unwrap_or(0),
                    },
                })
            })
            .map_err(|e| (500u16, format!("failed to query usage: {}", e)))?;

        let mut totals = UsageAgg::default();
        let mut by_day: BTreeMap<String, UsageAgg> = BTreeMap::new();
        let mut by_model: BTreeMap<String, UsageAgg> = BTreeMap::new();
        let mut by_provider: BTreeMap<String, UsageAgg> = BTreeMap::new();
        let mut by_kind: BTreeMap<String, UsageAgg> = BTreeMap::new();
        let mut by_user: BTreeMap<String, UsageAgg> = BTreeMap::new();

        for row in rows {
            let r = row.map_err(|e| (500u16, format!("failed to read usage row: {}", e)))?;
            totals.add(&r.agg);
            let day = if r.day.trim().is_empty() {
                "unknown".to_string()
            } else {
                r.day.clone()
            };
            let model = if r.model.trim().is_empty() {
                "(none)".to_string()
            } else {
                r.model.clone()
            };
            let provider = if r.provider.trim().is_empty() {
                "(none)".to_string()
            } else {
                r.provider.clone()
            };
            let kind = if r.kind.trim().is_empty() {
                "chat".to_string()
            } else {
                r.kind.clone()
            };
            let user = if r.username.trim().is_empty() {
                "unknown".to_string()
            } else {
                r.username.clone()
            };
            by_day.entry(day).or_default().add(&r.agg);
            by_model.entry(model).or_default().add(&r.agg);
            by_provider.entry(provider).or_default().add(&r.agg);
            by_kind.entry(kind).or_default().add(&r.agg);
            by_user.entry(user).or_default().add(&r.agg);
        }

        let cfg = config::load_config_row(&conn);
        let month_used = agent::month_total_tokens(&conn);
        let budget = agent::budget_json(month_used, cfg.monthly_token_limit, now);

        Ok(json!({
            "period": {
                "period": period_key,
                "label": label,
                "from": from_s,
                "to": to_s,
                "scope": if scope_all { "all" } else { "mine" },
            },
            "totals": usage_totals_json(&totals),
            "by_day": usage_map_to_list(&by_day, "day", true),
            "by_model": usage_map_to_list(&by_model, "model", false),
            "by_provider": usage_map_to_list(&by_provider, "provider", false),
            "by_kind": usage_map_to_list(&by_kind, "kind", false),
            "by_user": usage_map_to_list(&by_user, "user", false),
            "budget": budget,
        }))
    })
    .await?;
    Ok(Json(value))
}

// ---------------------------------------------------------------------------
// Chats
// ---------------------------------------------------------------------------

pub async fn list_chats(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
) -> Result<Json<Value>, ApiError> {
    let db = Arc::clone(&state.db_manager);
    let username = claims.sub.clone();
    let value = blocking_value(db, move |db| {
        let conn = db
            .get_system_conn()
            .map_err(|e| (500u16, format!("database error: {}", e)))?;
        let cfg = config::load_config_row(&conn);
        let chats = agent::list_chats(&conn, &username, cfg.history_ttl_hours)
            .map_err(|e| (500u16, e))?;
        Ok(json!({
            "chats": chats,
            "history_ttl_hours": cfg.history_ttl_hours,
        }))
    })
    .await?;
    Ok(Json(value))
}

#[derive(Deserialize, Default)]
pub struct CreateChatPayload {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
}

pub async fn create_chat(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
    Json(payload): Json<CreateChatPayload>,
) -> Result<Json<Value>, ApiError> {
    let project_id = payload
        .project_id
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty());
    if let Some(pid) = &project_id {
        if pid == "all" {
            return Err(api_error(
                400,
                "AI chats must target a concrete project, not 'all'",
            ));
        }
        if !check_project_access(&state, &claims, pid).await {
            return Err(api_error(403, "You do not have access to this project"));
        }
    }
    let title = payload.title;
    let username = claims.sub.clone();
    let db = Arc::clone(&state.db_manager);
    let value = blocking_value(db, move |db| {
        let conn = db
            .get_system_conn()
            .map_err(|e| (500u16, format!("database error: {}", e)))?;
        if let Some(pid) = project_id.as_deref() {
            let exists = conn
                .query_row("SELECT 1 FROM projects WHERE id = ?1", [pid], |_| Ok(true))
                .optional()
                .map_err(|e| (500u16, format!("failed to validate project: {}", e)))?
                .unwrap_or(false);
            if !exists {
                return Err((400u16, format!("project '{}' was not found", pid)));
            }
        }
        agent::create_chat(&conn, &username, title.as_deref(), project_id.as_deref())
            .map_err(|e| (500u16, e))
    })
    .await?;
    Ok(Json(value))
}

pub async fn get_chat(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
    Path(chat_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let username = claims.sub.clone();
    let db = Arc::clone(&state.db_manager);
    let value = blocking_value(db, move |db| {
        let conn = db
            .get_system_conn()
            .map_err(|e| (500u16, format!("database error: {}", e)))?;
        let chat = conn
            .query_row(
                "SELECT id, title, project_id, created_at, updated_at
                 FROM ai_chats WHERE id = ?1 AND username = ?2",
                params![&chat_id, &username],
                |row| {
                    Ok(json!({
                        "id": row.get::<_, String>(0)?,
                        "title": row.get::<_, String>(1)?,
                        "project_id": row.get::<_, Option<String>>(2)?,
                        "created_at": row.get::<_, String>(3)?,
                        "updated_at": row.get::<_, String>(4)?,
                    }))
                },
            )
            .optional()
            .map_err(|e| (500u16, format!("failed to load chat: {}", e)))?
            .ok_or_else(|| (404u16, "chat not found".to_string()))?;
        let cfg = config::load_config_row(&conn);
        let messages = agent::chat_messages_json(&conn, &chat_id, cfg.history_ttl_hours)
            .map_err(|e| (500u16, e))?;
        let chat_proposals = proposals::list_proposals(&conn, &username, None, Some(&chat_id))
            .map_err(|e| (500u16, e))?;
        Ok(json!({
            "chat": chat,
            "messages": messages,
            "proposals": chat_proposals,
            "history_ttl_hours": cfg.history_ttl_hours,
        }))
    })
    .await?;
    Ok(Json(value))
}

pub async fn delete_chat(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
    Path(chat_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let username = claims.sub.clone();
    let db = Arc::clone(&state.db_manager);
    let value = blocking_value(db, move |db| {
        let conn = db
            .get_system_conn()
            .map_err(|e| (500u16, format!("database error: {}", e)))?;
        let deleted = agent::delete_chat(&conn, &username, &chat_id).map_err(|e| (500u16, e))?;
        if !deleted {
            return Err((404u16, "chat not found".to_string()));
        }
        Ok(json!({ "ok": true }))
    })
    .await?;
    Ok(Json(value))
}

pub async fn clear_chat(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
    Path(chat_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let username = claims.sub.clone();
    let db = Arc::clone(&state.db_manager);
    let value = blocking_value(db, move |db| {
        let conn = db
            .get_system_conn()
            .map_err(|e| (500u16, format!("database error: {}", e)))?;
        let cleared = agent::clear_chat(&conn, &username, &chat_id).map_err(|e| (500u16, e))?;
        if !cleared {
            return Err((404u16, "chat not found".to_string()));
        }
        Ok(json!({ "ok": true }))
    })
    .await?;
    Ok(Json(value))
}

/// Signals a running agent generation for this chat to stop. Idempotent:
/// returns `stopped: false` when nothing is currently running.
pub async fn stop_message(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
    Path(chat_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let username = claims.sub.clone();
    let db = Arc::clone(&state.db_manager);
    let id = chat_id.clone();
    blocking_value(db, move |db| {
        let conn = db
            .get_system_conn()
            .map_err(|e| (500u16, format!("database error: {}", e)))?;
        if !agent::chat_exists(&conn, &username, &id).map_err(|e| (500u16, e))? {
            return Err((404u16, "chat not found".to_string()));
        }
        Ok(json!({ "ok": true }))
    })
    .await?;
    let stopped = agent::request_stop(&chat_id);
    Ok(Json(json!({ "stopped": stopped })))
}

pub async fn get_messages(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
    Path(chat_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let username = claims.sub.clone();
    let db = Arc::clone(&state.db_manager);
    let value = blocking_value(db, move |db| {
        let conn = db
            .get_system_conn()
            .map_err(|e| (500u16, format!("database error: {}", e)))?;
        if !agent::chat_exists(&conn, &username, &chat_id).map_err(|e| (500u16, e))? {
            return Err((404u16, "chat not found".to_string()));
        }
        let cfg = config::load_config_row(&conn);
        let messages = agent::chat_messages_json(&conn, &chat_id, cfg.history_ttl_hours)
            .map_err(|e| (500u16, e))?;
        Ok(json!({
            "chat_id": chat_id,
            "messages": messages,
            "history_ttl_hours": cfg.history_ttl_hours,
        }))
    })
    .await?;
    Ok(Json(value))
}

#[derive(Deserialize, Default)]
pub struct MessageContextPayload {
    #[serde(default)]
    pub page: Option<String>,
    #[serde(default)]
    pub issue_id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
}

#[derive(Deserialize)]
pub struct MessagePayload {
    pub content: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub page: Option<String>,
    #[serde(default)]
    pub issue_id: Option<String>,
    #[serde(default)]
    pub context: Option<MessageContextPayload>,
}

fn clean_opt(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub async fn post_message(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
    Path(chat_id): Path<String>,
    Json(payload): Json<MessagePayload>,
) -> Result<Json<Value>, ApiError> {
    let context = payload.context.unwrap_or_default();
    let project_id = clean_opt(payload.project_id.or(context.project_id));
    if let Some(pid) = &project_id {
        if pid == "all" {
            return Err(api_error(
                400,
                "AI chats must target a concrete project, not 'all'",
            ));
        }
        if !check_project_access(&state, &claims, pid).await {
            return Err(api_error(403, "You do not have access to this project"));
        }
    }
    let page = clean_opt(payload.page.or(context.page));
    let issue_id = clean_opt(payload.issue_id.or(context.issue_id));

    let req = SendRequest {
        username: claims.sub.clone(),
        is_admin: claims.is_admin,
        chat_id,
        content: payload.content,
        project_id,
        page,
        issue_id,
    };
    match agent::send_message(Arc::clone(&state.db_manager), req).await {
        Ok(value) => Ok(Json(value)),
        Err(AgentError::BadRequest(m)) => Err(api_error(400, m)),
        Err(AgentError::Forbidden(m)) => Err(api_error(403, m)),
        Err(AgentError::NotFound(m)) => Err(api_error(404, m)),
        Err(AgentError::TooManyRequests(m)) => Err(api_error(429, m)),
        Err(AgentError::Provider(m)) => Err(api_error(502, m)),
        Err(AgentError::Internal(m)) => Err(api_error(500, m)),
    }
}

// ---------------------------------------------------------------------------
// Dashboard proposals
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default)]
pub struct ProposalQuery {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub chat_id: Option<String>,
}

pub async fn list_proposals(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
    Query(q): Query<ProposalQuery>,
) -> Result<Json<Value>, ApiError> {
    let username = claims.sub.clone();
    let db = Arc::clone(&state.db_manager);
    let value = blocking_value(db, move |db| {
        let conn = db
            .get_system_conn()
            .map_err(|e| (500u16, format!("database error: {}", e)))?;
        let status = q
            .status
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let chat_id = q
            .chat_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let items = proposals::list_proposals(&conn, &username, status, chat_id)
            .map_err(|e| (500u16, e))?;
        Ok(json!({ "proposals": items }))
    })
    .await?;
    Ok(Json(value))
}

fn proposal_audit_details(action: &str, id: &str, value: &Value) -> String {
    let kind = value.get("kind").and_then(|v| v.as_str()).unwrap_or("?");
    let dashboard_name = value
        .get("dashboard_name")
        .and_then(|v| v.as_str())
        .unwrap_or("?");
    let dashboard_id = value
        .get("dashboard_id")
        .and_then(|v| v.as_str())
        .unwrap_or("?");
    let status = value.get("status").and_then(|v| v.as_str()).unwrap_or("?");
    format!(
        "proposal={id} kind={kind} dashboard={dashboard_name} dashboard_id={dashboard_id} status={status} action={action}"
    )
}

pub async fn accept_proposal(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let username = claims.sub.clone();
    let db = Arc::clone(&state.db_manager);
    let value = blocking_value(db, move |db| {
        let conn = db
            .get_system_conn()
            .map_err(|e| (500u16, format!("database error: {}", e)))?;
        let rollback_minutes = config::load_config_row(&conn).rollback_window_minutes;
        let outcome = proposals::accept_proposal(&conn, &username, &id, rollback_minutes);
        drop(conn);
        match outcome {
            Ok(v) => {
                let details = proposal_audit_details("accept", &id, &v);
                write_audit(db, &username, "AI_PROPOSAL_ACCEPT", &details);
                Ok(v)
            }
            Err(e) => Err((e.status, e.message)),
        }
    })
    .await?;
    Ok(Json(value))
}

pub async fn reject_proposal(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let username = claims.sub.clone();
    let db = Arc::clone(&state.db_manager);
    let value = blocking_value(db, move |db| {
        let conn = db
            .get_system_conn()
            .map_err(|e| (500u16, format!("database error: {}", e)))?;
        let outcome = proposals::reject_proposal(&conn, &username, &id);
        drop(conn);
        match outcome {
            Ok(v) => {
                let details = proposal_audit_details("reject", &id, &v);
                write_audit(db, &username, "AI_PROPOSAL_REJECT", &details);
                Ok(v)
            }
            Err(e) => Err((e.status, e.message)),
        }
    })
    .await?;
    Ok(Json(value))
}

pub async fn revert_proposal(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Claims>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let username = claims.sub.clone();
    let db = Arc::clone(&state.db_manager);
    let value = blocking_value(db, move |db| {
        let conn = db
            .get_system_conn()
            .map_err(|e| (500u16, format!("database error: {}", e)))?;
        let outcome = proposals::revert_proposal(&conn, &username, &id);
        drop(conn);
        match outcome {
            Ok(v) => {
                let details = proposal_audit_details("revert", &id, &v);
                write_audit(db, &username, "AI_PROPOSAL_REVERT", &details);
                Ok(v)
            }
            Err(e) => Err((e.status, e.message)),
        }
    })
    .await?;
    Ok(Json(value))
}
