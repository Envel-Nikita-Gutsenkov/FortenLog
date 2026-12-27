# Security & Infrastructure Hardening

FortenLog is built with a security-first mindset while keeping ingestion compatible with standard Sentry SDKs and preserving existing data.

## Authentication & Sessions
- **Argon2id** password hashing with per-password random salts and explicit parameters (`m=19456, t=2, p=1`); outdated hashes are rehashed after a successful login.
- **Concurrency and rate limits:** bounded concurrent Argon2 verification, login body size limit (8 KB), per-IP and per-account failed-attempt counters, progressive capped delays and a uniform `Invalid username or password` error.
- **Sessions:** cryptographically random secrets (256 bits) stored only as a SHA-256 hash, absolute expiry (24 hours by default), idle timeout, HttpOnly/SameSite=Strict cookies (`__Host-` on HTTPS, safe fallback on local HTTP), uniform cookie and Bearer expiry, server-side revocation on logout, password change, account deletion/role downgrade and “revoke other sessions”.
- **No secret leakage:** session secrets are not returned in login JSON or emitted to logs; the session list shows only non-reusable public identifiers.
- **WebAuthn:** passwordless login remains supported; mock endpoints are disabled unless `FORTENLOG_ALLOW_MOCK_WEBAUTHN=true` and are not part of the public production surface.
- **2FA (TOTP)** setup/verify endpoints and password login exist. TOTP is not yet required at login, and WebAuthn login/registration use mock implementations intended for development (`FORTENLOG_ALLOW_MOCK_WEBAUTHN=true`).

## Authorization
- **Deny by default:** every administrative route requires a valid server-side session. Public routes are limited to health, login/WebAuthn start/finish (mock policy), Sentry envelopes (`/api/:project_id/envelope/`) and PostHog capture/batch (`/capture`, `/batch`).
- **Stealth mode (optional):** `FORTENLOG_STEALTH_MODE=true` returns `404` instead of `401` when admin-API authentication fails. It does not hide the static UI, ingestion routes or the API-key-authenticated `/v1` API.
- **Password-change gate:** an account flagged `password_change_required` can only call `/api/system/me`, `/api/system/security/password` and logout.
- **Role/project isolation:** only administrators can manage users, global settings, API tokens, projects, backups, system diagnostics, audit logs and other administrative operations. Non-admins are restricted to explicitly allowed project IDs and all project-scoped queries verify ownership server-side.
- **CSRF/origin:** state-changing browser requests require the `X-FortenLog-Request` header; browser requests carrying an `Origin` must match the configured public origin or Host. CORS is split into same-origin admin UI, Bearer-only `/v1` API (no wildcard credentials), and SDK-compatible ingestion.

## API Tokens (REST API v1)
- Created, rotated and revoked by administrators under **Settings → API Keys**.
- Format `flpat_` + 64 hex characters (256-bit secret); only a SHA-256 hash is stored and the full token is displayed once.
- Bound to selected projects and granular scopes: `projects:read`, `issues:read`, `events:read`, `stats:read`, `analytics:read`, `sessions:read`, `uptime:read`, `releases:read`, and `issues:write`.
- Optional expiry or explicit permanent mode, optional IPv4/IPv6/CIDR allowlist, immediate revocation/rotation, per-token rate limiting, and audit entries without the secret.
- Tokens never grant administrative access and never allow arbitrary SQL. `issues:write` is limited to the triage fields exposed by the API (`status`, `resolved_in_version`, `is_suppressed`).
- Legacy tokens keep their existing scopes and are not silently granted new write permissions.

## Input, Output & Browser Security
- **XSS:** untrusted event/issue/token/project data is escaped or rendered via DOM text APIs; rich fields are never evaluated as code.
- **CSP:** `default-src 'self'; script-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'` (styles keep only the minimum needed by existing UI; no `unsafe-eval`). Inline handlers were migrated to `addEventListener`/delegation.
- **Headers:** `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy`, `Permissions-Policy`, HSTS on HTTPS and `Cache-Control: no-store` for administrative/auth/v1 JSON.
- **SQL & filesystem:** parameterized queries and whitelisted identifiers/sorts; project IDs are validated centrally and confined to the data directory; backup/restore/export names are basename-validated; no user input is passed to a shell.
- **Outbound HTTP:** uptime/integration requests use a central policy that only permits HTTP(S) to public IPs by default, rejects localhost/private/link-local/metadata ranges, re-validates redirects (max 3), enforces timeouts and caps response size. Legitimate internal monitoring requires explicit `FORTENLOG_OUTBOUND_ALLOWED_CIDRS`.

## Network & Reverse Proxy
- `FORTENLOG_TRUSTED_PROXIES` (comma-separated IP/CIDR list) controls whether `X-Forwarded-For`, `X-Real-IP`, `Forwarded` and `CF-Connecting-IP` are trusted. When empty, only the socket peer address is used.
- Client IP extraction handles direct connections, Docker bridge networks, embedded Nginx and external reverse proxies. Configure the proxy's source subnet (e.g. `172.16.0.0/12` for Docker) so audit/session binding and IP allowlists see the real client.
- `FORTENLOG_COOKIE_SECURE` can force or disable Secure cookies for local HTTP development; HTTPS deployments should leave it enabled or use `FORTENLOG_PUBLIC_ORIGIN=https://...`.
- Nginx examples terminate modern TLS, set security headers consistently, apply separate rate/body limits for login/admin/v1/ingestion, deny access to `.env`, databases, backups and hidden files, and can optionally restrict the admin panel to a CIDR allowlist without affecting SDK ingestion.

## Audit Logging & Retention
- Unified audit records include UTC time, action, actor username or token ID, project/object where applicable, masked IP and outcome. Secrets, passwords, full tokens, cookies and Authorization headers are never written.
- Audit/log retention is configurable (`FORTENLOG_AUDIT_RETENTION_DAYS`) and old entries are pruned by a background worker.

## Deployment
- Containers run as non-root UID/GID `65534:65534`, with dropped capabilities, `no-new-privileges`, read-only root filesystem, dedicated writable data volume and healthchecks.
- Initial installation prompts for an administrator password; entering it is hidden. Leaving it empty generates a strong random password that is printed **once** at the end of a successful interactive install (with username and panel URL). It is never written to logs, shell history or CI logs, and is not regenerated on updates or normal restarts.
- `.env` is created with `600` permissions, excluded from Git and Docker build context.

- **IP & HWID Privacy:** New events store client IPs masked at ingestion. After `compression_age_days` (default 30), old HWIDs are replaced with `REDACTED`, old IPs are masked, and old PostHog payload properties are deleted by the maintenance worker.
- **PII Stripping:** Passwords, tokens, secrets, email, user/full names and API keys are recursively removed from ingested payloads. Filesystem paths containing `/Users/` or `\Users\` are masked.
- **Encryption at Rest:** SQLite databases are plain files; store them on encrypted volumes (LUKS/BitLocker) and restrict filesystem permissions to the service account. AI API keys and the GitHub token are encrypted in `system.db` with AES-256-GCM.
