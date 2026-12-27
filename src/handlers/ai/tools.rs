//! Tool definitions and execution for the AI assistant.
//!
//! Tool definitions are declared in a fixed order and serialized byte
//! identically on every request so provider-side prompt caching can reuse the
//! stable prefix. GitHub tools are always present; when a project has no
//! repository linked they return an explicit, actionable error instead of
//! silently disappearing (which would invalidate the cached prefix).

use super::config::AiConfig;
use super::context::{truncate_chars, ProjectBrief};
use super::github;
use super::proposals::{self, DashboardRow, NewProposal};
use super::provider::{ToolCall, ToolDef};
use crate::db::DbManager;
use crate::handlers::dashboard::metrics::{run_metric_for_ai, ApiFilters};
use crate::handlers::dashboard::metrics_engine::{
    effective_chart, effective_kind, query_kind, validate_config, DashboardConfig, MetricConfig,
    CHARTS, KINDS, UNITS,
};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Map, Value};
use std::sync::Arc;

const MAX_LIST_ISSUES_LIMIT: usize = 50;
const MAX_PROPOSE_OPS: usize = 20;
const MAX_WIDGETS_PER_DASHBOARD: usize = 200;
const MAX_TOOL_OUTPUT_CHARS: usize = 24_000;

// Charts allowed per query type (mirrors the dashboard builder's table).
pub fn allowed_charts_for_query(query_type: &str) -> &'static [&'static str] {
    match query_type {
        "unique_users" | "current_version_share" | "error_free_users" | "percent_of_sum" => {
            &["kpi"]
        }
        "count_series" => &["line", "bar", "kpi"],
        "unique_users_series" | "new_returning" | "ratio_series" | "version_timeline"
        | "sum_series" | "cumulative_delta" => &["line", "bar"],
        "paired_outcomes" => &["bar", "line"],
        "distribution" | "latest_distribution" | "sum_rows" => {
            &["horizontal_bar", "bar", "pie", "doughnut", "table"]
        }
        "funnel" => &["funnel"],
        "retention" | "stats" => &["table"],
        _ => &["bar", "line", "table"],
    }
}

const PALETTES: &[&str] = &["neon_grape", "cyberpunk", "toxic_mint", "ocean_breeze", "sunset"];

pub fn tool_defs() -> Vec<ToolDef> {
    let obj = |props: Value, required: &[&str]| -> Value {
        json!({
            "type": "object",
            "properties": props,
            "required": required
        })
    };
    let string_prop = |desc: &str| json!({"type": "string", "description": desc});

    let widget_schema = json!({
        "type": "object",
        "description": "Dashboard widget using the metrics engine. Provide title, query and optionally description, note, unit, kind, chart, widthSpan, heightSpan, colorPalette, showLegend, showGridlines, xAxisLabel, yAxisLabel. Fields may be top-level or nested in a 'metric' object.",
        "properties": {
            "title": {"type": "string", "description": "Widget title in the user's language."},
            "description": {"type": "string", "description": "Short explanation of what the widget shows."},
            "note": {"type": "string", "description": "Optional caveat displayed under the chart."},
            "unit": {"type": "string", "enum": UNITS, "description": "Value unit; default count."},
            "kind": {"type": "string", "enum": KINDS, "description": "Output kind; inferred from query type when omitted."},
            "chart": {"type": "string", "enum": CHARTS, "description": "Chart type; must be allowed for the query type. Inferred when omitted."},
            "query": {
                "type": "object",
                "description": "Metric query. query.type is one of: unique_users, unique_users_series, new_returning, count_series, ratio_series, funnel, retention, latest_distribution, distribution, version_timeline, current_version_share, paired_outcomes, cumulative_delta, sum_series, sum_rows, percent_of_sum, stats, error_free_users. Flattened selector queries put events/event_kind/conditions at the query top level.",
                "properties": {
                    "type": {"type": "string"}
                },
                "required": ["type"]
            },
            "widthSpan": {"type": "string", "enum": ["1", "2", "3", "4"], "description": "Grid width: 1 (quarter row, KPIs), 2 (half, default), 3, 4 (full row)."},
            "heightSpan": {"type": "string", "enum": ["small", "medium", "large"], "description": "Widget height; default medium."},
            "colorPalette": {"type": "string", "enum": PALETTES, "description": "Chart palette; default neon_grape. Keep one palette per dashboard."},
            "showLegend": {"type": "boolean"},
            "showGridlines": {"type": "boolean"},
            "xAxisLabel": {"type": "string"},
            "yAxisLabel": {"type": "string"}
        },
        "required": ["title", "query"]
    });

    vec![
        ToolDef {
            name: "list_projects".to_string(),
            description: "List projects the current user can access, with id, name, linked GitHub repository, and compact issue/event counts. Call this first to learn valid project ids.".to_string(),
            parameters: obj(json!({}), &[]),
        },
        ToolDef {
            name: "project_overview".to_string(),
            description: "Summarize one project: issue counts, top issues, event counts and date range, top event titles, OS versions and release versions. Use it to discover real event names, properties and date ranges before building metrics.".to_string(),
            parameters: obj(
                json!({
                    "project_id": string_prop("Concrete project id (never 'all').")
                }),
                &["project_id"],
            ),
        },
        ToolDef {
            name: "list_issues".to_string(),
            description: "List issues of one project, optionally filtered by status and a title search. Returns issue id, title, culprit, status, event count, users affected, first/last seen.".to_string(),
            parameters: obj(
                json!({
                    "project_id": string_prop("Concrete project id (never 'all')."),
                    "status": string_prop("Optional status filter: unhandled, resolved, ignored, or all."),
                    "search": string_prop("Optional case-insensitive substring to match in the issue title or culprit."),
                    "limit": {"type": "integer", "minimum": 1, "maximum": 50, "description": "Default 20."},
                    "offset": {"type": "integer", "minimum": 0, "description": "Default 0."}
                }),
                &["project_id"],
            ),
        },
        ToolDef {
            name: "get_issue".to_string(),
            description: "Get one issue in detail: issue row, recent events (metadata only, no IP/hardware id), and a sanitized payload summary (exception/stack or event properties). Use it to explain an error or answer questions about an issue.".to_string(),
            parameters: obj(
                json!({
                    "project_id": string_prop("Concrete project id."),
                    "issue_id": string_prop("Issue id from list_issues.")
                }),
                &["project_id", "issue_id"],
            ),
        },
        ToolDef {
            name: "list_dashboards".to_string(),
            description: "List the current user's custom dashboards (id, name, project_id, widget count).".to_string(),
            parameters: obj(json!({}), &[]),
        },
        ToolDef {
            name: "get_dashboard".to_string(),
            description: "Get the full configuration (widget array) of one of the current user's dashboards. Use before updating a dashboard so unrelated widgets are preserved.".to_string(),
            parameters: obj(
                json!({
                    "dashboard_id": string_prop("Dashboard id from list_dashboards.")
                }),
                &["dashboard_id"],
            ),
        },
        ToolDef {
            name: "run_metric".to_string(),
            description: "Preview and validate a single widget metric against real project data. Input uses the same metric fields as a widget (title, query, unit, kind, chart, description, note). Returns the evaluated result plus data_min_date/data_max_date. Always preview non-trivial queries before proposing dashboards.".to_string(),
            parameters: obj(
                json!({
                    "project_id": string_prop("Concrete project id (never 'all')."),
                    "metric": {
                        "type": "object",
                        "properties": {
                            "title": {"type": "string"},
                            "description": {"type": "string"},
                            "note": {"type": "string"},
                            "unit": {"type": "string", "enum": UNITS},
                            "kind": {"type": "string", "enum": KINDS},
                            "chart": {"type": "string", "enum": CHARTS},
                            "query": {"type": "object", "description": "Metric query object with a 'type' field; see the widget schema."}
                        },
                        "required": ["query"]
                    },
                    "from": string_prop("Optional start date YYYY-MM-DD; defaults to earliest data date."),
                    "to": string_prop("Optional end date YYYY-MM-DD; defaults to latest data date."),
                    "granularity": string_prop("Optional bucket granularity: hour, day, week or month."),
                    "filters": {
                        "type": "object",
                        "properties": {
                            "version": {"type": "string"},
                            "os": {"type": "string"}
                        }
                    },
                    "lang": string_prop("Optional response language: ru or en.")
                }),
                &["project_id", "metric"],
            ),
        },
        ToolDef {
            name: "propose_dashboards".to_string(),
            description: "Propose creating, updating or deleting custom dashboards. NEVER changes dashboards directly: each operation becomes a pending proposal that the user must Accept or Rollback in the UI. Accepted changes can be rolled back for a limited window (default 60 minutes) unless overwritten. Batch several dashboards/widgets in one call (max 20 operations, max 200 widgets per dashboard).".to_string(),
            parameters: obj(
                json!({
                    "dashboards": {
                        "type": "array",
                        "maxItems": MAX_PROPOSE_OPS,
                        "items": {
                            "type": "object",
                            "properties": {
                                "action": {"type": "string", "enum": ["create", "update", "delete"]},
                                "id": {"type": "string", "description": "Existing dashboard id (required for update and delete)."},
                                "name": {"type": "string", "description": "Dashboard name (required for create; optional rename for update)."},
                                "project_id": {"type": "string", "description": "Concrete project id (required for create; never 'all')."},
                                "widgets": {
                                    "type": "array",
                                    "items": widget_schema.clone(),
                                    "description": "Full widget list (required for create and update)."
                                },
                                "change_summary": {"type": "string", "description": "Short human-readable summary of the change."}
                            },
                            "required": ["action"]
                        }
                    }
                }),
                &["dashboards"],
            ),
        },
        ToolDef {
            name: "github_tree".to_string(),
            description: "List files and directories in the GitHub repository linked to a project (read-only). Useful to find source files related to errors or features. Vendor/build folders are skipped and results are capped.".to_string(),
            parameters: obj(
                json!({
                    "project_id": string_prop("Concrete project id with a linked github_repo."),
                    "path": string_prop("Optional repository-relative directory path."),
                    "recursive": {"type": "boolean", "description": "List files recursively (default false)."}
                }),
                &["project_id"],
            ),
        },
        ToolDef {
            name: "github_read_file".to_string(),
            description: "Read a text file from the GitHub repository linked to a project (read-only, truncated to a character limit). Use it to correlate errors or questions with source code.".to_string(),
            parameters: obj(
                json!({
                    "project_id": string_prop("Concrete project id with a linked github_repo."),
                    "path": string_prop("Repository-relative file path."),
                    "max_chars": {"type": "integer", "minimum": 200, "maximum": 40000, "description": "Optional output character limit (default 12000)."}
                }),
                &["project_id", "path"],
            ),
        },
        ToolDef {
            name: "github_search".to_string(),
            description: "Search code in the GitHub repository linked to a project. Requires a GitHub token configured in AI settings; without one use github_tree and github_read_file.".to_string(),
            parameters: obj(
                json!({
                    "project_id": string_prop("Concrete project id with a linked github_repo."),
                    "query": string_prop("Code search query (symbols, error strings, file names).")
                }),
                &["project_id", "query"],
            ),
        },
        ToolDef {
            name: "list_docs".to_string(),
            description: "List the built-in FortenLog documentation sections (id, title, size). Call this first to find the section id for read_docs or search_docs when answering questions about the UI, REST API, Sentry/PostHog SDK integrations, deployment or troubleshooting.".to_string(),
            parameters: obj(json!({}), &[]),
        },
        ToolDef {
            name: "search_docs".to_string(),
            description: "Search the built-in FortenLog documentation (UI guide, REST API, Sentry/PostHog SDK guides, deployment, troubleshooting) for a keyword or phrase. Returns section id, title and a short snippet with its offset; follow up with read_docs to read the surrounding text. Use this instead of guessing how FortenLog works.".to_string(),
            parameters: obj(
                json!({
                    "query": string_prop("Case-insensitive keyword or phrase to search for."),
                    "section": string_prop("Optional section id to restrict the search (see list_docs)."),
                    "limit": {"type": "integer", "minimum": 1, "maximum": 20, "description": "Maximum number of snippets to return (default 8)."}
                }),
                &["query"],
            ),
        },
        ToolDef {
            name: "read_docs".to_string(),
            description: "Read a built-in FortenLog documentation section as plain text. Returns content plus total_chars/truncated/next_offset; call again with offset to continue when truncated. Use list_docs for valid section ids and search_docs to locate a topic. Ground answers about FortenLog screens, REST API /v1, SDK setup, deployment and troubleshooting in this documentation rather than guessing.".to_string(),
            parameters: obj(
                json!({
                    "section": string_prop("Documentation section id from list_docs (for example rest-api, python, troubleshooting)."),
                    "offset": {"type": "integer", "minimum": 0, "description": "Character offset to start reading from (default 0). Use next_offset from a previous read to continue."},
                    "max_chars": {"type": "integer", "minimum": 200, "maximum": 16000, "description": "Maximum characters to return (default 8000)."}
                }),
                &["section"],
            ),
        },
    ]
}

/// Execution context for a single assistant turn.
#[derive(Clone)]
pub struct ToolContext {
    pub db: Arc<DbManager>,
    pub username: String,
    pub is_admin: bool,
    pub projects: Vec<ProjectBrief>,
    pub cfg: AiConfig,
    pub github_token: Option<String>,
    pub chat_id: String,
    pub default_project: Option<String>,
}

pub fn load_accessible_projects(
    conn: &Connection,
    username: &str,
    is_admin: bool,
) -> Result<Vec<ProjectBrief>, String> {
    let allowed: Vec<String> = if is_admin {
        Vec::new()
    } else {
        let raw: Option<String> = conn
            .query_row(
                "SELECT allowed_projects FROM users WHERE username = ?1",
                [username],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("failed to load user: {}", e))?
            .flatten();
        raw.unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    };
    let mut stmt = conn
        .prepare("SELECT id, name, github_repo FROM projects ORDER BY name COLLATE NOCASE, id")
        .map_err(|e| format!("failed to list projects: {}", e))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(ProjectBrief {
                id: row.get(0)?,
                name: row.get(1)?,
                github_repo: row
                    .get::<_, Option<String>>(2)?
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
            })
        })
        .map_err(|e| format!("failed to read projects: {}", e))?;
    let mut out = Vec::new();
    for row in rows {
        let p = row.map_err(|e| format!("failed to read project: {}", e))?;
        if is_admin || allowed.iter().any(|a| a == &p.id) {
            out.push(p);
        }
    }
    Ok(out)
}

pub async fn execute(ctx: &ToolContext, call: &ToolCall) -> Value {
    let args = match &call.arguments {
        Value::Object(_) => call.arguments.clone(),
        other => json!({ "_raw": other }),
    };
    let result = match call.name.as_str() {
        "list_projects" => tool_list_projects(ctx).await,
        "project_overview" => tool_project_overview(ctx, args).await,
        "list_issues" => tool_list_issues(ctx, args).await,
        "get_issue" => tool_get_issue(ctx, args).await,
        "list_dashboards" => tool_list_dashboards(ctx).await,
        "get_dashboard" => tool_get_dashboard(ctx, args).await,
        "run_metric" => tool_run_metric(ctx, args).await,
        "propose_dashboards" => tool_propose_dashboards(ctx, args).await,
        "github_tree" => tool_github_tree(ctx, args).await,
        "github_read_file" => tool_github_read_file(ctx, args).await,
        "github_search" => tool_github_search(ctx, args).await,
        "list_docs" => tool_list_docs(),
        "search_docs" => tool_search_docs(args),
        "read_docs" => tool_read_docs(args),
        other => Err(format!("unknown tool '{}'", other)),
    };
    match result {
        Ok(value) => value,
        Err(message) => json!({ "error": message }),
    }
}

pub fn tool_result_string(value: &Value) -> String {
    let raw = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    if raw.chars().count() > MAX_TOOL_OUTPUT_CHARS {
        truncate_chars(&raw, MAX_TOOL_OUTPUT_CHARS)
    } else {
        raw
    }
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
}

fn tool_list_docs() -> Result<Value, String> {
    Ok(super::docs::list_sections_json())
}

fn tool_search_docs(args: Value) -> Result<Value, String> {
    let query = str_arg(&args, "query").ok_or_else(|| "query is required".to_string())?;
    let section = str_arg(&args, "section");
    let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(8) as usize;
    super::docs::search_sections(query, section, limit)
}

fn tool_read_docs(args: Value) -> Result<Value, String> {
    let section = str_arg(&args, "section")
        .ok_or_else(|| "section is required; call list_docs to see valid section ids".to_string())?;
    let offset = args.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let max_chars = args.get("max_chars").and_then(|v| v.as_u64()).unwrap_or(8000) as usize;
    super::docs::read_section(section, offset, max_chars)
}

fn require_project(ctx: &ToolContext, args: &Value) -> Result<ProjectBrief, String> {
    let pid = str_arg(args, "project_id").ok_or_else(|| "project_id is required".to_string())?;
    if pid == "all" {
        return Err(
            "project_id must be a concrete project; 'all projects' is never valid for metrics, dashboards or GitHub tools"
                .to_string(),
        );
    }
    ctx.projects
        .iter()
        .find(|p| p.id == pid)
        .cloned()
        .ok_or_else(|| {
            format!(
                "project '{}' is not accessible to this user; call list_projects for valid ids",
                pid
            )
        })
}

fn project_conn(
    db: &DbManager,
    project_id: &str,
) -> Result<r2d2::PooledConnection<r2d2_sqlite::SqliteConnectionManager>, String> {
    let pool = db
        .get_project_pool(project_id)
        .map_err(|e| format!("project database unavailable: {}", e))?;
    pool.get()
        .map_err(|e| format!("project database error: {}", e))
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| format!("tool task failed: {}", e))?
}

async fn tool_list_projects(ctx: &ToolContext) -> Result<Value, String> {
    let db = Arc::clone(&ctx.db);
    let projects = ctx.projects.clone();
    blocking(move || {
        let mut out = Vec::new();
        for p in projects {
            let mut entry = json!({
                "id": p.id,
                "name": p.name,
                "github_repo": p.github_repo,
            });
            if let Ok(conn) = project_conn(&db, &p.id) {
                let issues: i64 = conn
                    .query_row("SELECT COUNT(*) FROM issues", [], |r| r.get(0))
                    .unwrap_or(0);
                let unhandled: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM issues WHERE status = 'unhandled' AND COALESCE(is_suppressed, 0) = 0",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                let events: i64 = conn
                    .query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0))
                    .unwrap_or(0);
                let (min_ts, max_ts): (Option<String>, Option<String>) = conn
                    .query_row("SELECT MIN(timestamp), MAX(timestamp) FROM events", [], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })
                    .unwrap_or((None, None));
                if let Some(obj) = entry.as_object_mut() {
                    obj.insert("issues_total".to_string(), json!(issues));
                    obj.insert("issues_unhandled".to_string(), json!(unhandled));
                    obj.insert("events_total".to_string(), json!(events));
                    obj.insert("events_min_date".to_string(), json!(min_ts));
                    obj.insert("events_max_date".to_string(), json!(max_ts));
                }
            }
            out.push(entry);
        }
        Ok(json!({ "projects": out }))
    })
    .await
}

async fn tool_project_overview(ctx: &ToolContext, args: Value) -> Result<Value, String> {
    let project = require_project(ctx, &args)?;
    let db = Arc::clone(&ctx.db);
    let pid = project.id.clone();
    blocking(move || {
        let conn = project_conn(&db, &pid)?;
        let issues_total: i64 = conn
            .query_row("SELECT COUNT(*) FROM issues", [], |r| r.get(0))
            .unwrap_or(0);
        let unhandled: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM issues WHERE status = 'unhandled' AND COALESCE(is_suppressed, 0) = 0",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let suppressed: i64 = conn
            .query_row("SELECT COUNT(*) FROM issues WHERE COALESCE(is_suppressed, 0) = 1", [], |r| r.get(0))
            .unwrap_or(0);
        let mut top_issues = Vec::new();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT id, title, status, count, users_affected, first_seen, last_seen FROM issues ORDER BY count DESC, last_seen DESC LIMIT 8",
        ) {
            if let Ok(rows) = stmt.query_map([], |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "title": row.get::<_, String>(1)?,
                    "status": row.get::<_, String>(2)?,
                    "events": row.get::<_, i64>(3).unwrap_or(0),
                    "users_affected": row.get::<_, i64>(4).unwrap_or(0),
                    "first_seen": row.get::<_, String>(5).unwrap_or_default(),
                    "last_seen": row.get::<_, String>(6).unwrap_or_default(),
                }))
            }) {
                top_issues = rows.filter_map(|r| r.ok()).collect();
            }
        }
        let (events_total, min_ts, max_ts): (i64, Option<String>, Option<String>) = conn
            .query_row(
                "SELECT COUNT(*), MIN(timestamp), MAX(timestamp) FROM events",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap_or((0, None, None));
        let group = |sql: &str, limit: i64| -> Vec<Value> {
            let mut out = Vec::new();
            let wrapped = format!("SELECT value, cnt FROM ({}) LIMIT ?1", sql);
            if let Ok(mut stmt) = conn.prepare(&wrapped) {
                if let Ok(rows) = stmt.query_map([limit], |row| {
                    let value: Option<String> = row.get(0)?;
                    let cnt: i64 = row.get(1)?;
                    Ok(json!({"value": value, "count": cnt}))
                }) {
                    out = rows.filter_map(|r| r.ok()).collect();
                }
            }
            out
        };
        let by_kind = group(
            "SELECT event_type AS value, COUNT(*) AS cnt FROM events GROUP BY event_type ORDER BY cnt DESC, value",
            10,
        );
        let top_event_names = group(
            "SELECT title AS value, COUNT(*) AS cnt FROM events WHERE title IS NOT NULL AND title != '' GROUP BY title ORDER BY cnt DESC, value",
            20,
        );
        let top_os = group(
            "SELECT os AS value, COUNT(*) AS cnt FROM events WHERE os IS NOT NULL AND os != '' GROUP BY os ORDER BY cnt DESC, value",
            10,
        );
        let top_versions = group(
            "SELECT release_version AS value, COUNT(*) AS cnt FROM events WHERE release_version IS NOT NULL AND release_version != '' GROUP BY release_version ORDER BY cnt DESC, value",
            10,
        );
        let sessions: i64 = conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
            .unwrap_or(0);
        Ok(json!({
            "project_id": pid,
            "issues": {
                "total": issues_total,
                "unhandled": unhandled,
                "suppressed": suppressed,
                "top": top_issues
            },
            "events": {
                "total": events_total,
                "min_date": min_ts,
                "max_date": max_ts,
                "by_kind": by_kind,
                "top_event_names": top_event_names,
                "top_os": top_os,
                "top_versions": top_versions
            },
            "sessions": sessions
        }))
    })
    .await
}

async fn tool_list_issues(ctx: &ToolContext, args: Value) -> Result<Value, String> {
    let project = require_project(ctx, &args)?;
    let db = Arc::clone(&ctx.db);
    let search = str_arg(&args, "search").map(|s| s.to_string());
    let status = str_arg(&args, "status")
        .map(|s| s.to_lowercase())
        .filter(|s| s != "all");
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(20)
        .clamp(1, MAX_LIST_ISSUES_LIMIT as u64) as i64;
    let offset = args.get("offset").and_then(|v| v.as_i64()).unwrap_or(0).max(0);
    blocking(move || {
        let conn = project_conn(&db, &project.id)?;
        let mut where_parts: Vec<String> = Vec::new();
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(status) = &status {
            where_parts.push(format!("status = ?{}", params.len() + 1));
            params.push(Box::new(status.clone()));
        }
        if let Some(search) = &search {
            let escaped = search
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            where_parts.push(format!(
                "(LOWER(COALESCE(title, '')) LIKE ?{} ESCAPE '\\' OR LOWER(COALESCE(culprit, '')) LIKE ?{} ESCAPE '\\')",
                params.len() + 1,
                params.len() + 1
            ));
            params.push(Box::new(format!("%{}%", escaped.to_lowercase())));
        }
        let where_sql = if where_parts.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", where_parts.join(" AND "))
        };
        let count_sql = format!("SELECT COUNT(*) FROM issues{}", where_sql);
        let count_params: Vec<&dyn rusqlite::ToSql> = params.iter().map(|b| b.as_ref()).collect();
        let total: i64 = conn
            .query_row(&count_sql, count_params.as_slice(), |r| r.get(0))
            .unwrap_or(0);
        let sql = format!(
            "SELECT id, title, culprit, status, count, users_affected, first_seen, last_seen, is_suppressed, resolved_in_version FROM issues{} ORDER BY count DESC, last_seen DESC LIMIT ?{} OFFSET ?{}",
            where_sql,
            params.len() + 1,
            params.len() + 2
        );
        let mut all_params: Vec<&dyn rusqlite::ToSql> = params.iter().map(|b| b.as_ref()).collect();
        all_params.push(&limit);
        all_params.push(&offset);
        let mut items = Vec::new();
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| format!("failed to query issues: {}", e))?;
        let rows = stmt
            .query_map(all_params.as_slice(), |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "title": row.get::<_, String>(1)?,
                    "culprit": row.get::<_, Option<String>>(2)?,
                    "status": row.get::<_, String>(3)?,
                    "events": row.get::<_, i64>(4).unwrap_or(0),
                    "users_affected": row.get::<_, i64>(5).unwrap_or(0),
                    "first_seen": row.get::<_, String>(6).unwrap_or_default(),
                    "last_seen": row.get::<_, String>(7).unwrap_or_default(),
                    "is_suppressed": row.get::<_, Option<i64>>(8).unwrap_or(Some(0)).unwrap_or(0) != 0,
                    "resolved_in_version": row.get::<_, Option<String>>(9)?,
                }))
            })
            .map_err(|e| format!("failed to query issues: {}", e))?;
        for r in rows {
            if let Ok(v) = r {
                items.push(v);
            }
        }
        Ok(json!({
            "project_id": project.id,
            "total": total,
            "limit": limit,
            "offset": offset,
            "issues": items
        }))
    })
    .await
}

fn redact_json(value: &Value, depth: usize) -> Value {
    if depth > 8 {
        return json!("...");
    }
    match value {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                let lk = k.to_lowercase();
                if ["ip", "hwid", "email", "token", "password", "secret", "authorization", "cookie"]
                    .iter()
                    .any(|bad| lk == *bad || lk.contains("password") || lk.ends_with("_ip") || lk == "ip_address")
                {
                    out.insert(k.clone(), json!("[redacted]"));
                } else {
                    out.insert(k.clone(), redact_json(v, depth + 1));
                }
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(|v| redact_json(v, depth + 1)).collect()),
        other => other.clone(),
    }
}

fn summarize_payload(payload_hash: &str, conn: &Connection) -> Option<String> {
    let blob: Option<Vec<u8>> = conn
        .query_row(
            "SELECT data FROM payloads WHERE hash = ?1",
            [payload_hash],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    let blob = blob?;
    let raw = zstd::stream::decode_all(blob.as_slice()).ok()?;
    let value: Value = serde_json::from_slice(&raw).ok()?;
    // Sentry envelope payloads keep the actual event under `payload`.
    let event = value.get("payload").cloned().unwrap_or_else(|| value.clone());
    let summary = if event.get("exception").is_some() || event.get("message").is_some() {
        let mut exceptions = Vec::new();
        if let Some(exc) = event.get("exception") {
            let values = exc
                .get("values")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            for item in values {
                let mut frames = Vec::new();
                if let Some(stack) = item.pointer("/stacktrace/frames").and_then(|v| v.as_array()) {
                    let start = stack.len().saturating_sub(12);
                    for frame in &stack[start..] {
                        frames.push(json!({
                            "filename": frame.get("filename"),
                            "function": frame.get("function"),
                            "line": frame.get("lineno"),
                            "in_app": frame.get("in_app"),
                        }));
                    }
                }
                exceptions.push(json!({
                    "type": item.get("type"),
                    "value": item.get("value"),
                    "frames": frames
                }));
            }
        }
        json!({
            "message": event.get("message"),
            "platform": event.get("platform"),
            "release": event.get("release"),
            "environment": event.get("environment"),
            "exception": exceptions,
        })
    } else {
        redact_json(&event, 0)
    };
    let text = serde_json::to_string(&summary).unwrap_or_default();
    Some(truncate_chars(&text, 4000))
}

async fn tool_get_issue(ctx: &ToolContext, args: Value) -> Result<Value, String> {
    let project = require_project(ctx, &args)?;
    let issue_id = str_arg(&args, "issue_id")
        .ok_or_else(|| "issue_id is required".to_string())?
        .to_string();
    let db = Arc::clone(&ctx.db);
    blocking(move || {
        let conn = project_conn(&db, &project.id)?;
        let issue = conn
            .query_row(
                "SELECT id, title, culprit, status, count, users_affected, first_seen, last_seen, is_suppressed, resolved_in_version FROM issues WHERE id = ?1",
                [&issue_id],
                |row| {
                    Ok(json!({
                        "id": row.get::<_, String>(0)?,
                        "title": row.get::<_, String>(1)?,
                        "culprit": row.get::<_, Option<String>>(2)?,
                        "status": row.get::<_, String>(3)?,
                        "events": row.get::<_, i64>(4).unwrap_or(0),
                        "users_affected": row.get::<_, i64>(5).unwrap_or(0),
                        "first_seen": row.get::<_, String>(6).unwrap_or_default(),
                        "last_seen": row.get::<_, String>(7).unwrap_or_default(),
                        "is_suppressed": row.get::<_, Option<i64>>(8).unwrap_or(Some(0)).unwrap_or(0) != 0,
                        "resolved_in_version": row.get::<_, Option<String>>(9)?,
                    }))
                },
            )
            .optional()
            .map_err(|e| format!("failed to load issue: {}", e))?;
        let Some(issue) = issue else {
            return Err(format!("issue '{}' not found in project '{}'", issue_id, project.id));
        };
        let mut events = Vec::new();
        let mut first_payload_hash: Option<String> = None;
        if let Ok(mut stmt) = conn.prepare(
            "SELECT id, timestamp, event_type, os, browser, region, release_version, environment, title, payload_hash FROM events WHERE issue_id = ?1 ORDER BY timestamp DESC LIMIT 10",
        ) {
            if let Ok(rows) = stmt.query_map([&issue_id], |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "timestamp": row.get::<_, Option<String>>(1)?,
                    "event_type": row.get::<_, Option<String>>(2)?,
                    "os": row.get::<_, Option<String>>(3)?,
                    "browser": row.get::<_, Option<String>>(4)?,
                    "region": row.get::<_, Option<String>>(5)?,
                    "release_version": row.get::<_, Option<String>>(6)?,
                    "environment": row.get::<_, Option<String>>(7)?,
                    "title": row.get::<_, Option<String>>(8)?,
                    "payload_hash": row.get::<_, Option<String>>(9)?,
                }))
            }) {
                for r in rows.filter_map(|r| r.ok()) {
                    if first_payload_hash.is_none() {
                        first_payload_hash = r.get("payload_hash").and_then(|v| v.as_str()).map(|s| s.to_string());
                    }
                    let mut r = r;
                    if let Some(obj) = r.as_object_mut() {
                        obj.remove("payload_hash");
                    }
                    events.push(r);
                }
            }
        }
        let payload_summary = first_payload_hash
            .as_deref()
            .and_then(|hash| summarize_payload(hash, &conn));
        Ok(json!({
            "project_id": project.id,
            "issue": issue,
            "recent_events": events,
            "payload_summary": payload_summary
        }))
    })
    .await
}

async fn tool_list_dashboards(ctx: &ToolContext) -> Result<Value, String> {
    let db = Arc::clone(&ctx.db);
    let username = ctx.username.clone();
    blocking(move || {
        let conn = db.get_system_conn().map_err(|e| format!("database error: {}", e))?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, project_id, config, created_at FROM dashboards WHERE username = ?1 ORDER BY name COLLATE NOCASE, id LIMIT 200",
            )
            .map_err(|e| format!("failed to list dashboards: {}", e))?;
        let rows = stmt
            .query_map([&username], |row| {
                let config_raw: String = row.get(3)?;
                let config: Value = serde_json::from_str(&config_raw).unwrap_or_else(|_| json!([]));
                let widget_count = if let Some(arr) = config.as_array() {
                    arr.len()
                } else if let Some(arr) = config.get("widgets").and_then(|v| v.as_array()) {
                    arr.len()
                } else {
                    0
                };
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "name": row.get::<_, String>(1)?,
                    "project_id": row.get::<_, Option<String>>(2)?,
                    "widget_count": widget_count,
                    "created_at": row.get::<_, String>(4)?,
                }))
            })
            .map_err(|e| format!("failed to read dashboards: {}", e))?;
        let list: Vec<Value> = rows.filter_map(|r| r.ok()).collect();
        Ok(json!({ "dashboards": list }))
    })
    .await
}

async fn tool_get_dashboard(ctx: &ToolContext, args: Value) -> Result<Value, String> {
    let id = str_arg(&args, "dashboard_id")
        .ok_or_else(|| "dashboard_id is required".to_string())?
        .to_string();
    let db = Arc::clone(&ctx.db);
    let username = ctx.username.clone();
    blocking(move || {
        let conn = db.get_system_conn().map_err(|e| format!("database error: {}", e))?;
        let row = conn
            .query_row(
                "SELECT id, name, project_id, config, created_at FROM dashboards WHERE id = ?1 AND username = ?2",
                rusqlite::params![id, username],
                |row| {
                    let config_raw: String = row.get(3)?;
                    let config: Value =
                        serde_json::from_str(&config_raw).unwrap_or_else(|_| json!([]));
                    Ok(DashboardRow {
                        id: row.get(0)?,
                        username: String::new(),
                        name: row.get(1)?,
                        config,
                        project_id: row.get(2)?,
                        created_at: row.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("failed to load dashboard: {}", e))?;
        let Some(row) = row else {
            return Err(format!("dashboard '{}' was not found", id));
        };
        let config_text = serde_json::to_string(&row.config).unwrap_or_default();
        let truncated = config_text.chars().count() > 40_000;
        Ok(json!({
            "id": row.id,
            "name": row.name,
            "project_id": row.project_id,
            "created_at": row.created_at,
            "widgets": row.config,
            "truncated": truncated
        }))
    })
    .await
}

// ---------------------------------------------------------------------------
// Metric validation (shared by run_metric and propose_dashboards)
// ---------------------------------------------------------------------------

struct ValidatedMetric {
    title: String,
    description: String,
    note: String,
    unit: String,
    kind: String,
    chart: String,
    query: Value,
    config_value: Value,
}

fn clean_query_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                if v.is_null() {
                    continue;
                }
                let key = if k == "where" { "conditions" } else { k.as_str() };
                out.insert(key.to_string(), clean_query_json(v));
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(clean_query_json).collect()),
        other => other.clone(),
    }
}

fn validate_metric(raw: &Value) -> Result<ValidatedMetric, String> {
    let obj = raw
        .as_object()
        .ok_or_else(|| "metric must be a JSON object".to_string())?;
    // Accept both flat metric objects and nested `{ metric: { ... } }`.
    let nested = obj.get("metric").and_then(|v| v.as_object());
    let get = |key: &str| -> Option<&Value> {
        nested
            .and_then(|m| m.get(key))
            .or_else(|| obj.get(key))
    };
    let title = get("title")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "widget/metric title is required".to_string())?
        .chars()
        .take(200)
        .collect::<String>();
    let query = get("query")
        .cloned()
        .filter(|v| v.is_object())
        .ok_or_else(|| format!("query object with a 'type' field is required (metric '{}')", title))?;
    let description = get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let note = get("note").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut unit = get("unit")
        .and_then(|v| v.as_str())
        .unwrap_or("count")
        .trim()
        .to_string();
    if unit.is_empty() {
        unit = "count".to_string();
    }
    if !UNITS.contains(&unit.as_str()) {
        return Err(format!(
            "unsupported unit '{}' in metric '{}'; allowed: {}",
            unit,
            title,
            UNITS.join(", ")
        ));
    }
    let config_json = json!({
        "settings": {},
        "sections": [{"id": "widget", "title": "Widget"}],
        "metrics": [{
            "id": "main",
            "section": "widget",
            "title": title,
            "description": description,
            "note": if note.is_empty() { Value::Null } else { json!(note) },
            "unit": unit,
            "kind": get("kind").and_then(|v| v.as_str()).unwrap_or("").trim(),
            "chart": get("chart").and_then(|v| v.as_str()).unwrap_or("").trim(),
            "query": query
        }]
    });
    let config: DashboardConfig = serde_json::from_value(config_json)
        .map_err(|e| format!("invalid metric '{}': {}", title, e))?;
    validate_config(&config)?;
    let metric: &MetricConfig = &config.metrics[0];
    let q_kind = query_kind(&metric.query);
    let query_value = serde_json::to_value(&metric.query)
        .map_err(|e| format!("failed to serialize query: {}", e))?;
    let query_type = query_value
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or(q_kind)
        .to_string();
    let allowed = allowed_charts_for_query(&query_type);
    let chart = if metric.chart.is_empty() {
        let inferred = effective_chart(metric, effective_kind(metric, q_kind));
        if allowed.contains(&inferred.as_str()) {
            inferred
        } else {
            allowed[0].to_string()
        }
    } else {
        if !allowed.contains(&metric.chart.as_str()) {
            return Err(format!(
                "chart '{}' is not supported for query type '{}' (metric '{}'); allowed charts: {}",
                metric.chart,
                query_type,
                title,
                allowed.join(", ")
            ));
        }
        metric.chart.clone()
    };
    let kind = effective_kind(metric, q_kind).to_string();
    let cleaned = clean_query_json(&query_value);
    let stored_config = json!({
        "settings": {},
        "sections": [{"id": "widget", "title": "Widget"}],
        "metrics": [{
            "id": "main",
            "section": "widget",
            "title": title,
            "description": description,
            "unit": unit,
            "kind": kind,
            "chart": chart,
            "query": query
        }]
    });
    Ok(ValidatedMetric {
        title,
        description,
        note,
        unit,
        kind,
        chart,
        query: cleaned,
        config_value: stored_config,
    })
}

fn limit_arrays(value: &mut Value, truncated: &mut bool, depth: usize) {
    if depth > 8 {
        return;
    }
    match value {
        Value::Array(arr) => {
            if arr.len() > 48 {
                let tail_start = arr.len() - 12;
                let mut kept: Vec<Value> = arr[..24].to_vec();
                kept.extend_from_slice(&arr[tail_start..]);
                *arr = kept;
                *truncated = true;
            }
            for item in arr.iter_mut() {
                limit_arrays(item, truncated, depth + 1);
            }
        }
        Value::Object(map) => {
            for v in map.values_mut() {
                limit_arrays(v, truncated, depth + 1);
            }
        }
        _ => {}
    }
}

async fn tool_run_metric(ctx: &ToolContext, args: Value) -> Result<Value, String> {
    let project = require_project(ctx, &args)?;
    let metric_raw = args
        .get("metric")
        .cloned()
        .ok_or_else(|| "metric object is required".to_string())?;
    let metric = validate_metric(&metric_raw)?;
    let from = str_arg(&args, "from").map(|s| s.to_string());
    let to = str_arg(&args, "to").map(|s| s.to_string());
    let granularity = str_arg(&args, "granularity").map(|s| s.to_string());
    let lang = str_arg(&args, "lang").map(|s| s.to_string());
    let filters = ApiFilters {
        version: args
            .pointer("/filters/version")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        os: args
            .pointer("/filters/os")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
    };
    let result = run_metric_for_ai(
        Arc::clone(&ctx.db),
        project.id.clone(),
        metric.config_value,
        "main".to_string(),
        from,
        to,
        granularity,
        filters,
        lang,
    )
    .await?;
    let mut result = result;
    let mut arrays_truncated = false;
    limit_arrays(&mut result, &mut arrays_truncated, 0);
    if let Some(obj) = result.as_object_mut() {
        obj.insert(
            "query_type".to_string(),
            json!(metric.query.get("type").and_then(|v| v.as_str())),
        );
        obj.insert("resolved_chart".to_string(), json!(metric.chart));
        obj.insert("resolved_kind".to_string(), json!(metric.kind));
        if arrays_truncated {
            obj.insert(
                "_arrays_truncated".to_string(),
                json!("long arrays were shortened to the first 24 and last 12 items"),
            );
        }
    }
    Ok(result)
}

fn parse_widget(raw: &Value, project_id: &str) -> Result<Value, String> {
    let obj = raw
        .as_object()
        .ok_or_else(|| "widget must be a JSON object".to_string())?;
    let metric = validate_metric(raw)?;
    let get = |key: &str| obj.get(key);
    let palette = get("colorPalette")
        .or_else(|| get("color_palette"))
        .and_then(|v| v.as_str())
        .unwrap_or("neon_grape")
        .trim()
        .to_string();
    let palette = if PALETTES.contains(&palette.as_str()) {
        palette
    } else {
        return Err(format!(
            "unsupported colorPalette '{}' in widget '{}'; allowed: {}",
            palette,
            metric.title,
            PALETTES.join(", ")
        ));
    };
    let width_raw = get("widthSpan").or_else(|| get("width_span"));
    let width_span = match width_raw {
        None | Some(Value::Null) => "2".to_string(),
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    if !["1", "2", "3", "4"].contains(&width_span.as_str()) {
        return Err(format!(
            "widthSpan must be one of 1, 2, 3, 4 (widget '{}')",
            metric.title
        ));
    }
    let height_span = get("heightSpan")
        .or_else(|| get("height_span"))
        .and_then(|v| v.as_str())
        .unwrap_or("medium")
        .trim()
        .to_string();
    if !["small", "medium", "large"].contains(&height_span.as_str()) {
        return Err(format!(
            "heightSpan must be one of small, medium, large (widget '{}')",
            metric.title
        ));
    }
    let bool_or = |key: &str, default: bool| -> bool {
        get(key).and_then(|v| v.as_bool()).unwrap_or(default)
    };
    let string_or = |key: &str| -> String {
        get(key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .chars()
            .take(100)
            .collect()
    };
    Ok(json!({
        "engine": "metrics",
        "presetId": "",
        "title": metric.title,
        "projectId": project_id,
        "metric": {
            "id": "main",
            "unit": metric.unit,
            "kind": metric.kind,
            "chart": metric.chart,
            "query": metric.query,
            "description": metric.description,
            "note": metric.note
        },
        "widthSpan": width_span,
        "heightSpan": height_span,
        "colorPalette": palette,
        "showLegend": bool_or("showLegend", false),
        "showGridlines": bool_or("showGridlines", metric.chart == "line"),
        "xAxisLabel": string_or("xAxisLabel"),
        "yAxisLabel": string_or("yAxisLabel")
    }))
}

async fn tool_propose_dashboards(ctx: &ToolContext, args: Value) -> Result<Value, String> {
    let ops = args
        .get("dashboards")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "dashboards must be an array".to_string())?
        .clone();
    if ops.is_empty() {
        return Err("dashboards must contain at least one operation".to_string());
    }
    if ops.len() > MAX_PROPOSE_OPS {
        return Err(format!(
            "too many dashboard operations in one call ({}); maximum is {}",
            ops.len(),
            MAX_PROPOSE_OPS
        ));
    }
    let db = Arc::clone(&ctx.db);
    let username = ctx.username.clone();
    let chat_id = ctx.chat_id.clone();
    let default_project = ctx.default_project.clone();
    let accessible: Vec<String> = ctx.projects.iter().map(|p| p.id.clone()).collect();
    blocking(move || {
        let conn = db.get_system_conn().map_err(|e| format!("database error: {}", e))?;
        let mut created = Vec::new();
        let mut errors = Vec::new();
        for (idx, op) in ops.iter().enumerate() {
            match build_proposal_op(&conn, &op, &username, &accessible, default_project.as_deref()) {
                Ok(new_proposal) => {
                    match proposals::create_proposal(&conn, &new_proposal, &chat_id) {
                        Ok(value) => created.push(value),
                        Err(e) => errors.push(json!({"index": idx, "error": e})),
                    }
                }
                Err(e) => errors.push(json!({"index": idx, "error": e})),
            }
        }
        Ok(json!({
            "created": created,
            "errors": errors,
            "note": "Proposals are pending until the user presses Accept in the AI view. Nothing was changed in dashboards yet."
        }))
    })
    .await
}

fn dashboard_name_arg(op: &Value) -> Option<String> {
    op.get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn build_proposal_op(
    conn: &Connection,
    op: &Value,
    username: &str,
    accessible: &[String],
    default_project: Option<&str>,
) -> Result<NewProposal, String> {
    let action = op
        .get("action")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_else(|| "create".to_string());
    let change_summary = op
        .get("change_summary")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().chars().take(500).collect::<String>())
        .unwrap_or_default();
    match action.as_str() {
        "create" => {
            let name = dashboard_name_arg(op).ok_or_else(|| "name is required to create a dashboard".to_string())?;
            if name.chars().count() > 200 {
                return Err("dashboard name is too long (max 200 characters)".to_string());
            }
            let project_id = op
                .get("project_id")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| default_project.map(|s| s.to_string()))
                .ok_or_else(|| "project_id is required to create a dashboard".to_string())?;
            if project_id == "all" {
                return Err("project_id must be a concrete project, never 'all'".to_string());
            }
            if !accessible.iter().any(|p| p == &project_id) {
                return Err(format!("project '{}' is not accessible", project_id));
            }
            let widgets_raw = op
                .get("widgets")
                .and_then(|v| v.as_array())
                .ok_or_else(|| "widgets array is required to create a dashboard".to_string())?;
            if widgets_raw.is_empty() {
                return Err("widgets array must not be empty".to_string());
            }
            if widgets_raw.len() > MAX_WIDGETS_PER_DASHBOARD {
                return Err(format!(
                    "too many widgets ({}, max {})",
                    widgets_raw.len(),
                    MAX_WIDGETS_PER_DASHBOARD
                ));
            }
            let mut widgets = Vec::new();
            for (wi, w) in widgets_raw.iter().enumerate() {
                let parsed = parse_widget(w, &project_id)
                    .map_err(|e| format!("widget #{}: {}", wi + 1, e))?;
                widgets.push(parsed);
            }
            let id = uuid::Uuid::new_v4().to_string();
            let now = now_iso();
            let after = json!({
                "id": id,
                "username": username,
                "name": name,
                "config": Value::Array(widgets),
                "project_id": project_id,
                "created_at": now
            });
            let summary = if change_summary.is_empty() {
                format!("Create dashboard '{}' with {} widget(s)", name, widgets_raw.len())
            } else {
                change_summary
            };
            Ok(NewProposal {
                kind: "dashboard".to_string(),
                dashboard_id: id,
                dashboard_name: name,
                project_id: Some(project_id),
                before_json: None,
                after_json: Some(serde_json::to_string(&after).map_err(|e| e.to_string())?),
                change_summary: summary,
            })
        }
        "update" => {
            let id = op
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "id is required to update a dashboard".to_string())?;
            let existing = proposals::load_dashboard_row(conn, &id, username)?
                .ok_or_else(|| format!("dashboard '{}' was not found or belongs to another user", id))?;
            let name = match dashboard_name_arg(op) {
                Some(n) => {
                    if n.chars().count() > 200 {
                        return Err("dashboard name is too long (max 200 characters)".to_string());
                    }
                    n
                }
                None => existing.name.clone(),
            };
            let project_id = op
                .get("project_id")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| existing.project_id.clone());
            if let Some(pid) = &project_id {
                if pid == "all" {
                    return Err("project_id must be a concrete project, never 'all'".to_string());
                }
                if !accessible.iter().any(|p| p == pid) {
                    return Err(format!("project '{}' is not accessible", pid));
                }
            }
            let widgets_raw = op
                .get("widgets")
                .or_else(|| op.get("config"))
                .and_then(|v| v.as_array())
                .ok_or_else(|| "widgets array is required to update a dashboard".to_string())?;
            if widgets_raw.len() > MAX_WIDGETS_PER_DASHBOARD {
                return Err(format!(
                    "too many widgets ({}, max {})",
                    widgets_raw.len(),
                    MAX_WIDGETS_PER_DASHBOARD
                ));
            }
            let widget_project_id = project_id.clone().unwrap_or_else(|| "all".to_string());
            if widget_project_id == "all" {
                return Err("dashboard has no concrete project; pass project_id (never 'all')".to_string());
            }
            let mut widgets = Vec::new();
            for (wi, w) in widgets_raw.iter().enumerate() {
                let parsed = parse_widget(w, &widget_project_id)
                    .map_err(|e| format!("widget #{}: {}", wi + 1, e))?;
                widgets.push(parsed);
            }
            let after = json!({
                "id": id,
                "username": username,
                "name": name,
                "config": Value::Array(widgets),
                "project_id": project_id,
                "created_at": existing.created_at
            });
            let before = existing.to_json(username);
            let summary = if change_summary.is_empty() {
                format!("Update dashboard '{}' ({} widget(s))", name, widgets_raw.len())
            } else {
                change_summary
            };
            Ok(NewProposal {
                kind: "dashboard".to_string(),
                dashboard_id: id,
                dashboard_name: name,
                project_id,
                before_json: Some(serde_json::to_string(&before).map_err(|e| e.to_string())?),
                after_json: Some(serde_json::to_string(&after).map_err(|e| e.to_string())?),
                change_summary: summary,
            })
        }
        "delete" => {
            let id = op
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "id is required to delete a dashboard".to_string())?;
            let existing = proposals::load_dashboard_row(conn, &id, username)?
                .ok_or_else(|| format!("dashboard '{}' was not found or belongs to another user", id))?;
            let before = existing.to_json(username);
            let summary = if change_summary.is_empty() {
                format!("Delete dashboard '{}'", existing.name)
            } else {
                change_summary
            };
            Ok(NewProposal {
                kind: "dashboard".to_string(),
                dashboard_id: id,
                dashboard_name: existing.name,
                project_id: existing.project_id,
                before_json: Some(serde_json::to_string(&before).map_err(|e| e.to_string())?),
                after_json: None,
                change_summary: summary,
            })
        }
        other => Err(format!("unsupported action '{}' (use create, update or delete)", other)),
    }
}

pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

async fn resolve_repo(
    ctx: &ToolContext,
    args: &Value,
) -> Result<(ProjectBrief, github::GitHubRepo), String> {
    let project = require_project(ctx, args)?;
    let repo_str = project.github_repo.clone().ok_or_else(|| {
        format!(
            "project '{}' has no GitHub repository linked; ask an administrator to set github_repo in Projects",
            project.id
        )
    })?;
    let repo = github::parse_repo(&repo_str)
        .ok_or_else(|| format!("invalid github_repo '{}' configured for project '{}'", repo_str, project.id))?;
    Ok((project, repo))
}

async fn tool_github_tree(ctx: &ToolContext, args: Value) -> Result<Value, String> {
    let (project, repo) = resolve_repo(ctx, &args).await?;
    let path = str_arg(&args, "path").map(|s| s.to_string());
    let recursive = args.get("recursive").and_then(|v| v.as_bool()).unwrap_or(false);
    let mut value = github::tree(ctx.github_token.as_deref(), &repo, path.as_deref(), recursive)
        .await
        .map_err(|e| format!("GitHub error for project '{}': {}", project.id, e))?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("project_id".to_string(), json!(project.id));
    }
    Ok(value)
}

async fn tool_github_read_file(ctx: &ToolContext, args: Value) -> Result<Value, String> {
    let (project, repo) = resolve_repo(ctx, &args).await?;
    let path = str_arg(&args, "path").ok_or_else(|| "path is required".to_string())?;
    let max_chars = args
        .get("max_chars")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize);
    let mut value = github::read_file(ctx.github_token.as_deref(), &repo, path, max_chars)
        .await
        .map_err(|e| format!("GitHub error for project '{}': {}", project.id, e))?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("project_id".to_string(), json!(project.id));
    }
    Ok(value)
}

async fn tool_github_search(ctx: &ToolContext, args: Value) -> Result<Value, String> {
    let (project, repo) = resolve_repo(ctx, &args).await?;
    let query = str_arg(&args, "query").ok_or_else(|| "query is required".to_string())?;
    let mut value = github::search_code(ctx.github_token.as_deref(), &repo, query)
        .await
        .map_err(|e| format!("GitHub error for project '{}': {}", project.id, e))?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("project_id".to_string(), json!(project.id));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_charts_match_builder() {
        assert_eq!(allowed_charts_for_query("unique_users"), &["kpi"]);
        assert_eq!(allowed_charts_for_query("funnel"), &["funnel"]);
        assert!(allowed_charts_for_query("distribution").contains(&"pie"));
        assert_eq!(allowed_charts_for_query("unknown"), &["bar", "line", "table"]);
    }

    #[test]
    fn widget_validation_normalizes_query_and_meta() {
        let widget = json!({
            "title": "Daily users",
            "query": {
                "type": "unique_users_series",
                "events": ["app_open"],
                "where": [{"field": "os", "op": "eq", "value": "Linux"}]
            },
            "widthSpan": 4,
            "colorPalette": "sunset"
        });
        let parsed = parse_widget(&widget, "demo").unwrap();
        assert_eq!(parsed["engine"], "metrics");
        assert_eq!(parsed["projectId"], "demo");
        assert_eq!(parsed["widthSpan"], "4");
        assert_eq!(parsed["heightSpan"], "medium");
        assert_eq!(parsed["colorPalette"], "sunset");
        assert_eq!(parsed["metric"]["chart"], "line");
        assert_eq!(parsed["metric"]["kind"], "timeseries");
        assert_eq!(parsed["metric"]["query"]["conditions"][0]["field"], "os");
        assert!(parsed["metric"]["query"].get("where").is_none());
    }

    #[test]
    fn widget_rejects_disallowed_chart_and_missing_title() {
        let bad_chart = json!({
            "title": "Bad",
            "query": {"type": "unique_users"},
            "chart": "pie"
        });
        let err = parse_widget(&bad_chart, "demo").unwrap_err();
        assert!(err.contains("pie"));
        assert!(err.contains("allowed charts"));

        let no_title = json!({"query": {"type": "unique_users_series"}});
        assert!(parse_widget(&no_title, "demo").is_err());

        let bad_palette = json!({
            "title": "x",
            "query": {"type": "unique_users_series"},
            "colorPalette": "rainbow"
        });
        assert!(parse_widget(&bad_palette, "demo").is_err());
    }

    #[test]
    fn tool_defs_are_stable_and_cover_all_tools() {
        let a = tool_defs();
        let b = tool_defs();
        let names: Vec<String> = a.iter().map(|t| t.name.clone()).collect();
        assert_eq!(names, vec![
            "list_projects",
            "project_overview",
            "list_issues",
            "get_issue",
            "list_dashboards",
            "get_dashboard",
            "run_metric",
            "propose_dashboards",
            "github_tree",
            "github_read_file",
            "github_search",
            "list_docs",
            "search_docs",
            "read_docs",
        ]);
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            serde_json::to_string(&b).unwrap()
        );
        // GitHub tools are always defined regardless of configuration.
        assert!(names.iter().any(|n| n == "github_read_file"));
    }

    #[test]
    fn docs_tools_read_and_search() {
        let list = tool_list_docs().unwrap();
        let ids: Vec<&str> = list["sections"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|s| s["id"].as_str())
            .collect();
        assert!(ids.contains(&"python"));
        assert!(ids.contains(&"rest-api"));

        let read = tool_read_docs(json!({"section": "python", "max_chars": 1200})).unwrap();
        assert_eq!(read["section"], json!("python"));
        assert!(read["content"].as_str().unwrap().contains("sentry_sdk"));
        assert!(read["total_chars"].as_u64().unwrap() > 1200);

        let missing = tool_read_docs(json!({})).unwrap_err();
        assert!(missing.contains("section is required"));
        let unknown = tool_read_docs(json!({"section": "nope"})).unwrap_err();
        assert!(unknown.contains("unknown documentation section"));

        let search = tool_search_docs(json!({"query": "Electron", "section": "electron", "limit": 3})).unwrap();
        assert!(search["count"].as_u64().unwrap() >= 1);
    }

    #[test]
    fn payload_redaction_hides_sensitive_keys() {
        let v = json!({
            "ip": "1.2.3.4",
            "nested": {"hwid": "abc", "ok": 1},
            "arr": [{"token": "x", "name": "y"}]
        });
        let out = redact_json(&v, 0);
        assert_eq!(out["ip"], "[redacted]");
        assert_eq!(out["nested"]["hwid"], "[redacted]");
        assert_eq!(out["nested"]["ok"], 1);
        assert_eq!(out["arr"][0]["token"], "[redacted]");
        assert_eq!(out["arr"][0]["name"], "y");
    }
}
