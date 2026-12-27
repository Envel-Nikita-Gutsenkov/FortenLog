use super::*;
// ---------------------------------------------------------------------------
// Catalog
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct MetricDef {
    pub id: &'static str,
    pub section: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub formula: &'static str,
    pub unit: &'static str,
    pub kind: &'static str,
    pub chart: &'static str,
}

pub const SECTION_USERS: &str = "Пользователи и активность";
pub const SECTION_VERSIONS: &str = "Версии и обновления";
pub const SECTION_STABILITY: &str = "Стабильность";
pub const SECTION_DOWNLOADS: &str = "Загрузки и P2P";
pub const SECTION_TECH: &str = "Техническая аудитория";

/// All metrics exposed by the dashboard engine.
pub const METRICS: &[MetricDef] = &[
    // --- Пользователи и активность -------------------------------------
    MetricDef {
        id: "active_users",
        section: SECTION_USERS,
        title: "Активные пользователи",
        description: "Количество уникальных пользователей, отправивших хотя бы одно событие телеметрии за выбранный период.",
        formula: "COUNT(DISTINCT hwid) за период",
        unit: "users",
        kind: "kpi",
        chart: "kpi",
    },
    MetricDef {
        id: "dau",
        section: SECTION_USERS,
        title: "DAU — активные пользователи по дням",
        description: "Количество уникальных пользователей с хотя бы одним событием телеметрии в каждом временном интервале.",
        formula: "COUNT(DISTINCT hwid) за интервал",
        unit: "users",
        kind: "timeseries",
        chart: "line",
    },
    MetricDef {
        id: "wau",
        section: SECTION_USERS,
        title: "WAU — активные за 7 дней",
        description: "Количество уникальных пользователей, активных в скользящем окне 7 дней, заканчивающемся последним днём выбранного периода (в пределах периода).",
        formula: "COUNT(DISTINCT hwid) за [последний день периода − 6 дней; последний день периода]",
        unit: "users",
        kind: "kpi",
        chart: "kpi",
    },
    MetricDef {
        id: "mau",
        section: SECTION_USERS,
        title: "MAU — активные за 30 дней",
        description: "Количество уникальных пользователей, активных в скользящем окне 30 дней, заканчивающемся последним днём выбранного периода (в пределах периода).",
        formula: "COUNT(DISTINCT hwid) за [последний день периода − 29 дней; последний день периода]",
        unit: "users",
        kind: "kpi",
        chart: "kpi",
    },
    MetricDef {
        id: "user_activity",
        section: SECTION_USERS,
        title: "Новые и вернувшиеся пользователи",
        description: "По каждому интервалу: новые — пользователи, чьё первое событие за всё время попало в этот интервал; вернувшиеся — активные пользователи, впервые появившиеся раньше интервала.",
        formula: "Новые = COUNT(DISTINCT hwid), где MIN(timestamp за всё время) внутри интервала; Вернувшиеся = активные в интервале, у которых MIN(timestamp) раньше начала интервала",
        unit: "users",
        kind: "timeseries",
        chart: "bar",
    },
    MetricDef {
        id: "launches",
        section: SECTION_USERS,
        title: "Запуски лаунчера и игры по дням",
        description: "Количество событий запуска лаунчера (Launcher Loaded) и запуска игры (Game Launch Started) по интервалам. Точные дубликаты событий исключены.",
        formula: "COUNT(событий Launcher Loaded) и COUNT(событий Game Launch Started) по интервалам",
        unit: "count",
        kind: "timeseries",
        chart: "bar",
    },
    MetricDef {
        id: "game_launches_per_user",
        section: SECTION_USERS,
        title: "Среднее число запусков игры на пользователя",
        description: "Отношение числа запусков игры к числу уникальных пользователей, запускавших игру, в каждом интервале. Если в интервале запусков не было — нет данных.",
        formula: "COUNT(Game Launch Started) / COUNT(DISTINCT hwid с Game Launch Started) за интервал",
        unit: "ratio",
        kind: "timeseries",
        chart: "line",
    },
    MetricDef {
        id: "launcher_to_game_conversion",
        section: SECTION_USERS,
        title: "Конверсия открытия лаунчера в запуск игры",
        description: "Воронка: пользователи, открывшие лаунчер за период, и из них — те, кто после первого открытия лаунчера в периоде запустил игру. Проценты считаются относительно первого шага.",
        formula: "Шаг 1 = COUNT(DISTINCT hwid с Launcher Loaded); Шаг 2 = COUNT(DISTINCT hwid из шага 1 с Game Launch Started после первого Launcher Loaded); Доля = Шаг 2 / Шаг 1 × 100%",
        unit: "percent",
        kind: "funnel",
        chart: "funnel",
    },
    MetricDef {
        id: "retention",
        section: SECTION_USERS,
        title: "Удержание пользователей (Retention D1, D7, D30)",
        description: "Доля пользователей из когорты (по дате первого события) вернувшихся ровно на N-й день после первого события. Учитываются только когорты, у которых N-й день уже наступил в пределах периода.",
        formula: "Для N ∈ {1, 7, 30}: когорта = новые пользователи с первым событием в D, где D + N ≤ конец периода; удержанные = активные в день D + N; Retention = удержанные / когорта × 100%",
        unit: "percent",
        kind: "table",
        chart: "table",
    },

    // --- Версии и обновления -------------------------------------------
    MetricDef {
        id: "version_distribution",
        section: SECTION_VERSIONS,
        title: "Распределение активных пользователей по версиям лаунчера",
        description: "Активные пользователи периода, сгруппированные по последней известной версии лаунчера. Пользователи без известной версии попадают в группу «Неизвестно».",
        formula: "COUNT(DISTINCT hwid) по последней известной версии; Доля = COUNT(версия) / COUNT(всего активных) × 100%",
        unit: "users",
        kind: "distribution",
        chart: "horizontalBar",
    },
    MetricDef {
        id: "version_timeline",
        section: SECTION_VERSIONS,
        title: "Динамика распространения версий по дням",
        description: "Количество активных пользователей на каждой версии лаунчера по интервалам. Версия пользователя на интервал определяется по последнему известному событию версии на конец интервала.",
        formula: "COUNT(DISTINCT hwid) на версию V за интервал, где V — версия пользователя на конец интервала",
        unit: "users",
        kind: "timeseries",
        chart: "multiline",
    },
    MetricDef {
        id: "updates",
        section: SECTION_VERSIONS,
        title: "Успешные и неуспешные обновления",
        description: "Успешные обновления — события Launcher Updated. Неуспешные обновления показываются как «нет данных», так как клиент не отправляет отдельное событие о неудачном обновлении.",
        formula: "Успешные = COUNT(Launcher Updated); Неуспешные = нет данных",
        unit: "count",
        kind: "timeseries",
        chart: "bar",
    },
    MetricDef {
        id: "current_version_share",
        section: SECTION_VERSIONS,
        title: "Доля пользователей на актуальной версии",
        description: "Доля активных пользователей периода, у которых последняя известная версия совпадает с максимальной версией среди активных пользователей (сравнение по семантической версии).",
        formula: "COUNT(DISTINCT hwid с максимальной версией) / COUNT(DISTINCT hwid активных) × 100%",
        unit: "percent",
        kind: "kpi",
        chart: "kpi",
    },

    // --- Стабильность ---------------------------------------------------
    MetricDef {
        id: "game_launch_outcomes",
        section: SECTION_STABILITY,
        title: "Успешные и неуспешные запуски игры по дням",
        description: "Запуск игры (Game Launch Started) сопоставляется со следующим событием Game Exited того же пользователя. Код выхода 0 — успешный запуск, любой другой — неуспешный. Запуски без завершения не считаются неуспешными.",
        formula: "Успешный = exit_code = 0; Неуспешный = exit_code ≠ 0; Незавершённые (нет Game Exited) не входят в обе категории",
        unit: "count",
        kind: "timeseries",
        chart: "bar",
    },
    MetricDef {
        id: "launcher_errors",
        section: SECTION_STABILITY,
        title: "Количество ошибок лаунчера по дням",
        description: "Количество событий об ошибках, поступивших в Sentry, по интервалам. Точные дубликаты исключены.",
        formula: "COUNT(DISTINCT событий Sentry) за интервал",
        unit: "count",
        kind: "timeseries",
        chart: "line",
    },
    MetricDef {
        id: "error_free_users_rate",
        section: SECTION_STABILITY,
        title: "Процент пользователей без фатальных ошибок",
        description: "Доля активных пользователей периода, у которых не было событий ошибок в Sentry. Рассчитывается только если в событиях ошибок присутствует идентификатор пользователя (hwid); иначе — нет данных.",
        formula: "(1 − COUNT(DISTINCT hwid с ошибкой) / COUNT(DISTINCT hwid активных)) × 100%, если hwid доступен",
        unit: "percent",
        kind: "kpi",
        chart: "kpi",
    },
    MetricDef {
        id: "errors_by_version",
        section: SECTION_STABILITY,
        title: "Распределение ошибок по версиям лаунчера",
        description: "Количество событий ошибок Sentry, сгруппированных по версии лаунчера из поля release.",
        formula: "COUNT(событий Sentry) по версии; Доля = COUNT(версия) / COUNT(всех ошибок) × 100%",
        unit: "count",
        kind: "distribution",
        chart: "horizontalBar",
    },
    MetricDef {
        id: "top_errors",
        section: SECTION_STABILITY,
        title: "Наиболее распространённые ошибки",
        description: "Таблица ошибок, сгруппированных по первой строке сообщения. Показаны количество вхождений и число уникальных затронутых пользователей (если hwid присутствует в событиях ошибок).",
        formula: "occurrences = COUNT(событий); unique_users = COUNT(DISTINCT hwid) или нет данных",
        unit: "count",
        kind: "table",
        chart: "table",
    },

    // --- Загрузки и P2P --------------------------------------------------
    MetricDef {
        id: "download_volume",
        section: SECTION_DOWNLOADS,
        title: "Общий объём загруженных данных по дням",
        description: "Суммарный объём данных, загруженных за завершённые кампании (Download Campaign Finished), по источникам HTTP, P2P и локальный кеш. Разбивка по зеркалам не суммируется повторно.",
        formula: "SUM(http_bytes + p2p_bytes + local_bytes) по событиям Download Campaign Finished за интервал",
        unit: "bytes",
        kind: "timeseries",
        chart: "bar",
    },
    MetricDef {
        id: "download_sources",
        section: SECTION_DOWNLOADS,
        title: "Распределение объёма данных по источникам",
        description: "Объём трафика по источникам: HTTP-сервер, P2P-сеть и локальный кеш. Доли считаются от общего объёма.",
        formula: "HTTP = SUM(http_bytes); P2P = SUM(p2p_bytes); Локальный кеш = SUM(local_bytes); Доля = источник / (HTTP + P2P + кеш) × 100%",
        unit: "bytes",
        kind: "distribution",
        chart: "distribution",
    },
    MetricDef {
        id: "p2p_traffic",
        section: SECTION_DOWNLOADS,
        title: "P2P-трафик: получено и отдано по дням",
        description: "Прирост накопительных счётчиков p2p_total_downloaded и p2p_total_uploaded из Heartbeat между последовательными замерами. Первый замер периода используется как базовая точка. При сбросе счётчика учитывается новое значение, отрицательные значения исключены.",
        formula: "Для каждого пользователя: Δ = max(0, значение − предыдущее значение); при сбросе (значение < предыдущего) Δ = значение; сумма Δ по интервалам",
        unit: "bytes",
        kind: "timeseries",
        chart: "line",
    },
    MetricDef {
        id: "saved_traffic",
        section: SECTION_DOWNLOADS,
        title: "Объём сэкономленного серверного трафика",
        description: "Трафик, обслуженный без обращения к HTTP-серверу: из P2P-сети и локального кеша.",
        formula: "SUM(p2p_bytes + local_bytes) по событиям Download Campaign Finished за интервал",
        unit: "bytes",
        kind: "timeseries",
        chart: "bar",
    },
    MetricDef {
        id: "no_http_share",
        section: SECTION_DOWNLOADS,
        title: "Доля трафика без обращения к HTTP-серверу",
        description: "Доля загруженного объёма, обслуженного из P2P и локального кеша, от общего объёма загрузок за период.",
        formula: "(SUM(p2p_bytes) + SUM(local_bytes)) / SUM(http_bytes + p2p_bytes + local_bytes) × 100%",
        unit: "percent",
        kind: "kpi",
        chart: "kpi",
    },
    MetricDef {
        id: "download_speed",
        section: SECTION_DOWNLOADS,
        title: "Скорость загрузки (медиана и P95)",
        description: "Распределение скорости загрузки по кампаниям. В текущей телеметрии нет событий с длительностью загрузки, поэтому значения недоступны.",
        formula: "Медиана и P95 от (байты / длительность загрузки); источник данных отсутствует",
        unit: "bytes_per_sec",
        kind: "stats",
        chart: "stats",
    },
    MetricDef {
        id: "download_duration",
        section: SECTION_DOWNLOADS,
        title: "Продолжительность загрузки (медиана и P95)",
        description: "Распределение длительности загрузки. В текущей телеметрии нет событий с длительностью загрузки, поэтому значения недоступны.",
        formula: "Медиана и P95 от длительности загрузки; источник данных отсутствует",
        unit: "seconds",
        kind: "stats",
        chart: "stats",
    },
    MetricDef {
        id: "download_outcomes",
        section: SECTION_DOWNLOADS,
        title: "Исходы загрузок: успешные, прерванные и неуспешные",
        description: "Успешные загрузки — завершённые кампании Download Campaign Finished. Отдельные события о прерванных и неуспешных загрузках клиент не отправляет, поэтому для них показывается «нет данных» (а не ноль).",
        formula: "Успешные = COUNT(Download Campaign Finished); Прерванные = нет данных; Неуспешные = нет данных",
        unit: "count",
        kind: "distribution",
        chart: "distribution",
    },

    // --- Техническая аудитория -------------------------------------------
    MetricDef {
        id: "os_distribution",
        section: SECTION_TECH,
        title: "Распределение пользователей по операционным системам",
        description: "Активные пользователи периода, сгруппированные по операционной системе (значение $os из телеметрии, приведённое к Windows/macOS/Linux и др.).",
        formula: "COUNT(DISTINCT hwid) по последней известной ОС; Доля = COUNT(ОС) / COUNT(всего активных) × 100%",
        unit: "users",
        kind: "distribution",
        chart: "pie",
    },
    MetricDef {
        id: "os_versions",
        section: SECTION_TECH,
        title: "Версии операционных систем",
        description: "Распределение версий ОС из контекста событий ошибок Sentry. Покрывают только устройства, отправившие ошибку.",
        formula: "COUNT(событий Sentry) по паре «ОС + версия»; Доля = COUNT(ОС и версия) / COUNT(ошибок с версией ОС) × 100%",
        unit: "count",
        kind: "distribution",
        chart: "horizontalBar",
    },
    MetricDef {
        id: "arch_distribution",
        section: SECTION_TECH,
        title: "Распределение по архитектурам процессоров",
        description: "Активные пользователи периода, сгруппированные по архитектуре процессора из события Launcher Loaded (os_arch).",
        formula: "COUNT(DISTINCT hwid) по последней известной архитектуре; Доля = COUNT(архитектура) / COUNT(пользователей с известной архитектурой) × 100%",
        unit: "users",
        kind: "distribution",
        chart: "doughnut",
    },
    MetricDef {
        id: "ram_distribution",
        section: SECTION_TECH,
        title: "Распределение по объёму оперативной памяти",
        description: "Активные пользователи периода, сгруппированные по объёму ОЗУ из события Launcher Loaded (ram_total).",
        formula: "COUNT(DISTINCT hwid) по последнему известному объёму ОЗУ; Доля = COUNT(объём) / COUNT(пользователей с известным ОЗУ) × 100%",
        unit: "users",
        kind: "distribution",
        chart: "horizontalBar",
    },
];

/// English translations for the metric catalog (Russian is the source of truth).
pub struct MetricTranslation {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub formula: &'static str,
}

pub const METRICS_EN: &[MetricTranslation] = &[
    MetricTranslation { id: "active_users", title: "Active users", description: "Number of unique users who sent at least one telemetry event during the selected period.", formula: "COUNT(DISTINCT hwid) over the period" },
    MetricTranslation { id: "dau", title: "DAU — daily active users", description: "Number of unique users with at least one telemetry event in each time interval.", formula: "COUNT(DISTINCT hwid) per interval" },
    MetricTranslation { id: "wau", title: "WAU — active in the last 7 days", description: "Number of unique users active in a rolling 7-day window ending on the last day of the selected period (within the period).", formula: "COUNT(DISTINCT hwid) over [last day of period − 6 days; last day of period]" },
    MetricTranslation { id: "mau", title: "MAU — active in the last 30 days", description: "Number of unique users active in a rolling 30-day window ending on the last day of the selected period (within the period).", formula: "COUNT(DISTINCT hwid) over [last day of period − 29 days; last day of period]" },
    MetricTranslation { id: "user_activity", title: "New and returning users", description: "For each interval: new — users whose first ever event falls in the interval; returning — active users first seen before the interval.", formula: "New = COUNT(DISTINCT hwid) where MIN(timestamp over all time) is within the interval; Returning = active users in the interval whose MIN(timestamp) is before the interval start" },
    MetricTranslation { id: "launches", title: "Launcher and game launches by day", description: "Number of launcher launch events (Launcher Loaded) and game launch events (Game Launch Started) per interval. Exact duplicate events are excluded.", formula: "COUNT(Launcher Loaded events) and COUNT(Game Launch Started events) per interval" },
    MetricTranslation { id: "game_launches_per_user", title: "Average game launches per user", description: "Ratio of game launches to unique users who launched the game in each interval. No data if there were no launches in the interval.", formula: "COUNT(Game Launch Started) / COUNT(DISTINCT hwid with Game Launch Started) per interval" },
    MetricTranslation { id: "launcher_to_game_conversion", title: "Launcher open to game launch conversion", description: "Funnel: users who opened the launcher in the period and, of those, users who launched the game after their first launcher open in the period. Percentages are relative to the first step.", formula: "Step 1 = COUNT(DISTINCT hwid with Launcher Loaded); Step 2 = COUNT(DISTINCT hwid from step 1 with Game Launch Started after first Launcher Loaded); Rate = Step 2 / Step 1 × 100%" },
    MetricTranslation { id: "retention", title: "User retention (D1, D7, D30)", description: "Share of cohort users (by first event date) who returned exactly on day N after their first event. Only cohorts whose day N falls within the period are counted.", formula: "For N ∈ {1, 7, 30}: cohort = new users with first event on D where D + N ≤ period end; retained = active on day D + N; Retention = retained / cohort × 100%" },
    MetricTranslation { id: "version_distribution", title: "Active users by launcher version", description: "Active users in the period grouped by the last known launcher version. Users with no known version fall into the Unknown group.", formula: "COUNT(DISTINCT hwid) by last known version; Share = COUNT(version) / COUNT(all active) × 100%" },
    MetricTranslation { id: "version_timeline", title: "Version rollout over time", description: "Number of active users on each launcher version per interval. A user's version for an interval is taken from the last known version event at the end of the interval.", formula: "COUNT(DISTINCT hwid) per version V per interval, where V is the user's version at the end of the interval" },
    MetricTranslation { id: "updates", title: "Successful and failed updates", description: "Successful updates are Launcher Updated events. Failed updates are shown as no data because the client does not send a separate failed-update event.", formula: "Successful = COUNT(Launcher Updated); Failed = no data" },
    MetricTranslation { id: "current_version_share", title: "Share of users on the latest version", description: "Share of active users in the period whose last known version equals the highest version among active users (semantic version comparison).", formula: "COUNT(DISTINCT hwid with max version) / COUNT(DISTINCT active hwid) × 100%" },
    MetricTranslation { id: "game_launch_outcomes", title: "Successful and failed game launches by day", description: "A game launch (Game Launch Started) is paired with the next Game Exited event of the same user. Exit code 0 means success, any other code means failure. Launches without an exit event are not counted as failures.", formula: "Success = exit_code = 0; Failure = exit_code ≠ 0; Incomplete (no Game Exited) are excluded from both categories" },
    MetricTranslation { id: "launcher_errors", title: "Launcher errors by day", description: "Number of error events received in Sentry per interval. Exact duplicates are excluded.", formula: "COUNT(DISTINCT Sentry events) per interval" },
    MetricTranslation { id: "error_free_users_rate", title: "Share of users without fatal errors", description: "Share of active users in the period with no error events in Sentry. Computed only when error events contain a user identifier (hwid); otherwise — no data.", formula: "(1 − COUNT(DISTINCT hwid with error) / COUNT(DISTINCT active hwid)) × 100%, when hwid is available" },
    MetricTranslation { id: "errors_by_version", title: "Errors by launcher version", description: "Number of Sentry error events grouped by launcher version from the release field.", formula: "COUNT(Sentry events) by version; Share = COUNT(version) / COUNT(all errors) × 100%" },
    MetricTranslation { id: "top_errors", title: "Most frequent errors", description: "Table of errors grouped by the first line of the message. Shows occurrences and the number of unique affected users (when hwid is present in error events).", formula: "occurrences = COUNT(events); unique_users = COUNT(DISTINCT hwid) or no data" },
    MetricTranslation { id: "download_volume", title: "Total downloaded data by day", description: "Total data downloaded by completed campaigns (Download Campaign Finished) across HTTP, P2P and local cache sources. Per-mirror breakdown is not added on top.", formula: "SUM(http_bytes + p2p_bytes + local_bytes) over Download Campaign Finished events per interval" },
    MetricTranslation { id: "download_sources", title: "Download volume by source", description: "Traffic volume by source: HTTP server, P2P network and local cache. Shares are calculated from the total volume.", formula: "HTTP = SUM(http_bytes); P2P = SUM(p2p_bytes); Local cache = SUM(local_bytes); Share = source / (HTTP + P2P + cache) × 100%" },
    MetricTranslation { id: "p2p_traffic", title: "P2P traffic: received and sent by day", description: "Increment of cumulative p2p_total_downloaded and p2p_total_uploaded counters from Heartbeat between consecutive samples. The first sample in the period is the baseline. On counter reset the new value is used; negative values are excluded.", formula: "Per user: Δ = max(0, value − previous value); on reset (value < previous) Δ = value; sum Δ per interval" },
    MetricTranslation { id: "saved_traffic", title: "Saved server traffic", description: "Traffic served without contacting the HTTP server: from the P2P network and local cache.", formula: "SUM(p2p_bytes + local_bytes) over Download Campaign Finished events per interval" },
    MetricTranslation { id: "no_http_share", title: "Share of traffic served without HTTP", description: "Share of downloaded volume served from P2P and local cache out of the total download volume for the period.", formula: "(SUM(p2p_bytes) + SUM(local_bytes)) / SUM(http_bytes + p2p_bytes + local_bytes) × 100%" },
    MetricTranslation { id: "download_speed", title: "Download speed (median and P95)", description: "Distribution of download speed across campaigns. Current telemetry has no events with download duration, so values are unavailable.", formula: "Median and P95 of (bytes / download duration); source data is unavailable" },
    MetricTranslation { id: "download_duration", title: "Download duration (median and P95)", description: "Distribution of download duration. Current telemetry has no events with download duration, so values are unavailable.", formula: "Median and P95 of download duration; source data is unavailable" },
    MetricTranslation { id: "download_outcomes", title: "Download outcomes: successful, interrupted and failed", description: "Successful downloads are completed Download Campaign Finished campaigns. The client does not send separate events for interrupted or failed downloads, so they are shown as no data (not zero).", formula: "Successful = COUNT(Download Campaign Finished); Interrupted = no data; Failed = no data" },
    MetricTranslation { id: "os_distribution", title: "Users by operating system", description: "Active users in the period grouped by operating system ($os from telemetry normalized to Windows/macOS/Linux, etc.).", formula: "COUNT(DISTINCT hwid) by last known OS; Share = COUNT(OS) / COUNT(all active) × 100%" },
    MetricTranslation { id: "os_versions", title: "Operating system versions", description: "Distribution of OS versions from Sentry error event context. Covers only devices that reported an error.", formula: "COUNT(Sentry events) by OS + version pair; Share = COUNT(OS and version) / COUNT(errors with OS version) × 100%" },
    MetricTranslation { id: "arch_distribution", title: "Users by CPU architecture", description: "Active users in the period grouped by CPU architecture from the Launcher Loaded event (os_arch).", formula: "COUNT(DISTINCT hwid) by last known architecture; Share = COUNT(architecture) / COUNT(users with known architecture) × 100%" },
    MetricTranslation { id: "ram_distribution", title: "Users by RAM size", description: "Active users in the period grouped by RAM size from the Launcher Loaded event (ram_total).", formula: "COUNT(DISTINCT hwid) by last known RAM size; Share = COUNT(RAM size) / COUNT(users with known RAM) × 100%" },
];

pub fn section_label(section: &'static str, lang: Lang) -> &'static str {
    if lang == Lang::Ru {
        return section;
    }
    match section {
        SECTION_USERS => "Users & activity",
        SECTION_VERSIONS => "Versions & updates",
        SECTION_STABILITY => "Stability",
        SECTION_DOWNLOADS => "Downloads & P2P",
        SECTION_TECH => "Technical audience",
        other => other,
    }
}

/// Returns (title, description, formula) for a metric in the requested language.
pub fn localized_text(def: &MetricDef, lang: Lang) -> (&'static str, &'static str, &'static str) {
    if lang == Lang::En {
        if let Some(t) = METRICS_EN.iter().find(|t| t.id == def.id) {
            return (t.title, t.description, t.formula);
        }
    }
    (def.title, def.description, def.formula)
}

pub fn find_def(id: &str) -> Option<&'static MetricDef> {
    METRICS.iter().find(|m| m.id == id)
}

