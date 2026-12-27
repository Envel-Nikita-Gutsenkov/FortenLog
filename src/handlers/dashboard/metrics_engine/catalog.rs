//! Product-agnostic dashboard metric configuration.
//!
//! Nothing in this module (or in the rest of the engine) knows about a specific
//! product, event name or property name. A dashboard supplies a JSON config:
//!
//! ```json
//! {
//!   "settings": { "version_props": ["app_version"] },
//!   "sections": [{ "id": "users", "title": { "ru": "Пользователи", "en": "Users" } }],
//!   "metrics": [
//!     {
//!       "id": "dau",
//!       "section": "users",
//!       "title": { "ru": "DAU", "en": "DAU" },
//!       "unit": "users",
//!       "kind": "timeseries",
//!       "chart": "line",
//!       "query": { "type": "unique_users_series" }
//!     }
//!   ]
//! }
//! ```
//!
//! The engine validates the config and interprets it; a product-specific
//! config is just data saved next to a project.

use super::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Whitelisted metric units. The UI formats values based on these.
pub const UNITS: &[&str] = &[
    "count", "users", "percent", "bytes", "bytes_per_sec", "seconds", "ratio",
];

/// Whitelisted output kinds.
pub const KINDS: &[&str] = &[
    "kpi", "timeseries", "distribution", "funnel", "table", "stats", "outcomes",
];

/// Whitelisted chart types the frontend knows how to draw.
pub const CHARTS: &[&str] = &[
    "kpi", "line", "bar", "horizontal_bar", "pie", "doughnut", "funnel", "table", "stats",
];

/// Whitelisted filter operators.
pub const OPS: &[&str] = &["eq", "ne", "exists", "not_exists", "gt", "gte", "lt", "lte", "in", "contains"];

pub const MAX_METRICS: usize = 200;
pub const MAX_CONDITIONS: usize = 50;

/// Settings that tell the loader how to normalize telemetry columns. Defaults
/// are generic property names, never product-specific ones.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoadSettings {
    #[serde(default = "default_version_props")]
    pub version_props: Vec<String>,
    #[serde(default = "default_arch_props")]
    pub arch_props: Vec<String>,
    #[serde(default = "default_ram_props")]
    pub ram_props: Vec<String>,
    #[serde(default = "default_os_props")]
    pub os_props: Vec<String>,
    #[serde(default = "default_os_version_props")]
    pub os_version_props: Vec<String>,
}

fn default_version_props() -> Vec<String> {
    vec!["version".to_string(), "app_version".to_string(), "release_version".to_string()]
}
fn default_arch_props() -> Vec<String> {
    vec!["arch".to_string(), "os_arch".to_string(), "cpu_arch".to_string()]
}
fn default_ram_props() -> Vec<String> {
    vec!["ram_total".to_string(), "ram_bytes".to_string(), "memory_size".to_string()]
}
fn default_os_props() -> Vec<String> {
    vec!["$os".to_string(), "os".to_string(), "os_platform".to_string()]
}
fn default_os_version_props() -> Vec<String> {
    vec!["os_version".to_string()]
}

impl Default for LoadSettings {
    fn default() -> Self {
        LoadSettings {
            version_props: default_version_props(),
            arch_props: default_arch_props(),
            ram_props: default_ram_props(),
            os_props: default_os_props(),
            os_version_props: default_os_version_props(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SectionConfig {
    pub id: String,
    #[serde(default)]
    pub title: Localized,
}

/// A single row predicate. `field` resolves against normalized event columns
/// or `prop:<key>` / `$set:<key>` payload properties.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WhereClause {
    pub field: String,
    #[serde(default = "default_op")]
    pub op: String,
    #[serde(default)]
    pub value: Value,
}

fn default_op() -> String {
    "eq".to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Selector {
    /// Event names to match. Empty or `["*"]` matches any event.
    #[serde(default = "default_events")]
    pub events: Vec<String>,
    /// Restrict to an event source: `posthog` or `sentry`.
    #[serde(default)]
    pub event_kind: Option<String>,
    /// Additional predicates (all must match).
    #[serde(default, rename = "where", alias = "conditions")]
    pub conditions: Vec<WhereClause>,
}

fn default_events() -> Vec<String> {
    vec!["*".to_string()]
}

impl Default for Selector {
    fn default() -> Self {
        Selector {
            events: default_events(),
            event_kind: None,
            conditions: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SelectorQuery {
    #[serde(flatten)]
    pub selector: Selector,
    #[serde(default)]
    pub label: Option<Localized>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CountSeriesItem {
    pub label: Localized,
    #[serde(default)]
    pub events: Vec<String>,
    #[serde(default)]
    pub event_kind: Option<String>,
    #[serde(default, rename = "where", alias = "conditions")]
    pub conditions: Vec<WhereClause>,
    /// Render the series as "no data" (null points) instead of zeroes.
    #[serde(default)]
    pub no_data: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UniqueUsersQuery {
    #[serde(flatten)]
    pub selector: Selector,
    /// Rolling window of N days ending at the end of the period.
    #[serde(default)]
    pub window_days: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CountSeriesQuery {
    #[serde(flatten)]
    pub selector: Selector,
    #[serde(default)]
    pub series: Vec<CountSeriesItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RatioSeriesQuery {
    pub numerator: Selector,
    pub denominator: Selector,
    #[serde(default)]
    pub label: Option<Localized>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FunnelStep {
    pub label: Localized,
    #[serde(flatten)]
    pub selector: Selector,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FunnelQuery {
    pub steps: Vec<FunnelStep>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RetentionQuery {
    #[serde(flatten)]
    pub selector: Selector,
    #[serde(default = "default_retention_days")]
    pub days: Vec<i64>,
}

fn default_retention_days() -> Vec<i64> {
    vec![1, 7, 30]
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LatestDistributionQuery {
    #[serde(flatten)]
    pub selector: Selector,
    pub dimension: String,
    /// Drop empty values from the distribution.
    #[serde(default)]
    pub exclude_empty: bool,
    /// Group empty values under a localized "Unknown" label.
    #[serde(default)]
    pub unknown_label: bool,
    /// Optional display formatting: `bytes` (human-readable RAM label).
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DistributionQuery {
    #[serde(flatten)]
    pub selector: Selector,
    pub dimension: String,
    /// Group by the first line of the value (stack traces / multi-line titles).
    #[serde(default)]
    pub group_first_line: bool,
    /// Add a `unique_users` column to each row.
    #[serde(default)]
    pub unique_users: bool,
    #[serde(default)]
    pub exclude_empty: bool,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PairedOutcomesQuery {
    pub start: Selector,
    pub end: Selector,
    /// Property holding the outcome of the paired `end` event, e.g. `prop:exit_code`.
    #[serde(default)]
    pub outcome_field: Option<String>,
    /// Value of `outcome_field` that means success (default `0`).
    #[serde(default)]
    pub success_value: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CounterConfig {
    pub label: Localized,
    pub field: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CumulativeDeltaQuery {
    #[serde(flatten)]
    pub selector: Selector,
    pub counters: Vec<CounterConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SumSeriesQuery {
    #[serde(flatten)]
    pub selector: Selector,
    #[serde(default)]
    pub fields: Vec<String>,
    #[serde(default)]
    pub label: Option<Localized>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SumRow {
    pub label: Localized,
    #[serde(default)]
    pub fields: Vec<String>,
    /// Count matching events instead of summing fields.
    #[serde(default)]
    pub count_events: bool,
    #[serde(default)]
    pub no_data: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SumRowsQuery {
    #[serde(flatten)]
    pub selector: Selector,
    pub rows: Vec<SumRow>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PercentOfSumQuery {
    #[serde(flatten)]
    pub selector: Selector,
    #[serde(default)]
    pub numerator_fields: Vec<String>,
    #[serde(default)]
    pub denominator_fields: Vec<String>,
    #[serde(default)]
    pub label: Option<Localized>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StatsQuery {
    #[serde(flatten)]
    pub selector: Selector,
    /// Single numeric property to aggregate.
    #[serde(default)]
    pub field: Option<String>,
    /// Or derive a per-event ratio: sum(numerator_fields) / denominator_field.
    #[serde(default)]
    pub numerator_fields: Vec<String>,
    #[serde(default)]
    pub denominator_field: Option<String>,
    /// Percentile list (P50 is reported as median).
    #[serde(default = "default_percentiles")]
    pub percentiles: Vec<f64>,
}

fn default_percentiles() -> Vec<f64> {
    vec![50.0, 95.0]
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ErrorFreeUsersQuery {
    #[serde(flatten)]
    pub active: Selector,
    pub errors: Selector,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum QueryConfig {
    UniqueUsers(UniqueUsersQuery),
    UniqueUsersSeries(SelectorQuery),
    NewReturning(SelectorQuery),
    CountSeries(CountSeriesQuery),
    RatioSeries(RatioSeriesQuery),
    Funnel(FunnelQuery),
    Retention(RetentionQuery),
    LatestDistribution(LatestDistributionQuery),
    Distribution(DistributionQuery),
    VersionTimeline(SelectorQuery),
    CurrentVersionShare(SelectorQuery),
    PairedOutcomes(PairedOutcomesQuery),
    CumulativeDelta(CumulativeDeltaQuery),
    SumSeries(SumSeriesQuery),
    SumRows(SumRowsQuery),
    PercentOfSum(PercentOfSumQuery),
    Stats(StatsQuery),
    ErrorFreeUsers(ErrorFreeUsersQuery),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MetricConfig {
    pub id: String,
    #[serde(default = "default_section")]
    pub section: String,
    pub title: Localized,
    #[serde(default)]
    pub description: Localized,
    #[serde(default)]
    pub formula: Localized,
    #[serde(default = "default_unit")]
    pub unit: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub chart: String,
    /// Optional localized note surfaced as `meta.note` (e.g. why data is missing).
    #[serde(default)]
    pub note: Option<Localized>,
    pub query: QueryConfig,
}

fn default_section() -> String {
    "general".to_string()
}
fn default_unit() -> String {
    "count".to_string()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DashboardConfig {
    #[serde(default)]
    pub settings: LoadSettings,
    #[serde(default)]
    pub sections: Vec<SectionConfig>,
    #[serde(default)]
    pub metrics: Vec<MetricConfig>,
}

impl DashboardConfig {
    pub fn find_metric(&self, id: &str) -> Option<&MetricConfig> {
        self.metrics.iter().find(|m| m.id == id)
    }

    pub fn section_title(&self, id: &str, lang: Lang) -> String {
        if let Some(sec) = self.sections.iter().find(|s| s.id == id) {
            let t = sec.title.pick(lang);
            if !t.is_empty() {
                return t.to_string();
            }
        }
        id.to_string()
    }
}

/// Localizes a metric's title/description/formula for the catalog.
pub fn localized_metric(
    metric: &MetricConfig,
    config: &DashboardConfig,
    lang: Lang,
) -> (String, String, String, String) {
    (
        metric.title.pick(lang).to_string(),
        metric.description.pick(lang).to_string(),
        metric.formula.pick(lang).to_string(),
        config.section_title(&metric.section, lang),
    )
}

/// Resolves a metric's effective kind/chart, inferring defaults from the query.
/// Default output kind implied by a metric's query type when `kind` is empty.
pub fn query_kind(query: &QueryConfig) -> &'static str {
    match query {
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
    }
}

pub fn effective_kind(metric: &MetricConfig, query_kind: &'static str) -> &'static str {
    if !metric.kind.is_empty() {
        return match metric.kind.as_str() {
            "kpi" => "kpi",
            "timeseries" => "timeseries",
            "distribution" => "distribution",
            "funnel" => "funnel",
            "table" => "table",
            "stats" => "stats",
            "outcomes" => "outcomes",
            _ => query_kind,
        };
    }
    query_kind
}

pub fn effective_chart(metric: &MetricConfig, kind: &str) -> String {
    if !metric.chart.is_empty() && CHARTS.contains(&metric.chart.as_str()) {
        return metric.chart.clone();
    }
    match kind {
        "kpi" => "kpi",
        "timeseries" => "line",
        "distribution" => "horizontal_bar",
        "funnel" => "funnel",
        "table" => "table",
        "stats" => "table",
        "outcomes" => "bar",
        _ => "bar",
    }
    .to_string()
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn validate_selector(sel: &Selector, path: &str) -> Result<(), String> {
    if sel.conditions.len() > MAX_CONDITIONS {
        return Err(format!("{}: too many conditions", path));
    }
    if let Some(kind) = sel.event_kind.as_deref() {
        if kind != "posthog" && kind != "sentry" {
            return Err(format!("{}: unsupported event_kind '{}'", path, kind));
        }
    }
    for cond in &sel.conditions {
        if cond.field.trim().is_empty() {
            return Err(format!("{}: empty filter field", path));
        }
        if !OPS.contains(&cond.op.as_str()) {
            return Err(format!("{}: unsupported filter operator '{}'", path, cond.op));
        }
    }
    Ok(())
}

/// Validates a dashboard config: unique ids, whitelisted units/charts/operators
/// and safe dimension/field names. Returns a human-readable error on failure.
pub fn validate_config(config: &DashboardConfig) -> Result<(), String> {
    if config.metrics.len() > MAX_METRICS {
        return Err(format!("too many metrics (max {})", MAX_METRICS));
    }
    let mut seen: HashSet<String> = HashSet::new();
    for m in &config.metrics {
        if !valid_id(&m.id) {
            return Err(format!("invalid metric id '{}'", m.id));
        }
        if !seen.insert(m.id.clone()) {
            return Err(format!("duplicate metric id '{}'", m.id));
        }
        if m.title.is_empty() {
            return Err(format!("metric '{}' has no title", m.id));
        }
        if !UNITS.contains(&m.unit.as_str()) {
            return Err(format!("metric '{}': unsupported unit '{}'", m.id, m.unit));
        }
        if !m.kind.is_empty() && !KINDS.contains(&m.kind.as_str()) {
            return Err(format!("metric '{}': unsupported kind '{}'", m.id, m.kind));
        }
        if !m.chart.is_empty() && !CHARTS.contains(&m.chart.as_str()) {
            return Err(format!("metric '{}': unsupported chart '{}'", m.id, m.chart));
        }
        let path = format!("metric '{}'", m.id);
        match &m.query {
            QueryConfig::UniqueUsers(q) => validate_selector(&q.selector, &path)?,
            QueryConfig::UniqueUsersSeries(q)
            | QueryConfig::NewReturning(q)
            | QueryConfig::VersionTimeline(q)
            | QueryConfig::CurrentVersionShare(q) => validate_selector(&q.selector, &path)?,
            QueryConfig::CountSeries(q) => {
                validate_selector(&q.selector, &path)?;
                for item in &q.series {
                    validate_selector(
                        &Selector {
                            events: if item.events.is_empty() { default_events() } else { item.events.clone() },
                            event_kind: item.event_kind.clone(),
                            conditions: item.conditions.clone(),
                        },
                        &path,
                    )?;
                }
            }
            QueryConfig::RatioSeries(q) => {
                validate_selector(&q.numerator, &path)?;
                validate_selector(&q.denominator, &path)?;
            }
            QueryConfig::Funnel(q) => {
                if q.steps.len() < 2 {
                    return Err(format!("{}: funnel requires at least two steps", path));
                }
                for step in &q.steps {
                    validate_selector(&step.selector, &path)?;
                }
            }
            QueryConfig::Retention(q) => {
                validate_selector(&q.selector, &path)?;
                if q.days.is_empty() || q.days.iter().any(|d| *d <= 0 || *d > 3650) {
                    return Err(format!("{}: invalid retention days", path));
                }
            }
            QueryConfig::LatestDistribution(q) => {
                validate_selector(&q.selector, &path)?;
                if q.dimension.trim().is_empty() {
                    return Err(format!("{}: empty dimension", path));
                }
            }
            QueryConfig::Distribution(q) => {
                validate_selector(&q.selector, &path)?;
                if q.dimension.trim().is_empty() {
                    return Err(format!("{}: empty dimension", path));
                }
            }
            QueryConfig::PairedOutcomes(q) => {
                validate_selector(&q.start, &path)?;
                validate_selector(&q.end, &path)?;
            }
            QueryConfig::CumulativeDelta(q) => {
                validate_selector(&q.selector, &path)?;
                if q.counters.is_empty() {
                    return Err(format!("{}: cumulative_delta requires counters", path));
                }
                if q.counters.iter().any(|c| c.field.trim().is_empty()) {
                    return Err(format!("{}: counter field must not be empty", path));
                }
            }
            QueryConfig::SumSeries(q) => {
                validate_selector(&q.selector, &path)?;
                if q.fields.is_empty() {
                    return Err(format!("{}: sum_series requires fields", path));
                }
            }
            QueryConfig::SumRows(q) => {
                validate_selector(&q.selector, &path)?;
                if q.rows.is_empty() {
                    return Err(format!("{}: sum_rows requires rows", path));
                }
            }
            QueryConfig::PercentOfSum(q) => {
                validate_selector(&q.selector, &path)?;
                if q.denominator_fields.is_empty() {
                    return Err(format!("{}: percent_of_sum requires denominator_fields", path));
                }
            }
            QueryConfig::Stats(q) => {
                validate_selector(&q.selector, &path)?;
                let has_field = q.field.is_some();
                let has_ratio = !q.numerator_fields.is_empty() && q.denominator_field.is_some();
                if !has_field && !has_ratio {
                    return Err(format!("{}: stats requires field or numerator/denominator", path));
                }
            }
            QueryConfig::ErrorFreeUsers(q) => {
                validate_selector(&q.active, &path)?;
                validate_selector(&q.errors, &path)?;
            }
        }
    }
    Ok(())
}
