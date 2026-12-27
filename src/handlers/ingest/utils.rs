use serde_json::Value;
use sha2::{Sha256, Digest};

pub fn calculate_hash(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    format!("{:x}", hasher.finalize())
}

/// Validates a two-letter ISO country code supplied by an edge proxy or the
/// client geo context. Returns `None` for missing/invalid values instead of
/// inventing a location from the IP address.
pub fn normalize_country_code(raw: Option<&str>) -> Option<String> {
    let code = raw?.trim().to_ascii_uppercase();
    if code.len() == 2
        && code.chars().all(|c| c.is_ascii_alphabetic())
        && code != "XX"
        && code != "T1"
    {
        Some(code)
    } else {
        None
    }
}

/// Resolves a coarse country code from an explicit geo value (payload context)
/// or a trusted edge header (Cloudflare / reverse proxy). Never derives a fake
/// location from the IP hash.
pub fn resolve_region(
    headers: Option<&axum::http::HeaderMap>,
    explicit: Option<&str>,
) -> Option<String> {
    if let Some(code) = normalize_country_code(explicit) {
        return Some(code);
    }
    let headers = headers?;
    for name in ["cf-ipcountry", "x-country-code", "x-geoip-country"] {
        if let Some(value) = headers.get(name).and_then(|v| v.to_str().ok()) {
            if let Some(code) = normalize_country_code(Some(value)) {
                return Some(code);
            }
        }
    }
    None
}

pub fn mask_os_paths(text: &str) -> String {
    let mut result = text.to_string();

    // Mask Windows \Users\<Name>\
    let mut search_start = 0;
    while let Some(idx) = result[search_start..].find("\\Users\\") {
        let absolute_idx = search_start + idx;
        let start = absolute_idx + 7;
        if let Some(end) = result[start..].find('\\') {
            result.replace_range(start..start+end, "***");
            search_start = start + 3;
        } else {
            result.replace_range(start.., "***");
            break;
        }
    }
    // Mask macOS /Users/<Name>/
    let mut search_start = 0;
    while let Some(idx) = result[search_start..].find("/Users/") {
        let absolute_idx = search_start + idx;
        let start = absolute_idx + 7;
        if let Some(end) = result[start..].find('/') {
            result.replace_range(start..start+end, "***");
            search_start = start + 3;
        } else {
            result.replace_range(start.., "***");
            break;
        }
    }
    result
}

pub fn strip_pii(value: &mut Value) {
    if let Value::Object(map) = value {
        let pii_keys = ["password", "token", "secret", "email", "user_name", "full_name", "api_key"];
        for key in pii_keys {
            map.remove(key);
        }
        for v in map.values_mut() {
            strip_pii(v);
        }
    } else if let Value::Array(arr) = value {
        for v in arr.iter_mut() {
            strip_pii(v);
        }
    } else if let Value::String(s) = value {
        if s.contains("\\Users\\") || s.contains("/Users/") {
            *value = Value::String(mask_os_paths(s));
        }
    }
}

pub fn strip_volatile_analytics_fields(value: &mut Value) {
    if let Value::Object(map) = value {
        // Remove high-cardinality or volatile fields that break aggregation
        let volatile_keys = ["timestamp", "$time", "distinct_id", "session_id", "$session_id", "launcher_data_path", "ip", "uuid"];
        for key in volatile_keys {
            map.remove(key);
        }

        map.retain(|_, v| !v.is_null());

        for v in map.values_mut() {
            strip_volatile_analytics_fields(v);
        }
    } else if let Value::Array(arr) = value {
        for v in arr.iter_mut() {
            strip_volatile_analytics_fields(v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_mask_os_paths() {
        let windows_path = "Error in C:\\Users\\User\\AppData\\Local\\Game\\config.json";
        assert_eq!(mask_os_paths(windows_path), "Error in C:\\Users\\***\\AppData\\Local\\Game\\config.json");

        let mac_path = "Failed at /Users/AdminUser/Library/Application Support/";
        assert_eq!(mask_os_paths(mac_path), "Failed at /Users/***/Library/Application Support/");

        let safe_path = "/var/log/syslog";
        assert_eq!(mask_os_paths(safe_path), "/var/log/syslog");
    }

    #[test]
    fn test_strip_pii() {
        let mut data = json!({
            "password": "secret_password",
            "email": "user@example.com",
            "safe_field": "hello",
            "file_path": "C:\\Users\\Bob\\Downloads\\test.txt",
            "nested": {
                "token": "12345",
                "nested_path": "/Users/Alice/Desktop/file.png"
            }
        });

        strip_pii(&mut data);

        assert_eq!(data["password"], serde_json::Value::Null);
        assert_eq!(data["email"], serde_json::Value::Null);
        assert_eq!(data["safe_field"], "hello");
        assert_eq!(data["file_path"], "C:\\Users\\***\\Downloads\\test.txt");
        assert_eq!(data["nested"]["token"], serde_json::Value::Null);
        assert_eq!(data["nested"]["nested_path"], "/Users/***/Desktop/file.png");
    }

    #[test]
    fn test_strip_volatile_analytics_fields() {
        let mut data = json!({
            "event": "button_click",
            "timestamp": "2023-10-01T12:00:00Z",
            "ip": "192.168.1.1",
            "distinct_id": "user_123",
            "properties": {
                "button_name": "checkout",
                "$session_id": "sess_abc123"
            }
        });

        strip_volatile_analytics_fields(&mut data);

        assert_eq!(data["event"], "button_click");
        assert_eq!(data["timestamp"], serde_json::Value::Null);
        assert_eq!(data["ip"], serde_json::Value::Null);
        assert_eq!(data["distinct_id"], serde_json::Value::Null);
        assert_eq!(data["properties"]["button_name"], "checkout");
        assert_eq!(data["properties"]["$session_id"], serde_json::Value::Null);
    }

    #[test]
    fn test_normalize_os_and_browser() {
        assert_eq!(normalize_os(Some("darwin".into())).as_deref(), Some("macOS"));
        assert_eq!(normalize_os(Some("Windows 11".into())).as_deref(), Some("Windows"));
        assert_eq!(normalize_os(Some("Ubuntu 24.04".into())).as_deref(), Some("Linux"));
        // Electron is a runtime, not an OS.
        assert_eq!(normalize_os(Some("Electron/30.0".into())), None);
        assert_eq!(normalize_os(Some("Electron (Linux)".into())).as_deref(), Some("Linux"));

        assert_eq!(normalize_browser(Some("Electron/30.1".into())).as_deref(), Some("Electron"));
        assert_eq!(normalize_browser(Some("Chrome/124".into())).as_deref(), Some("Chrome"));
        assert_eq!(normalize_browser(Some("Edg/124".into())).as_deref(), Some("Edge"));
        assert_eq!(normalize_browser(Some("  ".into())), None);

        assert_eq!(normalize_country_code(Some("de")).as_deref(), Some("DE"));
        assert_eq!(normalize_country_code(Some("XX")), None);
        assert_eq!(normalize_country_code(Some("T1")), None);
    }
}

pub fn normalize_os(os: Option<String>) -> Option<String> {
    let raw = match os {
        Some(ref s) => s.trim(),
        None => return None,
    };
    if raw.is_empty() {
        return None;
    }
    let os_str = raw.to_ascii_lowercase();
    if os_str.contains("darwin")
        || os_str.contains("mac")
        || os_str.contains("os x")
        || os_str.contains("osx")
        || os_str.contains("apple")
    {
        Some("macOS".to_string())
    } else if os_str == "win"
        || os_str.starts_with("win")
        || os_str.contains("windows")
    {
        Some("Windows".to_string())
    } else if os_str.contains("linux")
        || os_str.contains("ubuntu")
        || os_str.contains("debian")
        || os_str.contains("fedora")
        || os_str.contains("centos")
        || os_str.contains("red hat")
        || os_str.contains("rhel")
        || os_str.contains("arch")
        || os_str.contains("manjaro")
        || os_str.contains("mint")
        || os_str.contains("suse")
        || os_str.contains("gentoo")
        || os_str.contains("alpine")
        || os_str.contains("kali")
        || os_str.contains("rocky")
        || os_str.contains("almalinux")
        || os_str.contains("nixos")
        || os_str.contains("raspbian")
        || os_str.contains("pop!_os")
    {
        Some("Linux".to_string())
    } else if os_str.contains("android") {
        Some("Android".to_string())
    } else if os_str.contains("ios") || os_str.contains("iphone") || os_str.contains("ipad") {
        Some("iOS".to_string())
    } else if os_str.contains("chromeos") || os_str.contains("chrome os") {
        Some("ChromeOS".to_string())
    } else if os_str.contains("electron") {
        // Electron is a runtime, not an operating system; don't surface it as an OS.
        None
    } else {
        let mut chars = raw.chars();
        match chars.next() {
            None => None,
            Some(f) => Some(f.to_uppercase().collect::<String>() + chars.as_str()),
        }
    }
}

/// Canonicalizes browser names reported by SDKs. Electron reports separate
/// renderer/main process names (and sometimes a bare Chromium name), which
/// should collapse into a single `Electron` entry.
pub fn normalize_browser(browser: Option<String>) -> Option<String> {
    let raw = browser?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("electron") {
        return Some("Electron".to_string());
    }
    if lower.contains("edge") || lower.contains("edg") {
        return Some("Edge".to_string());
    }
    if lower.contains("opera") || lower.starts_with("opr") {
        return Some("Opera".to_string());
    }
    if lower.contains("firefox") || lower.contains("fxios") {
        return Some("Firefox".to_string());
    }
    if lower.contains("safari") && !lower.contains("chrome") {
        return Some("Safari".to_string());
    }
    if lower.contains("chrome") || lower.contains("chromium") {
        return Some("Chrome".to_string());
    }
    if lower.contains("samsung") {
        return Some("Samsung Internet".to_string());
    }
    if lower.contains("msie") || lower.contains("internet explorer") {
        return Some("Internet Explorer".to_string());
    }
    Some(trimmed.to_string())
}

/// Extracts a release/version string from analytics event properties.
///
/// Product-agnostic heuristics: explicit `$release`, `app_version`, `version`
/// win; otherwise the first non-internal `*_version` property is used. Build
/// metadata properties such as `from_version`/`to_version` are ignored so a
/// version update event does not claim the old/new version as the current one.
pub fn extract_release(properties: Option<&serde_json::Value>) -> Option<String> {
    let props = properties?;
    for key in ["$release", "app_version", "version"] {
        if let Some(value) = props.get(key).and_then(|v| v.as_str()) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    if let Some(obj) = props.as_object() {
        for (key, value) in obj {
            let lower = key.to_ascii_lowercase();
            if !lower.ends_with("_version") {
                continue;
            }
            if lower.starts_with('$')
                || lower.starts_with("from_")
                || lower.starts_with("to_")
                || lower.contains("lib")
                || lower.contains("os_")
                || lower.contains("sdk")
            {
                continue;
            }
            if let Some(raw) = value.as_str() {
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}

/// Normalizes release identifiers like `Product@1.2.3+build` to `1.2.3`.
pub fn normalize_release_version(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let after_at = trimmed.rsplit('@').next().unwrap_or(trimmed);
    let core = after_at
        .split(['+', ' '])
        .next()
        .unwrap_or(after_at)
        .trim();
    if core.is_empty() {
        trimmed.to_string()
    } else {
        core.to_string()
    }
}

pub fn get_client_ip(headers: &axum::http::HeaderMap, socket_addr: &std::net::SocketAddr) -> String {
    crate::middleware::client_ip::client_ip_from_parts(headers, Some(socket_addr.ip())).to_string()
}

/// Approximate memory cost of an event buffered in the ingestion channel.
pub const QUEUE_EVENT_OVERHEAD_BYTES: usize = 256;

pub fn event_queue_cost(event: &crate::models::TelemetryEvent) -> usize {
    event.payload.len().saturating_add(QUEUE_EVENT_OVERHEAD_BYTES)
}

/// Enqueue an event while respecting both the channel capacity and the byte
/// budget. Returns `false` when the system is overloaded (caller should shed
/// load with HTTP 429 instead of growing memory unboundedly).
pub fn enqueue_event(state: &crate::handlers::ingest::AppState, event: crate::models::TelemetryEvent) -> bool {
    let cost = event_queue_cost(&event);
    if !state.metrics.try_reserve_queue_bytes(cost) {
        return false;
    }
    if state.ingest_tx.try_send(event).is_ok() {
        true
    } else {
        state.metrics.release_queue_bytes(cost);
        false
    }
}

/// Overload / rate-limit response with a `Retry-After` hint and connection close.
pub fn too_many_requests(retry_after_secs: u64) -> axum::response::Response {
    use axum::response::IntoResponse;
    let mut response = (
        axum::http::StatusCode::TOO_MANY_REQUESTS,
        [("Connection", "close")],
    )
        .into_response();
    if let Ok(value) = axum::http::HeaderValue::from_str(&retry_after_secs.to_string()) {
        response
            .headers_mut()
            .insert(axum::http::header::RETRY_AFTER, value);
    }
    response
}
