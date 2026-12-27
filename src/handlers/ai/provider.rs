//! Provider client for OpenAI-compatible and Anthropic-compatible APIs.
//!
//! Implements the wire requirements of Command Code and OpenCode Go/Console
//! (session headers, API formats) plus generic OpenAI-compatible endpoints.
//! Prompt caching works because the system prefix and tool definitions are
//! serialized byte-identically on every turn; usage reports cached tokens.

use super::config::{
    AiConfig, PROVIDER_COMMANDCODE, PROVIDER_OPENCODE_CONSOLE, PROVIDER_OPENCODE_GO,
    PROVIDER_OPENAI_COMPATIBLE,
};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApiFormat {
    Chat,
    Messages,
}

impl ApiFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            ApiFormat::Chat => "chat",
            ApiFormat::Messages => "messages",
        }
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Clone, Debug)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Clone, Debug)]
pub enum ChatMessage {
    System(String),
    User(String),
    Assistant { content: String, tool_calls: Vec<ToolCall> },
    Tool { tool_call_id: String, name: String, content: String },
}

#[derive(Clone, Debug, Default)]
pub struct Usage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub cached_tokens: u64,
    pub cache_creation_tokens: u64,
}

impl Usage {
    pub fn total_tokens(&self) -> u64 {
        self.prompt_tokens.saturating_add(self.completion_tokens)
    }
    pub fn add(&mut self, other: &Usage) {
        self.prompt_tokens = self.prompt_tokens.saturating_add(other.prompt_tokens);
        self.completion_tokens = self.completion_tokens.saturating_add(other.completion_tokens);
        self.cached_tokens = self.cached_tokens.saturating_add(other.cached_tokens);
        self.cache_creation_tokens = self.cache_creation_tokens.saturating_add(other.cache_creation_tokens);
    }
}

#[derive(Clone, Debug)]
pub struct ProviderResponse {
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
    pub finish_reason: String,
    pub usage: Usage,
}

pub fn resolve_format(cfg: &AiConfig) -> ApiFormat {
    match cfg.api_format.as_str() {
        "chat" => ApiFormat::Chat,
        "messages" => ApiFormat::Messages,
        _ => match cfg.provider.as_str() {
            PROVIDER_OPENCODE_GO | PROVIDER_OPENAI_COMPATIBLE => ApiFormat::Chat,
            PROVIDER_COMMANDCODE | PROVIDER_OPENCODE_CONSOLE => {
                let m = cfg.model.to_lowercase();
                if ["claude", "anthropic", "glm", "kimi", "deepseek"].iter().any(|k| m.contains(k)) {
                    ApiFormat::Messages
                } else {
                    ApiFormat::Chat
                }
            }
            _ => ApiFormat::Chat,
        },
    }
}

pub fn effective_base_url(cfg: &AiConfig) -> String {
    let base = cfg.base_url.trim();
    if !base.is_empty() {
        return base.trim_end_matches('/').to_string();
    }
    super::config::provider_default_base_url(&cfg.provider)
        .unwrap_or("")
        .trim_end_matches('/')
        .to_string()
}

pub fn completion_endpoint(cfg: &AiConfig, format: &ApiFormat) -> String {
    let base = effective_base_url(cfg);
    match cfg.provider.as_str() {
        PROVIDER_OPENCODE_CONSOLE => {
            if *format == ApiFormat::Messages {
                format!("{}/anthropic/v1/messages", base)
            } else {
                format!("{}/openai/v1/chat/completions", base)
            }
        }
        PROVIDER_OPENCODE_GO => format!("{}/chat/completions", base),
        PROVIDER_COMMANDCODE => {
            if *format == ApiFormat::Messages {
                format!("{}/messages", base)
            } else {
                format!("{}/chat/completions", base)
            }
        }
        _ => {
            if *format == ApiFormat::Messages {
                format!("{}/messages", base)
            } else {
                format!("{}/chat/completions", base)
            }
        }
    }
}

pub fn models_endpoint(cfg: &AiConfig) -> String {
    let base = effective_base_url(cfg);
    if cfg.provider == PROVIDER_OPENCODE_CONSOLE {
        format!("{}/v1/models", base)
    } else {
        format!("{}/models", base)
    }
}

/// Stable printable session id per user + conversation (chat).
pub fn session_id(username: &str, conversation_key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"fortenlog-ai:");
    hasher.update(username.as_bytes());
    hasher.update(b":");
    hasher.update(conversation_key.as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().take(16).map(|b| format!("{:02x}", b)).collect();
    format!("fla-{}", hex)
}

pub fn sanitize_secret(message: &str, secret: &str) -> String {
    let mut out = message.to_string();
    if !secret.is_empty() {
        out = out.replace(secret, "***");
    }
    if out.chars().count() > 500 {
        out = out.chars().take(500).collect::<String>() + "…";
    }
    out
}

fn extract_error(data: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(data) {
        if let Some(err) = value.get("error") {
            if let Some(s) = err.as_str() {
                if !s.is_empty() {
                    return s.to_string();
                }
            }
            if let Some(obj) = err.as_object() {
                if let Some(m) = obj.get("message").and_then(|v| v.as_str()) {
                    if !m.is_empty() {
                        return m.to_string();
                    }
                }
                if let Some(t) = obj.get("type").and_then(|v| v.as_str()) {
                    if !t.is_empty() {
                        return t.to_string();
                    }
                }
            }
        }
        for key in ["message", "detail"] {
            if let Some(s) = value.get(key).and_then(|v| v.as_str()) {
                if !s.is_empty() {
                    return s.to_string();
                }
            }
        }
    }
    let trimmed = data.trim();
    if trimmed.is_empty() {
        "empty error response".to_string()
    } else {
        trimmed.chars().take(300).collect()
    }
}

fn apply_headers(
    builder: reqwest::RequestBuilder,
    cfg: &AiConfig,
    api_key: &str,
    session: &str,
    format: &ApiFormat,
    with_body: bool,
) -> reqwest::RequestBuilder {
    let mut builder = builder
        .header("Accept", "application/json")
        .header("User-Agent", cfg.user_agent.trim());
    if with_body {
        builder = builder.header("Content-Type", "application/json");
    }
    if !api_key.is_empty() {
        builder = builder.header("Authorization", format!("Bearer {}", api_key));
    }
    match cfg.provider.as_str() {
        PROVIDER_COMMANDCODE => {
            builder = builder.header("CommandCode-Session-Id", session);
            if cfg.zdr {
                builder = builder.header("x-cmd-zdr", "1");
            }
            if *format == ApiFormat::Messages {
                builder = builder.header("anthropic-version", "2023-06-01");
            }
        }
        PROVIDER_OPENCODE_GO => {
            builder = builder.header("x-opencode-session", session);
        }
        PROVIDER_OPENCODE_CONSOLE => {
            builder = builder.header("x-opencode-session", session);
            if *format == ApiFormat::Messages {
                builder = builder.header("anthropic-version", "2023-06-01");
            }
        }
        _ => {
            // Some Anthropic-compatible gateways (including Synthetic's
            // /anthropic/v1 endpoint) expect x-api-key.
            if *format == ApiFormat::Messages && !api_key.is_empty() {
                builder = builder.header("x-api-key", api_key);
                builder = builder.header("anthropic-version", "2023-06-01");
            }
        }
    }
    builder
}

// ---------------------------------------------------------------------------
// Request serialization (pure)
// ---------------------------------------------------------------------------

fn tool_input_object(args: &Value) -> Value {
    match args {
        Value::Object(_) => args.clone(),
        other => json!({ "_raw": other }),
    }
}

pub fn build_openai_body(
    model: &str,
    max_tokens: u32,
    messages: &[ChatMessage],
    tools: &[ToolDef],
) -> Value {
    let mut msgs = Vec::new();
    for msg in messages {
        match msg {
            ChatMessage::System(text) => msgs.push(json!({"role": "system", "content": text})),
            ChatMessage::User(text) => msgs.push(json!({"role": "user", "content": text})),
            ChatMessage::Assistant { content, tool_calls } => {
                if tool_calls.is_empty() {
                    msgs.push(json!({"role": "assistant", "content": content}));
                } else {
                    let calls: Vec<Value> = tool_calls
                        .iter()
                        .map(|c| {
                            json!({
                                "id": c.id,
                                "type": "function",
                                "function": {
                                    "name": c.name,
                                    "arguments": serde_json::to_string(&c.arguments).unwrap_or_else(|_| "{}".to_string())
                                }
                            })
                        })
                        .collect();
                    let content_value = if content.is_empty() { Value::Null } else { json!(content) };
                    msgs.push(json!({"role": "assistant", "content": content_value, "tool_calls": calls}));
                }
            }
            ChatMessage::Tool { tool_call_id, name, content } => {
                msgs.push(json!({
                    "role": "tool",
                    "tool_call_id": tool_call_id,
                    "name": name,
                    "content": content
                }));
            }
        }
    }
    let mut body = Map::new();
    body.insert("model".to_string(), json!(model));
    body.insert("max_tokens".to_string(), json!(max_tokens));
    body.insert("stream".to_string(), json!(false));
    body.insert("messages".to_string(), Value::Array(msgs));
    if !tools.is_empty() {
        let defs: Vec<Value> = tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters
                    }
                })
            })
            .collect();
        body.insert("tools".to_string(), Value::Array(defs));
    }
    Value::Object(body)
}

pub fn build_anthropic_body(
    model: &str,
    max_tokens: u32,
    messages: &[ChatMessage],
    tools: &[ToolDef],
) -> Value {
    let mut system_parts: Vec<String> = Vec::new();
    let mut converted: Vec<(String, Vec<Value>)> = Vec::new();
    let push_blocks = |role: &str, blocks: Vec<Value>, converted: &mut Vec<(String, Vec<Value>)>| {
        if blocks.is_empty() {
            return;
        }
        if let Some(last) = converted.last_mut() {
            if last.0 == role {
                last.1.extend(blocks);
                return;
            }
        }
        converted.push((role.to_string(), blocks));
    };
    for msg in messages {
        match msg {
            ChatMessage::System(text) => {
                if !text.trim().is_empty() {
                    system_parts.push(text.clone());
                }
            }
            ChatMessage::User(text) => {
                push_blocks("user", vec![json!({"type": "text", "text": text})], &mut converted);
            }
            ChatMessage::Assistant { content, tool_calls } => {
                let mut blocks = Vec::new();
                if !content.trim().is_empty() {
                    blocks.push(json!({"type": "text", "text": content}));
                }
                for call in tool_calls {
                    blocks.push(json!({
                        "type": "tool_use",
                        "id": call.id,
                        "name": call.name,
                        "input": tool_input_object(&call.arguments)
                    }));
                }
                if blocks.is_empty() {
                    blocks.push(json!({"type": "text", "text": " "}));
                }
                push_blocks("assistant", blocks, &mut converted);
            }
            ChatMessage::Tool { tool_call_id, content, .. } => {
                push_blocks(
                    "user",
                    vec![json!({
                        "type": "tool_result",
                        "tool_use_id": tool_call_id,
                        "content": content
                    })],
                    &mut converted,
                );
            }
        }
    }
    // Anthropic requires the first message to be from the user.
    if let Some((role, _)) = converted.first() {
        if role == "assistant" {
            converted.insert(0, ("user".to_string(), vec![json!({"type": "text", "text": "(continued)"})]));
        }
    }
    let mut messages_json: Vec<Value> = converted
        .into_iter()
        .map(|(role, blocks)| json!({"role": role, "content": blocks}))
        .collect();
    // Explicit Anthropic cache breakpoints: the stable system prompt is cached
    // once, and the growing conversation prefix is cached up to the last block
    // (providers that cache automatically simply ignore the markers).
    if let Some(last_msg) = messages_json.last_mut() {
        if let Some(blocks) = last_msg.get_mut("content").and_then(|v| v.as_array_mut()) {
            if let Some(block) = blocks.last_mut().and_then(|b| b.as_object_mut()) {
                block.insert("cache_control".to_string(), json!({"type": "ephemeral"}));
            }
        }
    }
    let mut body = Map::new();
    body.insert("model".to_string(), json!(model));
    body.insert("max_tokens".to_string(), json!(max_tokens));
    if !system_parts.is_empty() {
        let mut system_blocks: Vec<Value> = system_parts
            .iter()
            .map(|text| json!({"type": "text", "text": text}))
            .collect();
        if let Some(last) = system_blocks.last_mut().and_then(|b| b.as_object_mut()) {
            last.insert("cache_control".to_string(), json!({"type": "ephemeral"}));
        }
        body.insert("system".to_string(), Value::Array(system_blocks));
    }
    body.insert("messages".to_string(), Value::Array(messages_json));
    if !tools.is_empty() {
        let defs: Vec<Value> = tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": t.parameters
                })
            })
            .collect();
        body.insert("tools".to_string(), Value::Array(defs));
    }
    Value::Object(body)
}

// ---------------------------------------------------------------------------
// Response parsing (pure)
// ---------------------------------------------------------------------------

fn parse_openai_content(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Array(parts) => {
            let mut out = String::new();
            for p in parts {
                if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
                    out.push_str(t);
                }
            }
            out
        }
        Value::Object(_) => value
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        _ => String::new(),
    }
}

pub fn parse_openai_response(data: &Value) -> Result<ProviderResponse, String> {
    if let Some(err) = data.get("error") {
        if !err.is_null() {
            return Err(format!("provider error: {}", extract_error(&data.to_string())));
        }
    }
    let choices = data
        .get("choices")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "provider response has no choices".to_string())?;
    let choice = choices.first().ok_or_else(|| "provider response has no choices".to_string())?;
    let message = choice.get("message");
    let content = message
        .and_then(|m| m.get("content"))
        .map(parse_openai_content)
        .unwrap_or_else(|| choice.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string());
    let mut tool_calls = Vec::new();
    if let Some(calls) = message.and_then(|m| m.get("tool_calls")).and_then(|v| v.as_array()) {
        for (idx, call) in calls.iter().enumerate() {
            let id = call
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("call_{}", idx));
            let func = call.get("function").cloned().unwrap_or(Value::Null);
            let name = func.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let args_raw = func.get("arguments");
            let arguments = match args_raw {
                Some(Value::String(s)) => serde_json::from_str::<Value>(s).unwrap_or(Value::String(s.clone())),
                Some(v) => v.clone(),
                None => json!({}),
            };
            if !name.is_empty() {
                tool_calls.push(ToolCall { id, name, arguments });
            }
        }
    }
    let finish_reason = choice
        .get("finish_reason")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let usage_val = data.get("usage").cloned().unwrap_or_else(|| json!({}));
    let prompt_tokens = usage_val
        .get("prompt_tokens")
        .or_else(|| usage_val.get("input_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let completion_tokens = usage_val
        .get("completion_tokens")
        .or_else(|| usage_val.get("output_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let mut cached_tokens = usage_val
        .get("cached_tokens")
        .or_else(|| usage_val.get("prompt_cache_hit_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    if cached_tokens == 0 {
        cached_tokens = usage_val
            .get("prompt_tokens_details")
            .and_then(|d| d.get("cached_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
    }
    let mut cache_creation_tokens = usage_val
        .get("prompt_cache_miss_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    if cache_creation_tokens == 0 {
        cache_creation_tokens = usage_val
            .get("prompt_tokens_details")
            .and_then(|d| d.get("created_cache_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
    }
    Ok(ProviderResponse {
        content,
        tool_calls,
        finish_reason,
        usage: Usage {
            prompt_tokens,
            completion_tokens,
            cached_tokens,
            cache_creation_tokens,
        },
    })
}

pub fn parse_anthropic_response(data: &Value) -> Result<ProviderResponse, String> {
    if let Some(err) = data.get("error") {
        if !err.is_null() {
            return Err(format!("provider error: {}", extract_error(&data.to_string())));
        }
    }
    let blocks = data
        .get("content")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "provider response has no content".to_string())?;
    let mut content = String::new();
    let mut tool_calls = Vec::new();
    for block in blocks {
        match block.get("type").and_then(|v| v.as_str()).unwrap_or("text") {
            "text" => {
                if let Some(t) = block.get("text").and_then(|v| v.as_str()) {
                    content.push_str(t);
                }
            }
            "tool_use" => {
                let id = block
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("tool_{}", tool_calls.len()));
                let name = block.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let arguments = block.get("input").cloned().unwrap_or_else(|| json!({}));
                if !name.is_empty() {
                    tool_calls.push(ToolCall { id, name, arguments });
                }
            }
            _ => {}
        }
    }
    let finish_reason = data
        .get("stop_reason")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let usage_val = data.get("usage").cloned().unwrap_or_else(|| json!({}));
    let input_tokens = usage_val.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
    let output_tokens = usage_val.get("output_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
    let cache_read = usage_val
        .get("cache_read_input_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let cache_creation = usage_val
        .get("cache_creation_input_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    Ok(ProviderResponse {
        content,
        tool_calls,
        finish_reason,
        usage: Usage {
            prompt_tokens: input_tokens + cache_read + cache_creation,
            completion_tokens: output_tokens,
            cached_tokens: cache_read,
            cache_creation_tokens: cache_creation,
        },
    })
}

// ---------------------------------------------------------------------------
// HTTP calls
// ---------------------------------------------------------------------------

fn build_client(cfg: &AiConfig) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(cfg.timeout_sec.clamp(5, 1800) as u64))
        .build()
        .map_err(|e| format!("failed to create HTTP client: {}", e))
}

pub async fn complete(
    cfg: &AiConfig,
    api_key: &str,
    username: &str,
    conversation_key: &str,
    messages: &[ChatMessage],
    tools: &[ToolDef],
    max_tokens_override: Option<u32>,
) -> Result<ProviderResponse, String> {
    if cfg.model.trim().is_empty() {
        return Err("model is not configured".to_string());
    }
    if api_key.trim().is_empty() {
        return Err("API key is not configured".to_string());
    }
    let format = resolve_format(cfg);
    let max_tokens = max_tokens_override.unwrap_or(cfg.max_output_tokens).max(1);
    let body = match format {
        ApiFormat::Chat => build_openai_body(&cfg.model, max_tokens, messages, tools),
        ApiFormat::Messages => build_anthropic_body(&cfg.model, max_tokens, messages, tools),
    };
    let endpoint = completion_endpoint(cfg, &format);
    let session = session_id(username, conversation_key);
    let client = build_client(cfg)?;

    let mut last_error = String::new();
    for attempt in 0..3u32 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(500 * attempt as u64)).await;
        }
        let builder = client.post(&endpoint).json(&body);
        let builder = apply_headers(builder, cfg, api_key, &session, &format, true);
        match builder.send().await {
            Ok(resp) => {
                let status = resp.status();
                let bytes = resp.bytes().await.map_err(|e| sanitize_secret(&format!("provider response read failed: {}", e), api_key))?;
                let text = String::from_utf8_lossy(&bytes);
                if status.is_success() {
                    let data: Value = serde_json::from_str(&text)
                        .map_err(|e| sanitize_secret(&format!("invalid provider response: {}", e), api_key))?;
                    let parsed = match format {
                        ApiFormat::Chat => parse_openai_response(&data),
                        ApiFormat::Messages => parse_anthropic_response(&data),
                    }
                    .map_err(|e| sanitize_secret(&e, api_key))?;
                    return Ok(parsed);
                }
                let msg = extract_error(&text);
                let retryable = status.as_u16() == 429 || status.as_u16() >= 500;
                last_error = sanitize_secret(
                    &format!("provider {} returned HTTP {}: {}", cfg.provider, status.as_u16(), msg),
                    api_key,
                );
                if !retryable {
                    return Err(last_error);
                }
            }
            Err(e) => {
                let retryable = e.is_timeout() || e.is_connect() || e.is_request();
                last_error = sanitize_secret(&format!("provider request failed: {}", e), api_key);
                if !retryable {
                    return Err(last_error);
                }
            }
        }
    }
    Err(last_error)
}

pub async fn list_models(
    cfg: &AiConfig,
    api_key: &str,
    username: &str,
) -> Result<Vec<Value>, String> {
    if api_key.trim().is_empty() {
        return Err("API key is not configured".to_string());
    }
    let format = resolve_format(cfg);
    let endpoint = models_endpoint(cfg);
    let session = session_id(username, "models");
    let client = build_client(cfg)?;
    let builder = client.get(&endpoint);
    let builder = apply_headers(builder, cfg, api_key, &session, &format, false);
    let resp = builder
        .send()
        .await
        .map_err(|e| sanitize_secret(&format!("models request failed: {}", e), api_key))?;
    let status = resp.status();
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| sanitize_secret(&format!("models response read failed: {}", e), api_key))?;
    let text = String::from_utf8_lossy(&bytes);
    if !status.is_success() {
        return Err(sanitize_secret(
            &format!("models endpoint returned HTTP {}: {}", status.as_u16(), extract_error(&text)),
            api_key,
        ));
    }
    let data: Value = serde_json::from_str(&text)
        .map_err(|e| sanitize_secret(&format!("invalid models response: {}", e), api_key))?;
    parse_models_list(&data)
}

pub fn parse_models_list(data: &Value) -> Result<Vec<Value>, String> {
    if let Some(err) = data.get("error") {
        if !err.is_null() {
            return Err(format!("provider error: {}", extract_error(&data.to_string())));
        }
    }
    let items: &Vec<Value> = if let Some(arr) = data.get("data").and_then(|v| v.as_array()) {
        arr
    } else if let Some(arr) = data.get("models").and_then(|v| v.as_array()) {
        arr
    } else if let Some(arr) = data.as_array() {
        arr
    } else {
        return Err("models response contains no model list".to_string());
    };
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in items {
        let id = item
            .get("id")
            .or_else(|| item.get("name"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let display = item
            .get("display_name")
            .or_else(|| item.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or(&id)
            .to_string();
        let mut entry = Map::new();
        entry.insert("id".to_string(), json!(id));
        entry.insert("name".to_string(), json!(display));
        if let Some(v) = item.get("description").and_then(|v| v.as_str()) {
            entry.insert("description".to_string(), json!(v));
        }
        if let Some(v) = item.get("context_length").or_else(|| item.get("context_window")).and_then(|v| v.as_u64()) {
            entry.insert("context_length".to_string(), json!(v));
        }
        if let Some(v) = item.get("max_output_length").or_else(|| item.get("max_tokens")).and_then(|v| v.as_u64()) {
            entry.insert("max_output_length".to_string(), json!(v));
        }
        if let Some(v) = item.get("alias_of").and_then(|v| v.as_str()) {
            entry.insert("alias_of".to_string(), json!(v));
        }
        if let Some(v) = item.get("supported_features").or_else(|| item.get("capabilities")) {
            entry.insert("supported_features".to_string(), v.clone());
        }
        if let Some(v) = item.get("pricing") {
            entry.insert("pricing".to_string(), v.clone());
        }
        if let Some(v) = item.get("hugging_face_id").and_then(|v| v.as_str()) {
            entry.insert("hugging_face_id".to_string(), json!(v));
        }
        out.push(Value::Object(entry));
        if out.len() >= 1000 {
            break;
        }
    }
    out.sort_by(|a, b| {
        let aid = a.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let bid = b.get("id").and_then(|v| v.as_str()).unwrap_or("");
        aid.cmp(bid)
    });
    if out.is_empty() {
        return Err("models endpoint returned no models".to_string());
    }
    Ok(out)
}

/// Tests connectivity: prefers GET /models, falls back to a tiny completion.
pub async fn test_connection(
    cfg: &AiConfig,
    api_key: &str,
    username: &str,
) -> Value {
    let started = Instant::now();
    if api_key.trim().is_empty() {
        return json!({"ok": false, "error": "API key is not configured"});
    }
    // Prefer a real minimal completion when a model is selected: some
    // providers expose /models publicly, so a model listing alone would not
    // verify the API key or chat endpoint. Fall back to model listing when no
    // model is configured or the completion endpoint fails.
    let models = list_models(cfg, api_key, username).await;
    let models_result = match &models {
        Ok(list) => json!({"model_count": list.len()}),
        Err(err) => json!({"models_error": err}),
    };
    if !cfg.model.trim().is_empty() {
        let messages = vec![ChatMessage::User("ping".to_string())];
        match complete(cfg, api_key, username, "test", &messages, &[], Some(16)).await {
            Ok(resp) => {
                let mut out = json!({
                    "ok": true,
                    "method": "completion",
                    "model": cfg.model,
                    "latency_ms": started.elapsed().as_millis() as u64,
                    "reply_chars": resp.content.chars().count()
                });
                if let Some(extra) = models_result.get("models_error") {
                    out["models_error"] = extra.clone();
                }
                return out;
            }
            Err(err) => {
                return json!({"ok": false, "error": err, "method": "completion", "model": cfg.model});
            }
        }
    }
    match models {
        Ok(_) => json!({
            "ok": true,
            "method": "models",
            "model_count": models_result.get("model_count").and_then(|v| v.as_u64()).unwrap_or(0),
            "latency_ms": started.elapsed().as_millis() as u64
        }),
        Err(err) => json!({"ok": false, "error": err, "method": "models"}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::ai::config::{AiConfig, PROVIDER_COMMANDCODE, PROVIDER_OPENCODE_CONSOLE, PROVIDER_OPENCODE_GO, PROVIDER_OPENAI_COMPATIBLE};

    fn cfg(provider: &str, model: &str) -> AiConfig {
        let mut c = AiConfig::default();
        c.provider = provider.to_string();
        c.model = model.to_string();
        c.base_url = "https://api.example.com/v1".to_string();
        c
    }

    #[test]
    fn format_resolution_matches_provider_rules() {
        assert_eq!(resolve_format(&cfg(PROVIDER_OPENCODE_GO, "claude-3")), ApiFormat::Chat);
        assert_eq!(resolve_format(&cfg(PROVIDER_OPENAI_COMPATIBLE, "DeepSeek")), ApiFormat::Chat);
        assert_eq!(resolve_format(&cfg(PROVIDER_COMMANDCODE, "claude-sonnet")), ApiFormat::Messages);
        assert_eq!(resolve_format(&cfg(PROVIDER_COMMANDCODE, "deepseek-v4")), ApiFormat::Messages);
        assert_eq!(resolve_format(&cfg(PROVIDER_COMMANDCODE, "gpt-5")), ApiFormat::Chat);
        assert_eq!(resolve_format(&cfg(PROVIDER_OPENCODE_CONSOLE, "glm-4.7")), ApiFormat::Messages);
        let mut c = cfg(PROVIDER_OPENAI_COMPATIBLE, "x");
        c.api_format = "messages".to_string();
        assert_eq!(resolve_format(&c), ApiFormat::Messages);
    }

    #[test]
    fn endpoints_match_provider_rules() {
        let c = cfg(PROVIDER_COMMANDCODE, "x");
        assert_eq!(completion_endpoint(&c, &ApiFormat::Messages), "https://api.example.com/v1/messages");
        assert_eq!(completion_endpoint(&c, &ApiFormat::Chat), "https://api.example.com/v1/chat/completions");
        assert_eq!(models_endpoint(&c), "https://api.example.com/v1/models");
        let c = cfg(PROVIDER_OPENCODE_CONSOLE, "x");
        assert_eq!(completion_endpoint(&c, &ApiFormat::Messages), "https://api.example.com/v1/anthropic/v1/messages");
        assert_eq!(completion_endpoint(&c, &ApiFormat::Chat), "https://api.example.com/v1/openai/v1/chat/completions");
        assert_eq!(models_endpoint(&c), "https://api.example.com/v1/v1/models");
        let c = cfg(PROVIDER_OPENCODE_GO, "x");
        assert_eq!(completion_endpoint(&c, &ApiFormat::Chat), "https://api.example.com/v1/chat/completions");
    }

    #[test]
    fn session_id_stable_and_safe() {
        let a = session_id("alice", "chat-1");
        let b = session_id("alice", "chat-1");
        let c = session_id("alice", "chat-2");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.starts_with("fla-"));
        assert!(a.chars().all(|ch| (0x21u32..=0x7eu32).contains(&(ch as u32))));
        assert!(a.len() <= 256);
    }

    #[test]
    fn openai_body_and_tool_calls() {
        let tools = vec![ToolDef {
            name: "list_projects".to_string(),
            description: "List projects".to_string(),
            parameters: json!({"type": "object", "properties": {}}),
        }];
        let msgs = vec![
            ChatMessage::System("prefix".to_string()),
            ChatMessage::User("hi".to_string()),
            ChatMessage::Assistant {
                content: String::new(),
                tool_calls: vec![ToolCall {
                    id: "call_1".to_string(),
                    name: "list_projects".to_string(),
                    arguments: json!({"x": 1}),
                }],
            },
            ChatMessage::Tool {
                tool_call_id: "call_1".to_string(),
                name: "list_projects".to_string(),
                content: "[]".to_string(),
            },
        ];
        let body = build_openai_body("model-x", 100, &msgs, &tools);
        assert_eq!(body["messages"][2]["tool_calls"][0]["function"]["name"], "list_projects");
        assert_eq!(body["messages"][3]["role"], "tool");
        assert_eq!(body["tools"][0]["type"], "function");
        let response = json!({
            "choices": [{
                "message": {
                    "content": null,
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": {"name": "list_projects", "arguments": "{\"x\":1}"}
                    }]
                },
                "finish_reason": "tool_calls"
            }],
            "usage": {
                "prompt_tokens": 100,
                "completion_tokens": 20,
                "prompt_tokens_details": {"cached_tokens": 40, "created_cache_tokens": 10}
            }
        });
        let parsed = parse_openai_response(&response).unwrap();
        assert_eq!(parsed.tool_calls.len(), 1);
        assert_eq!(parsed.tool_calls[0].arguments["x"], 1);
        assert_eq!(parsed.usage.prompt_tokens, 100);
        assert_eq!(parsed.usage.cached_tokens, 40);
        assert_eq!(parsed.usage.total_tokens(), 120);
    }

    #[test]
    fn anthropic_body_merges_roles_and_parses_tools() {
        let tools = vec![ToolDef {
            name: "run_metric".to_string(),
            description: "Run a metric".to_string(),
            parameters: json!({"type": "object", "properties": {}}),
        }];
        let msgs = vec![
            ChatMessage::System("stable prefix".to_string()),
            ChatMessage::User("first".to_string()),
            ChatMessage::User("second".to_string()),
            ChatMessage::Assistant {
                content: "calling".to_string(),
                tool_calls: vec![ToolCall {
                    id: "toolu_1".to_string(),
                    name: "run_metric".to_string(),
                    arguments: json!({"project_id": "p1"}),
                }],
            },
            ChatMessage::Tool {
                tool_call_id: "toolu_1".to_string(),
                name: "run_metric".to_string(),
                content: "{\"value\":1}".to_string(),
            },
        ];
        let body = build_anthropic_body("claude-x", 512, &msgs, &tools);
        assert_eq!(body["system"][0]["text"], "stable prefix");
        assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
        // Two consecutive user messages merge into one.
        assert_eq!(body["messages"].as_array().unwrap().len(), 3);
        assert_eq!(body["messages"][0]["content"].as_array().unwrap().len(), 2);
        assert_eq!(body["messages"][1]["content"][1]["type"], "tool_use");
        assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
        // The last block carries a conversation cache breakpoint.
        assert_eq!(body["messages"][2]["content"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(body["tools"][0]["input_schema"]["type"], "object");

        let response = json!({
            "content": [
                {"type": "thinking", "thinking": "hmm"},
                {"type": "text", "text": "hello"},
                {"type": "tool_use", "id": "toolu_2", "name": "run_metric", "input": {"project_id": "p1"}}
            ],
            "stop_reason": "tool_use",
            "usage": {
                "input_tokens": 50,
                "output_tokens": 20,
                "cache_read_input_tokens": 30,
                "cache_creation_input_tokens": 10
            }
        });
        let parsed = parse_anthropic_response(&response).unwrap();
        assert_eq!(parsed.content, "hello");
        assert_eq!(parsed.tool_calls.len(), 1);
        assert_eq!(parsed.tool_calls[0].id, "toolu_2");
        assert_eq!(parsed.usage.cached_tokens, 30);
        assert_eq!(parsed.usage.cache_creation_tokens, 10);
        assert_eq!(parsed.usage.prompt_tokens, 90);
        assert_eq!(parsed.usage.total_tokens(), 110);
    }

    #[test]
    fn sanitizes_secret_in_errors() {
        let msg = sanitize_secret("HTTP 401 key sk-secret rejected", "sk-secret");
        assert!(!msg.contains("sk-secret"));
        assert!(msg.contains("***"));
    }

    #[test]
    fn models_parsing_with_metadata() {
        let data = json!({
            "data": [
                {"id": "syn:large:text", "name": "DeepSeek", "context_length": 64000, "max_output_length": 8192, "alias_of": "hf:x", "supported_features": {"tools": true}},
                {"id": "b", "description": "B model"}
            ]
        });
        let list = parse_models_list(&data).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["id"], "b");
        assert_eq!(list[1]["id"], "syn:large:text");
        assert_eq!(list[1]["context_length"], 64000);
        assert_eq!(list[1]["supported_features"]["tools"], true);
    }
}
