//! Built-in FortenLog documentation for the AI assistant.
//!
//! The Documentation page (`ui/js/views/docs.js`) is the single source of truth
//! for user-facing docs (REST API, SDK integrations, UI guide, deployment,
//! troubleshooting). The assistant reads it through dedicated tools so answers
//! match the actual product instead of guesses. The HTML template is embedded
//! at compile time and converted to plain text once on first use.

use serde_json::{json, Value};
use std::sync::OnceLock;

const DOCS_SOURCE: &str = include_str!("../../../ui/js/views/docs.js");
const SECTION_MARKER: &str = "<div class=\"doc-section";
const DEFAULT_READ_CHARS: usize = 8000;
const MAX_READ_CHARS: usize = 16000;
const MAX_SEARCH_RESULTS: usize = 20;
const PRE_START: char = '\u{E000}';
const PRE_END: char = '\u{E001}';

pub struct DocSection {
    pub id: String,
    pub title: String,
    pub text: String,
}

fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut i = 0usize;
    let mut in_row = false;

    while i < html.len() {
        if html[i..].starts_with("<!--") {
            if let Some(end) = html[i..].find("-->") {
                i += end + 3;
                continue;
            }
        }
        if html[i..].starts_with('<') {
            let Some(end_rel) = html[i..].find('>') else {
                push_char(&mut out, '<');
                i += 1;
                continue;
            };
            let tag = &html[i..i + end_rel + 1];
            let lower = tag.to_ascii_lowercase();
            let name = tag_name(&lower);
            let after_tag = i + tag.len();

            // Container elements whose entire content is noise.
            if matches!(name, "svg" | "button" | "script" | "style" | "head") {
                let close = format!("</{}>", name);
                let rest_lower = html[after_tag..].to_ascii_lowercase();
                if let Some(pos) = rest_lower.find(&close) {
                    i = after_tag + pos + close.len();
                } else {
                    i = after_tag;
                }
                continue;
            }

            let closing = lower.starts_with("</");
            let self_closing = lower.ends_with("/>");
            match name {
                "br" | "hr" => out.push('\n'),
                "pre" => {
                    if closing {
                        out.push('\n');
                        out.push(PRE_END);
                        out.push('\n');
                    } else {
                        out.push('\n');
                        out.push(PRE_START);
                    }
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if !closing && !self_closing => {
                    let hashes = match name {
                        "h1" => "# ",
                        "h2" => "## ",
                        "h3" => "### ",
                        "h4" => "#### ",
                        "h5" => "##### ",
                        _ => "###### ",
                    };
                    ensure_newline(&mut out);
                    out.push_str(hashes);
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => out.push('\n'),
                "li" if !closing && !self_closing => {
                    ensure_newline(&mut out);
                    out.push_str("- ");
                }
                "p" | "tr" | "div" | "ul" | "ol" | "table" | "blockquote" | "li" => {
                    if !closing && !self_closing && name == "tr" {
                        in_row = false;
                    }
                    ensure_newline(&mut out);
                }
                "td" | "th" if !closing && !self_closing => {
                    if in_row {
                        out.push_str(" | ");
                    }
                    in_row = true;
                }
                _ => {}
            }
            i = after_tag;
            continue;
        }

        // Text node: decode the common HTML entities.
        if html[i..].starts_with('&') {
            if let Some(semi) = html[i..].find(';') {
                if semi > 0 && semi <= 12 {
                    if let Some(ch) = decode_entity(&html[i + 1..i + semi]) {
                        out.push(ch);
                        i += semi + 1;
                        continue;
                    }
                }
            }
        }
        let ch = html[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    normalize_text(&out)
}

fn push_char(out: &mut String, ch: char) {
    out.push(ch);
}

fn ensure_newline(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn tag_name(lower_tag: &str) -> &str {
    let inner = &lower_tag[1..lower_tag.len().saturating_sub(1)];
    let inner = inner.trim_start_matches('/');
    let end = inner
        .find(|c: char| c.is_whitespace() || c == '/')
        .unwrap_or(inner.len());
    &inner[..end]
}

fn decode_entity(entity: &str) -> Option<char> {
    match entity {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" | "#39" => Some('\''),
        "nbsp" => Some(' '),
        "mdash" => Some('—'),
        "ndash" => Some('–'),
        "hellip" => Some('…'),
        "rarr" => Some('→'),
        "larr" => Some('←'),
        "copy" => Some('©'),
        _ => {
            if let Some(hex) = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
                u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
            } else if let Some(dec) = entity.strip_prefix('#') {
                dec.parse::<u32>().ok().and_then(char::from_u32)
            } else {
                None
            }
        }
    }
}

fn normalize_text(raw: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut in_pre = false;
    for raw_line in raw.split('\n') {
        let (mut line, mut line_pre) = match raw_line.strip_prefix(PRE_START) {
            Some(rest) => (rest.to_string(), true),
            None => (raw_line.to_string(), in_pre),
        };
        if line.contains(PRE_END) {
            line = line.replace(PRE_END, "");
            line_pre = false;
        }
        if line_pre {
            lines.push(line.trim_end().to_string());
        } else {
            let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
            if collapsed.is_empty() {
                if lines.last().map(|l| !l.is_empty()).unwrap_or(false) {
                    lines.push(String::new());
                }
            } else {
                lines.push(collapsed);
            }
        }
        in_pre = line_pre;
    }
    while lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    lines.join("\n")
}

fn extract_title(section_html: &str) -> String {
    if let Some(h2_start) = section_html.find("<h2") {
        if let Some(open_end) = section_html[h2_start..].find('>') {
            let inner_start = h2_start + open_end + 1;
            if let Some(close_rel) = section_html[inner_start..].find("</h2>") {
                let inner = &section_html[inner_start..inner_start + close_rel];
                let plain = html_to_text(inner);
                let title = plain
                    .lines()
                    .map(|l| l.trim().trim_start_matches('#').trim())
                    .find(|l| !l.is_empty())
                    .unwrap_or("Documentation");
                return title.to_string();
            }
        }
    }
    "Documentation".to_string()
}

fn build_sections() -> Vec<DocSection> {
    let mut starts: Vec<usize> = Vec::new();
    let mut from = 0usize;
    while let Some(pos) = DOCS_SOURCE[from..].find(SECTION_MARKER) {
        let abs = from + pos;
        starts.push(abs);
        from = abs + SECTION_MARKER.len();
    }
    let mut sections = Vec::with_capacity(starts.len());
    for (idx, start) in starts.iter().copied().enumerate() {
        let next_start = starts.get(idx + 1).copied().unwrap_or_else(|| {
            DOCS_SOURCE[start..]
                .find("\n    `;")
                .map(|p| start + p)
                .unwrap_or(DOCS_SOURCE.len())
        });
        let slice = &DOCS_SOURCE[start..next_start];
        let Some(open_end) = slice.find('>') else {
            continue;
        };
        let opening_tag = &slice[..open_end];
        let Some(id_marker) = opening_tag.find("id=\"doc-") else {
            continue;
        };
        let id_start = id_marker + "id=\"doc-".len();
        let Some(id_end_rel) = opening_tag[id_start..].find('"') else {
            continue;
        };
        let id = opening_tag[id_start..id_start + id_end_rel].to_string();
        let title = extract_title(slice);
        let text = html_to_text(slice)
            .replace("\\${", "${")
            .replace("http://localhost:3000", "https://your.domain")
            .replace("http://127.0.0.1:3000", "https://your.domain")
            .replace("localhost:3000", "your.domain")
            .replace("127.0.0.1:3000", "your.domain");
        sections.push(DocSection { id, title, text });
    }
    sections
}

pub fn sections() -> &'static [DocSection] {
    static SECTIONS: OnceLock<Vec<DocSection>> = OnceLock::new();
    SECTIONS.get_or_init(build_sections)
}

pub fn find_section(id: &str) -> Option<&'static DocSection> {
    sections().iter().find(|s| s.id == id)
}

fn unknown_section_error(id: &str) -> String {
    let available: Vec<&str> = sections().iter().map(|s| s.id.as_str()).collect();
    format!(
        "unknown documentation section '{}'; valid sections: {}",
        id,
        available.join(", ")
    )
}

pub fn list_sections_json() -> Value {
    let items: Vec<Value> = sections()
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "title": s.title,
                "chars": s.text.chars().count(),
            })
        })
        .collect();
    json!({
        "sections": items,
        "hint": "Call read_docs with a section id to read it, or search_docs to find where a topic is covered.",
    })
}

pub fn read_section(id: &str, offset: usize, max_chars: usize) -> Result<Value, String> {
    let section = find_section(id.trim()).ok_or_else(|| unknown_section_error(id.trim()))?;
    let chars: Vec<char> = section.text.chars().collect();
    let total = chars.len();
    let offset = offset.min(total);
    let max_chars = if max_chars == 0 {
        DEFAULT_READ_CHARS
    } else {
        max_chars.clamp(200, MAX_READ_CHARS)
    };
    let end = (offset + max_chars).min(total);
    let content: String = chars[offset..end].iter().collect();
    let truncated = end < total;
    Ok(json!({
        "section": section.id,
        "title": section.title,
        "offset": offset,
        "total_chars": total,
        "truncated": truncated,
        "next_offset": if truncated { Value::from(end) } else { Value::Null },
        "content": content,
    }))
}

pub fn search_sections(
    query: &str,
    section_filter: Option<&str>,
    limit: usize,
) -> Result<Value, String> {
    let query = query.trim();
    if query.is_empty() {
        return Err("query is required".to_string());
    }
    if query.chars().count() > 200 {
        return Err("query is too long (max 200 characters)".to_string());
    }
    let filter = section_filter.map(str::trim).filter(|s| !s.is_empty());
    if let Some(id) = filter {
        if find_section(id).is_none() {
            return Err(unknown_section_error(id));
        }
    }
    let needle = query.to_lowercase();
    let needle_chars = needle.chars().count();
    let max_results = if limit == 0 {
        8
    } else {
        limit.min(MAX_SEARCH_RESULTS)
    };

    let mut results: Vec<Value> = Vec::new();
    'sections: for section in sections() {
        if let Some(id) = filter {
            if section.id != id {
                continue;
            }
        }
        let lower = section.text.to_lowercase();
        let chars: Vec<char> = section.text.chars().collect();
        let mut from = 0usize;
        loop {
            if from >= lower.len() {
                break;
            }
            let Some(pos) = lower[from..].find(&needle) else {
                break;
            };
            let byte_idx = from + pos;
            let char_offset = lower[..byte_idx].chars().count().min(chars.len());
            let start = char_offset.saturating_sub(160);
            let end = (char_offset + needle_chars + 240).min(chars.len());
            let raw: String = chars[start..end].iter().collect();
            let snippet = raw.split_whitespace().collect::<Vec<_>>().join(" ");
            results.push(json!({
                "section": section.id,
                "title": section.title,
                "offset": start,
                "snippet": snippet,
            }));
            if results.len() >= max_results {
                break 'sections;
            }
            from = byte_idx + needle.len().max(1);
            while from < lower.len() && !lower.is_char_boundary(from) {
                from += 1;
            }
        }
    }

    Ok(json!({
        "query": query,
        "count": results.len(),
        "results": results,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_sections_present_and_cover_integrations() {
        let ids: Vec<&str> = sections().iter().map(|s| s.id.as_str()).collect();
        for expected in [
            "quickstart",
            "overview",
            "ui-guide",
            "rest-api",
            "collecting-data",
            "dashboards",
            "ai-assistant",
            "analytics",
            "nextjs",
            "electron",
            "python",
            "java",
            "csharp",
            "go",
            "rust",
            "security",
            "databases",
            "monitoring",
            "deployment",
            "troubleshooting",
        ] {
            assert!(ids.contains(&expected), "missing doc section {expected}");
        }
        let all: String = sections()
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        for needle in [
            "Sentry",
            "PostHog",
            "Next.js",
            "Electron",
            "Python",
            "Java",
            "C#",
            "Go",
            "Rust",
            "/v1",
            "proxy_read_timeout",
        ] {
            assert!(all.contains(needle), "docs text missing {needle}");
        }
        assert!(!all.contains("<svg"), "svg markup leaked into docs text");
        assert!(!all.contains("<button"), "button markup leaked into docs text");
        assert!(!all.contains("localhost:3000"), "localhost placeholder leaked");
        assert!(!all.contains("</div>"), "html markup leaked into docs text");
        for s in sections() {
            assert!(!s.title.is_empty(), "section {} has empty title", s.id);
            assert!(s.text.chars().count() > 200, "section {} is too short", s.id);
        }
    }

    #[test]
    fn read_section_supports_pagination_and_rejects_unknown() {
        let full = read_section("rest-api", 0, 2000).unwrap();
        let total = full["total_chars"].as_u64().unwrap() as usize;
        assert!(total > 2000);
        assert_eq!(full["truncated"], json!(true));
        let next = full["next_offset"].as_u64().unwrap() as usize;
        assert_eq!(next, 2000);
        let second = read_section("rest-api", next, 2000).unwrap();
        assert_eq!(second["offset"], json!(2000));
        assert_ne!(full["content"], second["content"]);

        let err = read_section("does-not-exist", 0, 2000).unwrap_err();
        assert!(err.contains("unknown documentation section"));
        assert!(err.contains("troubleshooting"));
    }

    #[test]
    fn search_sections_finds_topics_and_filters() {
        let res = search_sections("proxy_read_timeout", None, 10).unwrap();
        assert!(res["count"].as_u64().unwrap() >= 1);
        let results = res["results"].as_array().unwrap();
        assert!(results.iter().any(|r| r["section"] == "troubleshooting"
            || r["section"] == "deployment"));
        assert!(results[0]["snippet"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("proxy_read_timeout"));

        let filtered = search_sections("Sentry", Some("python"), 5).unwrap();
        let arr = filtered["results"].as_array().unwrap();
        assert!(!arr.is_empty());
        assert!(arr.iter().all(|r| r["section"] == "python"));

        assert!(search_sections("  ", None, 5).is_err());
        assert!(search_sections("Sentry", Some("nope"), 5).is_err());
    }
}
