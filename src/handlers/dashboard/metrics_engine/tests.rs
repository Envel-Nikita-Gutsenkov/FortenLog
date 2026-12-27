use super::*;
// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn dt(day: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, day, 12, 0, 0).unwrap()
    }

    fn ev(
        day: u32,
        name: &str,
        user: Option<&str>,
        os: &str,
        version: Option<&str>,
        props: serde_json::Value,
    ) -> TelemetryEvent {
        let ts = dt(day);
        let date = ts.date_naive();
        let props_map = props.as_object().cloned().unwrap_or_default();
        TelemetryEvent {
            ts,
            date,
            kind: EventKind::Posthog,
            name: name.to_string(),
            user: user.map(|s| s.to_string()),
            os: os.to_string(),
            version: version.map(|s| s.to_string()),
            arch: None,
            ram_bytes: None,
            os_version: None,
            props: props_map,
        }
    }

    fn sentry_ev(
        day: u32,
        title: &str,
        os: &str,
        version: &str,
        user: Option<&str>,
    ) -> TelemetryEvent {
        let mut e = ev(day, title, user, os, Some(version), json!({}));
        e.kind = EventKind::Sentry;
        e
    }

    fn dataset(events: Vec<TelemetryEvent>, first_seen: &[(&str, u32)]) -> Dataset {
        let mut fs = HashMap::new();
        for (u, d) in first_seen {
            fs.insert(u.to_string(), dt(*d).date_naive());
        }
        let mut timeline: HashMap<String, Vec<(DateTime<Utc>, String)>> = HashMap::new();
        for e in &events {
            if let (Some(u), Some(v)) = (e.user.as_ref(), e.version.as_ref()) {
                timeline.entry(u.clone()).or_default().push((e.ts, v.clone()));
            }
        }
        for list in timeline.values_mut() {
            list.sort_by_key(|(t, _)| *t);
        }
        Dataset {
            events,
            first_seen: fs,
            version_timeline: timeline,
            data_min_date: Some(dt(1).date_naive()),
            data_max_date: Some(dt(30).date_naive()),
            from: dt(1).date_naive(),
            to: dt(30).date_naive(),
        }
    }

    fn params(from_day: u32, to_day: u32, gran: Granularity) -> MetricParams {
        MetricParams {
            from: dt(from_day).date_naive(),
            to: dt(to_day).date_naive(),
            granularity: gran,
            filters: DashboardFilters::default(),
            lang: Lang::Ru,
        }
    }

    fn series_values(res: &Value, series_idx: usize) -> Vec<Value> {
        res["series"][series_idx]["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["value"].clone())
            .collect()
    }

    /// Generic test configuration. Nothing here is product-specific: this is
    /// exactly the JSON shape a project stores in `project_metric_configs`.
    fn test_config_value() -> Value {
        json!({
            "settings": {
                "version_props": ["version"],
                "arch_props": ["arch"],
                "ram_props": ["ram_bytes"],
                "os_props": ["os"],
                "os_version_props": ["os_version"]
            },
            "sections": [
                { "id": "users", "title": { "ru": "Пользователи", "en": "Users" } },
                { "id": "stability", "title": { "ru": "Стабильность", "en": "Stability" } }
            ],
            "metrics": [
                {
                    "id": "dau",
                    "section": "users",
                    "title": { "ru": "DAU", "en": "DAU" },
                    "description": { "ru": "Уникальные пользователи", "en": "Unique users" },
                    "formula": { "ru": "COUNT(DISTINCT user)", "en": "COUNT(DISTINCT user)" },
                    "unit": "users",
                    "kind": "timeseries",
                    "chart": "line",
                    "query": { "type": "unique_users_series", "events": ["app_open"] }
                },
                {
                    "id": "active_users",
                    "section": "users",
                    "title": { "ru": "Активные", "en": "Active" },
                    "unit": "users",
                    "kind": "kpi",
                    "query": { "type": "unique_users", "events": ["app_open"] }
                },
                {
                    "id": "user_activity",
                    "section": "users",
                    "title": { "ru": "Активность", "en": "Activity" },
                    "unit": "users",
                    "kind": "timeseries",
                    "query": { "type": "new_returning", "events": ["app_open"] }
                },
                {
                    "id": "launches",
                    "section": "users",
                    "title": { "ru": "События", "en": "Events" },
                    "unit": "count",
                    "kind": "timeseries",
                    "query": {
                        "type": "count_series",
                        "events": ["*"],
                        "series": [
                            { "label": { "ru": "Старт", "en": "Start" }, "events": ["job_start"] },
                            { "label": { "ru": "Финиш", "en": "Finish" }, "events": ["job_finish"] },
                            { "label": { "ru": "Нет данных", "en": "No data" }, "events": ["absent"], "no_data": true }
                        ]
                    }
                },
                {
                    "id": "launch_rate",
                    "section": "users",
                    "title": { "ru": "Запусков на пользователя", "en": "Launches per user" },
                    "unit": "ratio",
                    "kind": "timeseries",
                    "chart": "line",
                    "query": {
                        "type": "ratio_series",
                        "numerator": { "events": ["job_start"] },
                        "denominator": { "events": ["app_open"] },
                        "label": { "ru": "Стартов/пользователь", "en": "Starts/user" }
                    }
                },
                {
                    "id": "conversion",
                    "section": "users",
                    "title": { "ru": "Конверсия", "en": "Conversion" },
                    "unit": "percent",
                    "kind": "funnel",
                    "chart": "funnel",
                    "query": {
                        "type": "funnel",
                        "steps": [
                            { "label": { "ru": "Открытие", "en": "Open" }, "events": ["app_open"] },
                            { "label": { "ru": "Запуск", "en": "Start" }, "events": ["job_start"] }
                        ]
                    }
                },
                {
                    "id": "retention",
                    "section": "users",
                    "title": { "ru": "Удержание", "en": "Retention" },
                    "unit": "percent",
                    "kind": "table",
                    "chart": "table",
                    "query": { "type": "retention", "events": ["app_open"], "days": [1, 7, 30] }
                },
                {
                    "id": "version_distribution",
                    "section": "users",
                    "title": { "ru": "Версии", "en": "Versions" },
                    "unit": "users",
                    "kind": "distribution",
                    "chart": "pie",
                    "query": {
                        "type": "latest_distribution",
                        "events": ["app_open"],
                        "dimension": "version"
                    }
                },
                {
                    "id": "version_timeline",
                    "section": "users",
                    "title": { "ru": "Версии по дням", "en": "Versions over time" },
                    "unit": "users",
                    "kind": "timeseries",
                    "chart": "line",
                    "query": { "type": "version_timeline", "events": ["app_open"] }
                },
                {
                    "id": "current_version_share",
                    "section": "users",
                    "title": { "ru": "Актуальная версия", "en": "Current version" },
                    "unit": "percent",
                    "kind": "kpi",
                    "query": { "type": "current_version_share", "events": ["app_open"] }
                },
                {
                    "id": "download_sources",
                    "section": "users",
                    "title": { "ru": "Источники", "en": "Sources" },
                    "unit": "bytes",
                    "kind": "distribution",
                    "chart": "doughnut",
                    "query": {
                        "type": "sum_rows",
                        "events": ["download_done"],
                        "rows": [
                            { "label": { "ru": "HTTP", "en": "HTTP" }, "fields": ["http_bytes"] },
                            { "label": { "ru": "P2P", "en": "P2P" }, "fields": ["p2p_bytes"] },
                            { "label": { "ru": "Кеш", "en": "Cache" }, "fields": ["local_bytes"] },
                            { "label": { "ru": "Нет данных", "en": "No data" }, "no_data": true }
                        ]
                    }
                },
                {
                    "id": "saved_traffic",
                    "section": "users",
                    "title": { "ru": "Сэкономлено", "en": "Saved" },
                    "unit": "bytes",
                    "kind": "timeseries",
                    "chart": "bar",
                    "query": {
                        "type": "sum_series",
                        "events": ["download_done"],
                        "fields": ["p2p_bytes", "local_bytes"]
                    }
                },
                {
                    "id": "no_http_share",
                    "section": "users",
                    "title": { "ru": "Без HTTP", "en": "No HTTP" },
                    "unit": "percent",
                    "kind": "kpi",
                    "query": {
                        "type": "percent_of_sum",
                        "events": ["download_done"],
                        "numerator_fields": ["p2p_bytes", "local_bytes"],
                        "denominator_fields": ["http_bytes", "p2p_bytes", "local_bytes"]
                    }
                },
                {
                    "id": "p2p_traffic",
                    "section": "users",
                    "title": { "ru": "P2P трафик", "en": "P2P traffic" },
                    "unit": "bytes",
                    "kind": "timeseries",
                    "query": {
                        "type": "cumulative_delta",
                        "events": ["ping"],
                        "counters": [
                            { "label": { "ru": "Получено", "en": "Downloaded" }, "field": "p2p_total_downloaded" },
                            { "label": { "ru": "Передано", "en": "Uploaded" }, "field": "p2p_total_uploaded" }
                        ]
                    }
                },
                {
                    "id": "job_outcomes",
                    "section": "stability",
                    "title": { "ru": "Исходы запусков", "en": "Launch outcomes" },
                    "unit": "count",
                    "kind": "outcomes",
                    "chart": "bar",
                    "query": {
                        "type": "paired_outcomes",
                        "start": { "events": ["job_start"] },
                        "end": { "events": ["job_finish"] },
                        "outcome_field": "exit_code",
                        "success_value": 0
                    }
                },
                {
                    "id": "top_errors",
                    "section": "stability",
                    "title": { "ru": "Частые ошибки", "en": "Top errors" },
                    "unit": "count",
                    "kind": "table",
                    "chart": "table",
                    "query": {
                        "type": "distribution",
                        "event_kind": "sentry",
                        "events": ["*"],
                        "dimension": "name",
                        "group_first_line": true,
                        "unique_users": true,
                        "limit": 10
                    }
                },
                {
                    "id": "errors_by_version",
                    "section": "stability",
                    "title": { "ru": "Ошибки по версиям", "en": "Errors by version" },
                    "unit": "count",
                    "kind": "distribution",
                    "chart": "bar",
                    "query": {
                        "type": "distribution",
                        "event_kind": "sentry",
                        "events": ["*"],
                        "dimension": "version"
                    }
                },
                {
                    "id": "error_free_users_rate",
                    "section": "stability",
                    "title": { "ru": "Без фатальных ошибок", "en": "Error-free users" },
                    "unit": "percent",
                    "kind": "kpi",
                    "query": {
                        "type": "error_free_users",
                        "events": ["app_open"],
                        "errors": { "event_kind": "sentry", "events": ["*"] }
                    }
                },
                {
                    "id": "ram_distribution",
                    "section": "users",
                    "title": { "ru": "Память", "en": "Memory" },
                    "unit": "users",
                    "kind": "distribution",
                    "chart": "doughnut",
                    "query": {
                        "type": "latest_distribution",
                        "events": ["app_open"],
                        "dimension": "ram_bytes",
                        "format": "bytes"
                    }
                },
                {
                    "id": "os_distribution",
                    "section": "users",
                    "title": { "ru": "ОС", "en": "OS" },
                    "unit": "users",
                    "kind": "distribution",
                    "chart": "pie",
                    "query": {
                        "type": "distribution",
                        "events": ["app_open"],
                        "dimension": "os+os_version",
                        "unique_users": true
                    }
                },
                {
                    "id": "download_stats",
                    "section": "users",
                    "title": { "ru": "Скорость", "en": "Speed" },
                    "unit": "bytes_per_sec",
                    "kind": "stats",
                    "chart": "table",
                    "query": {
                        "type": "stats",
                        "events": ["download_done"],
                        "numerator_fields": ["bytes"],
                        "denominator_field": "duration_ms",
                        "percentiles": [50, 95]
                    }
                },
                {
                    "id": "duration_stats",
                    "section": "users",
                    "title": { "ru": "Длительность", "en": "Duration" },
                    "unit": "seconds",
                    "kind": "stats",
                    "chart": "table",
                    "query": {
                        "type": "stats",
                        "events": ["download_done"],
                        "field": "duration_ms",
                        "percentiles": [50, 95]
                    }
                }
            ]
        })
    }

    fn test_config() -> DashboardConfig {
        let value = test_config_value();
        let config: DashboardConfig = serde_json::from_value(value).expect("config deserializes");
        validate_config(&config).expect("config validates");
        config
    }

    #[test]
    fn test_dau_unique_users_and_duplicate_event_dedupe() {
        // Duplicate event is removed by the loader; DAU counts unique users only.
        let events = vec![
            ev(1, "app_open", Some("u1"), "Windows", None, json!({})),
            ev(1, "app_open", Some("u1"), "Windows", None, json!({})),
            ev(1, "app_open", Some("u2"), "Linux", None, json!({})),
            ev(2, "app_open", Some("u1"), "Windows", None, json!({})),
        ];
        let ds = dataset(events, &[("u1", 1), ("u2", 1)]);
        let cfg = test_config();
        let res = evaluate(&ds, &cfg, "dau", &params(1, 2, Granularity::Day)).unwrap();
        let vals = series_values(&res, 0);
        assert_eq!(vals[0], json!(2));
        assert_eq!(vals[1], json!(1));

        let kpi = evaluate(&ds, &cfg, "active_users", &params(1, 2, Granularity::Day)).unwrap();
        assert_eq!(kpi["value"], json!(2));
        assert_eq!(kpi["unit"], json!("users"));
    }

    #[test]
    fn test_new_and_returning_users() {
        let events = vec![
            ev(1, "app_open", Some("u1"), "Windows", None, json!({})),
            ev(2, "app_open", Some("u1"), "Windows", None, json!({})),
            ev(2, "app_open", Some("u2"), "Windows", None, json!({})),
        ];
        let ds = dataset(events, &[("u1", 1), ("u2", 2)]);
        let cfg = test_config();
        let res = evaluate(&ds, &cfg, "user_activity", &params(1, 2, Granularity::Day)).unwrap();
        let new_vals = series_values(&res, 0);
        let ret_vals = series_values(&res, 1);
        assert_eq!(new_vals[0], json!(1));
        assert_eq!(new_vals[1], json!(1));
        assert_eq!(ret_vals[0], json!(0));
        assert_eq!(ret_vals[1], json!(1));
    }

    #[test]
    fn test_count_series_and_no_data_series() {
        let events = vec![
            ev(1, "job_start", Some("u1"), "Windows", None, json!({})),
            ev(1, "job_finish", Some("u1"), "Windows", None, json!({})),
            ev(2, "job_start", Some("u1"), "Windows", None, json!({})),
        ];
        let ds = dataset(events, &[("u1", 1)]);
        let cfg = test_config();
        let res = evaluate(&ds, &cfg, "launches", &params(1, 2, Granularity::Day)).unwrap();
        assert_eq!(series_values(&res, 0), vec![json!(1), json!(1)]);
        assert_eq!(series_values(&res, 1), vec![json!(1), json!(0)]);
        // A series explicitly marked `no_data` must be null, not zero.
        assert_eq!(series_values(&res, 2), vec![Value::Null, Value::Null]);
    }

    #[test]
    fn test_percent_bounds_and_no_data() {
        let events = vec![];
        let ds = dataset(events, &[]);
        let cfg = test_config();
        for def in &cfg.metrics {
            let res = evaluate(&ds, &cfg, &def.id, &params(1, 30, Granularity::Day)).unwrap();
            let check_number = |label: &str, v: &Value| {
                if let Some(n) = v.as_f64() {
                    assert!(n >= 0.0, "metric {} {} produced negative {}", def.id, label, n);
                    if def.unit == "percent" {
                        assert!(
                            (0.0..=100.0).contains(&n),
                            "metric {} {} out of range: {}",
                            def.id,
                            label,
                            n
                        );
                    }
                }
            };
            if let Some(v) = res.get("value") {
                check_number("value", v);
            }
            if let Some(rows) = res.get("rows").and_then(|v| v.as_array()) {
                for row in rows {
                    if let Some(p) = row.get("percent") {
                        check_number("row.percent", p);
                    }
                    if let Some(v) = row.get("value") {
                        check_number("row.value", v);
                    }
                }
            }
            if let Some(funnel) = res.get("funnel").and_then(|v| v.as_array()) {
                for step in funnel {
                    if let Some(p) = step.get("percent") {
                        check_number("funnel.percent", p);
                    }
                }
            }
        }
        // No data must be null, not zero, for derived metrics.
        let no_http = evaluate(&ds, &cfg, "no_http_share", &params(1, 30, Granularity::Day)).unwrap();
        assert!(no_http["value"].is_null());
        let share = evaluate(&ds, &cfg, "current_version_share", &params(1, 30, Granularity::Day)).unwrap();
        assert!(share["value"].is_null());
        let free = evaluate(&ds, &cfg, "error_free_users_rate", &params(1, 30, Granularity::Day)).unwrap();
        assert!(free["value"].is_null());
    }

    #[test]
    fn test_download_sources_and_saved_traffic() {
        let events = vec![
            ev(
                1,
                "download_done",
                Some("u1"),
                "Windows",
                None,
                json!({"http_bytes": 100, "p2p_bytes": 50, "local_bytes": 50, "mirror_bytes_x": 999}),
            ),
            ev(
                2,
                "download_done",
                Some("u1"),
                "Windows",
                None,
                json!({"http_bytes": 300, "p2p_bytes": 0, "local_bytes": 0}),
            ),
        ];
        let ds = dataset(events, &[("u1", 1)]);
        let cfg = test_config();
        let sources = evaluate(&ds, &cfg, "download_sources", &params(1, 2, Granularity::Day)).unwrap();
        let rows = sources["rows"].as_array().unwrap();
        // HTTP = 400, P2P = 50, local = 50, total = 500 (mirror_bytes must not be added)
        assert_eq!(rows[0]["name"], json!("HTTP"));
        assert_eq!(rows[0]["count"], json!(400));
        assert_eq!(rows[0]["percent"], json!(80));
        assert_eq!(rows[1]["count"], json!(50));
        assert_eq!(rows[2]["count"], json!(50));
        // Explicitly missing row stays null, not zero.
        assert!(rows[3]["count"].is_null());
        assert!(rows[3]["percent"].is_null());
        assert_eq!(sources["meta"]["total_value"], json!(500));

        let saved = evaluate(&ds, &cfg, "saved_traffic", &params(1, 2, Granularity::Day)).unwrap();
        let vals = series_values(&saved, 0);
        assert_eq!(vals[0], json!(100));
        assert_eq!(vals[1], json!(0));

        let share = evaluate(&ds, &cfg, "no_http_share", &params(1, 2, Granularity::Day)).unwrap();
        assert_eq!(share["value"], json!(20));
    }

    #[test]
    fn test_cumulative_counters_are_deltas_not_sums() {
        let events = vec![
            ev(1, "ping", Some("u1"), "Windows", None, json!({"p2p_total_downloaded": 100, "p2p_total_uploaded": 10})),
            ev(1, "ping", Some("u1"), "Windows", None, json!({"p2p_total_downloaded": 100, "p2p_total_uploaded": 10})),
            ev(2, "ping", Some("u1"), "Windows", None, json!({"p2p_total_downloaded": 150, "p2p_total_uploaded": 10})),
            ev(3, "ping", Some("u1"), "Windows", None, json!({"p2p_total_downloaded": 20, "p2p_total_uploaded": 5})), // reset
        ];
        let ds = dataset(events, &[("u1", 1)]);
        let cfg = test_config();
        let res = evaluate(&ds, &cfg, "p2p_traffic", &params(1, 3, Granularity::Day)).unwrap();
        let down = series_values(&res, 0);
        let up = series_values(&res, 1);
        // day1 baseline -> 0; day2 delta 50; day3 reset -> 20 (never negative)
        assert_eq!(down[0], json!(0));
        assert_eq!(down[1], json!(50));
        assert_eq!(down[2], json!(20));
        assert_eq!(up[0], json!(0));
        assert_eq!(up[1], json!(0));
        assert_eq!(up[2], json!(5));
        for v in down.iter().chain(up.iter()) {
            assert!(v.as_i64().unwrap() >= 0);
        }
    }

    #[test]
    fn test_paired_outcomes_incomplete_not_failed() {
        let events = vec![
            ev(1, "job_start", Some("u1"), "Windows", None, json!({})),
            ev(1, "job_finish", Some("u1"), "Windows", None, json!({"exit_code": 0})),
            ev(2, "job_start", Some("u1"), "Windows", None, json!({})),
            ev(2, "job_finish", Some("u1"), "Windows", None, json!({"exit_code": 1})),
            ev(3, "job_start", Some("u1"), "Windows", None, json!({})), // never finishes
        ];
        let ds = dataset(events, &[("u1", 1)]);
        let cfg = test_config();
        let res = evaluate(&ds, &cfg, "job_outcomes", &params(1, 3, Granularity::Day)).unwrap();
        let success = series_values(&res, 0);
        let failed = series_values(&res, 1);
        assert_eq!(success[0], json!(1));
        assert_eq!(failed[1], json!(1));
        assert_eq!(success[2], json!(0)); // incomplete is not successful or failed
        assert_eq!(failed[2], json!(0));
        assert_eq!(res["meta"]["incomplete"], json!(1));
    }

    #[test]
    fn test_conversion_funnel() {
        let events = vec![
            ev(1, "app_open", Some("u1"), "Windows", Some("3.0.0"), json!({})),
            ev(1, "job_start", Some("u1"), "Windows", Some("3.0.0"), json!({})),
            ev(1, "app_open", Some("u2"), "Windows", Some("3.0.0"), json!({})),
            ev(2, "app_open", Some("u3"), "Windows", Some("3.0.0"), json!({})),
            ev(2, "job_start", Some("u3"), "Windows", Some("3.0.0"), json!({})),
        ];
        let ds = dataset(events, &[("u1", 1), ("u2", 1), ("u3", 2)]);
        let cfg = test_config();
        let res = evaluate(&ds, &cfg, "conversion", &params(1, 2, Granularity::Day)).unwrap();
        let funnel = res["funnel"].as_array().unwrap();
        assert_eq!(funnel[0]["count"], json!(3));
        assert_eq!(funnel[0]["percent"].as_f64(), Some(100.0));
        assert_eq!(funnel[1]["count"], json!(2));
        let p = funnel[1]["percent"].as_f64().unwrap();
        assert!((p - 66.67).abs() < 0.1);
    }

    #[test]
    fn test_ratio_series_per_user() {
        let events = vec![
            ev(1, "app_open", Some("u1"), "Windows", None, json!({})),
            ev(1, "job_start", Some("u1"), "Windows", None, json!({})),
            ev(1, "job_start", Some("u1"), "Windows", None, json!({})),
            ev(1, "app_open", Some("u2"), "Windows", None, json!({})),
            ev(2, "app_open", Some("u1"), "Windows", None, json!({})),
        ];
        let ds = dataset(events, &[("u1", 1), ("u2", 1)]);
        let cfg = test_config();
        let res = evaluate(&ds, &cfg, "launch_rate", &params(1, 2, Granularity::Day)).unwrap();
        // day1: 2 starts / 2 users = 1; day2: 0 starts / 1 user = 0
        assert_eq!(series_values(&res, 0), vec![json!(1), json!(0)]);
    }

    #[test]
    fn test_retention_exact_day_matured_cohorts() {
        let events = vec![
            ev(1, "app_open", Some("u1"), "Windows", None, json!({})),
            ev(2, "app_open", Some("u1"), "Windows", None, json!({})),
            ev(1, "app_open", Some("u2"), "Windows", None, json!({})),
            ev(5, "app_open", Some("u3"), "Windows", None, json!({})),
            ev(6, "app_open", Some("u3"), "Windows", None, json!({})),
            ev(10, "app_open", Some("u4"), "Windows", None, json!({})),
        ];
        let ds = dataset(events, &[("u1", 1), ("u2", 1), ("u3", 5), ("u4", 10)]);
        let cfg = test_config();
        let res = evaluate(&ds, &cfg, "retention", &params(1, 10, Granularity::Day)).unwrap();
        let rows = res["rows"].as_array().unwrap();
        assert_eq!(rows[0]["name"], json!("D1"));
        assert_eq!(rows[0]["total"], json!(3));
        assert_eq!(rows[0]["count"], json!(2));
        let p = rows[0]["percent"].as_f64().unwrap();
        assert!((p - 66.67).abs() < 0.1);
        // D7: cohort first seen in [1,3] = u1,u2; none return day 8/9 => 0/2 = 0%
        assert_eq!(rows[1]["total"], json!(2));
        assert_eq!(rows[1]["count"], json!(0));
        assert_eq!(rows[1]["percent"], json!(0));
        // D30: no matured cohorts => null
        assert_eq!(rows[2]["total"], json!(0));
        assert!(rows[2]["percent"].is_null());
    }

    #[test]
    fn test_versions_and_current_version_share() {
        let events = vec![
            ev(1, "app_open", Some("u1"), "Windows", Some("3.0.0"), json!({})),
            ev(1, "app_open", Some("u2"), "Windows", Some("3.2.10"), json!({})),
            ev(1, "app_open", Some("u3"), "Windows", Some("3.2.2"), json!({})),
        ];
        let ds = dataset(events, &[("u1", 1), ("u2", 1), ("u3", 1)]);
        let cfg = test_config();
        let dist = evaluate(&ds, &cfg, "version_distribution", &params(1, 1, Granularity::Day)).unwrap();
        let rows = dist["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["name"], json!("3.0.0"));

        let share = evaluate(&ds, &cfg, "current_version_share", &params(1, 1, Granularity::Day)).unwrap();
        assert_eq!(share["meta"]["current_version"], json!("3.2.10"));
        let p = share["value"].as_f64().unwrap();
        assert!((p - 33.33).abs() < 0.1);

        let timeline = evaluate(&ds, &cfg, "version_timeline", &params(1, 1, Granularity::Day)).unwrap();
        let series = timeline["series"].as_array().unwrap();
        assert_eq!(series.len(), 3);
    }

    #[test]
    fn test_errors_and_top_errors_no_hwid() {
        let events = vec![
            sentry_ev(1, "Error: Cave:\nstack...", "Windows", "3.2.0", None),
            sentry_ev(1, "Error: Cave:\nother stack", "Windows", "3.2.0", None),
            sentry_ev(2, "TypeError: boom", "Linux", "3.1.0", None),
        ];
        let ds = dataset(events, &[]);
        let cfg = test_config();
        let top = evaluate(&ds, &cfg, "top_errors", &params(1, 2, Granularity::Day)).unwrap();
        let rows = top["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["name"], json!("Error: Cave:"));
        assert_eq!(rows[0]["count"], json!(2));
        assert!(rows[0]["unique_users"].is_null());

        let free = evaluate(&ds, &cfg, "error_free_users_rate", &params(1, 2, Granularity::Day)).unwrap();
        assert!(free["value"].is_null()); // cannot compute without hwid

        let by_ver = evaluate(&ds, &cfg, "errors_by_version", &params(1, 2, Granularity::Day)).unwrap();
        let vrows = by_ver["rows"].as_array().unwrap();
        assert_eq!(vrows[0]["name"], json!("3.2.0"));
        assert_eq!(vrows[0]["count"], json!(2));
    }

    #[test]
    fn test_error_free_users_rate() {
        let cfg = test_config();
        // No error events at all -> 100% when there is active audience.
        let events = vec![
            ev(1, "app_open", Some("u1"), "Windows", None, json!({})),
            ev(1, "app_open", Some("u2"), "Windows", None, json!({})),
        ];
        let ds = dataset(events, &[("u1", 1), ("u2", 1)]);
        let res = evaluate(&ds, &cfg, "error_free_users_rate", &params(1, 2, Granularity::Day)).unwrap();
        assert_eq!(res["value"], json!(100));

        // One of two users hit an error -> 50%.
        let events = vec![
            ev(1, "app_open", Some("u1"), "Windows", None, json!({})),
            ev(1, "app_open", Some("u2"), "Windows", None, json!({})),
            sentry_ev(1, "boom", "Windows", "3.2.0", Some("u1")),
        ];
        let ds = dataset(events, &[("u1", 1), ("u2", 1)]);
        let res = evaluate(&ds, &cfg, "error_free_users_rate", &params(1, 2, Granularity::Day)).unwrap();
        assert_eq!(res["value"], json!(50));
    }

    #[test]
    fn test_distribution_with_unique_users_and_stem_dimension() {
        let mut e1 = ev(1, "app_open", Some("u1"), "Windows", None, json!({}));
        e1.os_version = Some("10".to_string());
        let mut e2 = ev(1, "app_open", Some("u2"), "Windows", None, json!({}));
        e2.os_version = Some("10".to_string());
        let mut e3 = ev(1, "app_open", Some("u3"), "Linux", None, json!({}));
        e3.os_version = Some("6.8".to_string());
        let ds = dataset(vec![e1, e2, e3], &[("u1", 1), ("u2", 1), ("u3", 1)]);
        let cfg = test_config();
        let res = evaluate(&ds, &cfg, "os_distribution", &params(1, 1, Granularity::Day)).unwrap();
        let rows = res["rows"].as_array().unwrap();
        assert_eq!(rows[0]["name"], json!("Windows 10"));
        assert_eq!(rows[0]["count"], json!(2));
        assert_eq!(rows[0]["unique_users"], json!(2));
        let p = rows[0]["percent"].as_f64().unwrap();
        assert!((p - 66.67).abs() < 0.1);
    }

    #[test]
    fn test_stats_median_p95_and_ratio() {
        let cfg = test_config();
        let events = vec![
            ev(1, "download_done", Some("u1"), "Windows", None, json!({"duration_ms": 300, "bytes": 300})),
            ev(1, "download_done", Some("u1"), "Windows", None, json!({"duration_ms": 100, "bytes": 200})),
            ev(1, "download_done", Some("u1"), "Windows", None, json!({"duration_ms": 200, "bytes": 100})),
        ];
        let ds = dataset(events, &[("u1", 1)]);
        let res = evaluate(&ds, &cfg, "duration_stats", &params(1, 1, Granularity::Day)).unwrap();
        let rows = res["rows"].as_array().unwrap();
        assert_eq!(rows[0]["name"], json!("Медиана"));
        assert_eq!(rows[0]["value"], json!(200));
        assert_eq!(rows[1]["name"], json!("P95"));
        assert_eq!(rows[1]["value"], json!(300));

        // Ratio per event: 300/300=1, 200/100=2, 100/200=0.5 -> median 1, p95 2
        let ratio = evaluate(&ds, &cfg, "download_stats", &params(1, 1, Granularity::Day)).unwrap();
        let rrows = ratio["rows"].as_array().unwrap();
        assert_eq!(rrows[0]["value"], json!(1));
        assert_eq!(rrows[1]["value"], json!(2));

        // No data -> null percentiles, not zero.
        let empty = dataset(vec![], &[]);
        let no = evaluate(&empty, &cfg, "duration_stats", &params(1, 1, Granularity::Day)).unwrap();
        for row in no["rows"].as_array().unwrap() {
            assert!(row["value"].is_null());
        }
        assert_eq!(no["meta"]["no_data"], json!(true));
    }

    #[test]
    fn test_ram_distribution_uses_bytes_formatting() {
        let mut e1 = ev(1, "app_open", Some("u1"), "Windows", None, json!({}));
        e1.ram_bytes = Some(16 * 1024 * 1024 * 1024);
        let mut e2 = ev(1, "app_open", Some("u2"), "Windows", None, json!({}));
        e2.ram_bytes = Some(8 * 1024 * 1024 * 1024);
        let ds = dataset(vec![e1, e2], &[("u1", 1), ("u2", 1)]);
        let cfg = test_config();
        let res = evaluate(&ds, &cfg, "ram_distribution", &params(1, 1, Granularity::Day)).unwrap();
        let names: Vec<&str> = res["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["name"].as_str())
            .collect();
        assert_eq!(names, vec!["16 ГБ", "8 ГБ"]);
    }

    #[test]
    fn test_filters_by_os_and_version() {
        let events = vec![
            ev(1, "app_open", Some("u1"), "Windows", Some("3.0.0"), json!({})),
            ev(1, "app_open", Some("u2"), "Linux", Some("3.0.0"), json!({})),
            ev(1, "app_open", Some("u3"), "Windows", Some("3.2.0"), json!({})),
        ];
        let ds = dataset(events, &[("u1", 1), ("u2", 1), ("u3", 1)]);
        let cfg = test_config();
        let mut p = params(1, 1, Granularity::Day);
        p.filters.os = Some("Windows".to_string());
        let res = evaluate(&ds, &cfg, "active_users", &p).unwrap();
        assert_eq!(res["value"], json!(2));

        let mut p2 = params(1, 1, Granularity::Day);
        p2.filters.version = Some("3.0.0".to_string());
        let res2 = evaluate(&ds, &cfg, "active_users", &p2).unwrap();
        assert_eq!(res2["value"], json!(2));
    }

    #[test]
    fn test_weekly_and_monthly_buckets() {
        let events = vec![
            ev(1, "app_open", Some("u1"), "Windows", None, json!({})),
            ev(8, "app_open", Some("u1"), "Windows", None, json!({})),
        ];
        let ds = dataset(events, &[("u1", 1)]);
        let cfg = test_config();
        let month = evaluate(&ds, &cfg, "dau", &params(1, 30, Granularity::Month)).unwrap();
        assert_eq!(month["series"][0]["points"].as_array().unwrap().len(), 1);
        let week = evaluate(&ds, &cfg, "dau", &params(1, 14, Granularity::Week)).unwrap();
        assert!(week["series"][0]["points"].as_array().unwrap().len() >= 2);
    }

    #[test]
    fn test_localization_en() {
        let events = vec![ev(1, "app_open", Some("u1"), "Windows", None, json!({}))];
        let ds = dataset(events, &[("u1", 1)]);
        let cfg = test_config();
        let mut p = params(1, 1, Granularity::Day);
        p.lang = Lang::En;
        let res = evaluate(&ds, &cfg, "dau", &p).unwrap();
        assert_eq!(res["title"], json!("DAU"));
        assert_eq!(res["section"], json!("Users"));
        assert_eq!(res["description"], json!("Unique users"));
        assert_eq!(res["formula"], json!("COUNT(DISTINCT user)"));

        let retention = evaluate(&ds, &cfg, "retention", &p).unwrap();
        assert_eq!(retention["rows"][0]["label"], json!("Returned on day 1"));
        assert!(retention["meta"]["note"].as_str().unwrap().starts_with("Only cohorts"));

        let stats = evaluate(&ds, &cfg, "duration_stats", &p).unwrap();
        assert_eq!(stats["rows"][0]["name"], json!("Median"));

        // Russian is the default when lang is not specified.
        let ru = evaluate(&ds, &cfg, "dau", &params(1, 1, Granularity::Day)).unwrap();
        assert_eq!(ru["section"], json!("Пользователи"));
        assert_eq!(ru["lang"], json!("ru"));
    }

    #[test]
    fn test_validate_config_rejects_invalid() {
        let parse = |value: Value| -> Result<DashboardConfig, String> {
            let cfg: DashboardConfig =
                serde_json::from_value(value).map_err(|e| e.to_string())?;
            validate_config(&cfg)?;
            Ok(cfg)
        };
        let base_metric = |id: &str| {
            json!({
                "id": id,
                "title": "Metric",
                "unit": "count",
                "kind": "kpi",
                "query": { "type": "unique_users", "events": ["x"] }
            })
        };

        // Duplicate ids.
        let mut cfg = test_config_value();
        cfg["metrics"] = json!([base_metric("dup"), base_metric("dup")]);
        assert!(parse(cfg).unwrap_err().contains("duplicate"));

        // Unknown unit.
        let mut cfg = test_config_value();
        cfg["metrics"] = json!([{
            "id": "m1", "title": "M", "unit": "furlongs",
            "query": { "type": "unique_users", "events": ["x"] }
        }]);
        assert!(parse(cfg).unwrap_err().contains("unit"));

        // Unknown chart.
        let mut cfg = test_config_value();
        cfg["metrics"] = json!([{
            "id": "m1", "title": "M", "unit": "count", "chart": "radar",
            "query": { "type": "unique_users", "events": ["x"] }
        }]);
        assert!(parse(cfg).unwrap_err().contains("chart"));

        // Unknown filter operator.
        let mut cfg = test_config_value();
        cfg["metrics"] = json!([{
            "id": "m1", "title": "M", "unit": "count",
            "query": {
                "type": "unique_users",
                "events": ["x"],
                "where": [{"field": "os", "op": "like", "value": "Win"}]
            }
        }]);
        assert!(parse(cfg).unwrap_err().contains("operator"));

        // Invalid branch name.
        let mut cfg = test_config_value();
        cfg["metrics"] = json!([{
            "id": "m1", "title": "M", "unit": "count",
            "query": { "type": "not_a_query" }
        }]);
        assert!(parse(cfg).is_err());

        // Funnel needs at least two steps.
        let mut cfg = test_config_value();
        cfg["metrics"] = json!([{
            "id": "m1", "title": "M", "unit": "count", "kind": "funnel",
            "query": { "type": "funnel", "steps": [{ "label": "Only", "events": ["x"] }] }
        }]);
        assert!(parse(cfg).unwrap_err().contains("two steps"));

        // Retention days must be positive.
        let mut cfg = test_config_value();
        cfg["metrics"] = json!([{
            "id": "m1", "title": "M", "unit": "percent", "kind": "table",
            "query": { "type": "retention", "events": ["x"], "days": [0] }
        }]);
        assert!(parse(cfg).unwrap_err().contains("retention days"));

        // Empty title.
        let mut cfg = test_config_value();
        cfg["metrics"] = json!([{
            "id": "m1", "title": "", "unit": "count",
            "query": { "type": "unique_users", "events": ["x"] }
        }]);
        assert!(parse(cfg).unwrap_err().contains("title"));

        // The shipped test config itself is valid.
        assert!(parse(test_config_value()).is_ok());
    }

    #[test]
    fn test_config_roundtrip_serialization() {
        let cfg = test_config();
        let value = serde_json::to_value(&cfg).unwrap();
        let again: DashboardConfig = serde_json::from_value(value).unwrap();
        assert_eq!(again.metrics.len(), cfg.metrics.len());
        validate_config(&again).unwrap();
    }

    #[test]
    fn test_helpers() {
        assert_eq!(parse_ram_bytes(&json!("16GB")), Some(16 * 1024 * 1024 * 1024));
        assert_eq!(parse_ram_bytes(&json!("8 GB")), Some(8 * 1024 * 1024 * 1024));
        assert_eq!(parse_ram_bytes(&json!("512MB")), Some(512 * 1024 * 1024));
        assert_eq!(parse_ram_bytes(&json!("-3GB")), None);

        assert_eq!(compare_versions("3.2.10", "3.2.2"), std::cmp::Ordering::Greater);
        assert_eq!(compare_versions("3.0.0", "3.0.0"), std::cmp::Ordering::Equal);

        assert_eq!(normalize_os_name(Some("darwin")), "macOS");
        assert_eq!(normalize_os_name(Some("win32")), "Windows");
        assert_eq!(normalize_os_name(Some("")), "");
        assert_eq!(normalize_os_name(None), "");

        let props = json!({ "app_v": "1.2.3" }).as_object().cloned().unwrap();
        assert_eq!(
            parse_posthog_version(&props, &["app_v".to_string()]),
            Some("1.2.3".to_string())
        );
        assert_eq!(parse_posthog_version(&props, &["other".to_string()]), None);

        // Config-driven property names only.
        let props = json!({ "$os": "linux" }).as_object().cloned().unwrap();
        assert_eq!(
            parse_posthog_version(&props, &["$os".to_string()]),
            Some("linux".to_string())
        );
    }
}
