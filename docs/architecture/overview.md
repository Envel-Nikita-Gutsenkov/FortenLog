# FortenLog Architecture Overview

FortenLog is a self-hosted telemetry platform for error tracking (Sentry-compatible envelope ingestion) and product analytics (PostHog-compatible capture ingestion). It runs as a single Rust binary (Axum/Tokio) with embedded static UI assets and SQLite storage. It is designed for small-to-medium self-hosted deployments where operational simplicity matters more than horizontal scale.

## Components

- **HTTP server**: Axum router with public ingestion endpoints, session-authenticated admin/UI APIs, and a personal-access-token REST API under `/v1`.
- **Embedded UI**: vanilla HTML/CSS/JS assets embedded into the binary (`rust-embed`), served without external CDNs or build tooling.
- **Ingestion pipeline**: incoming events are parsed in request handlers, stripped of PII, assigned to projects, and pushed into a bounded in-process Tokio channel. A background worker drains the channel in batches and writes them to per-project SQLite databases.
- **Storage**: `system.db` for users/projects/settings/audit/uptime/AI metadata and one SQLite database per project under `projects/<id>.db`.
- **Background workers**: ingestion flush worker, session/uptime-related tasks, retention/compression maintenance, and scheduled backups.
- **AI assistant**: optional; proxies chat requests to a configured OpenAI- or Anthropic-compatible provider using project tools (issues, metrics, dashboards, GitHub read-only tools) with per-chat history, compaction, budgets, and proposal-based dashboard edits.

## Ingestion

Public endpoints:

- `POST /api/:project_id/envelope/` — Sentry envelopes. The project is taken from the path and the key must match the project's ingestion key (sent as `sentry_key` query parameter or inside `X-Sentry-Auth`). Authentication failures return `401`. Body limit is 512 KB. Individual envelope lines are parsed independently; lines over 256 KB or more than 50 lines in one request are rejected. Session heartbeats are accepted without creating an event row. Event fields extracted include exception type/value, first and last stack frames (`culprit`), tags (`release`, `environment`), OS, browser, region and hardware id (`contexts.device.id`).
- `POST /capture`, `/capture/`, `/batch`, `/batch/` — PostHog-style capture. The key can be supplied in the query string, as a top-level body field, or under `properties.token`; invalid or missing keys return `401`. A body containing only the key is treated as a heartbeat and returns `200`. Batches larger than 500 events return `413`. Per-event fields map to event name (`event` or `unnamed_event`), distinct id (`distinct_id`, `properties.distinct_id`, otherwise `anon`), OS, browser, country, release and environment.
- `GET /api/system/health` — returns `{"status":"ok"}`.

Limits applied before queueing:

- Per-IP token bucket: 100 requests per 60 seconds on ingestion endpoints (loopback addresses skip the project/IP limits for envelope ingestion).
- Per project+IP quotas: 10-minute window of 5 events / 200 KB and a 24-hour window of 10 events for envelope ingestion; capture uses the same 10-minute and 24-hour windows. Exceeding returns `429` with retry hints.
- Deduplication: after 50 identical fingerprints (`project-type-value` for Sentry, `project-event-distinct_id` for PostHog) in the active window, further duplicates are accepted with `200` and not stored.
- Payloads are stored compressed with zstd (level 3). Oversized JSON on capture (>512 KB) is truncated with a marker before storage.

The ingestion queue is bounded (`INGEST_CHANNEL_SIZE`, default 50,000). When full, requests receive `429` with a short retry hint instead of unbounded memory growth. A background worker flushes batches of `INGEST_BATCH_SIZE` (default 500) or every `INGEST_BATCH_INTERVAL_SECS` (default 1 second) in per-project transactions.

## Storage

- `system.db`: users, sessions, projects registry, system settings, audit logs, API keys, uptime monitors/logs, AI configuration, AI chats/messages/proposals, dashboards, usage stats.
- `projects/<project_id>.db`: `events`, `issues`, `payloads` (zstd-compressed event JSON), `sessions`, and `analytics_rollups`.
- SQLite PRAGMAs: WAL mode, `synchronous=NORMAL`, 8 MB page cache (`cache_size=-8192`), 32 MB mmap, `temp_store=MEMORY`, `busy_timeout=5000`; system DB uses `wal_autocheckpoint=1000`, project DBs use `wal_autocheckpoint=2000`.
- Retention: a maintenance worker runs hourly (and on startup) to enforce per-project retention (`retention_days`, default 14 days, clamped 1–3650; project rows also retain PostHog rollups longer, at least 420 days) by deleting old raw events/payloads/sessions/rollups. Older PostHog payload `properties` are masked when they exceed `compression_age_days` (default 30 days).
- Manual/admin maintenance: `VACUUM`, per-project and system backups via `VACUUM INTO` or SQLite backup API into `data/backups/`.
- Per-project query cache: bounded Moka cache sized by the project's `cache_size_mb` setting (default 256 MB weight limit).

## Analytics and dashboards

Events are normalized at ingestion: OS/browser names are canonicalized (for example Linux distros collapse into `linux`/`linux`, Electron process names into `electron`), and version/arch/RAM/platform fields can be mapped with project-level aliases. Dashboard queries run in the metrics engine (`/api/dashboard/metric`, catalog API) and support the query types documented in `docs/WIDGET_SCHEMA.md`. Dashboards are stored as JSON definitions and can be edited in the builder or through AI proposals.

## Security summary

- Argon2id password hashing; sessions use 256-bit random tokens with only a hash stored server-side; `HttpOnly`, `SameSite=Strict` cookies, secure prefix on HTTPS.
- CSRF protection on state-changing browser APIs via the `X-FortenLog-Request` header and Origin checks; session-auth middleware applies it except for the login endpoint.
- Role-based access: admins have full access; non-admin users are restricted to their assigned projects.
- Personal access tokens for `/v1` are stored hashed, support scopes, project binding, optional expiry and IP/CIDR allowlist.
- PII keys (`password`, `token`, `api_key`, etc.) are stripped from incoming payloads; IP addresses are masked before storage.
- Outbound URL validation blocks private/loopback/link-local targets by default (configurable via `FORTENLOG_OUTBOUND_ALLOWED_CIDRS`), including monitor targets and GitHub requests.
- Audit log records administrative actions and API-key issue updates; IPs are masked.
- Known limitations are documented in the root README (for example TOTP is not enforced at login, WebAuthn mock only when explicitly enabled, no alert delivery engine).

## What this architecture is not

- It is not a horizontally scaled or clustered system: ingestion, queueing and SQLite all live on one node. Capacity depends on disk speed, retention settings and query load; no published benchmark numbers are available.
- SQLite snapshots are consistent per database, not globally across databases.
- There is no built-in alert delivery (SMTP/webhook transport). SMTP/webhook settings in the UI store configuration values only.
