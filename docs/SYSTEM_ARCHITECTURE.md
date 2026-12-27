# FortenLog System Architecture

A detailed component/process overview lives in [architecture/overview.md](architecture/overview.md). This page summarizes the layout of the codebase and runtime processes.

## Processes and modules

```mermaid
flowchart TD
    Client["Client SDKs / browsers"] --> Proxy["Reverse proxy (Nginx, optional)"]
    Proxy --> Axum["Axum HTTP server (Tokio)"]
    Axum --> Public["Public ingestion: /api/:project/envelope/, /capture, /batch"]
    Axum --> UI["Session-auth APIs + embedded UI"]
    Axum --> V1["REST API v1 (Bearer flpat_ tokens)"]
    Public --> Queue["Bounded ingest queue (50,000)"]
    Queue --> Worker["Batch ingestion worker (500 events / 1s)"]
    Worker --> ProjDB[("data/projects/<id>.db")]
    UI --> SystemDB[("data/system.db")]
    UI --> ProjDB
    V1 --> SystemDB
    V1 --> ProjDB
    Maint["Maintenance worker: retention, compression, backups"] --> ProjDB
    Maint --> SystemDB
```

Key source areas:

- `src/main.rs` — environment configuration, router wiring, background workers, startup/bootstrap.
- `src/handlers/ingest/` (and related modules) — envelope and capture parsing, PII stripping, rate limits, deduplication.
- `src/handlers/dashboard/` — metric engine, catalog, dashboards, queries.
- `src/handlers/ai*` — AI assistant config, providers, chat, tools, proposals, usage.
- `src/handlers/settings/` — projects, users, storage, backups, audit, API keys.
- `src/db/` — SQLite connection management, per-project pools, schema, query cache.
- `ui/` — embedded static UI (vanilla JS views under `ui/js/views/`).
- `deployment/` — production deploy/update scripts, Compose file, Nginx template, backup script.

## Data stores

- `data/system.db`: users, sessions, projects registry, system settings, audit log, API keys, uptime monitors/logs, dashboards, AI configuration/chats/proposals/usage.
- `data/projects/<project_id>.db`: events, issues, compressed payloads, sessions, analytics rollups. Each project has its own SQLite database and connection pool.

## Ingestion pipeline

1. Request hits a public router with a 512 KB body limit.
2. The key is validated against the project (constant-time compare for Sentry keys); failures return `401`.
3. Per-IP and project+IP rate limits/quota checks run; exhausted limits return `429` with retry hints.
4. Payload lines/events are parsed independently; PII keys are stripped; JSON is zstd-compressed; dedupe fingerprints over the active window are dropped.
5. Parsed jobs are pushed into a bounded Tokio channel; if it is full the request returns `429` instead of unbounded buffering.
6. A background worker flushes in per-project transactions (`INGEST_BATCH_SIZE` default 500 or every `INGEST_BATCH_INTERVAL_SECS` default 1 second).

## Security model

- Password hashing uses Argon2id; sessions use random 256-bit tokens stored as hashes with `HttpOnly`/`SameSite=Strict` cookies.
- Browser state-changing admin APIs require the `X-FortenLog-Request` header; login/webauthn endpoints have 8 KB body limits.
- REST `/v1` uses personal access tokens (`flpat_`, SHA-256 stored) with scopes, project bindings, optional expiry and IP/CIDR allowlist.
- Outbound requests (uptime monitors, GitHub tools) validate URLs against private/loopback/link-local ranges unless `FORTENLOG_OUTBOUND_ALLOWED_CIDRS` allows them.
- Optional stealth mode (`FORTENLOG_STEALTH_MODE=true`) returns `404` instead of `401` for failed admin-API authentication. It does not hide static UI files, public ingestion routes or the `/v1` API-key routes.
- TOTP/WebAuthn limitations and the missing alert-delivery engine are documented in the README.
