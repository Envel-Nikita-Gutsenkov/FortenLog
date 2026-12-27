//! AI assistant configuration, validation and persistence.
//!
//! Configuration lives in the dedicated `ai_config` table (never in
//! `system_settings`, which is returned verbatim by an admin endpoint).
//! Secrets are stored encrypted in separate columns and are only ever exposed
//! as `has_api_key` / `has_github_token` booleans.

use crate::db::DbManager;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

pub const DEFAULT_HISTORY_TTL_HOURS: u32 = 24;
pub const DEFAULT_MONTHLY_TOKEN_LIMIT: u64 = 50_000_000;
pub const DEFAULT_CONTEXT_TOKEN_LIMIT: u32 = 100_000;
pub const DEFAULT_ROLLBACK_WINDOW_MINUTES: u32 = 60;
pub const DEFAULT_MAX_OUTPUT_TOKENS: u32 = 4096;
pub const DEFAULT_MAX_TOOL_ROUNDS: u8 = 12;
pub const DEFAULT_MAX_HISTORY_MESSAGES: u32 = 80;

pub const DEFAULT_TIMEOUT_SEC: u32 = 300;
pub const DEFAULT_COMPACT_THRESHOLD: u8 = 80;
pub const DEFAULT_USER_AGENT: &str = "fortenlog-ai/1.0";

pub const PROVIDER_OPENAI_COMPATIBLE: &str = "openai-compatible";
pub const PROVIDER_COMMANDCODE: &str = "commandcode";
pub const PROVIDER_OPENCODE_GO: &str = "opencode-go";
pub const PROVIDER_OPENCODE_CONSOLE: &str = "opencode-console";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AiConfig {
    pub enabled: bool,
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub api_format: String,
    pub zdr: bool,
    pub timeout_sec: u32,
    pub max_output_tokens: u32,
    pub context_token_limit: u32,
    pub compact_threshold_percent: u8,
    pub history_ttl_hours: u32,
    pub monthly_token_limit: u64,
    pub rollback_window_minutes: u32,
    pub max_tool_rounds: u8,
    pub max_history_messages: u32,
    pub system_prompt: String,
    pub user_agent: String,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: PROVIDER_OPENAI_COMPATIBLE.to_string(),
            base_url: String::new(),
            model: String::new(),
            api_format: "auto".to_string(),
            zdr: false,
            timeout_sec: DEFAULT_TIMEOUT_SEC,
            max_output_tokens: DEFAULT_MAX_OUTPUT_TOKENS,
            context_token_limit: DEFAULT_CONTEXT_TOKEN_LIMIT,
            compact_threshold_percent: DEFAULT_COMPACT_THRESHOLD,
            history_ttl_hours: DEFAULT_HISTORY_TTL_HOURS,
            monthly_token_limit: DEFAULT_MONTHLY_TOKEN_LIMIT,
            rollback_window_minutes: DEFAULT_ROLLBACK_WINDOW_MINUTES,
            max_tool_rounds: DEFAULT_MAX_TOOL_ROUNDS,
            max_history_messages: DEFAULT_MAX_HISTORY_MESSAGES,
            system_prompt: String::new(),
            user_agent: DEFAULT_USER_AGENT.to_string(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ProviderPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub default_base_url: &'static str,
    pub default_api_format: &'static str,
    pub notes: &'static str,
}

pub fn provider_presets() -> Vec<ProviderPreset> {
    vec![
        ProviderPreset {
            id: PROVIDER_OPENAI_COMPATIBLE,
            label: "OpenAI-compatible",
            default_base_url: "",
            default_api_format: "auto",
            notes: "Any OpenAI-compatible /chat/completions and /models endpoint (OpenAI, Synthetic, OpenRouter, local servers).",
        },
        ProviderPreset {
            id: PROVIDER_COMMANDCODE,
            label: "Command Code",
            default_base_url: "https://api.commandcode.ai/provider/v1",
            default_api_format: "auto",
            notes: "Sends CommandCode-Session-Id (stable per chat), optional x-cmd-zdr and anthropic-version when using the messages format.",
        },
        ProviderPreset {
            id: PROVIDER_OPENCODE_GO,
            label: "OpenCode Go",
            default_base_url: "https://opencode.ai/inference/go/v1",
            default_api_format: "auto",
            notes: "OpenAI chat format with x-opencode-session header.",
        },
        ProviderPreset {
            id: PROVIDER_OPENCODE_CONSOLE,
            label: "OpenCode Console",
            default_base_url: "https://opencode.ai/inference",
            default_api_format: "auto",
            notes: "Uses /openai/v1/chat/completions or /anthropic/v1/messages depending on format; sends x-opencode-session.",
        },
    ]
}

pub fn provider_label(id: &str) -> String {
    provider_presets()
        .into_iter()
        .find(|p| p.id == id)
        .map(|p| p.label.to_string())
        .unwrap_or_else(|| id.to_string())
}

pub fn provider_default_base_url(id: &str) -> Option<&'static str> {
    provider_presets()
        .into_iter()
        .find(|p| p.id == id && !p.default_base_url.is_empty())
        .map(|p| p.default_base_url)
}

pub fn validate_base_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if trimmed.len() > 500 {
        return Err("base_url is too long".to_string());
    }
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err("base_url must start with http:// or https://".to_string());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("base_url must not contain whitespace".to_string());
    }
    let authority = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or("")
        .split('/')
        .next()
        .unwrap_or("");
    if authority.is_empty() {
        return Err("base_url has no host".to_string());
    }
    if authority.contains('@') {
        return Err("base_url must not contain credentials".to_string());
    }
    Ok(())
}

pub fn validate_config(config: &AiConfig, has_api_key: bool) -> Result<(), String> {
    let provider_ids: Vec<&str> = provider_presets().iter().map(|p| p.id).collect();
    if !provider_ids.contains(&config.provider.as_str()) {
        return Err(format!("unsupported provider '{}'", config.provider));
    }
    if !matches!(config.api_format.as_str(), "auto" | "chat" | "messages") {
        return Err("api_format must be auto, chat or messages".to_string());
    }
    validate_base_url(&config.base_url)?;
    if config.base_url.trim().is_empty() && provider_default_base_url(&config.provider).is_none() && config.enabled {
        return Err("base_url is required".to_string());
    }
    if config.model.len() > 200 || config.model.chars().any(|c| c.is_control()) {
        return Err("invalid model name".to_string());
    }
    if !(5..=1800).contains(&config.timeout_sec) {
        return Err("timeout_sec must be between 5 and 1800".to_string());
    }
    if !(64..=32768).contains(&config.max_output_tokens) {
        return Err("max_output_tokens must be between 64 and 32768".to_string());
    }
    if !(2000..=2_000_000).contains(&config.context_token_limit) {
        return Err("context_token_limit must be between 2000 and 2000000".to_string());
    }
    if !(40..=95).contains(&config.compact_threshold_percent) {
        return Err("compact_threshold_percent must be between 40 and 95".to_string());
    }
    if config.history_ttl_hours > 8760 {
        return Err("history_ttl_hours must be between 0 and 8760".to_string());
    }
    if config.monthly_token_limit > 10_000_000_000 {
        return Err("monthly_token_limit must be at most 10 billion".to_string());
    }
    if !(1..=525_600).contains(&config.rollback_window_minutes) {
        return Err("rollback_window_minutes must be between 1 and 525600".to_string());
    }
    if !(1..=20).contains(&config.max_tool_rounds) {
        return Err("max_tool_rounds must be between 1 and 20".to_string());
    }
    if !(4..=500).contains(&config.max_history_messages) {
        return Err("max_history_messages must be between 4 and 500".to_string());
    }
    if config.system_prompt.chars().count() > 8000 {
        return Err("system_prompt must be at most 8000 characters".to_string());
    }
    if config.user_agent.trim().is_empty()
        || config.user_agent.len() > 200
        || config.user_agent.chars().any(|c| c.is_control())
    {
        return Err("user_agent must be 1..200 printable characters".to_string());
    }
    if config.enabled {
        if config.model.trim().is_empty() {
            return Err("model is required when AI is enabled".to_string());
        }
        if !has_api_key {
            return Err("API key is required when AI is enabled".to_string());
        }
    }
    Ok(())
}

/// Applies a partial JSON patch to an existing config. Secrets are handled by
/// the caller and never part of `AiConfig`.
pub fn apply_config_patch(existing: &mut AiConfig, patch: &Value) -> Result<(), String> {
    let Some(obj) = patch.as_object() else {
        return Err("request body must be a JSON object".to_string());
    };
    let set_bool = |key: &str, target: &mut bool| -> Result<(), String> {
        if let Some(v) = obj.get(key) {
            *target = v.as_bool().ok_or_else(|| format!("{} must be a boolean", key))?;
        }
        Ok(())
    };
    set_bool("enabled", &mut existing.enabled)?;
    set_bool("zdr", &mut existing.zdr)?;
    if let Some(v) = obj.get("provider") {
        existing.provider = v.as_str().ok_or("provider must be a string")?.trim().to_string();
    }
    if let Some(v) = obj.get("base_url") {
        existing.base_url = v.as_str().ok_or("base_url must be a string")?.trim().to_string();
    }
    if let Some(v) = obj.get("model") {
        existing.model = v.as_str().ok_or("model must be a string")?.trim().to_string();
    }
    if let Some(v) = obj.get("api_format") {
        existing.api_format = v.as_str().ok_or("api_format must be a string")?.trim().to_string();
    }
    if let Some(v) = obj.get("system_prompt") {
        existing.system_prompt = v.as_str().ok_or("system_prompt must be a string")?.to_string();
    }
    if let Some(v) = obj.get("user_agent") {
        existing.user_agent = v.as_str().ok_or("user_agent must be a string")?.trim().to_string();
    }
    macro_rules! set_num {
        ($key:expr, $field:expr, $ty:ty) => {
            if let Some(v) = obj.get($key) {
                let n = v
                    .as_u64()
                    .ok_or_else(|| format!("{} must be a non-negative integer", $key))?;
                $field = <$ty>::try_from(n).map_err(|_| format!("{} is out of range", $key))?;
            }
        };
    }
    set_num!("timeout_sec", existing.timeout_sec, u32);
    set_num!("max_output_tokens", existing.max_output_tokens, u32);
    set_num!("context_token_limit", existing.context_token_limit, u32);
    set_num!("compact_threshold_percent", existing.compact_threshold_percent, u8);
    set_num!("history_ttl_hours", existing.history_ttl_hours, u32);
    set_num!("monthly_token_limit", existing.monthly_token_limit, u64);
    set_num!("rollback_window_minutes", existing.rollback_window_minutes, u32);
    set_num!("max_tool_rounds", existing.max_tool_rounds, u8);
    set_num!("max_history_messages", existing.max_history_messages, u32);
    Ok(())
}

#[derive(Clone, Debug, Default)]
pub enum SecretUpdate {
    #[default]
    Keep,
    Set(String),
    Clear,
}

pub fn load_config_row(conn: &Connection) -> AiConfig {
    let raw: Option<String> = conn
        .query_row("SELECT config_json FROM ai_config WHERE id = 1", [], |row| row.get(0))
        .ok();
    match raw {
        Some(raw) => serde_json::from_str::<AiConfig>(&raw).unwrap_or_default(),
        None => AiConfig::default(),
    }
}

pub fn load_config_from_db(db: &DbManager) -> AiConfig {
    db.get_system_conn().map(|conn| load_config_row(&conn)).unwrap_or_default()
}

pub fn load_secret_columns(conn: &Connection) -> (Option<String>, Option<String>) {
    conn.query_row(
        "SELECT api_key_enc, github_token_enc FROM ai_config WHERE id = 1",
        [],
        |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, Option<String>>(1)?)),
    )
    .optional()
    .ok()
    .flatten()
    .unwrap_or((None, None))
}

pub fn decrypt_api_key(conn: &Connection, base_dir: &Path) -> Option<String> {
    let (enc, _) = load_secret_columns(conn);
    enc.and_then(|e| crate::handlers::ai::crypto::decrypt_secret(&e, base_dir).ok())
}

pub fn decrypt_github_token(conn: &Connection, base_dir: &Path) -> Option<String> {
    let (_, enc) = load_secret_columns(conn);
    enc.and_then(|e| crate::handlers::ai::crypto::decrypt_secret(&e, base_dir).ok())
}

pub fn has_api_key(conn: &Connection) -> bool {
    load_secret_columns(conn).0.is_some()
}

pub fn has_github_token(conn: &Connection) -> bool {
    load_secret_columns(conn).1.is_some()
}

/// Loads config + decrypted API key / GitHub token from a system connection.
pub fn load_runtime(conn: &Connection, base_dir: &Path) -> (AiConfig, Option<String>, Option<String>) {
    let cfg = load_config_row(conn);
    let api_key = decrypt_api_key(conn, base_dir);
    let github_token = decrypt_github_token(conn, base_dir);
    (cfg, api_key, github_token)
}

pub fn save_config(
    db: &DbManager,
    cfg: &AiConfig,
    api_key_update: SecretUpdate,
    github_token_update: SecretUpdate,
    updated_by: &str,
) -> Result<(), String> {
    let conn = db.get_system_conn().map_err(|e| format!("database error: {}", e))?;
    let (existing_key, existing_gh) = load_secret_columns(&conn);
    let config_json = serde_json::to_string(cfg).map_err(|e| e.to_string())?;

    let next_key: Option<String> = match api_key_update {
        SecretUpdate::Keep => existing_key,
        SecretUpdate::Clear => None,
        SecretUpdate::Set(v) => {
            let v = v.trim().to_string();
            if v.is_empty() {
                existing_key
            } else {
                Some(crate::handlers::ai::crypto::encrypt_secret(&v, &db.base_path)?)
            }
        }
    };
    let next_gh: Option<String> = match github_token_update {
        SecretUpdate::Keep => existing_gh,
        SecretUpdate::Clear => None,
        SecretUpdate::Set(v) => {
            let v = v.trim().to_string();
            if v.is_empty() {
                existing_gh
            } else {
                Some(crate::handlers::ai::crypto::encrypt_secret(&v, &db.base_path)?)
            }
        }
    };

    conn.execute(
        "INSERT INTO ai_config (id, config_json, api_key_enc, github_token_enc, updated_at, updated_by)
         VALUES (1, ?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(id) DO UPDATE SET
             config_json = excluded.config_json,
             api_key_enc = excluded.api_key_enc,
             github_token_enc = excluded.github_token_enc,
             updated_at = excluded.updated_at,
             updated_by = excluded.updated_by",
        params![
            config_json,
            next_key,
            next_gh,
            chrono::Utc::now().to_rfc3339(),
            updated_by
        ],
    )
    .map_err(|e| format!("failed to save AI config: {}", e))?;
    Ok(())
}

pub fn public_config_json(db: &DbManager, cfg: &AiConfig) -> Value {
    let conn = db.get_system_conn().ok();
    let (has_key, has_gh) = match &conn {
        Some(conn) => (has_api_key(conn), has_github_token(conn)),
        None => (false, false),
    };
    let mut value = serde_json::to_value(cfg).unwrap_or_else(|_| json!({}));
    if let Some(obj) = value.as_object_mut() {
        obj.insert("has_api_key".to_string(), json!(has_key));
        obj.insert("has_github_token".to_string(), json!(has_gh));
        obj.insert("provider_label".to_string(), json!(provider_label(&cfg.provider)));
        obj.insert("providers".to_string(), serde_json::to_value(provider_presets()).unwrap_or(json!([])));
        let effective_base = if cfg.base_url.trim().is_empty() {
            provider_default_base_url(&cfg.provider).unwrap_or("").to_string()
        } else {
            cfg.base_url.clone()
        };
        obj.insert("effective_base_url".to_string(), json!(effective_base));
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_requirements() {
        let cfg = AiConfig::default();
        assert_eq!(cfg.context_token_limit, 100_000);
        assert_eq!(cfg.history_ttl_hours, 24);
        assert_eq!(cfg.monthly_token_limit, 50_000_000);
        assert_eq!(cfg.rollback_window_minutes, 60);
        assert!(!cfg.enabled);
    }

    #[test]
    fn patch_partial_and_validation() {
        let mut cfg = AiConfig::default();
        apply_config_patch(
            &mut cfg,
            &json!({"enabled": true, "provider": "openai-compatible", "base_url": "https://api.example.com/v1", "model": "test-model"}),
        )
        .unwrap();
        assert!(validate_config(&cfg, false).is_err());
        assert!(validate_config(&cfg, true).is_ok());

        let mut bad = cfg.clone();
        apply_config_patch(&mut bad, &json!({"base_url": "ftp://evil"})).unwrap();
        assert!(validate_config(&bad, true).is_err());

        let mut bad = cfg.clone();
        apply_config_patch(&mut bad, &json!({"base_url": "https://user:pass@example.com/v1"})).unwrap();
        assert!(validate_config(&bad, true).is_err());

        let mut bad = cfg.clone();
        apply_config_patch(&mut bad, &json!({"context_token_limit": 10})).unwrap();
        assert!(validate_config(&bad, true).is_err());
    }

    #[test]
    fn provider_presets_cover_all() {
        let ids: Vec<&str> = provider_presets().iter().map(|p| p.id).collect();
        for id in [PROVIDER_OPENAI_COMPATIBLE, PROVIDER_COMMANDCODE, PROVIDER_OPENCODE_GO, PROVIDER_OPENCODE_CONSOLE] {
            assert!(ids.contains(&id));
        }
        assert!(provider_default_base_url(PROVIDER_COMMANDCODE).unwrap().contains("commandcode"));
    }
}
