# FortenLog Implementation Details

## Databases

- **System DB (`data/system.db`)**: users, sessions, project registry, system settings, audit log, API keys, uptime monitors/logs, dashboards, AI configuration/chats/proposals/usage.
- **Project DBs (`data/projects/<id>.db`)**: isolated `events`, `issues`, `payloads`, `sessions`, `analytics_rollups` per project.
- **Payload storage**: event JSON is stored in `payloads` with zstd compression and deduplicated by hash; event rows reference it.
- **SQLite settings**: WAL mode, `synchronous=NORMAL`, `busy_timeout=5000`, memory temp store, 32 MB mmap, 8 MB page cache; `wal_autocheckpoint` 1000 (system) / 2000 (project). Per-project query cache is a Moka cache bounded by `cache_size_mb` (default 256 MB weight).

## Ingestion

- **Batching**: queued in memory in a bounded Tokio channel (`INGEST_CHANNEL_SIZE`, default 50,000) and flushed by a worker in batches (`INGEST_BATCH_SIZE`, default 500) or every `INGEST_BATCH_INTERVAL_SECS` (default 1s).
- **Deduplication**: duplicate fingerprints are skipped after 50 occurrences in the active window (`{project}-{type}-{value}` for Sentry, `{project}-{event}-{distinct_id}` for PostHog).
- **Rate limiting**: 100 requests/60s per IP; per project+IP quotas of 5 events / 200 KB per 10 minutes and 10 events per 24 hours, returning `429`.
- **PII and IP**: sensitive keys (`password`, `token`, `api_key`, etc.) are stripped from payloads at ingestion; stored IP addresses are masked.
- **Retention**: maintenance runs hourly and enforces `retention_days` (default 14, per project or global) deleting old events/payloads/sessions/rollups; PostHog rollups are kept at least 420 days. PostHog payload properties older than `compression_age_days` (default 30) are masked.

## Security

- Passwords are hashed with Argon2id.
- Sessions are random tokens stored as hashes with `HttpOnly`/`SameSite=Strict` cookies, absolute and idle expiry; they are revoked on logout/password change/role changes.
- State-changing browser APIs require the `X-FortenLog-Request` header (plus origin checks); public ingestion endpoints and `/v1` are exempt.
- Public DSN keys only permit ingestion; admin APIs require a session, and `/v1` requires `flpat_` personal access tokens.
- TOTP setup exists but is not enforced at login; WebAuthn mock is disabled unless `FORTENLOG_ALLOW_MOCK_WEBAUTHN=true`. See README limitations.
- Audit logs record administrative actions with masked IP addresses and never include secrets.
- Outbound URL checks block private/loopback/link-local targets unless allowed via `FORTENLOG_OUTBOUND_ALLOWED_CIDRS`.

## Maintenance and backups

- A background worker runs retention/compression policies and optional scheduled backups (`auto_backup_enabled`, `backup_schedule`, `backup_retention_limit` in `system_settings`).
- Admin APIs expose backup list/create/restore/delete and `VACUUM` operations; backup files are written under `data/backups/` with restrictive permissions.
