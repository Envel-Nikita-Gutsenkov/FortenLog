# FortenLog Dashboard Widget Schema

Dashboard widgets are plain JSON objects. You can build them with the dashboard builder, import them via **Import JSON**, export them via **Export JSON**, or let the AI assistant propose them. Every widget on a dashboard belongs to the `metrics` engine and stores a complete query definition, so dashboards are portable between projects (when the target project has compatible telemetry).

## Widget object

```json
{
  "engine": "metrics",
  "presetId": "events_over_time",
  "title": "Events over time",
  "projectId": "my-project",
  "metric": {
    "id": "main",
    "unit": "count",
    "kind": "timeseries",
    "chart": "line",
    "query": {
      "type": "count_series",
      "events": ["*"],
      "series": [{ "label": "All events" }]
    },
    "description": "Volume of ingested events per bucket",
    "note": ""
  },
  "widthSpan": "2",
  "heightSpan": "medium",
  "colorPalette": "cyberpunk",
  "showLegend": true,
  "showGridlines": true,
  "xAxisLabel": "Time",
  "yAxisLabel": "Events"
}
```

| Field | Type | Notes |
| :--- | :--- | :--- |
| `engine` | `string` | `"metrics"` for the metrics engine, `"catalog"` for catalog widgets. |
| `presetId` | `string` | Preset identifier the widget was created from (`custom` for hand-written widgets). |
| `metricId` | `string` | Catalog metric id for `engine: "catalog"` widgets. |
| `title` | `string` | Widget heading shown in the grid. |
| `projectId` | `string` | Project the widget reads from. |
| `metric` | `object` | Query definition, unit, kind, chart type and optional description/note. |
| `widthSpan` | `"1".."4"` | Grid column span (default `"2"`). |
| `heightSpan` | `"small" \| "medium" \| "large"` | Grid row height (default `"medium"`). |
| `colorPalette` | `string` | `neon_grape`, `cyberpunk`, `toxic_mint`, `ocean_breeze`, `sunset`. |
| `showLegend` | `boolean` | Toggle chart legend. |
| `showGridlines` | `boolean` | Toggle gridlines on cartesian charts. |
| `xAxisLabel` | `string` | Optional X axis label. |
| `yAxisLabel` | `string` | Optional Y axis label. |

### `metric` object

| Field | Type | Notes |
| :--- | :--- | :--- |
| `id` | `string` | Metric identifier inside the widget; usually `"main"`. |
| `title` | `string` | Optional localized title for the metric. |
| `unit` | `string` | `count`, `users`, `percent`, `ratio`, `seconds`, `bytes`, `bytes_per_sec`. |
| `kind` | `string` | Display category: `kpi`, `timeseries`, `distribution`, `funnel`, `table`, `stats`, `outcomes`. |
| `chart` | `string` | Renderer: `kpi`, `line`, `bar`, `horizontal_bar`, `pie`, `doughnut`, `funnel`, `table`, `stats`. |
| `query` | `object` | Query definition (see below). |
| `description` | `string` | Optional helper text. |
| `note` | `string` | Optional footnote rendered under the chart. |

## Selectors

Most queries start with a selector that filters raw events before aggregation.

```json
{
  "events": ["app_launch", "session_end"],
  "event_kind": "posthog",
  "conditions": [
    { "field": "os", "op": "eq", "value": "windows" },
    { "field": "prop:feature", "op": "in", "value": ["beta", "canary"] }
  ]
}
```

| Field | Notes |
| :--- | :--- |
| `events` | Event names to match; default `["*"]` (all events). |
| `event_kind` | `posthog` (analytics events) or `sentry` (error/envelope events). |
| `conditions` / alias `where` | Array of `{ field, op?, value }`. Default `op` is `eq`. |

Supported `op` values: `eq`, `ne`, `exists`, `not_exists`, `gt`, `gte`, `lt`, `lte`, `in`, `contains`.

Selectable fields:

- Normalized columns: `name`, `kind`, `os`, `version`, `arch`, `os_version`, `ram_bytes`, `user`.
- PostHog properties: `prop:<key>`.
- Person properties: `$set:<key>`.
- Bare property names are treated as a property lookup when they don't match a normalized column.

Project-level custom aliases (configurable in metric settings) map raw fields into the normalized set: `version` (`version`, `app_version`, `release_version`), `arch` (`arch`, `os_arch`, `cpu_arch`), `ram_bytes` (`ram_total`, `ram_bytes`, `memory_size`), `os` (`$os`, `os`, `os_platform`), `os_version` (`os_version`). If your SDK sends a different key (for example `app_ver`), add it to the aliases or reference it as `prop:app_ver` in a selector.

Limits enforced by the query engine: up to 50 conditions per selector and up to 200 metrics per dashboard.

## Query types

| `type` | Purpose | Main parameters | Allowed charts |
| :--- | :--- | :--- | :--- |
| `unique_users` | Distinct users in a window | selector + `window_days?` | `kpi` |
| `unique_users_series` | Distinct users over time | selector + `label?` | `line`, `bar` |
| `new_returning` | New vs returning users | selector | `line`, `bar` |
| `count_series` | Event counts over time | selector + `series: [{ label, events?, event_kind?, conditions?, no_data? }]` | `line`, `bar`, `kpi` |
| `ratio_series` | Ratio of two selectors | `numerator`, `denominator`, `label?` | `line`, `bar` |
| `version_timeline` | Event volume by version | selector | `line`, `bar` |
| `current_version_share` | Share of the latest version | selector | `kpi` |
| `funnel` | Ordered step conversion | `steps: [{ label, ...selector }]` | `funnel` |
| `retention` | Return rate after N days | selector + `days` (default `[1,7,30]`) | `table` |
| `latest_distribution` | Distribution of the latest value per user | selector + `dimension`, `exclude_empty?`, `unknown_label?`, `format?`, `limit?` | `horizontal_bar`, `bar`, `pie`, `doughnut`, `table` |
| `distribution` | Group events by dimension | selector + `dimension`, `group_first_line?`, `unique_users?`, `exclude_empty?`, `format?`, `limit?` | `horizontal_bar`, `bar`, `pie`, `doughnut`, `table` |
| `paired_outcomes` | Success/failure pairing between two events | `start`, `end`, `outcome_field?`, `success_value?` (default `0`) | `bar`, `line` |
| `cumulative_delta` | Running counter totals | selector + `counters: [{ label, field }]` | `line`, `bar` |
| `sum_series` | Sum numeric fields over time | selector + `fields: []`, `label?` | `line`, `bar` |
| `sum_rows` | Sum numeric fields by row | selector + `rows: [{ label, fields?, count_events?, no_data? }]` | `horizontal_bar`, `bar`, `pie`, `doughnut`, `table` |
| `percent_of_sum` | Share of a total | selector + `numerator_fields: []`, `denominator_fields: []`, `label?` | `kpi` |
| `stats` | Percentile/numeric summary | selector + `field?` or `numerator_fields` + `denominator_field?`, `percentiles?` (default `[50,95]`) | `table` |
| `error_free_users` | Users with activity and no errors | top-level `active` selector fields + `errors` selector object | `kpi` |

`distribution` dimensions can be normalized fields (`os`, `version`, `arch`, `os_version`, `name`, `kind`) or property lookups such as `prop:app_version` / `$set:plan`.

### Query examples

Count series with two series:

```json
{
  "type": "count_series",
  "events": ["*"],
  "series": [
    { "label": "Errors", "event_kind": "sentry" },
    { "label": "Analytics", "event_kind": "posthog", "events": ["*"] }
  ]
}
```

Funnel:

```json
{
  "type": "funnel",
  "steps": [
    { "label": "Opened app", "events": ["app_open"] },
    { "label": "Started purchase", "events": ["checkout_start"] },
    { "label": "Purchased", "events": ["purchase"], "conditions": [{ "field": "country_code", "op": "eq", "value": "US" }] }
  ]
}
```

Error-free users:

```json
{
  "type": "error_free_users",
  "events": ["*"],
  "errors": { "event_kind": "sentry" }
}
```

Numeric stats over a property:

```json
{
  "type": "stats",
  "events": ["app_start"],
  "field": "prop:startup_ms",
  "percentiles": [50, 90, 99]
}
```

## Presets and dashboard templates

The builder ships presets grouped into `all`, `kpi`, `trends`, `breakdowns`, `users`, `reliability`, `advanced`:

- KPIs: `kpi_active_users`, `kpi_total_events`, `kpi_error_free`, `kpi_latest_version`
- Trends: `events_over_time`, `users_over_time`, `new_vs_returning`, `events_bar`, `version_adoption`, `errors_over_time`
- Breakdowns: `event_breakdown`, `platform_share`, `top_issues`, `ram_distribution`
- Reliability: `retention_cohort`, `conversion_funnel`
- Advanced: `numeric_stats`, `catalog_table`

Four templates seed multi-widget layouts: `product_overview`, `reliability`, `engagement`, `platform`.

## Metric catalog

Metric definitions live in project/dashboard configuration (`GET/POST /api/dashboard/metrics/config`). Each metric:

```json
{
  "id": "kpi_active_users",
  "section": "general",
  "title": { "en": "Active users", "ru": "Активные пользователи" },
  "description": "Unique users in the selected range",
  "formula": "",
  "unit": "users",
  "kind": "kpi",
  "chart": "kpi",
  "note": "",
  "query": {
    "type": "unique_users"
  }
}
```

`Localized` strings accept either a plain string or an `{ "en": "...", "ru": "..." }` object. Dashboard configuration wraps sections and metrics:

```json
{
  "settings": {
    "field_aliases": {
      "version": ["version", "app_version"],
      "arch": ["arch"],
      "ram_bytes": ["ram_total"],
      "os": ["$os", "os"],
      "os_version": ["os_version"]
    }
  },
  "sections": [{ "id": "general", "title": "General" }],
  "metrics": []
}
```

The catalog is available via `GET /api/dashboard/metrics/catalog?project_id=<id>&lang=en`.

## Legacy query format

Older dashboards may still contain legacy widgets with `{ table, metric, dimension, filters }`. The frontend normalizes them into the metrics engine when loaded, and `POST /api/dashboard/query` remains available for direct legacy queries (`{ project_id, table, metric, dimension, filters? }`). New widgets should use the schema above.

## Dashboard API (session auth)

All dashboard endpoints require a logged-in session and the `X-FortenLog-Request` CSRF header. Admin users can access any project; other users can only access projects listed in their allowed projects (the special `"all"` value is not honored for non-admin users).

- `GET /api/dashboards` — list dashboards available to the current user.
- `POST /api/dashboards` — create or update a dashboard definition.
- `DELETE /api/dashboards/:id` — delete a dashboard (owner or admin checked).
- `GET /api/dashboard/stats` — summary stats for the project.
- `POST /api/dashboard/metric` — run one metric query (`{ project_id, metric, from?, to?, granularity?, filters?: { version?, os? }, lang?, config? }`).
- `GET /api/dashboard/metrics/catalog?project_id=&lang=` — resolved catalog for a project.
- `GET/POST /api/dashboard/metrics/config` — read/write metric configuration for a project.

For a full walkthrough of building dashboards, see **Platform Documentation → Dashboards & Widgets** in the UI.
