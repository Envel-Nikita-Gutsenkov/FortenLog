# FortenLog REST API v1

FortenLog exposes a versioned REST API for querying projects, issues, events, analytics, sessions and uptime data.

All responses are JSON unless noted otherwise. Unknown or inaccessible project IDs return `404`; missing/invalid authentication or insufficient scope returns `401`/`403`.

## Authentication

Every `/v1/*` request needs a personal access token in the `Authorization` header:

```http
Authorization: Bearer flpat_<64 hex characters>
```

- Tokens start with `flpat_` and are shown once at creation. Only a SHA-256 hash is stored.
- Create, rotate or revoke tokens under **Settings → API Keys** (admin only; `/api/system/api-keys`).
- Tokens carry **scopes** (`projects:read`, `releases:read`, `issues:read`, `issues:write`, `events:read`, `stats:read`, `analytics:read`, `sessions:read`, `uptime:read`), an optional **project binding** (`*` or a list of project IDs), an optional **expiry**, and an optional **IP/CIDR allowlist**.
- Legacy aliases: `projects:read` also accepts `stats:read` for project list/detail; analytics accepts `analytics:read` or `stats:read`; sessions accepts `sessions:read` or `stats:read`.
- `GET /v1/system` accepts any valid token regardless of scope.

### Access control and limits

- Project-scoped routes first check the token's project binding (`*` means all projects) and then check that the project exists.
- List endpoints accept `limit` (default `50`, clamped to `1..500`) and `offset` (default `0`, negative values become `0`).
- The API is session-less and CORS-enabled for `v1` routes; it is not protected by the `X-FortenLog-Request` CSRF header (that header applies to browser-session routes).

### Base URL

```
https://your-fortenlog-host/v1/...
```

---

## System and projects

| Method | Path | Scope | Description |
| :--- | :--- | :--- | :--- |
| `GET` | `/v1/system` | any valid token | Server metadata: `version`, `api_version`, `server`, `accessible_projects`, `project_count`. |
| `GET` | `/v1/projects` | `projects:read` or `stats:read` | Projects visible to the token: `{ projects: [{ id, name, created_at, retention_days }], total }`. |
| `GET` | `/v1/projects/:project_id` | `projects:read` or `stats:read` | Public metadata for one project (`id`, `name`, `created_at`, `retention_days`, `project_id`). |
| `GET` | `/v1/projects/:project_id/releases` | `releases:read` | Distinct release versions observed in events and resolved versions of issues (sorted, capped at 500): `{ project_id, releases, total }`. |

---

## Issues

### `GET /v1/projects/:project_id/issues`

Scope: `issues:read`.

Query parameters:

- `limit`, `offset`
- `status` — filter by issue status (`unhandled`, `resolved`)
- `q` — substring search on `title` or `culprit`
- `sort` — `last_seen` (default), `first_seen`, `count`, `users_affected`

Response:

```json
{
  "total": 12,
  "limit": 50,
  "offset": 0,
  "items": [
    {
      "id": "…",
      "title": "TypeError: …",
      "culprit": "app.js in render",
      "status": "unhandled",
      "count": 42,
      "users_affected": 3,
      "first_seen": "2026-01-01 10:00:00",
      "last_seen": "2026-01-02 11:30:00",
      "is_suppressed": false,
      "resolved_in_version": null,
      "project_id": "my-project"
    }
  ]
}
```

### `GET /v1/projects/:project_id/issues/:issue_id`

Scope: `issues:read`. Returns the same issue object for a single issue, or `404` if not found.

### `PATCH /v1/projects/:project_id/issues/:issue_id`

Scope: `issues:write`. Updates issue status/metadata.

Request body (unknown fields are rejected):

```json
{
  "status": "resolved",
  "resolved_in_version": "1.4.2",
  "is_suppressed": false
}
```

- `status` — if present, must be `resolved` or `unhandled`.
- `resolved_in_version` — trimmed; must be 1–128 characters and contain no control characters.
- `is_suppressed` — boolean.
- At least one field is required, otherwise the endpoint returns `422`.
- On success: `204 No Content`. The action is written to the audit log (`API_UPDATE_ISSUE`).

---

## Events

### `GET /v1/projects/:project_id/events`

Scope: `events:read`.

Query parameters: `limit`, `offset`, `event_type` (for example `posthog` or `sentry`), `environment`, `release`, `since`, `until` (timestamps compared lexicographically against stored timestamps).

Response: `{ total, limit, offset, items: [{ id, issue_id, timestamp, event_type, os, browser, region, release_version, environment, hwid }] }`.

### `GET /v1/projects/:project_id/issues/:issue_id/events`

Scope: `events:read`. Lists events belonging to an issue, newest first. Same list parameters and item shape as above.

### `GET /v1/projects/:project_id/issues/:issue_id/events/:event_id`

Scope: `events:read`. Returns one event with its full decompressed payload (when the payload is still retained) plus metadata:

- Event fields: `id`, `issue_id`, `timestamp`, `event_type`, `hwid`, `ip_address`, `os`, `browser`, `region`, `release_version`, `environment`, `title`, `project_id`.
- Payload: `payload` (array of parsed JSON lines), `payload_size_original`, `payload_size_compressed`.

---

## Stats, analytics and sessions

### `GET /v1/projects/:project_id/stats`

Scope: `stats:read`. Aggregated project statistics:

- Event/issue counts: `total_events`, `total_issues`, `open_issues`, `resolved_issues`, `suppressed_issues`, `events_last_24h`, `events_last_7d`, `events_last_30d`.
- Sessions: `total_sessions`, `sessions_last_24h`, `error_sessions`, `crash_free_rate`.
- `breakdown`: `os`, `browser`, `release`, `environment` (top 10 each, OS/browser counts normalized).

### `GET /v1/projects/:project_id/analytics`

Scope: `analytics:read` or `stats:read`.

Query parameters:

- `since`, `until` — timestamp bounds (stored timestamp format)
- `granularity` — `day` (default), `week`, `month`

Response:

```json
{
  "project_id": "my-project",
  "granularity": "Y-m-d",
  "events_timeseries": [{ "date": "2026-01-01", "events": 120 }],
  "issues_timeseries": [{ "date": "2026-01-01", "new_issues": 3 }],
  "event_rollups": [{ "event_name": "purchase", "total_count": 45, "days_seen": 9 }]
}
```

### `GET /v1/projects/:project_id/sessions`

Scope: `sessions:read` or `stats:read`.

Query parameters: `limit`, `offset`.

Response: `{ total, crash_count, crash_free_rate, limit, offset, items: [{ id, hwid, release_version, environment, timestamp, is_error }] }`.

---

## Uptime monitoring

### `GET /v1/projects/:project_id/uptime`

Scope: `uptime:read`. Lists monitors for the project with their latest status and 24-hour availability:

```json
{
  "monitors": [
    {
      "id": "…",
      "name": "Website",
      "url": "https://example.com",
      "interval_secs": 60,
      "status": "up",
      "is_up": true,
      "latency_ms": 143,
      "last_checked": "2026-01-01 12:00:00",
      "uptime_24h_pct": 99.93
    }
  ]
}
```

### `GET /v1/projects/:project_id/uptime/:monitor_id/logs`

Scope: `uptime:read`. Returns recent probe results for a monitor that belongs to the project (`404` otherwise).

Query parameters: `limit` (default `100`, clamped to `1..500`), `since` (timestamp).

Response: `{ monitor_id, total, up_count, down_count, avg_latency_ms, logs: [{ timestamp, latency_ms, status_code, is_up }] }`.

---

## Error responses

| Status | Meaning |
| :--- | :--- |
| `401` | Missing, malformed, expired or unknown token, or IP not in the token's allowlist. |
| `403` | Token lacks the required scope or is not bound to the requested project. |
| `404` | Project, issue, event, monitor or path not found. |
| `422` | Validation failure (for example an invalid `PATCH` body). |
| `429` | Rate limited. |

Error bodies are empty or generic; internal details are not exposed.

## Public ingestion endpoints (no token required)

These are not under `/v1` and use project DSN keys instead:

- `POST /api/:project_id/envelope/` — Sentry envelope ingestion (`sentry_key` in query or `X-Sentry-Auth`).
- `POST /capture`, `POST /capture/`, `POST /batch`, `POST /batch/` — PostHog-style event ingestion (`api_key` query or payload field).
- `GET /api/system/health` — returns `{"status":"ok"}`.

See **Platform Documentation → Overview** and **Collecting Data** for payload formats and rate limits.
