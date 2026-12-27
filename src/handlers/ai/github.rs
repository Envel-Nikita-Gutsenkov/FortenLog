//! Read-only GitHub access for the AI assistant.
//!
//! Lets the assistant inspect a project's source repository (file tree,
//! individual files, optional code search) to correlate issues with code.
//! Only public GitHub endpoints are used; an optional token raises rate limits
//! and enables code search. Tokens are never logged or included in errors.

use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

const API_BASE: &str = "https://api.github.com";
const MAX_TREE_ENTRIES: usize = 400;
const MAX_FILE_BYTES: usize = 128 * 1024;
const MAX_FILE_CHARS_DEFAULT: usize = 12_000;
const MAX_FILE_CHARS_LIMIT: usize = 40_000;
const MAX_SEARCH_RESULTS: usize = 20;

const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "vendor",
    ".git",
    "dist",
    "build",
    "__pycache__",
    ".venv",
    "venv",
    "target",
    ".next",
    ".nuxt",
    ".idea",
    ".vscode",
];

const SKIP_FILES: &[&str] = &[
    "package-lock.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "go.sum",
    "poetry.lock",
    "composer.lock",
    "Gemfile.lock",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitHubRepo {
    pub owner: String,
    pub name: String,
}

impl GitHubRepo {
    pub fn full_name(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

fn valid_repo_part(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 100
        && part != "."
        && part != ".."
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// Parses `owner/repo`, a github.com URL (with or without `.git`, trailing
/// slash or query string) into a validated repository reference.
pub fn parse_repo(input: &str) -> Option<GitHubRepo> {
    let mut s = input.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(idx) = s.find(['?', '#']) {
        s = &s[..idx];
    }
    for prefix in [
        "https://github.com/",
        "http://github.com/",
        "https://www.github.com/",
        "http://www.github.com/",
        "github.com/",
        "www.github.com/",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
            break;
        }
    }
    let s = s.trim().trim_matches('/');
    let s = s.strip_suffix(".git").unwrap_or(s).trim_end_matches('/');
    let mut parts = s.split('/');
    let owner = parts.next()?;
    let name = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if !valid_repo_part(owner) || !valid_repo_part(name) {
        return None;
    }
    Some(GitHubRepo {
        owner: owner.to_string(),
        name: name.to_string(),
    })
}

/// Normalizes a repository-relative path and rejects traversal/absolute paths.
pub fn normalize_repo_path(path: &str) -> Result<String, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.starts_with('/') {
        return Err("path must be relative to the repository root".to_string());
    }
    if trimmed.contains('\\') {
        return Err("backslashes are not allowed in repository paths".to_string());
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("invalid control characters in path".to_string());
    }
    if trimmed.len() > 500 {
        return Err("path is too long".to_string());
    }
    let mut segments = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err("path traversal is not allowed".to_string());
        }
        segments.push(seg);
    }
    Ok(segments.join("/"))
}

fn url_encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        let c = b as char;
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
            out.push(c);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn encode_path(path: &str) -> String {
    path.split('/').map(url_encode).collect::<Vec<_>>().join("/")
}

fn sanitize(message: &str, token: Option<&str>) -> String {
    let mut out = message.to_string();
    if let Some(t) = token {
        let t = t.trim();
        if !t.is_empty() {
            out = out.replace(t, "***");
        }
    }
    if out.chars().count() > 500 {
        out = out.chars().take(500).collect::<String>() + "…";
    }
    out
}

struct GhResponse {
    status: u16,
    headers: reqwest::header::HeaderMap,
    text: String,
}

async fn gh_get(token: Option<&str>, url: &str, accept: &str) -> Result<GhResponse, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("fortenlog-ai/1.0")
        .build()
        .map_err(|e| format!("failed to create GitHub HTTP client: {}", e))?;
    let mut req = client
        .get(url)
        .header("Accept", accept)
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(t) = token {
        let t = t.trim();
        if !t.is_empty() {
            req = req.header("Authorization", format!("Bearer {}", t));
        }
    }
    let resp = req
        .send()
        .await
        .map_err(|e| sanitize(&format!("GitHub request failed: {}", e), token))?;
    let status = resp.status().as_u16();
    let headers = resp.headers().clone();
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| sanitize(&format!("GitHub response read failed: {}", e), token))?;
    Ok(GhResponse {
        status,
        headers,
        text: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

fn github_message(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(|s| s.to_string()))
        .unwrap_or_else(|| body.trim().chars().take(200).collect())
}

fn map_http_error(resp: &GhResponse, token: Option<&str>) -> String {
    let message = match resp.status {
        404 => "repository, ref or path not found (check the repository name and token access)".to_string(),
        401 => "GitHub authentication failed (check the GitHub token in AI settings)".to_string(),
        403 => {
            let remaining = resp
                .headers
                .get("x-ratelimit-remaining")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            let body = github_message(&resp.text);
            if remaining == "0" || body.to_lowercase().contains("rate limit") {
                "GitHub rate limit exceeded (connect a GitHub token in AI settings to raise the limit)".to_string()
            } else {
                format!("GitHub access forbidden: {}", body)
            }
        }
        422 => format!("GitHub rejected the request: {}", github_message(&resp.text)),
        other => format!("GitHub returned HTTP {}: {}", other, github_message(&resp.text)),
    };
    sanitize(&message, token)
}

fn is_skipped_path(path: &str, is_blob: bool) -> bool {
    for seg in path.split('/') {
        if SKIP_DIRS.contains(&seg) {
            return true;
        }
    }
    if is_blob {
        let lower = path.to_lowercase();
        if lower.contains(".min.") {
            return true;
        }
        let name = path.rsplit('/').next().unwrap_or(path);
        if SKIP_FILES.contains(&name) {
            return true;
        }
        if lower.ends_with(".map") || lower.ends_with(".lock") {
            return true;
        }
    }
    false
}

fn branch_cache() -> &'static moka::future::Cache<String, String> {
    static CACHE: std::sync::OnceLock<moka::future::Cache<String, String>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        moka::future::Cache::builder()
            .max_capacity(64)
            .time_to_live(Duration::from_secs(300))
            .build()
    })
}

fn tree_cache() -> &'static moka::future::Cache<String, Arc<Value>> {
    static CACHE: std::sync::OnceLock<moka::future::Cache<String, Arc<Value>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        moka::future::Cache::builder()
            .max_capacity(32)
            .time_to_live(Duration::from_secs(300))
            .build()
    })
}

fn file_cache() -> &'static moka::future::Cache<String, Arc<Value>> {
    static CACHE: std::sync::OnceLock<moka::future::Cache<String, Arc<Value>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        moka::future::Cache::builder()
            .max_capacity(64)
            .time_to_live(Duration::from_secs(300))
            .build()
    })
}

pub async fn default_branch(token: Option<&str>, repo: &GitHubRepo) -> Result<String, String> {
    let key = repo.full_name();
    if let Some(branch) = branch_cache().get(&key).await {
        return Ok(branch);
    }
    let url = format!("{}/repos/{}", API_BASE, key);
    let resp = gh_get(token, &url, "application/vnd.github+json").await?;
    if !(200..300).contains(&resp.status) {
        return Err(map_http_error(&resp, token));
    }
    let data: Value = serde_json::from_str(&resp.text)
        .map_err(|e| sanitize(&format!("invalid GitHub repository response: {}", e), token))?;
    let branch = data
        .get("default_branch")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("main")
        .to_string();
    branch_cache().insert(key, branch.clone()).await;
    Ok(branch)
}

async fn fetch_tree(token: Option<&str>, repo: &GitHubRepo, branch: &str) -> Result<Arc<Value>, String> {
    let key = format!("{}@{}", repo.full_name(), branch);
    if let Some(tree) = tree_cache().get(&key).await {
        return Ok(tree);
    }
    let url = format!(
        "{}/repos/{}/git/trees/{}?recursive=1",
        API_BASE,
        repo.full_name(),
        url_encode(branch)
    );
    let resp = gh_get(token, &url, "application/vnd.github+json").await?;
    if !(200..300).contains(&resp.status) {
        return Err(map_http_error(&resp, token));
    }
    let data: Value = serde_json::from_str(&resp.text)
        .map_err(|e| sanitize(&format!("invalid GitHub tree response: {}", e), token))?;
    let entries = data
        .get("tree")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let tree = Arc::new(Value::Array(entries));
    tree_cache().insert(key, Arc::clone(&tree)).await;
    Ok(tree)
}

/// Lists repository files/directories. `path` optionally restricts to a
/// subtree and `recursive=false` limits output to immediate children.
pub async fn tree(
    token: Option<&str>,
    repo: &GitHubRepo,
    path: Option<&str>,
    recursive: bool,
) -> Result<Value, String> {
    let prefix = normalize_repo_path(path.unwrap_or(""))?;
    let branch = default_branch(token, repo).await?;
    let raw = fetch_tree(token, repo, &branch).await?;
    let raw_entries = raw.as_array().cloned().unwrap_or_default();

    let mut entries: Vec<Value> = Vec::new();
    let mut total_matches = 0usize;
    let mut truncated = false;

    for entry in raw_entries {
        let Some(entry_path) = entry.get("path").and_then(|v| v.as_str()) else {
            continue;
        };
        let kind = entry.get("type").and_then(|v| v.as_str()).unwrap_or("blob");
        if kind != "blob" && kind != "tree" {
            continue;
        }
        let is_blob = kind == "blob";
        if is_skipped_path(entry_path, is_blob) {
            continue;
        }
        if !prefix.is_empty() {
            let with_slash = format!("{}/", prefix);
            if entry_path != prefix && !entry_path.starts_with(&with_slash) {
                continue;
            }
        }
        if !recursive {
            let rel = if prefix.is_empty() {
                entry_path
            } else {
                entry_path.strip_prefix(&format!("{}/", prefix)).unwrap_or("")
            };
            if rel.is_empty() || rel.contains('/') {
                continue;
            }
        }
        total_matches += 1;
        if entries.len() >= MAX_TREE_ENTRIES {
            truncated = true;
            continue;
        }
        let mut item = serde_json::Map::new();
        item.insert("path".to_string(), json!(entry_path));
        item.insert("type".to_string(), json!(kind));
        if let Some(size) = entry.get("size").and_then(|v| v.as_u64()) {
            item.insert("size".to_string(), json!(size));
        }
        entries.push(Value::Object(item));
    }

    Ok(json!({
        "repo": repo.full_name(),
        "branch": branch,
        "path": prefix,
        "recursive": recursive,
        "total_matches": total_matches,
        "truncated": truncated,
        "entries": entries,
    }))
}

fn looks_binary(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(8192)];
    sample.contains(&0)
}

/// Reads a single file from the repository (bounded in size and output chars).
pub async fn read_file(
    token: Option<&str>,
    repo: &GitHubRepo,
    path: &str,
    max_chars: Option<usize>,
) -> Result<Value, String> {
    let normalized = normalize_repo_path(path)?;
    if normalized.is_empty() {
        return Err("file path is required".to_string());
    }
    let max_chars = max_chars
        .unwrap_or(MAX_FILE_CHARS_DEFAULT)
        .clamp(200, MAX_FILE_CHARS_LIMIT);
    let branch = default_branch(token, repo).await?;
    let cache_key = format!("{}@{}:{}", repo.full_name(), branch, normalized);

    let cached = file_cache().get(&cache_key).await;
    if let Some(hit) = cached {
        if let (Some(size), Some(content)) = (
            hit.get("size").and_then(|v| v.as_u64()),
            hit.get("content").and_then(|v| v.as_str()),
        ) {
            let mut chars = content.chars();
            let clipped: String = chars.by_ref().take(max_chars).collect();
            let truncated = chars.next().is_some();
            return Ok(json!({
                "repo": repo.full_name(),
                "branch": branch,
                "path": normalized,
                "size": size,
                "truncated": truncated,
                "content": clipped,
            }));
        }
    }

    let url = format!(
        "{}/repos/{}/contents/{}?ref={}",
        API_BASE,
        repo.full_name(),
        encode_path(&normalized),
        url_encode(&branch)
    );
    let resp = gh_get(token, &url, "application/vnd.github.raw").await?;
    if resp.status == 404 {
        return Err(format!(
            "file '{}' not found in {} (branch '{}')",
            normalized,
            repo.full_name(),
            branch
        ));
    }
    if !(200..300).contains(&resp.status) {
        return Err(map_http_error(&resp, token));
    }
    let raw = resp.text.as_bytes();
    let size = raw.len();
    if looks_binary(raw) {
        return Err(format!("file '{}' appears to be binary", normalized));
    }
    let truncated_bytes = raw.len() > MAX_FILE_BYTES;
    let slice = &raw[..raw.len().min(MAX_FILE_BYTES)];
    let content = String::from_utf8_lossy(slice).into_owned();
    file_cache()
        .insert(
            cache_key,
            Arc::new(json!({"size": size, "content": content})),
        )
        .await;

    let mut chars = content.chars();
    let clipped: String = chars.by_ref().take(max_chars).collect();
    let truncated = truncated_bytes || chars.next().is_some();
    Ok(json!({
        "repo": repo.full_name(),
        "branch": branch,
        "path": normalized,
        "size": size,
        "truncated": truncated,
        "content": clipped,
    }))
}

/// Searches code inside the repository. GitHub's code search API requires a
/// token; without one a clear error is returned so the assistant can fall back
/// to the file tree and file reads.
pub async fn search_code(token: Option<&str>, repo: &GitHubRepo, query: &str) -> Result<Value, String> {
    let query = query.trim();
    if query.is_empty() {
        return Err("search query is required".to_string());
    }
    let token = token.map(|t| t.trim()).filter(|t| !t.is_empty());
    if token.is_none() {
        return Err(
            "GitHub code search requires a GitHub token (add one in AI settings); use github_tree and github_read_file instead"
                .to_string(),
        );
    }
    let q = format!("{} repo:{}", query, repo.full_name());
    let url = format!("{}/search/code?q={}&per_page={}", API_BASE, url_encode(&q), MAX_SEARCH_RESULTS);
    let resp = gh_get(token, &url, "application/vnd.github.text-match+json").await?;
    if !(200..300).contains(&resp.status) {
        return Err(map_http_error(&resp, token));
    }
    let data: Value = serde_json::from_str(&resp.text)
        .map_err(|e| sanitize(&format!("invalid GitHub search response: {}", e), token))?;
    let total_count = data.get("total_count").and_then(|v| v.as_u64()).unwrap_or(0);
    let mut results = Vec::new();
    if let Some(items) = data.get("items").and_then(|v| v.as_array()) {
        for item in items.iter().take(MAX_SEARCH_RESULTS) {
            let path = item.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let mut snippets = Vec::new();
            if let Some(matches) = item.get("text_matches").and_then(|v| v.as_array()) {
                for m in matches.iter().take(3) {
                    if let Some(fragment) = m.get("fragment").and_then(|v| v.as_str()) {
                        let clipped: String = fragment.chars().take(400).collect();
                        snippets.push(clipped);
                    }
                }
            }
            results.push(json!({"path": path, "snippets": snippets}));
        }
    }
    Ok(json!({
        "repo": repo.full_name(),
        "query": query,
        "total_count": total_count,
        "results": results,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_repository_urls() {
        let r = parse_repo("https://github.com/Envel-Experimental/HeliosLauncher").unwrap();
        assert_eq!(r.full_name(), "Envel-Experimental/HeliosLauncher");
        let r = parse_repo("https://github.com/owner/repo.git/").unwrap();
        assert_eq!(r.full_name(), "owner/repo");
        let r = parse_repo("owner/repo?tab=readme").unwrap();
        assert_eq!(r.full_name(), "owner/repo");
        let r = parse_repo("github.com/a.b/c_d-e").unwrap();
        assert_eq!(r.full_name(), "a.b/c_d-e");
        assert!(parse_repo("not a repo").is_none());
        assert!(parse_repo("owner/repo/extra").is_none());
        assert!(parse_repo("https://gitlab.com/owner/repo").is_none());
    }

    #[test]
    fn rejects_path_traversal() {
        assert_eq!(normalize_repo_path("src/main.rs").unwrap(), "src/main.rs");
        assert_eq!(normalize_repo_path("./src//main.rs").unwrap(), "src/main.rs");
        assert_eq!(normalize_repo_path("").unwrap(), "");
        assert!(normalize_repo_path("../etc/passwd").is_err());
        assert!(normalize_repo_path("src/../../etc/passwd").is_err());
        assert!(normalize_repo_path("/etc/passwd").is_err());
        assert!(normalize_repo_path("src\\main.rs").is_err());
    }

    #[test]
    fn skips_vendor_paths() {
        assert!(is_skipped_path("node_modules/foo/index.js", true));
        assert!(is_skipped_path("package-lock.json", true));
        assert!(is_skipped_path("dist/app.min.js", true));
        assert!(!is_skipped_path("src/main.rs", true));
        assert!(is_skipped_path("node_modules", false));
    }

    #[test]
    fn sanitizes_token_in_errors() {
        let msg = sanitize("failed with ghp_secret123 while requesting", Some("ghp_secret123"));
        assert!(!msg.contains("ghp_secret123"));
        assert!(msg.contains("***"));
    }
}
