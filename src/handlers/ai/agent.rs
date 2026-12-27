//! Agent orchestration for the AI assistant.
//!
//! One request = one user message + one or more provider calls (tool loop).
//! Every provider call is recorded in `ai_usage` (success and failures) and is
//! preceded by the monthly token budget check. Conversation history is stored
//! in `ai_messages` and expires after the configured TTL; the provider prefix
//! stays cache-friendly because the system prompt and tool definitions are
//! byte-identical and the volatile context is persisted next to the user
//! message instead of inside the system prompt.

use super::config::{self, AiConfig};
use super::context::{self, ProjectBrief};
use super::proposals;
use super::provider::{self, ChatMessage, ToolCall, ToolDef, Usage};
use super::tools::{self, ToolContext};
use crate::db::DbManager;
use chrono::{DateTime, Datelike, SecondsFormat, TimeZone, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};

pub const MAX_INPUT_CHARS: usize = 32_000;
const KEEP_RECENT_MESSAGES: usize = 6;
const MAX_SUMMARY_CHARS: usize = 24_000;
const MAX_HISTORY_LOAD: usize = 600;

#[derive(Clone, Debug)]
pub struct SendRequest {
    pub username: String,
    pub is_admin: bool,
    pub chat_id: String,
    pub content: String,
    pub project_id: Option<String>,
    pub page: Option<String>,
    pub issue_id: Option<String>,
}

#[derive(Debug, Clone)]
pub enum AgentError {
    BadRequest(String),
    Forbidden(String),
    NotFound(String),
    TooManyRequests(String),
    Provider(String),
    Internal(String),
}

impl AgentError {
    pub fn status_code(&self) -> u16 {
        match self {
            AgentError::BadRequest(_) => 400,
            AgentError::Forbidden(_) => 403,
            AgentError::NotFound(_) => 404,
            AgentError::TooManyRequests(_) => 429,
            AgentError::Provider(_) => 502,
            AgentError::Internal(_) => 500,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            AgentError::BadRequest(m)
            | AgentError::Forbidden(m)
            | AgentError::NotFound(m)
            | AgentError::TooManyRequests(m)
            | AgentError::Provider(m)
            | AgentError::Internal(m) => m,
        }
    }
}

// ---------------------------------------------------------------------------
// Chat locks: parallel chats run concurrently, the same chat is serialized.
// ---------------------------------------------------------------------------

fn chat_locks() -> &'static dashmap::DashMap<String, Arc<tokio::sync::Mutex<()>>> {
    static LOCKS: OnceLock<dashmap::DashMap<String, Arc<tokio::sync::Mutex<()>>>> = OnceLock::new();
    LOCKS.get_or_init(dashmap::DashMap::new)
}

fn chat_lock(chat_id: &str) -> Arc<tokio::sync::Mutex<()>> {
    chat_locks()
        .entry(chat_id.to_string())
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

// ---------------------------------------------------------------------------
// Active generation cancellation (Stop button)
// ---------------------------------------------------------------------------

fn active_generations(
) -> &'static dashmap::DashMap<String, Arc<tokio::sync::watch::Sender<bool>>> {
    static ACTIVE: OnceLock<
        dashmap::DashMap<String, Arc<tokio::sync::watch::Sender<bool>>>,
    > = OnceLock::new();
    ACTIVE.get_or_init(dashmap::DashMap::new)
}

/// Removes the cancellation entry when the generation ends, unless a newer
/// generation for the same chat has already replaced it.
struct GenerationGuard {
    chat_id: String,
    sender: Arc<tokio::sync::watch::Sender<bool>>,
}

impl GenerationGuard {
    fn register(chat_id: &str) -> (Self, tokio::sync::watch::Receiver<bool>) {
        let (sender, receiver) = tokio::sync::watch::channel(false);
        let sender = Arc::new(sender);
        active_generations().insert(chat_id.to_string(), Arc::clone(&sender));
        (
            Self {
                chat_id: chat_id.to_string(),
                sender,
            },
            receiver,
        )
    }

    fn is_cancelled(&self) -> bool {
        *self.sender.borrow()
    }
}

impl Drop for GenerationGuard {
    fn drop(&mut self) {
        let same = active_generations()
            .get(&self.chat_id)
            .map(|entry| Arc::ptr_eq(entry.value(), &self.sender))
            .unwrap_or(false);
        if same {
            active_generations().remove(&self.chat_id);
        }
    }
}

/// Signals the running generation for `chat_id` to stop. Returns true when a
/// running request existed. Idempotent when nothing is running.
pub fn request_stop(chat_id: &str) -> bool {
    if let Some(entry) = active_generations().get(chat_id) {
        entry.value().send_replace(true);
        true
    } else {
        false
    }
}

async fn wait_for_cancel(receiver: &mut tokio::sync::watch::Receiver<bool>) {
    loop {
        if *receiver.borrow() {
            return;
        }
        if receiver.changed().await.is_err() {
            // The sender was dropped; cancellation is no longer possible.
            std::future::pending::<()>().await;
        }
    }
}

// ---------------------------------------------------------------------------
// Budget helpers (shared with routes)
// ---------------------------------------------------------------------------

pub fn month_start_rfc3339(now: DateTime<Utc>) -> String {
    let first = now.date_naive().with_day(1).unwrap_or(now.date_naive());
    let naive = first.and_hms_opt(0, 0, 0).unwrap();
    Utc.from_utc_datetime(&naive).to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn month_key(now: DateTime<Utc>) -> String {
    format!("{:04}-{:02}", now.year(), now.month())
}

/// Sum of successful provider token usage in the current UTC calendar month.
pub fn month_total_tokens(conn: &Connection) -> u64 {
    let start = month_start_rfc3339(Utc::now());
    let total: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(total_tokens), 0) FROM ai_usage WHERE success = 1 AND created_at >= ?1",
            [&start],
            |row| row.get(0),
        )
        .unwrap_or(0);
    total.max(0) as u64
}

pub fn budget_json(used: u64, limit: u64, now: DateTime<Utc>) -> Value {
    let remaining = if limit > 0 { limit.saturating_sub(used) } else { 0 };
    let used_percent = if limit > 0 {
        ((used as f64 / limit as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    json!({
        "used": used,
        "limit": limit,
        "unlimited": limit == 0,
        "remaining": remaining,
        "used_percent": used_percent,
        "month": month_key(now),
    })
}

async fn check_budget(db: &Arc<DbManager>, cfg: &AiConfig) -> Result<(u64, u64), AgentError> {
    let limit = cfg.monthly_token_limit;
    let dbc = Arc::clone(db);
    let used = tokio::task::spawn_blocking(move || {
        dbc.get_system_conn()
            .map(|conn| month_total_tokens(&conn))
            .unwrap_or(0)
    })
    .await
    .unwrap_or(0);
    if limit > 0 && used >= limit {
        return Err(AgentError::TooManyRequests(format!(
            "Monthly token limit reached: {} of {} tokens used. Increase monthly_token_limit in AI Settings or wait for the next month.",
            used, limit
        )));
    }
    Ok((used, limit))
}

pub async fn current_budget(db: &Arc<DbManager>, cfg: &AiConfig) -> Value {
    let dbc = Arc::clone(db);
    let used = tokio::task::spawn_blocking(move || {
        dbc.get_system_conn()
            .map(|conn| month_total_tokens(&conn))
            .unwrap_or(0)
    })
    .await
    .unwrap_or(0);
    budget_json(used, cfg.monthly_token_limit, Utc::now())
}

// ---------------------------------------------------------------------------
// Usage recording
// ---------------------------------------------------------------------------

pub struct UsageRecord<'a> {
    pub username: &'a str,
    pub chat_id: Option<&'a str>,
    pub provider: &'a str,
    pub model: &'a str,
    pub usage: &'a Usage,
    pub kind: &'a str,
    pub success: bool,
    pub error: Option<&'a str>,
}

pub fn record_usage(conn: &Connection, rec: &UsageRecord<'_>) -> Result<(), String> {
    let error = rec.error.map(|e| e.chars().take(500).collect::<String>());
    conn.execute(
        "INSERT INTO ai_usage (username, chat_id, provider, model, prompt_tokens, completion_tokens, cached_tokens, cache_creation_tokens, total_tokens, kind, success, error, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            rec.username,
            rec.chat_id,
            rec.provider,
            rec.model,
            rec.usage.prompt_tokens as i64,
            rec.usage.completion_tokens as i64,
            rec.usage.cached_tokens as i64,
            rec.usage.cache_creation_tokens as i64,
            rec.usage.total_tokens() as i64,
            rec.kind,
            rec.success as i32,
            error,
            super::tools::now_iso(),
        ],
    )
    .map_err(|e| format!("failed to record usage: {}", e))?;
    Ok(())
}

async fn record_usage_async(
    db: &Arc<DbManager>,
    username: String,
    chat_id: Option<String>,
    cfg: AiConfig,
    usage: Usage,
    kind: &'static str,
    success: bool,
    error: Option<String>,
) {
    let dbc = Arc::clone(db);
    let _ = tokio::task::spawn_blocking(move || {
        if let Ok(conn) = dbc.get_system_conn() {
            let rec = UsageRecord {
                username: &username,
                chat_id: chat_id.as_deref(),
                provider: &cfg.provider,
                model: &cfg.model,
                usage: &usage,
                kind,
                success,
                error: error.as_deref(),
            };
            let _ = record_usage(&conn, &rec);
        }
    })
    .await;
}

// ---------------------------------------------------------------------------
// Stored messages
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct StoredMessage {
    pub id: String,
    pub role: String,
    pub content: String,
    pub tool_calls_json: Option<String>,
    pub tool_call_id: Option<String>,
    pub name: Option<String>,
    pub created_at: String,
}

pub fn normalize_cutoff(cutoff: Option<String>) -> Option<String> {
    cutoff.and_then(|c| {
        context::parse_timestamp(&c).map(|dt| dt.to_rfc3339_opts(SecondsFormat::Millis, true))
    })
}

pub fn load_chat_history(
    conn: &Connection,
    chat_id: &str,
    cutoff: Option<&str>,
) -> Result<Vec<StoredMessage>, String> {
    let sql = match cutoff {
        Some(_) => "SELECT id, role, content, tool_calls_json, tool_call_id, name, created_at FROM ai_messages WHERE chat_id = ?1 AND is_compacted = 0 AND is_summary = 0 AND created_at >= ?2 ORDER BY rowid ASC",
        None => "SELECT id, role, content, tool_calls_json, tool_call_id, name, created_at FROM ai_messages WHERE chat_id = ?1 AND is_compacted = 0 AND is_summary = 0 ORDER BY rowid ASC",
    };
    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| format!("failed to load history: {}", e))?;
    let map_row = |row: &rusqlite::Row| -> rusqlite::Result<StoredMessage> {
        Ok(StoredMessage {
            id: row.get(0)?,
            role: row.get(1)?,
            content: row.get(2)?,
            tool_calls_json: row.get(3)?,
            tool_call_id: row.get(4)?,
            name: row.get(5)?,
            created_at: row.get(6)?,
        })
    };
    let rows: Vec<StoredMessage> = match cutoff {
        Some(c) => {
            let iter = stmt.query_map(params![chat_id, c], map_row).map_err(|e| e.to_string())?;
            iter.filter_map(|r| r.ok()).collect()
        }
        None => {
            let iter = stmt.query_map(params![chat_id], map_row).map_err(|e| e.to_string())?;
            iter.filter_map(|r| r.ok()).collect()
        }
    };
    if rows.len() > MAX_HISTORY_LOAD {
        Ok(rows[rows.len() - MAX_HISTORY_LOAD..].to_vec())
    } else {
        Ok(rows)
    }
}

/// Strips the persisted `<runtime_context>...</runtime_context>` prefix for UI display.
pub fn strip_runtime_context(content: &str) -> String {
    let trimmed = content.trim_start();
    if let Some(after_open) = trimmed.strip_prefix("<runtime_context>") {
        if let Some(pos) = after_open.find("</runtime_context>") {
            let rest = &after_open[pos + "</runtime_context>".len()..];
            return rest.trim_start_matches(['\n', '\r']).to_string();
        }
    }
    content.to_string()
}

fn parse_tool_calls(raw: &str) -> Option<Vec<ToolCall>> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let arr = value.as_array()?;
    let mut out = Vec::new();
    for item in arr {
        let id = item.get("id").and_then(|v| v.as_str())?.to_string();
        let name = item.get("name").and_then(|v| v.as_str())?.to_string();
        let arguments = item.get("arguments").cloned().unwrap_or_else(|| json!({}));
        out.push(ToolCall { id, name, arguments });
    }
    Some(out)
}

fn tool_calls_to_json(calls: &[ToolCall]) -> String {
    let arr: Vec<Value> = calls
        .iter()
        .map(|c| json!({"id": c.id, "name": c.name, "arguments": c.arguments}))
        .collect();
    serde_json::to_string(&Value::Array(arr)).unwrap_or_else(|_| "[]".to_string())
}

fn build_provider_messages(
    system_text: &str,
    summary: Option<&str>,
    history: &[StoredMessage],
) -> Vec<ChatMessage> {
    let mut out = vec![ChatMessage::System(system_text.to_string())];
    if let Some(s) = summary.map(str::trim).filter(|s| !s.is_empty()) {
        out.push(ChatMessage::User(format!(
            "<conversation_summary>\n{}\n</conversation_summary>",
            s
        )));
    }
    for m in history {
        match m.role.as_str() {
            "user" => out.push(ChatMessage::User(m.content.clone())),
            "assistant" => {
                let tool_calls = m
                    .tool_calls_json
                    .as_deref()
                    .and_then(parse_tool_calls)
                    .unwrap_or_default();
                out.push(ChatMessage::Assistant {
                    content: m.content.clone(),
                    tool_calls,
                });
            }
            "tool" => out.push(ChatMessage::Tool {
                tool_call_id: m.tool_call_id.clone().unwrap_or_default(),
                name: m.name.clone().unwrap_or_default(),
                content: m.content.clone(),
            }),
            _ => {}
        }
    }
    out
}

struct NewMessage<'a> {
    chat_id: &'a str,
    role: &'a str,
    content: &'a str,
    tool_calls_json: Option<&'a str>,
    tool_call_id: Option<&'a str>,
    name: Option<&'a str>,
    tokens_in: u64,
    tokens_out: u64,
    cached_tokens: u64,
}

async fn insert_message(db: &Arc<DbManager>, msg: NewMessage<'_>, created_at: Option<String>) -> Result<String, AgentError> {
    let id = uuid::Uuid::new_v4().to_string();
    let now = created_at.unwrap_or_else(super::tools::now_iso);
    let dbc = Arc::clone(db);
    let insert_id = id.clone();
    let chat_id = msg.chat_id.to_string();
    let role = msg.role.to_string();
    let content = msg.content.to_string();
    let tool_calls_json = msg.tool_calls_json.map(|s| s.to_string());
    let tool_call_id = msg.tool_call_id.map(|s| s.to_string());
    let name = msg.name.map(|s| s.to_string());
    let tokens_in = msg.tokens_in as i64;
    let tokens_out = msg.tokens_out as i64;
    let cached_tokens = msg.cached_tokens as i64;
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let conn = dbc.get_system_conn().map_err(|e| format!("database error: {}", e))?;
        conn.execute(
            "INSERT INTO ai_messages (id, chat_id, role, content, tool_calls_json, tool_call_id, name, tokens_in, tokens_out, cached_tokens, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![insert_id, chat_id, role, content, tool_calls_json, tool_call_id, name, tokens_in, tokens_out, cached_tokens, now],
        )
        .map_err(|e| format!("failed to save message: {}", e))?;
        Ok(())
    })
    .await
    .map_err(|e| AgentError::Internal(format!("database task failed: {}", e)))?
    .map_err(AgentError::Internal)?;
    Ok(id)
}

// ---------------------------------------------------------------------------
// History compaction
// ---------------------------------------------------------------------------

async fn compact_history(
    db: &Arc<DbManager>,
    cfg: &AiConfig,
    api_key: &str,
    username: &str,
    chat_id: &str,
    summary: &mut Option<String>,
    history: &mut Vec<StoredMessage>,
) -> Result<bool, AgentError> {
    if history.len() <= KEEP_RECENT_MESSAGES {
        return Ok(false);
    }
    let compact_count = history.len() - KEEP_RECENT_MESSAGES;
    // Never compact the newest message (the current user turn).
    let compact_count = compact_count.min(history.len().saturating_sub(1));
    if compact_count == 0 {
        return Ok(false);
    }
    check_budget(db, cfg).await?;
    let to_compact: Vec<StoredMessage> = history[..compact_count].to_vec();

    let max_transcript_chars = ((cfg.context_token_limit as usize).saturating_mul(3)).clamp(4_000, 200_000);
    let mut transcript = String::new();
    for m in &to_compact {
        if transcript.chars().count() > max_transcript_chars {
            transcript.push_str("\n... (earlier messages omitted)\n");
            break;
        }
        let body = match m.role.as_str() {
            "assistant" => {
                let mut text = context::truncate_chars(&m.content, 1800);
                if let Some(calls) = m.tool_calls_json.as_deref().and_then(parse_tool_calls) {
                    for c in calls {
                        text.push_str(&format!(
                            " [tool call {}({})]",
                            c.name,
                            context::truncate_chars(&c.arguments.to_string(), 600)
                        ));
                    }
                }
                text
            }
            "tool" => format!(
                "tool result [{}]: {}",
                m.name.clone().unwrap_or_default(),
                context::truncate_chars(&m.content, 1500)
            ),
            "user" => context::truncate_chars(&strip_runtime_context(&m.content), 1200),
            _ => context::truncate_chars(&m.content, 1200),
        };
        transcript.push_str(&format!("[{}]\n{}\n\n", m.role, body));
    }

    let old_summary = summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("(none)");
    let messages = vec![
        ChatMessage::System(
            "You compress conversation history for FortenLog's built-in AI assistant. Preserve: user goals and preferences, access-filtered project ids, dashboard ids/names and widget decisions, issue ids/titles, event names and metric findings, important tool errors, pending tasks and constraints. Output a compact structured summary in the same language as the conversation. Do not invent facts. No preamble."
                .to_string(),
        ),
        ChatMessage::User(format!(
            "Existing summary:\n{}\n\nConversation messages to compress:\n{}\n\nWrite the updated summary.",
            old_summary, transcript
        )),
    ];
    let max_out = cfg.max_output_tokens.min(2048).max(256);
    let result = provider::complete(
        cfg,
        api_key,
        username,
        chat_id,
        &messages,
        &[],
        Some(max_out),
    )
    .await;

    let new_summary = match result {
        Ok(resp) => {
            record_usage_async(
                db,
                username.to_string(),
                Some(chat_id.to_string()),
                cfg.clone(),
                resp.usage.clone(),
                "compact",
                true,
                None,
            )
            .await;
            let trimmed = resp.content.trim();
            if trimmed.is_empty() {
                heuristic_summary(old_summary_opt(summary.as_deref()), &to_compact)
            } else {
                context::truncate_chars(trimmed, MAX_SUMMARY_CHARS)
            }
        }
        Err(err) => {
            let sanitized = provider::sanitize_secret(&err, api_key);
            record_usage_async(
                db,
                username.to_string(),
                Some(chat_id.to_string()),
                cfg.clone(),
                Usage::default(),
                "compact",
                false,
                Some(sanitized),
            )
            .await;
            // Fall back to a deterministic local summary so a provider hiccup
            // does not brick the conversation.
            heuristic_summary(old_summary_opt(summary.as_deref()), &to_compact)
        }
    };
    let new_summary = new_summary.trim().to_string();
    if new_summary.is_empty() {
        return Err(AgentError::Provider(
            "history compaction produced an empty summary".to_string(),
        ));
    }

    let ids: Vec<String> = to_compact.iter().map(|m| m.id.clone()).collect();
    let dbc = Arc::clone(db);
    let chat_id_owned = chat_id.to_string();
    let summary_owned = new_summary.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let conn = dbc.get_system_conn().map_err(|e| format!("database error: {}", e))?;
        conn.execute(
            "UPDATE ai_chats SET summary = ?1, updated_at = ?2 WHERE id = ?3",
            params![summary_owned, super::tools::now_iso(), chat_id_owned],
        )
        .map_err(|e| format!("failed to save summary: {}", e))?;
        for id in ids {
            let _ = conn.execute(
                "UPDATE ai_messages SET is_compacted = 1 WHERE id = ?1",
                [&id],
            );
        }
        Ok(())
    })
    .await
    .map_err(|e| AgentError::Internal(format!("compaction task failed: {}", e)))?
    .map_err(AgentError::Internal)?;

    *summary = Some(new_summary);
    history.drain(..compact_count);
    Ok(true)
}

fn old_summary_opt(summary: Option<&str>) -> Option<&str> {
    summary.map(str::trim).filter(|s| !s.is_empty())
}

/// Deterministic fallback summary used when the compaction model call fails or
/// returns an empty answer. Keeps the most recent compacted turns verbatim-ish.
fn heuristic_summary(existing: Option<&str>, compacted: &[StoredMessage]) -> String {
    let mut out = String::new();
    if let Some(prev) = existing {
        out.push_str("Earlier summary:\n");
        out.push_str(&context::truncate_chars(prev, 1500));
        out.push_str("\n\n");
    }
    out.push_str("Compacted conversation excerpt:\n");
    let mut lines: Vec<String> = Vec::new();
    for m in compacted.iter().rev().take(30).collect::<Vec<_>>().into_iter().rev() {
        let body = match m.role.as_str() {
            "user" => strip_runtime_context(&m.content),
            "assistant" => {
                let mut text = m.content.clone();
                if let Some(calls) = m.tool_calls_json.as_deref().and_then(parse_tool_calls) {
                    for c in calls {
                        text.push_str(&format!(" [tool {}]", c.name));
                    }
                }
                text
            }
            "tool" => format!(
                "tool result [{}]: {}",
                m.name.clone().unwrap_or_default(),
                m.content
            ),
            _ => m.content.clone(),
        };
        let flat = body.split_whitespace().collect::<Vec<_>>().join(" ");
        let line = format!("- {}: {}", m.role, flat);
        lines.push(context::truncate_chars(&line, 280));
    }
    out.push_str(&lines.join("\n"));
    context::truncate_chars(&out, MAX_SUMMARY_CHARS)
}

/// Last-resort in-memory shrinking when a single turn still exceeds the context
/// budget after compaction (e.g. very large tool outputs or a very low limit).
fn shrink_messages(messages: &mut [ChatMessage], tools: &[ToolDef], max_tokens: u64) {
    let mut cap = 6000usize;
    for _ in 0..8 {
        if context::estimate_messages_tokens(messages, tools) <= max_tokens {
            return;
        }
        for msg in messages.iter_mut() {
            match msg {
                ChatMessage::Tool { content, .. } => {
                    if content.chars().count() > cap {
                        *content = context::truncate_chars(content, cap);
                    }
                }
                ChatMessage::Assistant { content, .. } => {
                    if content.chars().count() > cap {
                        *content = context::truncate_chars(content, cap);
                    }
                }
                ChatMessage::User(content) => {
                    let limit = cap.max(4000);
                    if content.chars().count() > limit {
                        *content = context::truncate_chars(content, limit);
                    }
                }
                ChatMessage::System(_) => {}
            }
        }
        if cap <= 750 {
            break;
        }
        cap /= 2;
    }
}

// ---------------------------------------------------------------------------
// Main entry point
// ---------------------------------------------------------------------------

struct LoadedState {
    cfg: AiConfig,
    api_key: String,
    github_token: Option<String>,
    projects: Vec<ProjectBrief>,
    default_project: Option<String>,
    history: Vec<StoredMessage>,
    summary: Option<String>,
    user_created_at: String,
}

/// Finishes a stopped request: records a short assistant marker, returns any
/// proposals created so far and the current budget so the UI can settle.
async fn cancelled_response(
    db: &Arc<DbManager>,
    cfg: &AiConfig,
    username: &str,
    chat_id: &str,
    started_at: &str,
    turn_usage: &Usage,
) -> Result<Value, AgentError> {
    let content = "Generation stopped by user.";
    let created_at = super::tools::now_iso();
    let msg_id = insert_message(
        db,
        NewMessage {
            chat_id,
            role: "assistant",
            content,
            tool_calls_json: None,
            tool_call_id: None,
            name: None,
            tokens_in: 0,
            tokens_out: 0,
            cached_tokens: 0,
        },
        Some(created_at.clone()),
    )
    .await?;

    let db_d = Arc::clone(db);
    let username_d = username.to_string();
    let chat_id_d = chat_id.to_string();
    let since = started_at.to_string();
    let proposals_list = tokio::task::spawn_blocking(move || -> Result<Vec<Value>, String> {
        let conn = db_d
            .get_system_conn()
            .map_err(|e| format!("database error: {}", e))?;
        proposals::list_proposals_since(&conn, &username_d, &chat_id_d, &since)
    })
    .await
    .map_err(|e| AgentError::Internal(format!("database task failed: {}", e)))?
    .map_err(AgentError::Internal)?;

    let budget = current_budget(db, cfg).await;
    Ok(json!({
        "cancelled": true,
        "message": {
            "id": msg_id,
            "role": "assistant",
            "content": content,
            "created_at": created_at,
        },
        "proposals": proposals_list,
        "usage": {
            "prompt_tokens": turn_usage.prompt_tokens,
            "completion_tokens": turn_usage.completion_tokens,
            "cached_tokens": turn_usage.cached_tokens,
            "cache_creation_tokens": turn_usage.cache_creation_tokens,
            "total_tokens": turn_usage.total_tokens(),
        },
        "budget": budget,
    }))
}

pub async fn send_message(db: Arc<DbManager>, req: SendRequest) -> Result<Value, AgentError> {
    let content = req.content.trim().to_string();
    if content.is_empty() {
        return Err(AgentError::BadRequest("message content is empty".to_string()));
    }
    if content.chars().count() > MAX_INPUT_CHARS {
        return Err(AgentError::BadRequest(format!(
            "message is too long ({} characters); maximum is {}",
            content.chars().count(),
            MAX_INPUT_CHARS
        )));
    }

    let lock = chat_lock(&req.chat_id);
    let _guard = lock.lock().await;
    let (generation, mut cancel_rx) = GenerationGuard::register(&req.chat_id);

    // --- Phase A: validate, persist user message, load history -------------
    let db_a = Arc::clone(&db);
    let username = req.username.clone();
    let chat_id = req.chat_id.clone();
    let is_admin = req.is_admin;
    let content_for_db = content.clone();
    let req_project = req.project_id.clone().filter(|s| !s.trim().is_empty());
    let page = req.page.clone();
    let issue_id = req.issue_id.clone();

    let loaded = tokio::task::spawn_blocking(move || -> Result<LoadedState, AgentError> {
        let conn = db_a
            .get_system_conn()
            .map_err(|e| AgentError::Internal(format!("database error: {}", e)))?;
        let chat_row: Option<(String, Option<String>, Option<String>)> = conn
            .query_row(
                "SELECT title, project_id, summary FROM ai_chats WHERE id = ?1 AND username = ?2",
                params![chat_id, username],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| AgentError::Internal(format!("failed to load chat: {}", e)))?;
        let Some((title, chat_project_id, summary)) = chat_row else {
            return Err(AgentError::NotFound("chat not found".to_string()));
        };

        let (cfg, api_key_opt, github_token) = config::load_runtime(&conn, &db_a.base_path);
        if !cfg.enabled {
            return Err(AgentError::BadRequest(
                "AI assistant is disabled. An administrator can enable it in AI Settings (/ai-settings)."
                    .to_string(),
            ));
        }
        let api_key = api_key_opt.ok_or_else(|| {
            AgentError::BadRequest(
                "AI API key is not configured. An administrator can set it in AI Settings (/ai-settings)."
                    .to_string(),
            )
        })?;
        if cfg.model.trim().is_empty() {
            return Err(AgentError::BadRequest(
                "AI model is not configured. An administrator can set it in AI Settings (/ai-settings)."
                    .to_string(),
            ));
        }

        let projects = tools::load_accessible_projects(&conn, &username, is_admin)
            .map_err(AgentError::Internal)?;
        if let Some(pid) = &req_project {
            if !projects.iter().any(|p| &p.id == pid) {
                return Err(AgentError::Forbidden(format!(
                    "project '{}' is not accessible to this user",
                    pid
                )));
            }
        }
        let default_project = req_project
            .clone()
            .or_else(|| chat_project_id.clone())
            .or_else(|| {
                if projects.len() == 1 {
                    Some(projects[0].id.clone())
                } else {
                    None
                }
            });

        let limit = cfg.monthly_token_limit;
        let used = month_total_tokens(&conn);
        if limit > 0 && used >= limit {
            return Err(AgentError::TooManyRequests(format!(
                "Monthly token limit reached: {} of {} tokens used. Increase monthly_token_limit in AI Settings or wait for the next month.",
                used, limit
            )));
        }

        let issue_context = issue_id.map(|id| {
            format!(
                "issue_id={} project_id={}",
                id,
                default_project.clone().unwrap_or_default()
            )
        });
        let budget_line = if limit > 0 {
            Some(format!(
                "{} of {} tokens used this month ({} remaining)",
                used,
                limit,
                limit.saturating_sub(used)
            ))
        } else {
            Some(format!("{} tokens used this month (no monthly limit)", used))
        };
        let vc = context::VolatileContext {
            now_utc: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            username: username.clone(),
            is_admin,
            projects: projects.clone(),
            active_project: default_project.clone(),
            page,
            issue_context,
            budget_line,
        };
        let augmented = format!("{}\n\n{}", vc.render(), content_for_db);
        let user_created_at = super::tools::now_iso();
        let user_msg_id = uuid::Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO ai_messages (id, chat_id, role, content, created_at) VALUES (?1, ?2, 'user', ?3, ?4)",
            params![user_msg_id, chat_id, augmented, user_created_at],
        )
        .map_err(|e| AgentError::Internal(format!("failed to save message: {}", e)))?;

        let title_is_default = title.trim().is_empty() || title.trim() == "New chat";
        if title_is_default {
            let first_line = content_for_db.lines().next().unwrap_or("").trim();
            let mut new_title: String = first_line.chars().take(60).collect();
            if new_title.trim().is_empty() {
                new_title = "New chat".to_string();
            }
            conn.execute(
                "UPDATE ai_chats SET title = ?1, updated_at = ?2 WHERE id = ?3",
                params![new_title, user_created_at, chat_id],
            )
            .map_err(|e| AgentError::Internal(format!("failed to update chat: {}", e)))?;
        } else {
            conn.execute(
                "UPDATE ai_chats SET updated_at = ?1 WHERE id = ?2",
                params![user_created_at, chat_id],
            )
            .map_err(|e| AgentError::Internal(format!("failed to update chat: {}", e)))?;
        }
        if let Some(pid) = &default_project {
            if chat_project_id.is_none() {
                let _ = conn.execute(
                    "UPDATE ai_chats SET project_id = ?1 WHERE id = ?2 AND project_id IS NULL",
                    params![pid, chat_id],
                );
            }
        }

        let cutoff = normalize_cutoff(context::history_cutoff(cfg.history_ttl_hours));
        let history = load_chat_history(&conn, &chat_id, cutoff.as_deref())
            .map_err(AgentError::Internal)?;

        Ok(LoadedState {
            cfg,
            api_key,
            github_token,
            projects,
            default_project,
            history,
            summary,
            user_created_at,
        })
    })
    .await
    .map_err(|e| AgentError::Internal(format!("database task failed: {}", e)))??;

    let LoadedState {
        cfg,
        api_key,
        github_token,
        projects,
        default_project,
        mut history,
        mut summary,
        user_created_at,
    } = loaded;

    let mut turn_usage = Usage::default();
    if generation.is_cancelled() {
        return cancelled_response(
            &db,
            &cfg,
            &req.username,
            &req.chat_id,
            &user_created_at,
            &turn_usage,
        )
        .await;
    }

    // --- Phase B: build provider context, compact if necessary -------------
    let tools = tools::tool_defs();
    let system_text = context::system_prompt(&cfg);
    let threshold = (cfg.context_token_limit as u64) * (cfg.compact_threshold_percent as u64) / 100;
    let mut messages = build_provider_messages(&system_text, summary.as_deref(), &history);
    let should_compact = context::estimate_messages_tokens(&messages, &tools) > threshold
        || history.len() > cfg.max_history_messages as usize;
    if should_compact {
        let compacted = tokio::select! {
            biased;
            _ = wait_for_cancel(&mut cancel_rx) => {
                return cancelled_response(
                    &db,
                    &cfg,
                    &req.username,
                    &req.chat_id,
                    &user_created_at,
                    &turn_usage,
                )
                .await;
            }
            res = compact_history(
                &db,
                &cfg,
                &api_key,
                &req.username,
                &req.chat_id,
                &mut summary,
                &mut history,
            ) => res?,
        };
        if compacted {
            messages = build_provider_messages(&system_text, summary.as_deref(), &history);
        }
    }
    let max_ctx = cfg.context_token_limit as u64;
    if context::estimate_messages_tokens(&messages, &tools) > max_ctx {
        shrink_messages(&mut messages, &tools, max_ctx);
    }

    let tool_ctx = ToolContext {
        db: Arc::clone(&db),
        username: req.username.clone(),
        is_admin,
        projects,
        cfg: cfg.clone(),
        github_token,
        chat_id: req.chat_id.clone(),
        default_project,
    };

    // --- Phase C: provider tool loop ---------------------------------------
    let mut final_message: Option<Value> = None;
    let max_rounds = cfg.max_tool_rounds as u32;
    let chat_id = req.chat_id.clone();
    let username = req.username.clone();

    for round in 0..=max_rounds {
        if generation.is_cancelled() {
            return cancelled_response(
                &db,
                &cfg,
                &username,
                &chat_id,
                &user_created_at,
                &turn_usage,
            )
            .await;
        }
        check_budget(&db, &cfg).await?;
        let allow_tools = round < max_rounds;
        let round_tools: Vec<ToolDef> = if allow_tools { tools.clone() } else { Vec::new() };
        if !allow_tools {
            // Ephemeral hint (never persisted) so the last call produces a text summary
            // instead of imitating tool-call markup.
            messages.push(ChatMessage::User(
                "[System note: the tool-call budget for this turn is exhausted. Do not call any tools and do not write tool-call markup such as XML tags or JSON objects for tools. Reply to the user in plain text: summarize what you checked, list any proposals already created (they wait for Accept in the UI), and state what remains to be done.]".to_string(),
            ));
        }
        let result = tokio::select! {
            biased;
            _ = wait_for_cancel(&mut cancel_rx) => {
                return cancelled_response(
                    &db,
                    &cfg,
                    &username,
                    &chat_id,
                    &user_created_at,
                    &turn_usage,
                )
                .await;
            }
            res = provider::complete(
                &cfg,
                &api_key,
                &username,
                &chat_id,
                &messages,
                &round_tools,
                None,
            ) => res,
        };
        match result {
            Ok(resp) => {
                turn_usage.add(&resp.usage);
                record_usage_async(
                    &db,
                    username.clone(),
                    Some(chat_id.clone()),
                    cfg.clone(),
                    resp.usage.clone(),
                    "chat",
                    true,
                    None,
                )
                .await;

                if !resp.tool_calls.is_empty() && allow_tools {
                    let calls_json = tool_calls_to_json(&resp.tool_calls);
                    insert_message(
                        &db,
                        NewMessage {
                            chat_id: &chat_id,
                            role: "assistant",
                            content: &resp.content,
                            tool_calls_json: Some(&calls_json),
                            tool_call_id: None,
                            name: None,
                            tokens_in: resp.usage.prompt_tokens,
                            tokens_out: resp.usage.completion_tokens,
                            cached_tokens: resp.usage.cached_tokens,
                        },
                        None,
                    )
                    .await?;
                    messages.push(ChatMessage::Assistant {
                        content: resp.content.clone(),
                        tool_calls: resp.tool_calls.clone(),
                    });
                    for (idx, call) in resp.tool_calls.iter().enumerate() {
                        if generation.is_cancelled() {
                            // Keep the stored tool-call round structurally valid for
                            // the next request by answering the remaining calls.
                            for remaining in &resp.tool_calls[idx..] {
                                let stub = tools::tool_result_string(&json!({
                                    "cancelled": true,
                                    "error": "generation stopped by user"
                                }));
                                insert_message(
                                    &db,
                                    NewMessage {
                                        chat_id: &chat_id,
                                        role: "tool",
                                        content: &stub,
                                        tool_calls_json: None,
                                        tool_call_id: Some(&remaining.id),
                                        name: Some(&remaining.name),
                                        tokens_in: 0,
                                        tokens_out: 0,
                                        cached_tokens: 0,
                                    },
                                    None,
                                )
                                .await?;
                            }
                            return cancelled_response(
                                &db,
                                &cfg,
                                &username,
                                &chat_id,
                                &user_created_at,
                                &turn_usage,
                            )
                            .await;
                        }
                        let tool_value = tools::execute(&tool_ctx, call).await;
                        let tool_text = tools::tool_result_string(&tool_value);
                        insert_message(
                            &db,
                            NewMessage {
                                chat_id: &chat_id,
                                role: "tool",
                                content: &tool_text,
                                tool_calls_json: None,
                                tool_call_id: Some(&call.id),
                                name: Some(&call.name),
                                tokens_in: 0,
                                tokens_out: 0,
                                cached_tokens: 0,
                            },
                            None,
                        )
                        .await?;
                        messages.push(ChatMessage::Tool {
                            tool_call_id: call.id.clone(),
                            name: call.name.clone(),
                            content: tool_text,
                        });
                    }
                    continue;
                }

                let final_content = if resp.content.trim().is_empty() {
                    if !resp.tool_calls.is_empty() {
                        "Tool call limit reached. Please ask again or increase max_tool_rounds in AI Settings."
                            .to_string()
                    } else {
                        "(empty response)".to_string()
                    }
                } else {
                    resp.content.clone()
                };
                let created_at = super::tools::now_iso();
                let msg_id = insert_message(
                    &db,
                    NewMessage {
                        chat_id: &chat_id,
                        role: "assistant",
                        content: &final_content,
                        tool_calls_json: None,
                        tool_call_id: None,
                        name: None,
                        tokens_in: resp.usage.prompt_tokens,
                        tokens_out: resp.usage.completion_tokens,
                        cached_tokens: resp.usage.cached_tokens,
                    },
                    Some(created_at.clone()),
                )
                .await?;
                final_message = Some(json!({
                    "id": msg_id,
                    "role": "assistant",
                    "content": final_content,
                    "created_at": created_at,
                }));
                break;
            }
            Err(err) => {
                let sanitized = provider::sanitize_secret(&err, &api_key);
                record_usage_async(
                    &db,
                    username.clone(),
                    Some(chat_id.clone()),
                    cfg.clone(),
                    Usage::default(),
                    "chat",
                    false,
                    Some(sanitized.clone()),
                )
                .await;
                return Err(AgentError::Provider(sanitized));
            }
        }
    }

    // --- Phase D: collect proposals + budget --------------------------------
    let db_d = Arc::clone(&db);
    let username_d = username.clone();
    let chat_id_d = chat_id.clone();
    let since = user_created_at.clone();
    let proposals_list = tokio::task::spawn_blocking(move || -> Result<Vec<Value>, String> {
        let conn = db_d.get_system_conn().map_err(|e| format!("database error: {}", e))?;
        proposals::list_proposals_since(&conn, &username_d, &chat_id_d, &since)
    })
    .await
    .map_err(|e| AgentError::Internal(format!("database task failed: {}", e)))?
    .map_err(AgentError::Internal)?;

    let budget = current_budget(&db, &cfg).await;
    let message = final_message.unwrap_or_else(|| {
        json!({"id": "", "role": "assistant", "content": "(empty response)", "created_at": super::tools::now_iso()})
    });
    Ok(json!({
        "message": message,
        "proposals": proposals_list,
        "usage": {
            "prompt_tokens": turn_usage.prompt_tokens,
            "completion_tokens": turn_usage.completion_tokens,
            "cached_tokens": turn_usage.cached_tokens,
            "cache_creation_tokens": turn_usage.cache_creation_tokens,
            "total_tokens": turn_usage.total_tokens(),
        },
        "budget": budget,
    }))
}

/// Clears a chat's messages and summary (chat row/title kept).
pub fn clear_chat(conn: &Connection, username: &str, chat_id: &str) -> Result<bool, String> {
    let exists: bool = conn
        .query_row(
            "SELECT 1 FROM ai_chats WHERE id = ?1 AND username = ?2",
            params![chat_id, username],
            |_| Ok(true),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .unwrap_or(false);
    if !exists {
        return Ok(false);
    }
    conn.execute("DELETE FROM ai_messages WHERE chat_id = ?1", params![chat_id])
        .map_err(|e| e.to_string())?;
    let now = super::tools::now_iso();
    conn.execute(
        "UPDATE ai_chats SET summary = NULL, updated_at = ?1 WHERE id = ?2",
        params![now, chat_id],
    )
    .map_err(|e| e.to_string())?;
    // Pending dashboard proposals belong to the cleared conversation; expire
    // them so they cannot be accepted later out of context. Accepted/reverted
    // proposals stay as change history.
    conn.execute(
        "UPDATE ai_proposals SET status = 'rejected', rejected_at = ?1 WHERE chat_id = ?2 AND status = 'pending'",
        params![now, chat_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(true)
}

/// Deletes a chat plus its messages; proposals are kept (history of changes).
pub fn delete_chat(conn: &Connection, username: &str, chat_id: &str) -> Result<bool, String> {
    let deleted = conn
        .execute(
            "DELETE FROM ai_chats WHERE id = ?1 AND username = ?2",
            params![chat_id, username],
        )
        .map_err(|e| e.to_string())?;
    if deleted > 0 {
        conn.execute("DELETE FROM ai_messages WHERE chat_id = ?1", params![chat_id])
            .map_err(|e| e.to_string())?;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// Chat list for a user with message counts and last message preview.
pub fn list_chats(conn: &Connection, username: &str, ttl_hours: u32) -> Result<Vec<Value>, String> {
    let cutoff = normalize_cutoff(context::history_cutoff(ttl_hours));
    let mut stmt = conn
        .prepare(
            "SELECT c.id, c.title, c.project_id, c.created_at, c.updated_at,
                    (SELECT COUNT(*) FROM ai_messages m WHERE m.chat_id = c.id AND m.is_summary = 0 AND (?2 IS NULL OR m.created_at >= ?2)) AS msg_count,
                    (SELECT m2.content FROM ai_messages m2 WHERE m2.chat_id = c.id AND m2.role IN ('user','assistant') AND (?2 IS NULL OR m2.created_at >= ?2) ORDER BY m2.rowid DESC LIMIT 1) AS last_content
             FROM ai_chats c
             WHERE c.username = ?1
             ORDER BY c.updated_at DESC, c.rowid DESC
             LIMIT 100",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![username, cutoff], |row| {
            let last: Option<String> = row.get(6)?;
            let preview = last
                .map(|s| strip_runtime_context(&s))
                .map(|s| context::truncate_chars(s.trim(), 160));
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "title": row.get::<_, String>(1)?,
                "project_id": row.get::<_, Option<String>>(2)?,
                "created_at": row.get::<_, String>(3)?,
                "updated_at": row.get::<_, String>(4)?,
                "message_count": row.get::<_, i64>(5)?,
                "last_preview": preview,
            }))
        })
        .map_err(|e| e.to_string())?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// Messages of a chat within the history TTL, with runtime context stripped.
pub fn chat_messages_json(
    conn: &Connection,
    chat_id: &str,
    ttl_hours: u32,
) -> Result<Vec<Value>, String> {
    let cutoff = normalize_cutoff(context::history_cutoff(ttl_hours));
    let mut stmt = conn
        .prepare(
            "SELECT id, role, content, tool_calls_json, tool_call_id, name, tokens_in, tokens_out, cached_tokens, created_at
             FROM ai_messages
             WHERE chat_id = ?1 AND is_compacted = 0 AND is_summary = 0 AND (?2 IS NULL OR created_at >= ?2)
             ORDER BY rowid ASC
             LIMIT 1000",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![chat_id, cutoff], |row| {
            let role: String = row.get(1)?;
            let content: String = row.get(2)?;
            let tool_calls_json: Option<String> = row.get(3)?;
            let display_content = if role == "user" {
                strip_runtime_context(&content)
            } else {
                content
            };
            let tool_calls: Option<Value> = tool_calls_json
                .as_deref()
                .and_then(|s| serde_json::from_str::<Value>(s).ok());
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "role": role,
                "content": display_content,
                "tool_calls": tool_calls,
                "tool_call_id": row.get::<_, Option<String>>(4)?,
                "name": row.get::<_, Option<String>>(5)?,
                "tokens_in": row.get::<_, i64>(6)?,
                "tokens_out": row.get::<_, i64>(7)?,
                "cached_tokens": row.get::<_, i64>(8)?,
                "created_at": row.get::<_, String>(9)?,
            }))
        })
        .map_err(|e| e.to_string())?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// Ensures a chat belongs to the user and returns its (to prove existence).
pub fn chat_exists(conn: &Connection, username: &str, chat_id: &str) -> Result<bool, String> {
    let found = conn
        .query_row(
            "SELECT 1 FROM ai_chats WHERE id = ?1 AND username = ?2",
            params![chat_id, username],
            |_| Ok(true),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .unwrap_or(false);
    Ok(found)
}

/// Creates a chat for the user; validates optional project access via the caller.
pub fn create_chat(
    conn: &Connection,
    username: &str,
    title: Option<&str>,
    project_id: Option<&str>,
) -> Result<Value, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let now = super::tools::now_iso();
    let title = title
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(80).collect::<String>())
        .unwrap_or_else(|| "New chat".to_string());
    conn.execute(
        "INSERT INTO ai_chats (id, username, title, project_id, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, username, title, project_id, now, now],
    )
    .map_err(|e| format!("failed to create chat: {}", e))?;
    Ok(json!({
        "id": id,
        "title": title,
        "project_id": project_id,
        "created_at": now,
        "updated_at": now,
        "message_count": 0,
    }))
}

pub fn pending_proposals_for_chat(
    conn: &Connection,
    username: &str,
    chat_id: &str,
) -> Result<Vec<Value>, String> {
    proposals::list_proposals(conn, username, Some("pending"), Some(chat_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored(role: &str, content: &str, calls: Option<&str>) -> StoredMessage {
        StoredMessage {
            id: "m".to_string(),
            role: role.to_string(),
            content: content.to_string(),
            tool_calls_json: calls.map(str::to_string),
            tool_call_id: None,
            name: if role == "tool" { Some("run_metric".to_string()) } else { None },
            created_at: "2026-01-01T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn heuristic_summary_strips_context_and_mentions_tools() {
        let compacted = vec![
            stored(
                "user",
                "<runtime_context>volatile-secret</runtime_context>\n\nCheck issue 42",
                None,
            ),
            stored(
                "assistant",
                "Looking it up",
                Some("[{\"id\":\"c1\",\"name\":\"get_issue\",\"arguments\":{}}]"),
            ),
            stored("tool", "{\"title\":\"Crash\"}", None),
        ];
        let summary = heuristic_summary(Some("earlier"), &compacted);
        assert!(summary.contains("Earlier summary"));
        assert!(summary.contains("Check issue 42"));
        assert!(summary.contains("[tool get_issue]"));
        assert!(summary.contains("tool result [run_metric]"));
        assert!(!summary.contains("volatile-secret"));
        assert!(summary.chars().count() <= MAX_SUMMARY_CHARS);
    }
}
