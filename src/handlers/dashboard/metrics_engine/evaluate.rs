use super::*;
use serde_json::Value;

// ---------------------------------------------------------------------------
// Generic evaluation of a configured metric
// ---------------------------------------------------------------------------

/// Evaluates a configured metric by id. Returns `None` only when the metric is
/// not present in the config.
pub fn evaluate(
    dataset: &Dataset,
    config: &DashboardConfig,
    metric_id: &str,
    params: &MetricParams,
) -> Option<Value> {
    let metric = config.find_metric(metric_id)?;
    Some(evaluate_metric(dataset, config, metric, params))
}

pub fn evaluate_metric(
    dataset: &Dataset,
    config: &DashboardConfig,
    metric: &MetricConfig,
    params: &MetricParams,
) -> Value {
    let from = params.from;
    let to = params.to;
    let gran = params.granularity;
    let keys: Vec<String> = bucket_info(from, to, gran).into_iter().map(|b| b.0).collect();
    let bounds: HashMap<String, (NaiveDate, NaiveDate)> = bucket_info(from, to, gran)
        .into_iter()
        .map(|(k, a, b)| (k, (a, b)))
        .collect();
    let events = filtered_events(dataset, &params.filters);

    let query_kind = match metric.query {
        QueryConfig::UniqueUsers(_)
        | QueryConfig::CurrentVersionShare(_)
        | QueryConfig::PercentOfSum(_)
        | QueryConfig::ErrorFreeUsers(_) => "kpi",
        QueryConfig::UniqueUsersSeries(_)
        | QueryConfig::NewReturning(_)
        | QueryConfig::CountSeries(_)
        | QueryConfig::RatioSeries(_)
        | QueryConfig::VersionTimeline(_)
        | QueryConfig::CumulativeDelta(_)
        | QueryConfig::SumSeries(_) => "timeseries",
        QueryConfig::Funnel(_) => "funnel",
        QueryConfig::Retention(_) | QueryConfig::Distribution(_) => "table",
        QueryConfig::LatestDistribution(_) | QueryConfig::SumRows(_) => "distribution",
        QueryConfig::PairedOutcomes(_) => "outcomes",
        QueryConfig::Stats(_) => "stats",
    };
    let kind = effective_kind(metric, query_kind);
    let chart = effective_chart(metric, kind);

    let body = match &metric.query {
        QueryConfig::UniqueUsers(q) => eval_unique_users(dataset, &events, q, params),
        QueryConfig::UniqueUsersSeries(q) => {
            eval_unique_users_series(dataset, &events, q, metric, params, &keys)
        }
        QueryConfig::NewReturning(q) => {
            eval_new_returning(dataset, &events, q, params, &keys, &bounds)
        }
        QueryConfig::CountSeries(q) => {
            eval_count_series(dataset, &events, q, metric, params, &keys)
        }
        QueryConfig::RatioSeries(q) => {
            eval_ratio_series(dataset, &events, q, params, &keys)
        }
        QueryConfig::Funnel(q) => eval_funnel(dataset, &events, q, params),
        QueryConfig::Retention(q) => eval_retention(dataset, &events, q, params),
        QueryConfig::LatestDistribution(q) => {
            eval_latest_distribution(dataset, &events, q, params)
        }
        QueryConfig::Distribution(q) => eval_distribution(dataset, &events, q, params),
        QueryConfig::VersionTimeline(q) => {
            eval_version_timeline(dataset, &events, q, params, &keys, &bounds)
        }
        QueryConfig::CurrentVersionShare(q) => {
            eval_current_version_share(dataset, &events, q, params)
        }
        QueryConfig::PairedOutcomes(q) => eval_paired_outcomes(dataset, &events, q, params),
        QueryConfig::CumulativeDelta(q) => {
            eval_cumulative_delta(dataset, &events, q, params, &keys)
        }
        QueryConfig::SumSeries(q) => eval_sum_series(dataset, &events, q, metric, params, &keys),
        QueryConfig::SumRows(q) => eval_sum_rows(dataset, &events, q, params),
        QueryConfig::PercentOfSum(q) => eval_percent_of_sum(dataset, &events, q, params),
        QueryConfig::Stats(q) => eval_stats(dataset, &events, q, params),
        QueryConfig::ErrorFreeUsers(q) => eval_error_free_users(dataset, &events, q, params),
    };

    let (title, description, formula, section) = localized_metric(metric, config, params.lang);
    let mut result = json!({
        "metric": metric.id,
        "title": title,
        "section": section,
        "description": description,
        "formula": formula,
        "unit": metric.unit,
        "kind": kind,
        "chart": chart,
        "granularity": gran.as_str(),
        "from": from.format("%Y-%m-%d").to_string(),
        "to": to.format("%Y-%m-%d").to_string(),
        "lang": params.lang.as_str(),
    });

    if let (Some(base), Some(body_obj)) = (result.as_object_mut(), body.as_object()) {
        for (k, v) in body_obj {
            if k == "meta" {
                // Merge meta and add the configured static note (if not overridden).
                let mut meta = base
                    .get("meta")
                    .and_then(|m| m.as_object())
                    .cloned()
                    .unwrap_or_default();
                if let Some(new_meta) = v.as_object() {
                    for (mk, mv) in new_meta {
                        meta.insert(mk.clone(), mv.clone());
                    }
                }
                if let Some(note) = &metric.note {
                    let text = note.pick(params.lang);
                    if !text.is_empty() {
                        meta.entry("note".to_string()).or_insert_with(|| json!(text));
                    }
                }
                base.insert("meta".to_string(), Value::Object(meta));
            } else {
                base.insert(k.clone(), v.clone());
            }
        }
    }
    result
}

// ---------------------------------------------------------------------------
// Field / dimension / selector resolution
// ---------------------------------------------------------------------------

fn prop_key(field: &str) -> Option<&str> {
    field
        .strip_prefix("prop:")
        .or_else(|| field.strip_prefix("$set:"))
        .or_else(|| field.strip_prefix("set:"))
}

fn field_json(ev: &TelemetryEvent, field: &str) -> Option<Value> {
    match field {
        "name" => Some(json!(ev.name)),
        "kind" => Some(json!(ev.kind.as_str())),
        "os" => Some(json!(ev.os)),
        "user" => ev.user.as_ref().map(|u| json!(u)),
        "version" => ev.version.as_ref().map(|v| json!(v)),
        "arch" => ev.arch.as_ref().map(|v| json!(v)),
        "os_version" => ev.os_version.as_ref().map(|v| json!(v)),
        "ram_bytes" => ev.ram_bytes.map(|b| json!(b)),
        other => {
            if let Some(key) = prop_key(other) {
                let key = key.trim_start_matches('$');
                if other.starts_with("prop:") {
                    ev.props.get(key).cloned()
                } else {
                    ev.props
                        .get("$set")
                        .and_then(|v| v.as_object())
                        .and_then(|m| m.get(key))
                        .cloned()
                        .or_else(|| ev.props.get(key).cloned())
                }
            } else {
                // Bare field names fall back to a payload property.
                ev.props.get(other).cloned()
            }
        }
    }
}

fn field_string(ev: &TelemetryEvent, field: &str) -> Option<String> {
    field_json(ev, field).and_then(|v| match v {
        Value::String(s) if !s.is_empty() => Some(s),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    })
}

fn value_eq(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Number(a), Value::String(s)) => {
            s.trim().parse::<f64>().ok().and_then(|b| a.as_f64().map(|a| a == b)).unwrap_or(false)
        }
        (Value::String(a), Value::Number(b)) => {
            a.trim().parse::<f64>().ok().and_then(|a| b.as_f64().map(|b| a == b)).unwrap_or(false)
        }
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::String(a), Value::String(b)) => a == b,
        _ => actual == expected || (actual.is_null() && expected.is_null()),
    }
}

fn value_as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn matches_condition(ev: &TelemetryEvent, cond: &WhereClause) -> bool {
    let actual = field_json(ev, &cond.field);
    match cond.op.as_str() {
        "exists" => actual
            .as_ref()
            .map(|v| match v {
                Value::Null => false,
                Value::String(s) => !s.is_empty(),
                _ => true,
            })
            .unwrap_or(false),
        "not_exists" => !matches_condition(
            ev,
            &WhereClause { field: cond.field.clone(), op: "exists".into(), value: Value::Null },
        ),
        "eq" => actual.as_ref().map(|a| value_eq(a, &cond.value)).unwrap_or(false),
        "ne" => actual.as_ref().map(|a| !value_eq(a, &cond.value)).unwrap_or(true),
        "gt" | "gte" | "lt" | "lte" => match (
            actual.as_ref().and_then(value_as_f64),
            value_as_f64(&cond.value),
        ) {
            (Some(a), Some(b)) => match cond.op.as_str() {
                "gt" => a > b,
                "gte" => a >= b,
                "lt" => a < b,
                "lte" => a <= b,
                _ => false,
            },
            _ => false,
        },
        "in" => cond
            .value
            .as_array()
            .map(|list| actual.as_ref().map(|a| list.iter().any(|x| value_eq(a, x))).unwrap_or(false))
            .unwrap_or(false),
        "contains" => {
            let needle = cond.value.as_str().unwrap_or("").to_lowercase();
            let hay = actual
                .as_ref()
                .and_then(|v| v.as_str().map(|s| s.to_lowercase()))
                .unwrap_or_default();
            !needle.is_empty() && hay.contains(&needle)
        }
        _ => false,
    }
}

fn selector_matches(ev: &TelemetryEvent, sel: &Selector) -> bool {
    let any_event = sel.events.is_empty() || sel.events.iter().any(|e| e == "*");
    if !any_event && !sel.events.iter().any(|e| e == &ev.name) {
        return false;
    }
    if let Some(kind) = sel.event_kind.as_deref() {
        if kind != ev.kind.as_str() {
            return false;
        }
    }
    sel.conditions.iter().all(|c| matches_condition(ev, c))
}

fn selected<'a>(dataset: &'a Dataset, events: &[&'a TelemetryEvent], sel: &Selector) -> Vec<&'a TelemetryEvent> {
    let _ = dataset;
    events.iter().copied().filter(|e| selector_matches(e, sel)).collect()
}

fn dimension_part(ev: &TelemetryEvent, part: &str) -> Option<String> {
    let part = part.trim();
    match part {
        "ram_bytes" | "ram" => ev.ram_bytes.map(|b| b.to_string()),
        other => field_string(ev, other),
    }
}

fn dimension_value(ev: &TelemetryEvent, dimension: &str) -> Option<String> {
    let parts: Vec<&str> = dimension.split('+').collect();
    if parts.len() == 1 {
        return dimension_part(ev, parts[0]);
    }
    let vals: Vec<String> = parts.iter().filter_map(|p| dimension_part(ev, p)).collect();
    if vals.is_empty() {
        None
    } else {
        Some(vals.join(" "))
    }
}

fn formatted_dimension(raw: &str, format: Option<&str>, lang: Lang) -> String {
    if format == Some("bytes") {
        if let Ok(bytes) = raw.parse::<i64>() {
            if bytes > 0 {
                return format_ram_label(bytes, lang);
            }
        }
    }
    raw.to_string()
}

fn dim_label(ev: &TelemetryEvent, dimension: &str, fmt: Option<&str>, lang: Lang, unknown: &str) -> String {
    match dimension_value(ev, dimension) {
        Some(v) => formatted_dimension(&v, fmt, lang),
        None => unknown.to_string(),
    }
}

fn is_empty_label(l: &str) -> bool {
    l.is_empty() || l == "Неизвестно" || l == "Unknown"
}

fn any_events(events: &[&TelemetryEvent]) -> bool {
    !events.is_empty()
}

// ---------------------------------------------------------------------------
// Query implementations
// ---------------------------------------------------------------------------

fn eval_unique_users(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &UniqueUsersQuery,
    params: &MetricParams,
) -> Value {
    let sel = selected(dataset, events, &q.selector);
    let scoped: Vec<&TelemetryEvent> = match q.window_days {
        Some(days) if days > 0 => {
            let start = params.to - Duration::days(days - 1);
            sel.into_iter().filter(|e| e.date >= start && e.date <= params.to).collect()
        }
        _ => sel,
    };
    let users = active_user_set(&scoped);
    let value = if any_events(events) { json!(users.len()) } else { Value::Null };
    let mut out = json!({ "value": value });
    if let Some(days) = q.window_days {
        out["meta"] = json!({ "window_days": days });
    }
    out
}

fn eval_unique_users_series(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &SelectorQuery,
    metric: &MetricConfig,
    params: &MetricParams,
    keys: &[String],
) -> Value {
    let sel = selected(dataset, events, &q.selector);
    let has_events = any_events(events);
    let mut sets: HashMap<String, HashSet<&str>> = HashMap::new();
    for ev in &sel {
        if let Some(u) = ev.user.as_deref() {
            let k = bucket_key(ev.date, params.granularity);
            sets.entry(k).or_default().insert(u);
        }
    }
    let counts: HashMap<String, i64> = sets.iter().map(|(k, s)| (k.clone(), s.len() as i64)).collect();
    let values = count_map_to_values(keys, &counts, has_events);
    let label = q
        .label
        .as_ref()
        .map(|l| l.pick(params.lang).to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| metric.title.pick(params.lang).to_string());
    json!({ "series": [series_entry(&label, keys, &values)] })
}

fn eval_new_returning(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &SelectorQuery,
    params: &MetricParams,
    keys: &[String],
    bounds: &HashMap<String, (NaiveDate, NaiveDate)>,
) -> Value {
    let is_en = params.lang == Lang::En;
    let sel = selected(dataset, events, &q.selector);
    let has_events = any_events(events);
    let mut new_sets: HashMap<String, HashSet<&str>> = HashMap::new();
    let mut ret_sets: HashMap<String, HashSet<&str>> = HashMap::new();
    for ev in &sel {
        let Some(u) = ev.user.as_deref() else { continue };
        let Some(fs) = dataset.first_seen.get(u).copied() else { continue };
        let k = bucket_key(ev.date, params.granularity);
        let Some((b_start, b_end)) = bounds.get(&k) else { continue };
        if fs >= *b_start && fs <= *b_end {
            new_sets.entry(k).or_default().insert(u);
        } else if fs < *b_start {
            ret_sets.entry(k).or_default().insert(u);
        }
    }
    let new_counts: HashMap<String, i64> = new_sets.iter().map(|(k, s)| (k.clone(), s.len() as i64)).collect();
    let ret_counts: HashMap<String, i64> = ret_sets.iter().map(|(k, s)| (k.clone(), s.len() as i64)).collect();
    let new_vals = count_map_to_values(keys, &new_counts, has_events);
    let ret_vals = count_map_to_values(keys, &ret_counts, has_events);
    json!({
        "series": [
            series_entry(if is_en { "New" } else { "Новые" }, keys, &new_vals),
            series_entry(if is_en { "Returning" } else { "Вернувшиеся" }, keys, &ret_vals),
        ],
    })
}

fn count_series_by_bucket(
    events: &[&TelemetryEvent],
    sel: &Selector,
    _keys: &[String],
    gran: Granularity,
) -> HashMap<String, i64> {
    let mut counts: HashMap<String, i64> = HashMap::new();
    for ev in events {
        if selector_matches(ev, sel) {
            *counts.entry(bucket_key(ev.date, gran)).or_insert(0) += 1;
        }
    }
    counts
}

fn eval_count_series(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &CountSeriesQuery,
    metric: &MetricConfig,
    params: &MetricParams,
    keys: &[String],
) -> Value {
    let has_events = any_events(events);
    if q.series.is_empty() {
        let counts = count_series_by_bucket(events, &q.selector, keys, params.granularity);
        let values = count_map_to_values(keys, &counts, has_events);
        let label = metric.title.pick(params.lang).to_string();
        return json!({ "series": [series_entry(&label, keys, &values)] });
    }
    let mut series = Vec::new();
    for item in &q.series {
        let label = item.label.pick(params.lang).to_string();
        if item.no_data {
            let nulls: HashMap<String, Value> = keys.iter().map(|k| (k.clone(), Value::Null)).collect();
            series.push(series_entry(&label, keys, &nulls));
            continue;
        }
        let mut conditions = q.selector.conditions.clone();
        conditions.extend(item.conditions.clone());
        let sel = Selector {
            events: if item.events.is_empty() {
                q.selector.events.clone()
            } else {
                item.events.clone()
            },
            event_kind: item.event_kind.clone().or_else(|| q.selector.event_kind.clone()),
            conditions,
        };
        let counts = count_series_by_bucket(events, &sel, keys, params.granularity);
        let values = count_map_to_values(keys, &counts, has_events);
        series.push(series_entry(&label, keys, &values));
    }
    let _ = dataset;
    json!({ "series": series })
}

fn eval_ratio_series(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &RatioSeriesQuery,
    params: &MetricParams,
    keys: &[String],
) -> Value {
    let num_sel = selected(dataset, events, &q.numerator);
    let den_sel = selected(dataset, events, &q.denominator);
    let has_events = any_events(events);
    let mut counts: HashMap<String, i64> = HashMap::new();
    for ev in &num_sel {
        *counts.entry(bucket_key(ev.date, params.granularity)).or_insert(0) += 1;
    }
    let mut users: HashMap<String, HashSet<&str>> = HashMap::new();
    for ev in &den_sel {
        if let Some(u) = ev.user.as_deref() {
            users.entry(bucket_key(ev.date, params.granularity)).or_default().insert(u);
        }
    }
    let values: HashMap<String, Value> = keys
        .iter()
        .map(|k| {
            let c = counts.get(k).copied().unwrap_or(0);
            let u = users.get(k).map(|s| s.len()).unwrap_or(0);
            let v = if !has_events || u == 0 { Value::Null } else { num(c as f64 / u as f64) };
            (k.clone(), v)
        })
        .collect();
    let label = q
        .label
        .as_ref()
        .map(|l| l.pick(params.lang).to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_default();
    json!({ "series": [series_entry(&label, keys, &values)] })
}

fn eval_funnel(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &FunnelQuery,
    params: &MetricParams,
) -> Value {
    let is_en = params.lang == Lang::En;
    let steps: Vec<(String, Vec<&TelemetryEvent>)> = q
        .steps
        .iter()
        .map(|s| (s.label.pick(params.lang).to_string(), selected(dataset, events, &s.selector)))
        .collect();
    if steps.is_empty() {
        return json!({ "funnel": [], "value": Value::Null, "meta": { "no_data": true } });
    }

    // Collect per-user ordered event timestamps for every step.
    let mut per_user: HashMap<&str, Vec<(DateTime<Utc>, usize)>> = HashMap::new();
    for (idx, (_, list)) in steps.iter().enumerate() {
        for ev in list {
            if let Some(u) = ev.user.as_deref() {
                per_user.entry(u).or_default().push((ev.ts, idx));
            }
        }
    }

    let mut reached = vec![0i64; steps.len()];
    for (_user, mut seq) in per_user {
        seq.sort_by_key(|(t, _)| *t);
        let mut current_step = 0usize;
        let mut last_ts: Option<DateTime<Utc>> = None;
        for (ts, step_idx) in seq {
            if step_idx != current_step {
                continue;
            }
            if let Some(prev) = last_ts {
                if ts < prev {
                    continue;
                }
            }
            reached[current_step] += 1;
            last_ts = Some(ts);
            current_step += 1;
            if current_step >= steps.len() {
                break;
            }
        }
    }

    let base = reached[0];
    let funnel: Vec<Value> = steps
        .iter()
        .enumerate()
        .map(|(i, (label, _))| {
            let percent = if i == 0 {
                if base > 0 { Some(100.0) } else { None }
            } else {
                pct(reached[i] as f64, base as f64)
            };
            json!({
                "step": label,
                "count": reached[i],
                "percent": opt_num(percent),
            })
        })
        .collect();
    let last_percent = if steps.len() > 1 {
        pct(reached[steps.len() - 1] as f64, base as f64)
    } else if base > 0 {
        Some(100.0)
    } else {
        None
    };
    let _ = is_en;
    json!({
        "funnel": funnel,
        "value": opt_num(last_percent),
        "meta": { "no_data": base == 0 },
    })
}

fn eval_retention(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &RetentionQuery,
    params: &MetricParams,
) -> Value {
    let is_en = params.lang == Lang::En;
    let sel = selected(dataset, events, &q.selector);
    let mut date_sets: HashMap<&str, HashSet<NaiveDate>> = HashMap::new();
    for ev in &sel {
        if let Some(u) = ev.user.as_deref() {
            date_sets.entry(u).or_default().insert(ev.date);
        }
    }
    let mut rows = Vec::new();
    let mut first_value: Option<f64> = None;
    for n in &q.days {
        let n = *n;
        let limit = params.to - Duration::days(n);
        let mut cohort = 0i64;
        let mut retained = 0i64;
        if limit >= params.from {
            for (user, &fs) in &dataset.first_seen {
                if fs >= params.from && fs <= limit {
                    cohort += 1;
                    let target = fs + Duration::days(n);
                    if date_sets.get(user.as_str()).map(|s| s.contains(&target)).unwrap_or(false) {
                        retained += 1;
                    }
                }
            }
        }
        let percent = pct(retained as f64, cohort as f64);
        if n == q.days[0] {
            first_value = percent;
        }
        rows.push(json!({
            "name": format!("D{}", n),
            "label": if is_en { format!("Returned on day {}", n) } else { format!("Возврат на {} день", n) },
            "count": retained,
            "total": cohort,
            "percent": opt_num(percent),
        }));
    }
    json!({
        "rows": rows,
        "value": opt_num(first_value),
        "meta": {
            "note": if is_en {
                "Only cohorts that had enough time to return within the period are counted."
            } else {
                "Учитываются только когорты, успевшие вернуться в пределах периода."
            }
        }
    })
}

fn eval_latest_distribution(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &LatestDistributionQuery,
    params: &MetricParams,
) -> Value {
    let unknown = if params.lang == Lang::En { "Unknown".to_string() } else { "Неизвестно".to_string() };
    let sel = selected(dataset, events, &q.selector);
    let fmt = q.format.as_deref();
    let latest = latest_per_user(&sel, |ev| match dimension_value(ev, &q.dimension) {
        Some(v) => formatted_dimension(&v, fmt, params.lang),
        None => String::new(),
    });
    let mut counts: HashMap<String, i64> = HashMap::new();
    for v in latest.values() {
        if v.is_empty() {
            if q.exclude_empty || !q.unknown_label {
                continue;
            }
            *counts.entry(unknown.clone()).or_insert(0) += 1;
        } else {
            *counts.entry(v.clone()).or_insert(0) += 1;
        }
    }
    let mut total = 0i64;
    for c in counts.values() {
        total += *c;
    }
    let mut rows = distribution_rows(&counts, total as f64);
    if let Some(limit) = q.limit {
        rows.truncate(limit);
    }
    let _ = dataset;
    json!({
        "rows": rows,
        "meta": { "total_users": total, "no_data": total == 0 }
    })
}

fn eval_distribution(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &DistributionQuery,
    params: &MetricParams,
) -> Value {
    let unknown = if params.lang == Lang::En { "Unknown".to_string() } else { "Неизвестно".to_string() };
    let sel = selected(dataset, events, &q.selector);
    let fmt = q.format.as_deref();
    struct Agg {
        count: i64,
        users: HashSet<String>,
        has_user: bool,
    }
    let mut agg: HashMap<String, Agg> = HashMap::new();
    let mut total = 0i64;
    for ev in &sel {
        let mut label = dim_label(ev, &q.dimension, fmt, params.lang, &unknown);
        if q.group_first_line {
            label = label.lines().next().unwrap_or(&label).trim().to_string();
        }
        if is_empty_label(&label) && q.exclude_empty {
            continue;
        }
        let entry = agg.entry(label).or_insert(Agg {
            count: 0,
            users: HashSet::new(),
            has_user: false,
        });
        entry.count += 1;
        total += 1;
        if let Some(u) = ev.user.as_deref() {
            entry.has_user = true;
            entry.users.insert(u.to_string());
        }
    }
    let total_f = total as f64;
    let mut list: Vec<(String, Agg)> = agg.into_iter().collect();
    if q.unique_users {
        list.sort_by(|a, b| b.1.count.cmp(&a.1.count).then_with(|| a.0.cmp(&b.0)));
    } else {
        list.sort_by(|a, b| b.1.count.cmp(&a.1.count).then_with(|| a.0.cmp(&b.0)));
    }
    if let Some(limit) = q.limit {
        list.truncate(limit);
    }
    let rows: Vec<Value> = list
        .into_iter()
        .map(|(name, a)| {
            let mut row = json!({
                "name": name,
                "count": a.count,
                "percent": opt_num(pct(a.count as f64, total_f)),
            });
            if q.unique_users {
                row["unique_users"] = if a.has_user { json!(a.users.len()) } else { Value::Null };
            }
            row
        })
        .collect();
    let _ = dataset;
    json!({
        "rows": rows,
        "meta": { "total": total, "no_data": total == 0 }
    })
}

fn eval_version_timeline(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &SelectorQuery,
    params: &MetricParams,
    keys: &[String],
    bounds: &HashMap<String, (NaiveDate, NaiveDate)>,
) -> Value {
    let unknown = if params.lang == Lang::En { "Unknown".to_string() } else { "Неизвестно".to_string() };
    let sel = selected(dataset, events, &q.selector);
    let has_events = any_events(events);
    let mut per_bucket: HashMap<String, HashSet<&str>> = HashMap::new();
    for ev in &sel {
        let Some(u) = ev.user.as_deref() else { continue };
        let k = bucket_key(ev.date, params.granularity);
        per_bucket.entry(k).or_default().insert(u);
    }
    let mut version_bucket_counts: HashMap<String, HashMap<String, i64>> = HashMap::new();
    let mut version_totals: HashMap<String, i64> = HashMap::new();
    for (key, users) in &per_bucket {
        let end_date = bounds.get(key).map(|(_, b)| *b).unwrap_or(params.to);
        let end_ts = date_to_utc_end(end_date);
        for user in users {
            let ver = version_at(&dataset.version_timeline, user, end_ts).unwrap_or_else(|| unknown.clone());
            *version_bucket_counts.entry(ver.clone()).or_default().entry(key.clone()).or_insert(0) += 1;
            *version_totals.entry(ver).or_insert(0) += 1;
        }
    }
    let mut versions: Vec<(String, i64)> = version_totals.into_iter().collect();
    versions.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| compare_versions(&a.0, &b.0)));
    versions.truncate(10);
    let mut series = Vec::new();
    for (ver, _) in &versions {
        let values: HashMap<String, Value> = keys
            .iter()
            .map(|k| {
                let v = if has_events {
                    let c = version_bucket_counts
                        .get(ver)
                        .and_then(|m| m.get(k))
                        .copied()
                        .unwrap_or(0);
                    json!(c)
                } else {
                    Value::Null
                };
                (k.clone(), v)
            })
            .collect();
        series.push(series_entry(ver, keys, &values));
    }
    json!({ "series": series, "meta": { "versions_shown": series.len() } })
}

fn eval_current_version_share(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &SelectorQuery,
    _params: &MetricParams,
) -> Value {
    let sel = selected(dataset, events, &q.selector);
    let latest = latest_per_user(&sel, |ev| ev.version.clone().unwrap_or_default());
    let known: Vec<&String> = latest.values().filter(|v| !v.is_empty()).collect();
    let total_users = latest.len();
    let current = known.iter().map(|s| s.as_str()).max_by(|a, b| compare_versions(a, b));
    let on_current = match current {
        Some(cv) => known.iter().filter(|v| v.as_str() == cv).count(),
        None => 0,
    };
    let share = pct(on_current as f64, total_users as f64);
    let _ = dataset;
    json!({
        "value": opt_num(share),
        "meta": {
            "current_version": current,
            "users_on_current": if current.is_some() { json!(on_current) } else { Value::Null },
            "total_users": total_users,
            "no_data": current.is_none() || total_users == 0
        }
    })
}

fn eval_paired_outcomes(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &PairedOutcomesQuery,
    params: &MetricParams,
) -> Value {
    let is_en = params.lang == Lang::En;
    let mut per_user: HashMap<&str, Vec<&TelemetryEvent>> = HashMap::new();
    let mut any = false;
    for ev in events {
        let is_start = selector_matches(ev, &q.start);
        let is_end = selector_matches(ev, &q.end);
        if !is_start && !is_end {
            continue;
        }
        any = true;
        if let Some(u) = ev.user.as_deref() {
            per_user.entry(u).or_default().push(ev);
        }
    }
    let mut success = Vec::new();
    let mut failed = Vec::new();
    let mut incomplete = 0i64;
    let success_value = if q.success_value.is_null() { json!(0) } else { q.success_value.clone() };
    for (_user, mut list) in per_user {
        list.sort_by_key(|e| e.ts);
        let mut pending: Option<NaiveDate> = None;
        for ev in list {
            if selector_matches(ev, &q.start) {
                if pending.is_some() {
                    incomplete += 1;
                }
                pending = Some(ev.date);
            } else if selector_matches(ev, &q.end) {
                if let Some(start_date) = pending.take() {
                    if start_date < params.from || start_date > params.to {
                        continue;
                    }
                    match q.outcome_field.as_deref() {
                        None => success.push(start_date),
                        Some(field) => match field_json(ev, field) {
                            Some(val) if value_eq(&val, &success_value) => success.push(start_date),
                            Some(_) => failed.push(start_date),
                            None => incomplete += 1,
                        },
                    }
                }
            }
        }
        if pending.is_some() {
            incomplete += 1;
        }
    }
    let mut success_counts: HashMap<String, i64> = HashMap::new();
    let mut failed_counts: HashMap<String, i64> = HashMap::new();
    for d in success {
        *success_counts.entry(bucket_key(d, params.granularity)).or_insert(0) += 1;
    }
    for d in failed {
        *failed_counts.entry(bucket_key(d, params.granularity)).or_insert(0) += 1;
    }
    let keys: Vec<String> = bucket_info(params.from, params.to, params.granularity)
        .into_iter()
        .map(|b| b.0)
        .collect();
    let sv = count_map_to_values(&keys, &success_counts, any);
    let fv = count_map_to_values(&keys, &failed_counts, any);
    let _ = (dataset, is_en);
    json!({
        "series": [
            series_entry(if params.lang == Lang::En { "Successful" } else { "Успешные" }, &keys, &sv),
            series_entry(if params.lang == Lang::En { "Failed" } else { "Неуспешные" }, &keys, &fv),
        ],
        "meta": { "incomplete": incomplete, "no_data": !any }
    })
}

fn eval_cumulative_delta(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &CumulativeDeltaQuery,
    params: &MetricParams,
    keys: &[String],
) -> Value {
    let sel = selected(dataset, events, &q.selector);
    let has_data = any_events(&sel);
    let mut per_user: HashMap<&str, Vec<&TelemetryEvent>> = HashMap::new();
    for ev in &sel {
        if let Some(u) = ev.user.as_deref() {
            per_user.entry(u).or_default().push(*ev);
        }
    }
    let mut totals: Vec<HashMap<String, i64>> = vec![HashMap::new(); q.counters.len()];
    for (_user, mut list) in per_user {
        list.sort_by_key(|e| e.ts);
        let mut prev: Vec<Option<i64>> = vec![None; q.counters.len()];
        for ev in list {
            let k = bucket_key(ev.date, params.granularity);
            for (i, counter) in q.counters.iter().enumerate() {
                let field = counter.field.strip_prefix("prop:").unwrap_or(&counter.field);
                let cur = json_u64(&ev.props, field).unwrap_or(0);
                let delta = match prev[i] {
                    None => 0,
                    Some(p) if cur >= p => cur - p,
                    Some(_) => cur,
                };
                prev[i] = Some(cur);
                *totals[i].entry(k.clone()).or_insert(0) += delta.max(0);
            }
        }
    }
    let series: Vec<Value> = q
        .counters
        .iter()
        .enumerate()
        .map(|(i, counter)| {
            let values = count_map_to_values(keys, &totals[i], has_data);
            series_entry(counter.label.pick(params.lang), keys, &values)
        })
        .collect();
    let _ = dataset;
    json!({ "series": series, "meta": { "no_data": !has_data } })
}

fn eval_sum_series(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &SumSeriesQuery,
    metric: &MetricConfig,
    params: &MetricParams,
    keys: &[String],
) -> Value {
    let sel = selected(dataset, events, &q.selector);
    let has_data = any_events(&sel);
    let mut counts: HashMap<String, i64> = HashMap::new();
    let mut total = 0i64;
    for ev in &sel {
        let mut sum = 0i64;
        for f in &q.fields {
            let field = f.strip_prefix("prop:").unwrap_or(f.as_str());
            sum += json_u64(&ev.props, field).unwrap_or(0);
        }
        total += sum;
        *counts.entry(bucket_key(ev.date, params.granularity)).or_insert(0) += sum;
    }
    let values = count_map_to_values(keys, &counts, has_data);
    let label = q
        .label
        .as_ref()
        .map(|l| l.pick(params.lang).to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| metric.title.pick(params.lang).to_string());
    let _ = dataset;
    json!({
        "series": [series_entry(&label, keys, &values)],
        "meta": { "total_value": if has_data { json!(total) } else { Value::Null }, "no_data": !has_data }
    })
}

fn eval_sum_rows(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &SumRowsQuery,
    params: &MetricParams,
) -> Value {
    let sel = selected(dataset, events, &q.selector);
    let has_data = any_events(&sel);
    let mut values: Vec<Option<i64>> = Vec::new();
    for row in &q.rows {
        if row.no_data {
            values.push(None);
            continue;
        }
        let val = if row.count_events {
            sel.len() as i64
        } else {
            let mut sum = 0i64;
            for ev in &sel {
                for f in &row.fields {
                    let field = f.strip_prefix("prop:").unwrap_or(f.as_str());
                    sum += json_u64(&ev.props, field).unwrap_or(0);
                }
            }
            sum
        };
        values.push(Some(val));
    }
    let total: i64 = values.iter().filter_map(|v| *v).sum();
    let rows: Vec<Value> = q
        .rows
        .iter()
        .zip(values.iter())
        .map(|(row, val)| {
            let (count, percent) = match val {
                Some(v) => (json!(v), opt_num(pct(*v as f64, total as f64))),
                None => (Value::Null, Value::Null),
            };
            json!({
                "name": row.label.pick(params.lang),
                "count": count,
                "percent": percent,
            })
        })
        .collect();
    let _ = (dataset, params);
    json!({
        "rows": rows,
        "meta": {
            "total_value": if has_data { json!(total) } else { Value::Null },
            "no_data": !has_data || total == 0
        }
    })
}

fn eval_percent_of_sum(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &PercentOfSumQuery,
    params: &MetricParams,
) -> Value {
    let sel = selected(dataset, events, &q.selector);
    let has_data = any_events(&sel);
    let mut num = 0i64;
    let mut den = 0i64;
    for ev in &sel {
        for f in &q.numerator_fields {
            let field = f.strip_prefix("prop:").unwrap_or(f.as_str());
            num += json_u64(&ev.props, field).unwrap_or(0);
        }
        for f in &q.denominator_fields {
            let field = f.strip_prefix("prop:").unwrap_or(f.as_str());
            den += json_u64(&ev.props, field).unwrap_or(0);
        }
    }
    let share = if has_data { pct(num as f64, den as f64) } else { None };
    let _ = (dataset, params);
    json!({
        "value": opt_num(share),
        "meta": {
            "total_value": if has_data { json!(den) } else { Value::Null },
            "numerator_value": if has_data { json!(num) } else { Value::Null },
            "no_data": !has_data || den == 0
        }
    })
}

fn percentile(sorted: &[f64], p: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let p = p.clamp(0.0, 100.0);
    if (p - 50.0).abs() < 1e-9 && sorted.len() >= 2 {
        let mid = sorted.len() / 2;
        if sorted.len() % 2 == 0 {
            return Some((sorted[mid - 1] + sorted[mid]) / 2.0);
        }
        return Some(sorted[mid]);
    }
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    let idx = rank.saturating_sub(1).min(sorted.len() - 1);
    Some(sorted[idx])
}

fn json_f64(props: &Map<String, Value>, key: &str) -> Option<f64> {
    props.get(key).and_then(|v| {
        if let Some(n) = v.as_f64() {
            if n.is_finite() && n >= 0.0 { Some(n) } else { None }
        } else if let Some(s) = v.as_str() {
            s.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0)
        } else {
            None
        }
    })
}

fn eval_stats(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &StatsQuery,
    params: &MetricParams,
) -> Value {
    let sel = selected(dataset, events, &q.selector);
    let mut values: Vec<f64> = Vec::new();
    for ev in &sel {
        if !q.numerator_fields.is_empty() && q.denominator_field.is_some() {
            let mut num = 0.0;
            for f in &q.numerator_fields {
                let field = f.strip_prefix("prop:").unwrap_or(f.as_str());
                num += json_f64(&ev.props, field).unwrap_or(0.0);
            }
            let den_field = q.denominator_field.as_deref().unwrap_or("");
            let den = json_f64(&ev.props, den_field.strip_prefix("prop:").unwrap_or(den_field))
                .unwrap_or(0.0);
            if den > 0.0 && num > 0.0 {
                values.push(num / den);
            }
        } else if let Some(field) = q.field.as_deref() {
            let field = field.strip_prefix("prop:").unwrap_or(field);
            if let Some(v) = json_f64(&ev.props, field) {
                values.push(v);
            }
        }
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let rows: Vec<Value> = q
        .percentiles
        .iter()
        .map(|p| {
            let name = if (*p - 50.0).abs() < 1e-9 {
                if params.lang == Lang::En { "Median".to_string() } else { "Медиана".to_string() }
            } else {
                format!("P{}", p.round() as i64)
            };
            let value = percentile(&values, *p);
            json!({ "name": name, "value": opt_num(value) })
        })
        .collect();
    let _ = dataset;
    json!({
        "rows": rows,
        "meta": { "no_data": values.is_empty(), "count": values.len() }
    })
}

fn eval_error_free_users(
    dataset: &Dataset,
    events: &[&TelemetryEvent],
    q: &ErrorFreeUsersQuery,
    params: &MetricParams,
) -> Value {
    let is_en = params.lang == Lang::En;
    let active_sel = selected(dataset, events, &q.active);
    let error_sel = selected(dataset, events, &q.errors);
    let active = active_user_set(&active_sel);
    let error_users: HashSet<&str> = error_sel.iter().filter_map(|e| e.user.as_deref()).collect();
    if error_sel.is_empty() {
        let v = if active.is_empty() { None } else { Some(100.0) };
        return json!({
            "value": opt_num(v),
            "meta": {
                "no_data": active.is_empty(),
                "note": if is_en {
                    "No error events were recorded during the period."
                } else {
                    "Событий ошибок за период не зарегистрировано."
                }
            }
        });
    }
    if error_users.is_empty() {
        return json!({
            "value": Value::Null,
            "meta": {
                "no_data": true,
                "note": if is_en {
                    "Error events have no user identifier, so the share cannot be calculated."
                } else {
                    "В событиях ошибок отсутствует идентификатор пользователя, поэтому рассчитать долю нельзя."
                }
            }
        });
    }
    if active.is_empty() {
        return json!({ "value": Value::Null, "meta": { "no_data": true } });
    }
    let affected = error_users.intersection(&active).count();
    let share = pct((active.len() - affected) as f64, active.len() as f64);
    json!({
        "value": opt_num(share),
        "meta": { "affected_users": affected, "total_users": active.len(), "no_data": false }
    })
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

fn latest_per_user<F>(events: &[&TelemetryEvent], extract: F) -> HashMap<String, String>
where
    F: Fn(&TelemetryEvent) -> String,
{
    let mut latest: HashMap<String, (DateTime<Utc>, String)> = HashMap::new();
    for ev in events {
        let Some(user) = ev.user.as_deref() else { continue };
        let value = extract(ev);
        match latest.get(user) {
            Some((ts, _)) if *ts > ev.ts => {}
            _ => {
                latest.insert(user.to_string(), (ev.ts, value));
            }
        }
    }
    latest
        .into_iter()
        .map(|(u, (_, v))| (u, v))
        .collect()
}

fn distribution_rows(counts: &HashMap<String, i64>, total: f64) -> Vec<Value> {
    let mut list: Vec<(String, i64)> = counts.iter().map(|(k, v)| (k.clone(), *v)).collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list.into_iter()
        .map(|(name, count)| {
            json!({
                "name": name,
                "count": count,
                "percent": opt_num(pct(count as f64, total)),
            })
        })
        .collect()
}
