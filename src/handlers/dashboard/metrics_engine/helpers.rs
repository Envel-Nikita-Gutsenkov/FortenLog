use super::*;
// ---------------------------------------------------------------------------
// Time bucket helpers
// ---------------------------------------------------------------------------

pub(super) fn bucket_key(date: NaiveDate, gran: Granularity) -> String {
    match gran {
        Granularity::Day => date.format("%Y-%m-%d").to_string(),
        Granularity::Week => date.format("%G-W%V").to_string(),
        Granularity::Month => date.format("%Y-%m").to_string(),
    }
}

/// Returns (bucket_key, first_date_in_bucket, last_date_in_bucket) for every
/// bucket touched by [from, to], in chronological order.
pub(super) fn bucket_info(from: NaiveDate, to: NaiveDate, gran: Granularity) -> Vec<(String, NaiveDate, NaiveDate)> {
    let mut out: Vec<(String, NaiveDate, NaiveDate)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut d = from;
    while d <= to {
        let key = bucket_key(d, gran);
        match index.get(&key) {
            Some(&i) => out[i].2 = d,
            None => {
                index.insert(key.clone(), out.len());
                out.push((key, d, d));
            }
        }
        d += Duration::days(1);
    }
    out
}

pub(super) fn date_to_utc_end(date: NaiveDate) -> DateTime<Utc> {
    date.and_hms_opt(23, 59, 59)
        .map(|ndt| ndt.and_utc())
        .unwrap_or_else(Utc::now)
}

// ---------------------------------------------------------------------------
// Parsing / formatting helpers
// ---------------------------------------------------------------------------

pub fn normalize_os_name(raw: Option<&str>) -> String {
    let s = raw.unwrap_or("").trim();
    if s.is_empty() {
        return "Не определено".to_string();
    }
    let l = s.to_ascii_lowercase();
    if l.contains("win") {
        "Windows".to_string()
    } else if l.contains("mac") || l.contains("darwin") || l.contains("osx") || l.contains("os x") {
        "macOS".to_string()
    } else if l.contains("linux") || l.contains("ubuntu") {
        "Linux".to_string()
    } else if l == "fedora" || l.contains("fedora") || l.contains("debian") || l.contains("arch") {
        // Preserve the reported distribution name (e.g. Fedora), it is useful
        // for the technical audience breakdown.
        if s.len() == 1 {
            s.to_ascii_uppercase()
        } else {
            let mut chars = s.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => s.to_string(),
            }
        }
    } else {
        let mut chars = s.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => s.to_string(),
        }
    }
}

/// Normalizes a Sentry release string like `FLauncher@3.2.0+a3160af` to `3.2.0`.
pub fn parse_sentry_version(rel: Option<&str>) -> Option<String> {
    let r = rel?.trim();
    if r.is_empty() {
        return None;
    }
    let after = r.split('@').nth(1).unwrap_or(r);
    let v = after.split('+').next().unwrap_or(after).trim();
    if v.is_empty() {
        None
    } else {
        Some(v.to_string())
    }
}

/// Parses RAM values such as `16GB`, `8 GB`, `512MB` or a byte count into bytes.
pub fn parse_ram_bytes(v: &Value) -> Option<i64> {
    if let Some(n) = v.as_i64() {
        return if n >= 0 { Some(n) } else { None };
    }
    if let Some(f) = v.as_f64() {
        return if f >= 0.0 { Some(f as i64) } else { None };
    }
    let s = v.as_str()?.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    let number: String = s
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect::<String>()
        .replace(',', ".");
    let n: f64 = number.parse().ok()?;
    if !n.is_finite() || n < 0.0 {
        return None;
    }
    let mult = if s.contains("tb") || s.contains("тб") {
        1024.0 * 1024.0 * 1024.0 * 1024.0
    } else if s.contains("gb") || s.contains("гб") || s.contains("gib") || s.contains("гиб") {
        1024.0 * 1024.0 * 1024.0
    } else if s.contains("mb") || s.contains("мб") || s.contains("mib") || s.contains("миб") {
        1024.0 * 1024.0
    } else if s.contains("kb") || s.contains("кб") {
        1024.0
    } else {
        // Bare number is assumed to be a byte count.
        1.0
    };
    Some((n * mult).round() as i64)
}

pub(super) fn json_u64(props: &Map<String, Value>, key: &str) -> Option<i64> {
    props.get(key).and_then(|v| {
        if let Some(n) = v.as_i64() {
            Some(n.max(0))
        } else if let Some(f) = v.as_f64() {
            if f.is_finite() && f >= 0.0 { Some(f as i64) } else { None }
        } else if let Some(s) = v.as_str() {
            s.trim().parse::<i64>().ok().map(|n| n.max(0))
        } else {
            None
        }
    })
}

pub(super) fn json_i64_any(props: &Map<String, Value>, key: &str) -> Option<i64> {
    props.get(key).and_then(|v| {
        if let Some(n) = v.as_i64() {
            Some(n)
        } else if let Some(f) = v.as_f64() {
            if f.is_finite() { Some(f as i64) } else { None }
        } else if let Some(s) = v.as_str() {
            s.trim().parse::<i64>().ok()
        } else {
            None
        }
    })
}

pub(super) fn json_string(props: &Map<String, Value>, key: &str) -> Option<String> {
    props.get(key).and_then(|v| {
        if let Some(s) = v.as_str() {
            if s.is_empty() { None } else { Some(s.to_string()) }
        } else {
            None
        }
    })
}

pub(super) fn set_string(props: &Map<String, Value>, key: &str) -> Option<String> {
    props
        .get("$set")
        .and_then(|v| v.as_object())
        .and_then(|m| m.get(key))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

/// Extracts launcher version carried directly by a PostHog event, if any.
pub fn parse_posthog_version(props: &Map<String, Value>) -> Option<String> {
    for key in ["launcher_version", "version", "to_version"] {
        if let Some(s) = json_string(props, key) {
            return Some(s);
        }
    }
    if let Some(s) = set_string(props, "launcher_version") {
        return Some(s);
    }
    None
}

pub fn is_version_event(name: &str) -> bool {
    matches!(name, "Launcher Loaded" | "Launcher First Launch" | "Launcher Updated")
}

pub(super) fn version_at(
    timeline: &HashMap<String, Vec<(DateTime<Utc>, String)>>,
    user: &str,
    ts: DateTime<Utc>,
) -> Option<String> {
    let list = timeline.get(user)?;
    let mut found: Option<String> = None;
    for (t, v) in list {
        if *t <= ts {
            found = Some(v.clone());
        } else {
            break;
        }
    }
    found
}

pub(super) fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> Vec<u64> {
        s.trim_start_matches('v')
            .split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse::<u64>().ok())
            .collect()
    };
    let va = parse(a);
    let vb = parse(b);
    if va.is_empty() && vb.is_empty() {
        return a.cmp(b);
    }
    let len = va.len().max(vb.len());
    for i in 0..len {
        let x = va.get(i).copied().unwrap_or(0);
        let y = vb.get(i).copied().unwrap_or(0);
        match x.cmp(&y) {
            std::cmp::Ordering::Equal => continue,
            other => return other,
        }
    }
    a.cmp(b)
}

pub(super) fn num(v: f64) -> Value {
    if !v.is_finite() {
        return Value::Null;
    }
    if (v - v.round()).abs() < 1e-9 && v.abs() < 9_007_199_254_740_992.0 {
        json!(v.round() as i64)
    } else {
        json!((v * 100.0).round() / 100.0)
    }
}

pub(super) fn opt_num(v: Option<f64>) -> Value {
    match v {
        Some(x) => num(x),
        None => Value::Null,
    }
}

pub(super) fn pct(part: f64, total: f64) -> Option<f64> {
    if total <= 0.0 || !total.is_finite() {
        None
    } else {
        Some(((part / total) * 100.0).clamp(0.0, 100.0))
    }
}

pub(super) fn format_ram_label(bytes: i64, lang: Lang) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    let (gb_unit, mb_unit, b_unit) = if lang == Lang::En {
        ("GB", "MB", "B")
    } else {
        ("ГБ", "МБ", "Б")
    };
    if bytes >= 1024 * 1024 * 1024 {
        let gb = bytes as f64 / GIB;
        if (gb - gb.round()).abs() < 0.05 {
            format!("{} {}", gb.round() as i64, gb_unit)
        } else {
            format!("{:.1} {}", gb, gb_unit)
        }
    } else if bytes >= 1024 * 1024 {
        format!("{} {}", (bytes as f64 / MIB).round() as i64, mb_unit)
    } else {
        format!("{} {}", bytes, b_unit)
    }
}

pub(super) fn count_map_to_values(keys: &[String], counts: &HashMap<String, i64>, existed: bool) -> HashMap<String, Value> {
    keys.iter()
        .map(|k| {
            let v = if existed {
                json!(counts.get(k).copied().unwrap_or(0))
            } else {
                Value::Null
            };
            (k.clone(), v)
        })
        .collect()
}

pub(super) fn series_entry(name: &str, keys: &[String], values: &HashMap<String, Value>) -> Value {
    let points: Vec<Value> = keys
        .iter()
        .map(|k| json!({"bucket": k, "value": values.get(k).cloned().unwrap_or(Value::Null)}))
        .collect();
    json!({ "name": name, "points": points })
}

pub(super) fn events_for_props<'a>(events: &'a [&'a TelemetryEvent], name: &str) -> Vec<&'a TelemetryEvent> {
    events.iter().copied().filter(|e| e.name == name).collect()
}

pub(super) fn active_user_set<'a>(events: &[&'a TelemetryEvent]) -> HashSet<&'a str> {
    events.iter().filter_map(|e| e.user.as_deref()).collect()
}


pub(super) fn filtered_events<'a>(dataset: &'a Dataset, filters: &DashboardFilters) -> Vec<&'a TelemetryEvent> {
    let mut out = Vec::new();
    for ev in &dataset.events {
        if let Some(ref os) = filters.os {
            if !os.is_empty() && ev.os != *os {
                continue;
            }
        }
        if let Some(ref ver) = filters.launcher_version {
            if !ver.is_empty() {
                let ev_ver = ev.version.clone().or_else(|| {
                    ev.user
                        .as_deref()
                        .and_then(|u| version_at(&dataset.version_timeline, u, ev.ts))
                });
                if ev_ver.as_deref() != Some(ver.as_str()) {
                    continue;
                }
            }
        }
        out.push(ev);
    }
    out
}

