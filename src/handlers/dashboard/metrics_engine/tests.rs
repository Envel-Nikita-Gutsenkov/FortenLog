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

    fn ev(day: u32, name: &str, user: Option<&str>, os: &str, version: Option<&str>, props: serde_json::Value) -> TelemetryEvent {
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
            arch: props_map.get("os_arch").and_then(|v| v.as_str()).map(|s| s.to_string()),
            ram_bytes: props_map.get("ram_total").and_then(parse_ram_bytes),
            os_version: None,
            props: props_map,
        }
    }

    fn sentry_ev(day: u32, title: &str, os: &str, version: &str, user: Option<&str>, props: serde_json::Value) -> TelemetryEvent {
        let mut e = ev(day, title, user, os, Some(version), props);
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

    #[test]
    fn test_dau_unique_users_and_duplicate_event_dedupe() {
        // Duplicate event is removed by the loader; DAU counts unique users only.
        let events = vec![
            ev(1, "Heartbeat", Some("u1"), "Windows", None, json!({})),
            ev(1, "Heartbeat", Some("u1"), "Windows", None, json!({})),
            ev(1, "Heartbeat", Some("u2"), "Linux", None, json!({})),
            ev(2, "Heartbeat", Some("u1"), "Windows", None, json!({})),
        ];
        let ds = dataset(events, &[("u1", 1), ("u2", 1)]);
        let res = evaluate(&ds, "dau", &params(1, 2, Granularity::Day)).unwrap();
        let vals = series_values(&res, 0);
        assert_eq!(vals[0], json!(2));
        assert_eq!(vals[1], json!(1));
    }

    #[test]
    fn test_new_and_returning_users() {
        let events = vec![
            ev(1, "Heartbeat", Some("u1"), "Windows", None, json!({})),
            ev(2, "Heartbeat", Some("u1"), "Windows", None, json!({})),
            ev(2, "Heartbeat", Some("u2"), "Windows", None, json!({})),
        ];
        // u1 first seen day 1, u2 first seen day 2
        let ds = dataset(events, &[("u1", 1), ("u2", 2)]);
        let res = evaluate(&ds, "user_activity", &params(1, 2, Granularity::Day)).unwrap();
        let new_vals = series_values(&res, 0);
        let ret_vals = series_values(&res, 1);
        assert_eq!(new_vals[0], json!(1)); // u1 new on day 1
        assert_eq!(new_vals[1], json!(1)); // u2 new on day 2
        assert_eq!(ret_vals[0], json!(0));
        assert_eq!(ret_vals[1], json!(1)); // u1 returned on day 2
    }

    #[test]
    fn test_percent_bounds_and_no_data() {
        let events = vec![];
        let ds = dataset(events, &[]);
        for def in METRICS {
            let res = evaluate(&ds, def.id, &params(1, 30, Granularity::Day)).unwrap();
            if let Some(v) = res.get("value").and_then(|v| v.as_f64()) {
                assert!((0.0..=100.0).contains(&v), "metric {} produced out of range {}", def.id, v);
            }
            if let Some(rows) = res.get("rows").and_then(|v| v.as_array()) {
                for row in rows {
                    if let Some(p) = row.get("percent").and_then(|v| v.as_f64()) {
                        assert!((0.0..=100.0).contains(&p), "metric {} row percent {}", def.id, p);
                    }
                }
            }
        }
        // No data must be null, not zero, for derived metrics.
        let no_http = evaluate(&ds, "no_http_share", &params(1, 30, Granularity::Day)).unwrap();
        assert!(no_http["value"].is_null());
    }

    #[test]
    fn test_download_sources_and_saved_traffic() {
        let events = vec![
            ev(
                1,
                "Download Campaign Finished",
                Some("u1"),
                "Windows",
                None,
                json!({"http_bytes": 100, "p2p_bytes": 50, "local_bytes": 50, "mirror_bytes_x": 999}),
            ),
            ev(
                2,
                "Download Campaign Finished",
                Some("u1"),
                "Windows",
                None,
                json!({"http_bytes": 300, "p2p_bytes": 0, "local_bytes": 0}),
            ),
        ];
        let ds = dataset(events, &[("u1", 1)]);
        let sources = evaluate(&ds, "download_sources", &params(1, 2, Granularity::Day)).unwrap();
        let rows = sources["rows"].as_array().unwrap();
        // HTTP = 400, P2P = 50, local = 50, total = 500 (mirror_bytes must not be added)
        assert_eq!(rows[0]["name"], json!("HTTP"));
        assert_eq!(rows[0]["count"], json!(400));
        assert_eq!(rows[0]["percent"], json!(80));
        assert_eq!(rows[1]["count"], json!(50));
        assert_eq!(rows[2]["count"], json!(50));

        let saved = evaluate(&ds, "saved_traffic", &params(1, 2, Granularity::Day)).unwrap();
        let vals = series_values(&saved, 0);
        assert_eq!(vals[0], json!(100));
        assert_eq!(vals[1], json!(0));

        let share = evaluate(&ds, "no_http_share", &params(1, 2, Granularity::Day)).unwrap();
        assert_eq!(share["value"], json!(20));
    }

    #[test]
    fn test_p2p_cumulative_counters_are_deltas_not_sums() {
        let events = vec![
            ev(1, "Heartbeat", Some("u1"), "Windows", None, json!({"p2p_total_downloaded": 100, "p2p_total_uploaded": 10})),
            ev(1, "Heartbeat", Some("u1"), "Windows", None, json!({"p2p_total_downloaded": 100, "p2p_total_uploaded": 10})),
            ev(2, "Heartbeat", Some("u1"), "Windows", None, json!({"p2p_total_downloaded": 150, "p2p_total_uploaded": 10})),
            ev(3, "Heartbeat", Some("u1"), "Windows", None, json!({"p2p_total_downloaded": 20, "p2p_total_uploaded": 5})), // reset
        ];
        let ds = dataset(events, &[("u1", 1)]);
        let res = evaluate(&ds, "p2p_traffic", &params(1, 3, Granularity::Day)).unwrap();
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
    fn test_game_launch_outcomes_incomplete_not_failed() {
        let events = vec![
            ev(1, "Game Launch Started", Some("u1"), "Windows", None, json!({})),
            ev(1, "Game Exited", Some("u1"), "Windows", None, json!({"exit_code": 0})),
            ev(2, "Game Launch Started", Some("u1"), "Windows", None, json!({})),
            ev(2, "Game Exited", Some("u1"), "Windows", None, json!({"exit_code": 1})),
            ev(3, "Game Launch Started", Some("u1"), "Windows", None, json!({})), // never exits
        ];
        let ds = dataset(events, &[("u1", 1)]);
        let res = evaluate(&ds, "game_launch_outcomes", &params(1, 3, Granularity::Day)).unwrap();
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
            ev(1, "Launcher Loaded", Some("u1"), "Windows", Some("3.0.0"), json!({})),
            ev(1, "Game Launch Started", Some("u1"), "Windows", Some("3.0.0"), json!({})),
            ev(1, "Launcher Loaded", Some("u2"), "Windows", Some("3.0.0"), json!({})),
            ev(2, "Launcher Loaded", Some("u3"), "Windows", Some("3.0.0"), json!({})),
            ev(2, "Game Launch Started", Some("u3"), "Windows", Some("3.0.0"), json!({})),
        ];
        let ds = dataset(events, &[("u1", 1), ("u2", 1), ("u3", 2)]);
        let res = evaluate(&ds, "launcher_to_game_conversion", &params(1, 2, Granularity::Day)).unwrap();
        let funnel = res["funnel"].as_array().unwrap();
        assert_eq!(funnel[0]["count"], json!(3));
        assert_eq!(funnel[0]["percent"], json!(100.0));
        assert_eq!(funnel[1]["count"], json!(2));
        let p = funnel[1]["percent"].as_f64().unwrap();
        assert!((p - 66.67).abs() < 0.1);
    }

    #[test]
    fn test_retention_exact_day_matured_cohorts() {
        // u1 first seen day 1, returns day 2 (D1)
        // u2 first seen day 1, does not return
        // u3 first seen day 5 (D1 would be day 6; within period)
        let events = vec![
            ev(1, "Heartbeat", Some("u1"), "Windows", None, json!({})),
            ev(2, "Heartbeat", Some("u1"), "Windows", None, json!({})),
            ev(1, "Heartbeat", Some("u2"), "Windows", None, json!({})),
            ev(5, "Heartbeat", Some("u3"), "Windows", None, json!({})),
            ev(6, "Heartbeat", Some("u3"), "Windows", None, json!({})),
            ev(10, "Heartbeat", Some("u4"), "Windows", None, json!({})),
        ];
        let ds = dataset(events, &[("u1", 1), ("u2", 1), ("u3", 5), ("u4", 10)]);
        // period 1..10: D1 cohort = first seen in [1, 9] = u1,u2,u3; retained on +1 = u1,u3 => 2/3
        let res = evaluate(&ds, "retention", &params(1, 10, Granularity::Day)).unwrap();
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
            ev(1, "Launcher Loaded", Some("u1"), "Windows", Some("3.0.0"), json!({})),
            ev(1, "Launcher Loaded", Some("u2"), "Windows", Some("3.2.10"), json!({})),
            ev(1, "Launcher Loaded", Some("u3"), "Windows", Some("3.2.2"), json!({})),
        ];
        let ds = dataset(events, &[("u1", 1), ("u2", 1), ("u3", 1)]);
        let dist = evaluate(&ds, "version_distribution", &params(1, 1, Granularity::Day)).unwrap();
        let rows = dist["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["name"], json!("3.0.0")); // sorted by count then version

        let share = evaluate(&ds, "current_version_share", &params(1, 1, Granularity::Day)).unwrap();
        assert_eq!(share["meta"]["current_version"], json!("3.2.10"));
        let p = share["value"].as_f64().unwrap();
        assert!((p - 33.33).abs() < 0.1);
    }

    #[test]
    fn test_errors_and_top_errors_no_hwid() {
        let events = vec![
            sentry_ev(1, "Error: Game Crash: java.lang.NullPointerException\nstack...", "Windows", "3.2.0", None, json!({})),
            sentry_ev(1, "Error: Game Crash: java.lang.NullPointerException\nother stack", "Windows", "3.2.0", None, json!({})),
            sentry_ev(2, "TypeError: boom", "Linux", "3.1.0", None, json!({})),
        ];
        let ds = dataset(events, &[]);
        let top = evaluate(&ds, "top_errors", &params(1, 2, Granularity::Day)).unwrap();
        let rows = top["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["name"], json!("Error: Game Crash: java.lang.NullPointerException"));
        assert_eq!(rows[0]["count"], json!(2));
        assert!(rows[0]["unique_users"].is_null());

        let free = evaluate(&ds, "error_free_users_rate", &params(1, 2, Granularity::Day)).unwrap();
        assert!(free["value"].is_null()); // cannot compute without hwid

        let by_ver = evaluate(&ds, "errors_by_version", &params(1, 2, Granularity::Day)).unwrap();
        let vrows = by_ver["rows"].as_array().unwrap();
        assert_eq!(vrows[0]["name"], json!("3.2.0"));
        assert_eq!(vrows[0]["count"], json!(2));
    }

    #[test]
    fn test_filters_by_os_and_version() {
        let events = vec![
            ev(1, "Heartbeat", Some("u1"), "Windows", Some("3.0.0"), json!({})),
            ev(1, "Heartbeat", Some("u2"), "Linux", Some("3.0.0"), json!({})),
            ev(1, "Heartbeat", Some("u3"), "Windows", Some("3.2.0"), json!({})),
        ];
        let ds = dataset(events, &[("u1", 1), ("u2", 1), ("u3", 1)]);
        let mut p = params(1, 1, Granularity::Day);
        p.filters.os = Some("Windows".to_string());
        let res = evaluate(&ds, "active_users", &p).unwrap();
        assert_eq!(res["value"], json!(2));

        let mut p2 = params(1, 1, Granularity::Day);
        p2.filters.launcher_version = Some("3.0.0".to_string());
        let res2 = evaluate(&ds, "active_users", &p2).unwrap();
        assert_eq!(res2["value"], json!(2));
    }

    #[test]
    fn test_weekly_and_monthly_buckets() {
        let events = vec![
            ev(1, "Heartbeat", Some("u1"), "Windows", None, json!({})),
            ev(8, "Heartbeat", Some("u1"), "Windows", None, json!({})),
        ];
        let ds = dataset(events, &[("u1", 1)]);
        let month = evaluate(&ds, "dau", &params(1, 30, Granularity::Month)).unwrap();
        assert_eq!(month["series"][0]["points"].as_array().unwrap().len(), 1);
        let week = evaluate(&ds, "dau", &params(1, 14, Granularity::Week)).unwrap();
        assert!(week["series"][0]["points"].as_array().unwrap().len() >= 2);
    }

    #[test]
    fn test_ram_parser() {
        assert_eq!(parse_ram_bytes(&json!("16GB")), Some(16 * 1024 * 1024 * 1024));
        assert_eq!(parse_ram_bytes(&json!("8 GB")), Some(8 * 1024 * 1024 * 1024));
        assert_eq!(parse_ram_bytes(&json!("512MB")), Some(512 * 1024 * 1024));
        assert_eq!(parse_ram_bytes(&json!("-3GB")), None);
    }
}
