# Performance & Capacity Notes

FortenLog does not publish synthetic benchmark results. This document describes the actual implementation choices that affect throughput, memory and disk usage, and how to size a deployment. All numbers below are defaults from the source code or environment variables; real capacity depends on hardware, workload and retention settings.

## Execution model

- One Rust binary using Tokio with Axum, serving HTTP and embedded static assets.
- Ingestion requests are parsed and validated on the request path, then queued in a bounded in-process Tokio channel (`INGEST_CHANNEL_SIZE`, default `50_000`).
- A background worker flushes queued events in batches (`INGEST_BATCH_SIZE`, default `500`) or on a timer (`INGEST_BATCH_INTERVAL_SECS`, default `1` second) inside per-project SQLite transactions.
- Session heartbeats use a separate bounded queue (capacity 10,000).
- When the ingest queue is full, requests receive `429` with a retry hint; there is no unbounded buffering.

## Rate limits and protection defaults

- Ingestion requests per IP: 100 per 60 seconds (token-bucket in memory).
- Project+IP quotas:
  - Envelope ingestion: 5 events / 200 KB per 10 minutes, 10 events per 24 hours.
  - Capture ingestion: 5 events / 200 KB per 10 minutes, 10 events per 24 hours.
  - Exceeding a quota returns `429` with a 600-second retry hint.
- Duplicate suppression: after 50 matching fingerprints in the active window, duplicates are accepted (`200`) and not persisted.
- Request body limits: 512 KB for public ingestion routes, 4 MB for the authenticated admin/AI API, 8 KB for login and WebAuthn login endpoints.
- Only 50 envelope lines per request are processed; a single line is capped at 256 KB.

## Storage characteristics

- Each project has its own SQLite database (`data/projects/<id>.db`), which keeps write contention local to a project. All databases use WAL mode so readers (dashboards) do not block the single writer.
- Payloads are stored as zstd-compressed JSON (level 3) in a deduplicated `payloads` table keyed by hash, so identical payloads are stored once per project. Actual compression ratio depends on payload shape.
- Raw data retention defaults to 14 days per project (configurable 1–3650 days via project or global retention settings), so disk usage is bounded by traffic × retention. Old PostHog payload properties are masked after `compression_age_days` (default 30).
- A per-project Moka query cache holds dashboard results with a weight bound based on `cache_size_mb` (default 256 MB).
- Host-level retention, disk I/O, and WAL size depend on write volume. `PRAGMA wal_autocheckpoint=2000` is set on project databases; periodic `VACUUM` is available from the admin storage screen/API.

## Resource expectations

No fixed memory or CPU figures are claimed. In practice:

- Memory usage is driven by the bounded queues, per-project SQLite caches (`cache_size` 8 MB × connections), and the Moka query cache weight limits. These limits bound worst-case memory, but exact RSS depends on how many projects are actively queried.
- CPU is mostly spent in JSON/zstd processing on ingestion and SQLite queries for dashboards. Dashboards with large time ranges and many widgets will use more CPU; use retention settings and narrower time ranges to keep queries fast.
- The Docker production compose file sets explicit container limits (512 MB memory, 1 CPU for the app) as a starting point; adjust to your workload.

## What is not measured here

Do not trust external marketing figures for "requests per second", "binary size", "latency" or "memory". Those depend on build profile, hardware, payload sizes and workload. To measure your own capacity:

1. Generate realistic traffic using your SDK or `curl` against `/capture/` and `/api/<project>/envelope/` respecting DSN keys and rate limits.
2. Watch server CPU/RSS, SQLite WAL growth and dashboard query latency while traffic runs.
3. Check `GET /api/system/health` and storage stats (`GET /api/settings/storage`) for backlog and disk usage.
