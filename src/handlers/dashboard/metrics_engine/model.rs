use super::*;
// ---------------------------------------------------------------------------
// Dataset types
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventKind {
    Posthog,
    Sentry,
}

impl EventKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            EventKind::Posthog => "posthog",
            EventKind::Sentry => "sentry",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TelemetryEvent {
    pub ts: DateTime<Utc>,
    pub date: NaiveDate,
    pub kind: EventKind,
    /// Event name for PostHog, error message (title) for Sentry.
    pub name: String,
    pub user: Option<String>,
    pub os: String,
    pub version: Option<String>,
    pub arch: Option<String>,
    pub ram_bytes: Option<i64>,
    pub os_version: Option<String>,
    pub props: Map<String, Value>,
}

/// Generic dashboard filters. `version` and `os` are optional dimensions that
/// are always available from the normalized telemetry columns; the frontend
/// may also show them as configurable filters.
#[derive(Clone, Debug, Default)]
pub struct DashboardFilters {
    pub version: Option<String>,
    pub os: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Granularity {
    Day,
    Week,
    Month,
}

impl Granularity {
    pub fn parse(value: Option<&str>) -> Self {
        match value.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("week") | Some("неделя") | Some("неделю") => Granularity::Week,
            Some("month") | Some("месяц") | Some("месяцев") => Granularity::Month,
            _ => Granularity::Day,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Granularity::Day => "day",
            Granularity::Week => "week",
            Granularity::Month => "month",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    pub fn parse(value: Option<&str>) -> Self {
        match value.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("en") | Some("eng") | Some("english") => Lang::En,
            _ => Lang::Ru,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Lang::Ru => "ru",
            Lang::En => "en",
        }
    }
}

#[derive(Clone, Debug)]
pub struct MetricParams {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub granularity: Granularity,
    pub filters: DashboardFilters,
    pub lang: Lang,
}

#[derive(Clone, Debug)]
pub struct Dataset {
    /// Events inside [from, to], deduplicated and sorted by timestamp ascending.
    pub events: Vec<TelemetryEvent>,
    /// Earliest observed event date per user across all time.
    pub first_seen: HashMap<String, NaiveDate>,
    /// Version history per user across all time, sorted by timestamp ascending.
    pub version_timeline: HashMap<String, Vec<(DateTime<Utc>, String)>>,
    pub data_min_date: Option<NaiveDate>,
    pub data_max_date: Option<NaiveDate>,
    pub from: NaiveDate,
    pub to: NaiveDate,
}

impl Dataset {
    /// All versions that have ever been observed in version-carrying events.
    pub fn available_versions(&self) -> Vec<String> {
        let mut set: HashSet<String> = HashSet::new();
        for list in self.version_timeline.values() {
            for (_, v) in list {
                set.insert(v.clone());
            }
        }
        let mut out: Vec<String> = set.into_iter().collect();
        out.sort_by(|a, b| compare_versions(a, b));
        out
    }

    /// All normalized OS names observed in the loaded period.
    pub fn available_os(&self) -> Vec<String> {
        let mut set: HashSet<String> = HashSet::new();
        for ev in &self.events {
            if !ev.os.is_empty() {
                set.insert(ev.os.clone());
            }
        }
        let mut out: Vec<String> = set.into_iter().collect();
        out.sort();
        out
    }
}

/// Localized string used by metric configs. Accepts either `"текст"` or
/// `{"ru": "текст", "en": "text"}`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Localized {
    Plain(String),
    Map {
        #[serde(default)]
        ru: String,
        #[serde(default)]
        en: String,
    },
}

impl Default for Localized {
    fn default() -> Self {
        Localized::Plain(String::new())
    }
}

impl Localized {
    pub fn new(ru: &str, en: &str) -> Self {
        Localized::Map {
            ru: ru.to_string(),
            en: en.to_string(),
        }
    }

    pub fn pick(&self, lang: Lang) -> &str {
        match self {
            Localized::Plain(s) => s,
            Localized::Map { ru, en } => {
                if lang == Lang::En && !en.is_empty() {
                    en
                } else {
                    ru
                }
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Localized::Plain(s) => s.is_empty(),
            Localized::Map { ru, en } => ru.is_empty() && en.is_empty(),
        }
    }
}
