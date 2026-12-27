use super::*;
// ---------------------------------------------------------------------------
// Evaluation
// ---------------------------------------------------------------------------

pub fn evaluate(dataset: &Dataset, metric_id: &str, params: &MetricParams) -> Option<Value> {
    let def = find_def(metric_id)?;
    let from = params.from;
    let to = params.to;
    let gran = params.granularity;
    let keys: Vec<String> = bucket_info(from, to, gran).into_iter().map(|b| b.0).collect();
    let events = filtered_events(dataset, &params.filters);
    let has_events = !events.is_empty();
    let is_en = params.lang == Lang::En;
    let pick = |ru_text: &'static str, en_text: &'static str| -> &'static str {
        if is_en { en_text } else { ru_text }
    };
    let unknown_version = || pick("Неизвестно", "Unknown").to_string();
    let (title, description, formula) = localized_text(def, params.lang);
    let section = section_label(def.section, params.lang);

    let mut result = json!({
        "metric": def.id,
        "title": title,
        "section": section,
        "description": description,
        "formula": formula,
        "unit": def.unit,
        "kind": def.kind,
        "chart": def.chart,
        "granularity": gran.as_str(),
        "from": from.format("%Y-%m-%d").to_string(),
        "to": to.format("%Y-%m-%d").to_string(),
        "lang": params.lang.as_str(),
    });

    let extra = match metric_id {
        "active_users" => {
            let users = active_user_set(&events);
            json!({
                "value": if has_events { json!(users.len()) } else { Value::Null },
            })
        }
        "dau" => {
            let mut counts: HashMap<String, i64> = HashMap::new();
            let mut sets: HashMap<String, HashSet<&str>> = HashMap::new();
            for ev in &events {
                if let Some(u) = ev.user.as_deref() {
                    let k = bucket_key(ev.date, gran);
                    sets.entry(k).or_default().insert(u);
                }
            }
            for (k, s) in sets {
                counts.insert(k, s.len() as i64);
            }
            let values = count_map_to_values(&keys, &counts, has_events);
            json!({
                "series": [series_entry(pick("Активные пользователи", "Active users"), &keys, &values)],
            })
        }
        "wau" => {
            let start = to - Duration::days(6);
            let value = if has_events {
                let users: HashSet<&str> = events
                    .iter()
                    .filter(|e| e.date >= start && e.date <= to)
                    .filter_map(|e| e.user.as_deref())
                    .collect();
                json!(users.len())
            } else {
                Value::Null
            };
            json!({ "value": value, "meta": { "window_days": 7 } })
        }
        "mau" => {
            let start = to - Duration::days(29);
            let value = if has_events {
                let users: HashSet<&str> = events
                    .iter()
                    .filter(|e| e.date >= start && e.date <= to)
                    .filter_map(|e| e.user.as_deref())
                    .collect();
                json!(users.len())
            } else {
                Value::Null
            };
            json!({ "value": value, "meta": { "window_days": 30 } })
        }
        "user_activity" => {
            let bounds: HashMap<String, (NaiveDate, NaiveDate)> = bucket_info(from, to, gran)
                .into_iter()
                .map(|(k, a, b)| (k, (a, b)))
                .collect();
            let mut new_sets: HashMap<String, HashSet<&str>> = HashMap::new();
            let mut ret_sets: HashMap<String, HashSet<&str>> = HashMap::new();
            for ev in &events {
                let Some(u) = ev.user.as_deref() else { continue };
                let Some(fs) = dataset.first_seen.get(u).copied() else { continue };
                let k = bucket_key(ev.date, gran);
                let Some((b_start, b_end)) = bounds.get(&k) else { continue };
                if fs >= *b_start && fs <= *b_end {
                    new_sets.entry(k).or_default().insert(u);
                } else if fs < *b_start {
                    ret_sets.entry(k).or_default().insert(u);
                }
            }
            let new_counts: HashMap<String, i64> = new_sets
                .iter()
                .map(|(k, s)| (k.clone(), s.len() as i64))
                .collect();
            let ret_counts: HashMap<String, i64> = ret_sets
                .iter()
                .map(|(k, s)| (k.clone(), s.len() as i64))
                .collect();
            let new_vals = count_map_to_values(&keys, &new_counts, has_events);
            let ret_vals = count_map_to_values(&keys, &ret_counts, has_events);
            json!({
                "series": [
                    series_entry(pick("Новые", "New"), &keys, &new_vals),
                    series_entry(pick("Вернувшиеся", "Returning"), &keys, &ret_vals),
                ],
            })
        }
        "launches" => {
            let mut launcher: HashMap<String, i64> = HashMap::new();
            let mut game: HashMap<String, i64> = HashMap::new();
            for ev in &events {
                let k = bucket_key(ev.date, gran);
                if ev.name == "Launcher Loaded" {
                    *launcher.entry(k).or_insert(0) += 1;
                } else if ev.name == "Game Launch Started" {
                    *game.entry(k).or_insert(0) += 1;
                }
            }
            let lv = count_map_to_values(&keys, &launcher, has_events);
            let gv = count_map_to_values(&keys, &game, has_events);
            json!({
                "series": [
                    series_entry(pick("Запуски лаунчера", "Launcher launches"), &keys, &lv),
                    series_entry(pick("Запуски игры", "Game launches"), &keys, &gv),
                ],
            })
        }
        "game_launches_per_user" => {
            let mut launches: HashMap<String, i64> = HashMap::new();
            let mut users: HashMap<String, HashSet<&str>> = HashMap::new();
            for ev in &events {
                if ev.name == "Game Launch Started" {
                    let k = bucket_key(ev.date, gran);
                    *launches.entry(k.clone()).or_insert(0) += 1;
                    if let Some(u) = ev.user.as_deref() {
                        users.entry(k).or_default().insert(u);
                    }
                }
            }
            let values: HashMap<String, Value> = keys
                .iter()
                .map(|k| {
                    let l = launches.get(k).copied().unwrap_or(0);
                    let u = users.get(k).map(|s| s.len()).unwrap_or(0);
                    let v = if !has_events || u == 0 {
                        Value::Null
                    } else {
                        num(l as f64 / u as f64)
                    };
                    (k.clone(), v)
                })
                .collect();
            json!({ "series": [series_entry(pick("Запусков игры на пользователя", "Game launches per user"), &keys, &values)] })
        }
        "launcher_to_game_conversion" => {
            let mut first_loaded: HashMap<&str, DateTime<Utc>> = HashMap::new();
            for ev in &events {
                if ev.name == "Launcher Loaded" {
                    if let Some(u) = ev.user.as_deref() {
                        first_loaded
                            .entry(u)
                            .and_modify(|t| {
                                if ev.ts < *t {
                                    *t = ev.ts;
                                }
                            })
                            .or_insert(ev.ts);
                    }
                }
            }
            let mut launched: HashSet<&str> = HashSet::new();
            for ev in &events {
                if ev.name == "Game Launch Started" {
                    if let Some(u) = ev.user.as_deref() {
                        if let Some(&loaded_at) = first_loaded.get(u) {
                            if ev.ts >= loaded_at {
                                launched.insert(u);
                            }
                        }
                    }
                }
            }
            let step1 = first_loaded.len() as i64;
            let step2 = launched.len() as i64;
            let step2_pct = pct(step2 as f64, step1 as f64);
            let funnel = json!([
                {
                    "step": pick("Открыл лаунчер", "Opened the launcher"),
                    "count": step1,
                    "percent": if step1 > 0 { json!(100.0) } else { Value::Null }
                },
                {
                    "step": pick("Запустил игру", "Started the game"),
                    "count": step2,
                    "percent": opt_num(step2_pct),
                }
            ]);
            json!({
                "funnel": funnel,
                "value": opt_num(step2_pct),
                "meta": { "no_data": step1 == 0 }
            })
        }
        "retention" => {
            let mut date_sets: HashMap<&str, HashSet<NaiveDate>> = HashMap::new();
            for ev in &events {
                if let Some(u) = ev.user.as_deref() {
                    date_sets.entry(u).or_default().insert(ev.date);
                }
            }
            let mut rows = Vec::new();
            let mut first_value: Option<f64> = None;
            for n in [1i64, 7, 30] {
                let limit = to - Duration::days(n);
                let mut cohort = 0i64;
                let mut retained = 0i64;
                if limit >= from {
                    for (user, &fs) in &dataset.first_seen {
                        if fs >= from && fs <= limit {
                            cohort += 1;
                            let target = fs + Duration::days(n);
                            if date_sets.get(user.as_str()).map(|s| s.contains(&target)).unwrap_or(false) {
                                retained += 1;
                            }
                        }
                    }
                }
                let percent = pct(retained as f64, cohort as f64);
                if n == 1 {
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
                "meta": { "note": pick("Учитываются только когорты, успевшие вернуться в пределах периода.", "Only cohorts that had enough time to return within the period are counted.") }
            })
        }
        "version_distribution" => {
            let latest = latest_per_user(&events, |ev| ev.version.clone().unwrap_or_else(unknown_version));
            let mut counts: HashMap<String, i64> = HashMap::new();
            for v in latest.values() {
                *counts.entry(v.clone()).or_insert(0) += 1;
            }
            let total: i64 = counts.values().sum();
            let rows = distribution_rows(&counts, total as f64);
            json!({
                "rows": rows,
                "meta": { "total_users": total, "no_data": total == 0 }
            })
        }
        "version_timeline" => {
            let bounds = bucket_info(from, to, gran);
            let mut per_bucket: HashMap<String, HashMap<&str, &str>> = HashMap::new();
            for ev in &events {
                let Some(u) = ev.user.as_deref() else { continue };
                let k = bucket_key(ev.date, gran);
                per_bucket.entry(k).or_default().entry(u).or_insert("");
            }
            // Determine version as of the end of each bucket for every active user.
            let mut version_bucket_counts: HashMap<String, HashMap<String, i64>> = HashMap::new();
            let mut version_totals: HashMap<String, i64> = HashMap::new();
            for (key, users_map) in &per_bucket {
                let end_date = bounds
                    .iter()
                    .find(|(k, _, _)| k == key)
                    .map(|(_, _, b)| *b)
                    .unwrap_or(to);
                let end_ts = date_to_utc_end(end_date);
                for user in users_map.keys() {
                    let ver = version_at(&dataset.version_timeline, user, end_ts)
                        .unwrap_or_else(unknown_version);
                    *version_bucket_counts
                        .entry(ver.clone())
                        .or_default()
                        .entry(key.clone())
                        .or_insert(0) += 1;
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
                series.push(series_entry(ver, &keys, &values));
            }
            json!({ "series": series, "meta": { "versions_shown": series.len() } })
        }
        "updates" => {
            let mut counts: HashMap<String, i64> = HashMap::new();
            for ev in &events {
                if ev.name == "Launcher Updated" {
                    *counts.entry(bucket_key(ev.date, gran)).or_insert(0) += 1;
                }
            }
            let success_vals = count_map_to_values(&keys, &counts, has_events);
            let failed_vals: HashMap<String, Value> =
                keys.iter().map(|k| (k.clone(), Value::Null)).collect();
            json!({
                "series": [
                    series_entry(pick("Успешные обновления", "Successful updates"), &keys, &success_vals),
                    series_entry(pick("Неуспешные обновления", "Failed updates"), &keys, &failed_vals),
                ],
                "meta": {
                    "failed_no_data": true,
                    "note": pick("Клиент не отправляет события о неуспешных обновлениях — показано «нет данных».", "The client does not send failed-update events — shown as no data.")
                }
            })
        }
        "current_version_share" => {
            let latest = latest_per_user(&events, |ev| ev.version.clone().unwrap_or_default());
            let known: Vec<&String> = latest.values().filter(|v| !v.is_empty()).collect();
            let total_users = latest.len();
            let current = known.iter().map(|s| s.as_str()).max_by(|a, b| compare_versions(a, b));
            let on_current = match current {
                Some(cv) => known.iter().filter(|v| v.as_str() == cv).count(),
                None => 0,
            };
            let share = pct(on_current as f64, total_users as f64);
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
        "game_launch_outcomes" => {
            let (success, failed, incomplete) = launch_outcomes(&events, from, to);
            let mut success_counts: HashMap<String, i64> = HashMap::new();
            let mut failed_counts: HashMap<String, i64> = HashMap::new();
            for d in success {
                *success_counts.entry(bucket_key(d, gran)).or_insert(0) += 1;
            }
            for d in failed {
                *failed_counts.entry(bucket_key(d, gran)).or_insert(0) += 1;
            }
            let any_launch_events = events
                .iter()
                .any(|e| e.name == "Game Launch Started" || e.name == "Game Exited");
            let sv = count_map_to_values(&keys, &success_counts, any_launch_events);
            let fv = count_map_to_values(&keys, &failed_counts, any_launch_events);
            json!({
                "series": [
                    series_entry(pick("Успешные запуски", "Successful launches"), &keys, &sv),
                    series_entry(pick("Неуспешные запуски", "Failed launches"), &keys, &fv),
                ],
                "meta": { "incomplete": incomplete, "no_data": !any_launch_events }
            })
        }
        "launcher_errors" => {
            let mut counts: HashMap<String, i64> = HashMap::new();
            for ev in &events {
                if ev.kind == EventKind::Sentry {
                    *counts.entry(bucket_key(ev.date, gran)).or_insert(0) += 1;
                }
            }
            let vals = count_map_to_values(&keys, &counts, has_events);
            json!({
                "series": [series_entry(pick("Ошибки лаунчера", "Launcher errors"), &keys, &vals)],
            })
        }
        "error_free_users_rate" => {
            let sentry: Vec<&&TelemetryEvent> =
                events.iter().filter(|e| e.kind == EventKind::Sentry).collect();
            let error_users: HashSet<&str> = sentry
                .iter()
                .filter_map(|e| e.user.as_deref())
                .collect();
            let active = active_user_set(&events);
            if sentry.is_empty() {
                // No error telemetry at all: if users are active, zero errors is a
                // known value and 100% is correct.
                let v = if active.is_empty() { None } else { Some(100.0) };
                json!({
                    "value": opt_num(v),
                    "meta": { "no_data": active.is_empty(), "note": pick("Событий ошибок за период не зарегистрировано.", "No error events were recorded during the period.") }
                })
            } else if error_users.is_empty() {
                json!({
                    "value": Value::Null,
                    "meta": {
                        "no_data": true,
                        "note": pick("В событиях ошибок отсутствует идентификатор пользователя (hwid), поэтому рассчитать долю нельзя.", "Error events have no user identifier (hwid), so the share cannot be calculated.")
                    }
                })
            } else if active.is_empty() {
                json!({ "value": Value::Null, "meta": { "no_data": true } })
            } else {
                let affected = error_users.intersection(&active).count();
                let share = pct((active.len() - affected) as f64, active.len() as f64);
                json!({
                    "value": opt_num(share),
                    "meta": { "affected_users": affected, "total_users": active.len(), "no_data": false }
                })
            }
        }
        "errors_by_version" => {
            let sentry: Vec<&&TelemetryEvent> =
                events.iter().filter(|e| e.kind == EventKind::Sentry).collect();
            let mut counts: HashMap<String, i64> = HashMap::new();
            for ev in &sentry {
                let v = ev.version.clone().unwrap_or_else(unknown_version);
                *counts.entry(v).or_insert(0) += 1;
            }
            let total: i64 = counts.values().sum();
            let rows = distribution_rows(&counts, total as f64);
            json!({
                "rows": rows,
                "meta": { "total_errors": total, "no_data": total == 0 }
            })
        }
        "top_errors" => {
            let sentry: Vec<&&TelemetryEvent> =
                events.iter().filter(|e| e.kind == EventKind::Sentry).collect();
            let total = sentry.len() as f64;
            struct Agg {
                count: i64,
                users: HashSet<String>,
                has_user: bool,
            }
            let mut agg: HashMap<String, Agg> = HashMap::new();
            for ev in &sentry {
                let key = ev
                    .name
                    .lines()
                    .next()
                    .unwrap_or(&ev.name)
                    .trim()
                    .to_string();
                let entry = agg.entry(key).or_insert_with(|| Agg {
                    count: 0,
                    users: HashSet::new(),
                    has_user: false,
                });
                entry.count += 1;
                if let Some(u) = ev.user.as_deref() {
                    entry.has_user = true;
                    entry.users.insert(u.to_string());
                }
            }
            let mut list: Vec<(String, Agg)> = agg.into_iter().collect();
            list.sort_by(|a, b| b.1.count.cmp(&a.1.count).then_with(|| a.0.cmp(&b.0)));
            list.truncate(25);
            let rows: Vec<Value> = list
                .into_iter()
                .map(|(name, a)| {
                    let unique_users = if a.has_user {
                        json!(a.users.len())
                    } else {
                        Value::Null
                    };
                    json!({
                        "name": name,
                        "count": a.count,
                        "unique_users": unique_users,
                        "percent": opt_num(pct(a.count as f64, total)),
                    })
                })
                .collect();
            json!({
                "rows": rows,
                "meta": { "total_errors": sentry.len(), "no_data": sentry.is_empty() }
            })
        }
        "download_volume" => {
            let campaigns = events_for_props(&events, "Download Campaign Finished");
            let existed = !campaigns.is_empty();
            let mut counts: HashMap<String, i64> = HashMap::new();
            for ev in &campaigns {
                let http = json_u64(&ev.props, "http_bytes").unwrap_or(0);
                let p2p = json_u64(&ev.props, "p2p_bytes").unwrap_or(0);
                let local = json_u64(&ev.props, "local_bytes").unwrap_or(0);
                let k = bucket_key(ev.date, gran);
                *counts.entry(k).or_insert(0) += http + p2p + local;
            }
            let values = count_map_to_values(&keys, &counts, existed);
            json!({
                "series": [series_entry(pick("Объём загруженных данных", "Downloaded volume"), &keys, &values)],
                "meta": { "no_data": !existed }
            })
        }
        "download_sources" => {
            let campaigns = events_for_props(&events, "Download Campaign Finished");
            let existed = !campaigns.is_empty();
            let mut http = 0i64;
            let mut p2p = 0i64;
            let mut local = 0i64;
            for ev in &campaigns {
                http += json_u64(&ev.props, "http_bytes").unwrap_or(0);
                p2p += json_u64(&ev.props, "p2p_bytes").unwrap_or(0);
                local += json_u64(&ev.props, "local_bytes").unwrap_or(0);
            }
            let total = http + p2p + local;
            let rows = json!([
                {
                    "name": "HTTP",
                    "count": if existed { json!(http) } else { Value::Null },
                    "percent": opt_num(pct(http as f64, total as f64)),
                },
                {
                    "name": "P2P",
                    "count": if existed { json!(p2p) } else { Value::Null },
                    "percent": opt_num(pct(p2p as f64, total as f64)),
                },
                {
                    "name": pick("Локальный кеш", "Local cache"),
                    "count": if existed { json!(local) } else { Value::Null },
                    "percent": opt_num(pct(local as f64, total as f64)),
                }
            ]);
            json!({
                "rows": rows,
                "meta": { "total_bytes": if existed { json!(total) } else { Value::Null }, "no_data": !existed || total == 0 }
            })
        }
        "p2p_traffic" => {
            let heartbeats = events_for_props(&events, "Heartbeat");
            let existed = !heartbeats.is_empty();
            let mut per_user: HashMap<&str, Vec<&TelemetryEvent>> = HashMap::new();
            for ev in &heartbeats {
                if let Some(u) = ev.user.as_deref() {
                    per_user.entry(u).or_default().push(*ev);
                }
            }
            let mut down_deltas: HashMap<String, i64> = HashMap::new();
            let mut up_deltas: HashMap<String, i64> = HashMap::new();
            for (_user, mut list) in per_user {
                list.sort_by_key(|e| e.ts);
                let mut prev_down: Option<i64> = None;
                let mut prev_up: Option<i64> = None;
                for ev in list {
                    let d = json_u64(&ev.props, "p2p_total_downloaded").unwrap_or(0);
                    let u = json_u64(&ev.props, "p2p_total_uploaded").unwrap_or(0);
                    let dd = match prev_down {
                        None => 0,
                        Some(p) if d >= p => d - p,
                        Some(_) => d,
                    };
                    let du = match prev_up {
                        None => 0,
                        Some(p) if u >= p => u - p,
                        Some(_) => u,
                    };
                    prev_down = Some(d);
                    prev_up = Some(u);
                    let k = bucket_key(ev.date, gran);
                    *down_deltas.entry(k.clone()).or_insert(0) += dd.max(0);
                    *up_deltas.entry(k).or_insert(0) += du.max(0);
                }
            }
            let down_vals = count_map_to_values(&keys, &down_deltas, existed);
            let up_vals = count_map_to_values(&keys, &up_deltas, existed);
            json!({
                "series": [
                    series_entry(pick("Получено (P2P)", "Received (P2P)"), &keys, &down_vals),
                    series_entry(pick("Отдано (P2P)", "Sent (P2P)"), &keys, &up_vals),
                ],
                "meta": { "no_data": !existed }
            })
        }
        "saved_traffic" => {
            let campaigns = events_for_props(&events, "Download Campaign Finished");
            let existed = !campaigns.is_empty();
            let mut counts: HashMap<String, i64> = HashMap::new();
            let mut total = 0i64;
            for ev in &campaigns {
                let p2p = json_u64(&ev.props, "p2p_bytes").unwrap_or(0);
                let local = json_u64(&ev.props, "local_bytes").unwrap_or(0);
                let saved = p2p + local;
                total += saved;
                *counts.entry(bucket_key(ev.date, gran)).or_insert(0) += saved;
            }
            let values = count_map_to_values(&keys, &counts, existed);
            json!({
                "series": [series_entry(pick("Сэкономленный трафик", "Saved traffic"), &keys, &values)],
                "meta": { "total_bytes": if existed { json!(total) } else { Value::Null }, "no_data": !existed }
            })
        }
        "no_http_share" => {
            let campaigns = events_for_props(&events, "Download Campaign Finished");
            let existed = !campaigns.is_empty();
            let mut http = 0i64;
            let mut non_http = 0i64;
            for ev in &campaigns {
                http += json_u64(&ev.props, "http_bytes").unwrap_or(0);
                non_http += json_u64(&ev.props, "p2p_bytes").unwrap_or(0)
                    + json_u64(&ev.props, "local_bytes").unwrap_or(0);
            }
            let total = http + non_http;
            let share = if existed { pct(non_http as f64, total as f64) } else { None };
            json!({
                "value": opt_num(share),
                "meta": {
                    "total_bytes": if existed { json!(total) } else { Value::Null },
                    "non_http_bytes": if existed { json!(non_http) } else { Value::Null },
                    "no_data": !existed || total == 0
                }
            })
        }
        "download_speed" => json!({
            "rows": [
                { "name": pick("Медиана", "Median"), "value": Value::Null },
                { "name": "P95", "value": Value::Null }
            ],
            "meta": {
                "no_data": true,
                "note": pick("В телеметрии отсутствуют события с длительностью загрузки, поэтому скорость рассчитать нельзя.", "Telemetry has no events with download duration, so speed cannot be calculated.")
            }
        }),
        "download_duration" => json!({
            "rows": [
                { "name": pick("Медиана", "Median"), "value": Value::Null },
                { "name": "P95", "value": Value::Null }
            ],
            "meta": {
                "no_data": true,
                "note": pick("В телеметрии отсутствуют события о длительности загрузки.", "Telemetry has no events with download duration.")
            }
        }),
        "download_outcomes" => {
            let campaigns = events_for_props(&events, "Download Campaign Finished");
            let existed = !campaigns.is_empty();
            let rows = json!([
                {
                    "name": pick("Успешные", "Successful"),
                    "count": if existed { json!(campaigns.len()) } else { Value::Null },
                    "percent": if existed { json!(100.0) } else { Value::Null },
                },
                { "name": pick("Прерванные", "Interrupted"), "count": Value::Null, "percent": Value::Null },
                { "name": pick("Неуспешные", "Failed"), "count": Value::Null, "percent": Value::Null }
            ]);
            json!({
                "rows": rows,
                "meta": {
                    "no_data": !existed,
                    "note": pick("Клиент отправляет только события о завершённых загрузках; прерванные и неуспешные операции считаются «нет данных», а не нулём.", "The client only sends events for completed downloads; interrupted and failed operations are shown as no data, not zero.")
                }
            })
        }
        "os_distribution" => {
            let latest = latest_per_user(&events, |ev| ev.os.clone());
            let mut counts: HashMap<String, i64> = HashMap::new();
            for v in latest.values() {
                *counts.entry(v.clone()).or_insert(0) += 1;
            }
            let total: i64 = counts.values().sum();
            let rows = distribution_rows(&counts, total as f64);
            json!({ "rows": rows, "meta": { "total_users": total, "no_data": total == 0 } })
        }
        "os_versions" => {
            let sentry: Vec<&&TelemetryEvent> =
                events.iter().filter(|e| e.kind == EventKind::Sentry).collect();
            let mut counts: HashMap<String, i64> = HashMap::new();
            for ev in &sentry {
                if let Some(ver) = ev.os_version.as_deref() {
                    if !ver.is_empty() {
                        let label = format!("{} {}", ev.os, ver);
                        *counts.entry(label).or_insert(0) += 1;
                    }
                }
            }
            let total: i64 = counts.values().sum();
            let rows = distribution_rows(&counts, total as f64);
            json!({
                "rows": rows,
                "meta": {
                    "total": total,
                    "no_data": total == 0,
                    "note": pick("Версии ОС доступны только от устройств, отправивших событие ошибки в Sentry.", "OS versions are only available from devices that reported a Sentry error event.")
                }
            })
        }
        "arch_distribution" => {
            let latest = latest_per_user(&events, |ev| ev.arch.clone().unwrap_or_default());
            let counts = value_counts_without_unknown(&latest);
            let total: i64 = counts.values().sum();
            let rows = distribution_rows(&counts, total as f64);
            json!({
                "rows": rows,
                "meta": { "total_users": total, "no_data": total == 0 }
            })
        }
        "ram_distribution" => {
            let latest = latest_per_user(&events, |ev| {
                ev.ram_bytes.map(|b| b.to_string()).unwrap_or_default()
            });
            let mut counts: HashMap<String, i64> = HashMap::new();
            for raw in latest.values() {
                if let Ok(bytes) = raw.parse::<i64>() {
                    if bytes > 0 {
                        *counts.entry(format_ram_label(bytes, params.lang)).or_insert(0) += 1;
                    }
                }
            }
            let total: i64 = counts.values().sum();
            let rows = distribution_rows(&counts, total as f64);
            json!({
                "rows": rows,
                "meta": { "total_users": total, "no_data": total == 0 }
            })
        }
        _ => return None,
    };

    if let (Some(base), Some(extra_obj)) = (result.as_object_mut(), extra.as_object()) {
        for (k, v) in extra_obj {
            base.insert(k.clone(), v.clone());
        }
    }
    Some(result)
}

pub(super) fn latest_per_user<F>(events: &[&TelemetryEvent], extract: F) -> HashMap<String, String>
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

pub(super) fn value_counts_without_unknown(map: &HashMap<String, String>) -> HashMap<String, i64> {
    let mut counts: HashMap<String, i64> = HashMap::new();
    for v in map.values() {
        if !v.is_empty() {
            *counts.entry(v.clone()).or_insert(0) += 1;
        }
    }
    counts
}

pub(super) fn distribution_rows(counts: &HashMap<String, i64>, total: f64) -> Vec<Value> {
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

/// Pairs `Game Launch Started` with the next `Game Exited` per user.
/// Returns (successful start dates, failed start dates, incomplete count).
pub(super) fn launch_outcomes(
    events: &[&TelemetryEvent],
    from: NaiveDate,
    to: NaiveDate,
) -> (Vec<NaiveDate>, Vec<NaiveDate>, i64) {
    let mut per_user: HashMap<&str, Vec<&TelemetryEvent>> = HashMap::new();
    for ev in events {
        if ev.name == "Game Launch Started" || ev.name == "Game Exited" {
            if let Some(u) = ev.user.as_deref() {
                per_user.entry(u).or_default().push(*ev);
            }
        }
    }
    let mut success = Vec::new();
    let mut failed = Vec::new();
    let mut incomplete = 0i64;
    for (_user, mut list) in per_user {
        list.sort_by_key(|e| e.ts);
        let mut pending: Option<NaiveDate> = None;
        for ev in list {
            if ev.name == "Game Launch Started" {
                if pending.is_some() {
                    incomplete += 1;
                }
                pending = Some(ev.date);
            } else if ev.name == "Game Exited" {
                if let Some(start_date) = pending.take() {
                    if start_date < from || start_date > to {
                        continue;
                    }
                    let code = json_i64_any(&ev.props, "exit_code");
                    match code {
                        Some(0) => success.push(start_date),
                        Some(_) => failed.push(start_date),
                        None => incomplete += 1,
                    }
                }
            }
        }
        if pending.is_some() {
            incomplete += 1;
        }
    }
    (success, failed, incomplete)
}

