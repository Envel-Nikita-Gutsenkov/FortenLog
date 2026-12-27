<div align="center">
  <img src="docs/assets/screenshots/logo.png" alt="FortenLog Logo" width="200" style="border-radius: 12px; margin-bottom: 16px;">
  <h1>FortenLog</h1>
  <p><b>Self-hosted crash reporting, product analytics and uptime monitoring in a single Rust binary.</b></p>
  <p><i>Sentry/PostHog-compatible ingestion · embedded SQLite storage · built-in web UI</i></p>

  <p>
    <a href="#capabilities"><img src="https://img.shields.io/badge/Backend-Rust-f74c00?style=for-the-badge&logo=rust" alt="Rust"></a>
    <a href="#ingestion-and-sdk-compatibility"><img src="https://img.shields.io/badge/Ingestion-Sentry%20%7C%20PostHog-6f42c1?style=for-the-badge&logo=sentry" alt="Sentry and PostHog compatible"></a>
    <a href="#license"><img src="https://img.shields.io/badge/License-AGPLv3-blue?style=for-the-badge" alt="License"></a>
  </p>
</div>

> [!WARNING]
> **Public Beta**
> FortenLog is in active development. APIs, database schemas and deployment scripts may change between releases. Keep backups and test upgrades before using it in production.

---

## 📸 Screenshots

<p align="center">
  <b>Issues Feed &amp; Error Tracking</b><br>
  <img src="docs/assets/screenshots/issues_dark.png" width="800" alt="Issues Feed" />
</p>

<p align="center">
  <b>Analytics &amp; Insights (per project)</b><br>
  <img src="docs/assets/screenshots/analytics_dark.png" width="800" alt="Analytics Dashboard" />
</p>

<div align="center">
  <table>
    <tr>
      <td align="center" width="50%">
        <b>Login Portal</b><br>
        <img src="docs/assets/screenshots/login.png" width="100%" alt="Login Portal" />
      </td>
      <td align="center" width="50%">
        <b>Uptime Monitoring</b><br>
        <img src="docs/assets/screenshots/uptime_dark.png" width="100%" alt="Uptime Monitoring" />
      </td>
    </tr>
    <tr>
      <td align="center" width="50%">
        <b>Issue Details (Overview)</b><br>
        <img src="docs/assets/screenshots/issue_info_main_dark.png" width="100%" alt="Issue Details Overview" />
      </td>
      <td align="center" width="50%">
        <b>Issue Details (Stack Trace)</b><br>
        <img src="docs/assets/screenshots/issue_info_stacktrace_dark.png" width="100%" alt="Issue Details Stack Trace" />
      </td>
    </tr>
    <tr>
      <td align="center" width="50%">
        <b>Events Explorer</b><br>
        <img src="docs/assets/screenshots/events_dark.png" width="100%" alt="Events Log" />
      </td>
      <td align="center" width="50%">
        <b>Payload Inspector</b><br>
        <img src="docs/assets/screenshots/events_inspector_dark.png" width="100%" alt="Event Inspector" />
      </td>
    </tr>
    <tr>
      <td align="center" width="50%">
        <b>Storage Management &amp; Backups</b><br>
        <img src="docs/assets/screenshots/storage_dark.png" width="100%" alt="Storage and Backups" />
      </td>
      <td align="center" width="50%">
        <b>User Administration</b><br>
        <img src="docs/assets/screenshots/users_dark.png" width="100%" alt="User Management" />
      </td>
    </tr>
    <tr>
      <td align="center" width="50%">
        <b>Light Theme</b><br>
        <img src="docs/assets/screenshots/issues_light.png" width="100%" alt="Issues Light Theme" />
      </td>
      <td align="center" width="50%">
        <!-- Empty cell to balance layout -->
      </td>
    </tr>
  </table>
</div>

---

## What is FortenLog?

FortenLog is a compact, self-hosted observability server for teams and projects that want to keep telemetry data on their own infrastructure without running a multi-service stack (database cluster, message broker, search cluster, etc.).

It is designed as a **single Rust server + SQLite databases + static web UI**:

- Ingest Sentry-style crash envelopes and PostHog-style analytics events.
- Group errors into issues, inspect stack traces and raw event payloads.
- Explore per-project telemetry: OS/browser shares, releases, regions and custom events.
- Build custom dashboards and widgets with a visual editor and metric catalog.
- Monitor HTTP(S) endpoints with periodic probes.
- Keep data bounded with retention rules, PII masking, backups and vacuuming.

It fits small and medium-sized self-hosted deployments and teams that prefer a simple operational model. It is **not** a drop-in replacement for every feature of Sentry or PostHog—only a practical subset needed for many projects.

---

## Capabilities

### Ingestion and SDK compatibility

- **Sentry Envelope endpoint:** `POST /api/:project_id/envelope/?sentry_key=<PROJECT_API_KEY>` (also accepts `X-Sentry-Auth`). Parses envelopes into events, exceptions, stack traces and metadata.
- **PostHog-compatible endpoints:** `POST /capture`, `/capture/`, `/batch`, `/batch/` with an `api_key`/`token` in the query string or JSON payload.
- **Bounded async pipeline:** requests are accepted into a bounded in-memory queue and written to SQLite in background batches (`INGEST_CHANNEL_SIZE`, `INGEST_BATCH_SIZE`, `INGEST_BATCH_INTERVAL_SECS`).
- **Safety limits:** per-IP and per-project rate limits, request/body size limits, batch/event caps, envelope line limits and spam deduplication.
- **PII stripping on ingest:** common sensitive keys (`password`, `token`, `secret`, `email`, `api_key`, etc.) are removed from stored payloads before persistence.
- **Normalized telemetry fields:** OS and browser/runtime names are canonicalized on ingest and on read (for example, Electron variants collapse into a single `Electron` entry; Linux distributions collapse into `Linux`).

### Crash and issue tracking

- Issues feed grouped from incoming errors, with search, sorting, status and project filtering.
- Issue details with stack trace, breadcrumbs/context, affected users and individual events.
- Triage actions: mark resolved/unhandled, suppress, set `resolved_in_version`, export issue data, clear project data and delete individual events.
- Pagination and density modes for large issue lists.

### Per-project analytics

- Analytics & Insights is **per project**; selecting “All Projects” shows a project picker instead of aggregated analytics.
- OS and browser/runtime distribution bars show **percentage shares** (with counts available in the tooltip).
- Region map uses explicit geo context or trusted edge headers (not guessed from IP hashes).
- Release table shows stability, adoption share and user counts.
- Telemetry event cards show event-type shares as percentages.
- Analytics are backed by project-level event rows and aggregated PostHog rollups.

### Dashboards and widgets

- Visual custom dashboard builder with saved dashboards.
- Widget presets, dashboard templates and a project metric catalog.
- Metric query engine covering unique users, time series, funnels, retention, distributions, version share/timeline, ratios, sums, percent-of-sum, stats and error-free users.
- Widget editor with chart type, unit, description, note, color palette, width/height, axis labels, legend and grid settings.
- Dashboard builder UI supports **Russian and English** (language selector); the rest of the interface is primarily English.

### Events explorer

- Browse raw project events with filters (event type, OS, browser, search) and inspect decompressed payloads.
- CSV export of recent events and project/issue export endpoints.
- Event deletion for cleanup.

### Uptime monitoring

- HTTP/HTTPS GET probes with configurable interval (10 seconds to 1 day, default 60 seconds); each monitor runs independently on its own schedule.
- Failed probes are verified after 3 seconds before being recorded as downtime, then retried with 1 minute, 5 minute and 10 minute backoff until recovery.
- Tracks status code, latency and up/down state, with recent logs and a 24-hour uptime percentage.
- Outbound requests are filtered to protect against SSRF (private/loopback/link-local/metadata ranges blocked by default; `FORTENLOG_OUTBOUND_ALLOWED_CIDRS` explicitly allows internal targets).

### Storage, retention and backups

- **Per-project SQLite database files** with WAL mode; project data is physically isolated.
- Optional per-project/global retention window (default **14 days**, configurable from 1 to 3650 days); expired events, sessions and analytics rollups are pruned by a background worker.
- After `compression_age_days` (default 30), heavy PostHog payloads are removed and old IP/HWID values are masked.
- Raw payloads are compressed with Zstandard.
- Manual and system backups, restore, VACUUM, and backup retention limits.
- Backup/restore commands rely on operator-controlled storage; copy backups off-host for disaster recovery.

### Access control, security and API

- Admin and non-admin users; non-admin accounts are restricted to explicitly assigned project IDs.
- Server-side sessions with absolute expiry (24 hours) and idle timeout, plus revocation on logout, password change and role/account changes.
- Argon2id password hashing with rehashing, per-IP/per-account login throttling, progressive delays and uniform login errors.
- Password-change-required gate for administrative routes.
- CSRF protection (`X-FortenLog-Request` header plus `Origin` validation), deny-by-default auth middleware, strict CSP, security headers, `Cache-Control: no-store` on admin/API JSON.
- Trusted reverse-proxy configuration (`FORTENLOG_TRUSTED_PROXIES`) for correct client IP detection.
- Audit log with masked IPs (never passwords, cookies, full tokens or Authorization headers), configurable retention.
- Scoped, project-bound API tokens for the `/v1` REST API.

### Built-in AI assistant

- Dedicated **AI** section in the sidebar with multiple parallel chats (create, switch, clear, delete). Chat history is persisted with a configurable TTL (default 24 hours) and is tied to the logged-in user.
- The assistant knows the FortenLog interface: it can explain navigation, settings, analytics and dashboard workflows and answer questions about issues, events and metrics for every project the user can access.
- **Project-aware tools:** list projects, project overview, search/read issues, read issue events, list/read dashboards, run metric queries (graphs are always scoped to one concrete project; there is no "all projects" analytics), and read linked GitHub repositories (file tree, file read, code search) when a repository URL/token is configured.
- **Dashboard authoring:** the agent can propose creating, updating or deleting custom dashboards with any supported widget type, query, palette, span and styling. Changes are created as proposals and are **not** written to the database until the user accepts them in the chat.
- **Accept / Reject / Revert:** pending proposals can be rejected with no side effects. Accepted proposals remain revertible for a configurable window (default 60 minutes, configurable in AI Settings) unless the dashboard is overwritten or changed later, in which case revert is refused as a conflict.
- **Token efficiency:** stable system prompt and fixed tool order are sent byte-identically for provider-side prompt caching; volatile context (page, project, issue, time) is placed at the end. For Anthropic-format requests, `cache_control` markers are added to the static system prompt and the trailing stable prefix. Cache-hit statistics are tracked when the provider reports cached tokens. Long conversations are automatically compacted with an LLM summary (or a heuristic fallback) at a configurable threshold, and the context size is bounded by a configurable token limit (default 100,000).
- Responses are synchronous (no streaming); tool use is bounded by a configurable number of rounds. The assistant is designed to summarize and query data, not to run arbitrary code.

### AI settings

- Available under **AI → Settings** for administrators.
- Supports any **OpenAI-compatible** API (`/chat/completions`, `/models`), plus presets for **CommandCode** and **OpenCode** (Go and Console) with their provider-specific base URLs, formats and headers. The API format can be selected explicitly or auto-detected.
- Provider picker, searchable model dropdown loaded from the provider's `/models` endpoint (with manual model entry), per-model selection, connection test and model refresh.
- API keys and the optional GitHub token are encrypted at rest with server-side encryption and are never returned by the API, written to logs, audit entries or error messages. Empty fields keep existing secrets; explicit clear actions remove them.
- Usage statistics by period (day, 7 days, 30 days, current month, custom range) and scope, including calls, prompt/completion tokens, cached tokens, cache-hit percentage, breakdown by model, provider, kind and user.
- Configurable monthly token limit (default 50,000,000 tokens; `0` disables the limit) with a hard stop returning HTTP 429 before further provider calls.
- Configurable history TTL, context token limit, compaction threshold, history message cap, tool round cap, rollback window and custom operator system prompt.
- Optional GitHub repository URL per project (plus optional token) lets the assistant read source code when investigating issues. Unauthenticated GitHub requests are rate-limited by GitHub.

### Deployment model

- Single Rust binary with embedded UI (`rust-embed`), or a hardened Docker image + Compose setup.
- `setup.sh` (Linux/macOS) and `setup.ps1` (Windows) bootstrap `.env` and Docker Compose.
- `deployment/prod_deploy.sh` provides a guided VPS deployment with either host Nginx integration or a containerized Nginx proxy, optional TLS certificate setup, admin CIDR allowlist and security hardening.
- `deployment/prod_update.sh` upgrades while preserving `.env`, credentials and the data volume.
- `deployment/backup.sh` creates consistent database snapshots with retention.

---

## Current limitations

FortenLog is intentionally small, so some common observability features are not implemented yet:

- **Single node only:** SQLite does not provide multi-node replication or high availability. Backups and host failover are the operator's responsibility.
- **Partial protocol compatibility:** Sentry/PostHog ingestion covers the common envelope/capture flows, not every SDK feature or edge case. Test your SDK version before relying on it.
- **No alerting/webhooks:** there is no Slack/Discord/email alerting engine.
- **No TCP or TLS-expiry uptime monitoring:** uptime monitors currently make HTTP(S) requests only.
- **WebAuthn / TOTP status:** WebAuthn endpoints are mock implementations disabled unless `FORTENLOG_ALLOW_MOCK_WEBAUTHN=true`. TOTP setup/verify endpoints exist, but full 2FA enforcement during login is not implemented yet. Use strong unique passwords and protect the admin interface.
- **No published performance guarantees:** batching, queueing and SQLite tuning are configurable, but throughput and latency depend on hardware, payload size, retention settings and workload. Benchmark on your own environment.
- **AI assistant is not a code executor:** it can read linked GitHub files and query FortenLog data, and can propose dashboards, but it does not run shell commands or modify source code. Proposals cover dashboards only; accepting is manual.
- **AI requests are synchronous** and have no streaming UI. Long multi-tool answers may take seconds and are subject to the configured timeout. Provider rate limits, model availability and token prices are controlled by the upstream provider.
- **Token estimates and compaction are approximate:** the context estimator is heuristic, and compaction summarizes older messages with an extra provider call that also counts toward usage. Prompt caching depends on the provider supporting it and reporting cached tokens.
- **AI providers vary:** OpenAI-compatible behavior is implemented per the documented API; CommandCode and OpenCode presets are configured from their public provider conventions but may need adjustment if those services change. No embeddings/RAG index is built.
- **UI localization is partial:** the dashboard builder has RU/EN translations; most other views are English.
- **License and beta status:** see the note at the top; review API/DB changes before upgrading.

---

## 🛠️ Deployment

### Quick start with the setup scripts

On Linux/macOS:

```bash
git clone https://github.com/Envel-Nikita-Gutsenkov/FortenLog.git
cd FortenLog
chmod +x setup.sh
./setup.sh
```

On Windows (PowerShell):

```powershell
git clone https://github.com/Envel-Nikita-Gutsenkov/FortenLog.git
cd FortenLog
.\setup.ps1
```

The scripts prompt for the deployment port, domain and admin user. If you leave the password empty, a random admin password is generated and shown once at the end of a successful interactive installation. Configuration is written to `.env` with permissions `600`; never commit `.env`.

### Manual Docker Compose

```bash
git clone https://github.com/Envel-Nikita-Gutsenkov/FortenLog.git
cd FortenLog
```

Create a `.env` file (use your own values; do not reuse example credentials):

```env
FORTENLOG_ADMIN_USER=admin
FORTENLOG_ADMIN_PASS=<generate-a-strong-password>
PORT=3000
DOMAIN=localhost
```

Start the container:

```bash
docker compose up -d --build
```

By default Compose binds the app to `127.0.0.1:3000`. Put a reverse proxy (Caddy, Nginx, etc.) in front of it for public traffic. The container runs as non-root with a read-only root filesystem, dropped capabilities and a single writable data volume.

**Caddyfile example:**

```caddyfile
telemetry.example.com {
    reverse_proxy 127.0.0.1:3000
}
```

**Nginx example:**

```nginx
server {
    listen 80;
    server_name telemetry.example.com;
    location / {
        proxy_pass http://127.0.0.1:3000;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
    }
}
```

Set `FORTENLOG_TRUSTED_PROXIES` to your proxy's source IP/CIDR ranges so forwarded client IP headers are trusted, and set `FORTENLOG_PUBLIC_ORIGIN=https://telemetry.example.com` for origin validation and Secure cookies.

### Guided VPS deployment

The scripts under `deployment/` automate a more complete setup:

```bash
cd deployment
chmod +x prod_deploy.sh prod_update.sh backup.sh
./prod_deploy.sh
```

`prod_deploy.sh` supports host Nginx integration (existing Nginx on ports 80/443) or a standalone containerized Nginx, configures TLS certificate paths, generates hardened Nginx rules and can restrict the admin panel to an IP/CIDR allowlist. Docker/Docker Compose installation is optional and only offered interactively on supported distributions.

### Updating

```bash
git pull
docker compose down
docker compose up -d --build
```

Or with the production deployment suite:

```bash
cd deployment
./prod_update.sh
```

Updates preserve `.env`, credentials and the data volume.

### Environment variables

Common settings:

| Variable | Purpose |
| --- | --- |
| `PORT` | HTTP listen port (default `3000`). |
| `FORTENLOG_BIND_ADDR` | Listen address for the binary (default `0.0.0.0`; containers bind internally and Compose publishes to `127.0.0.1`). |
| `FORTENLOG_DATA_DIR` | Data directory for `system.db`, `projects/` and backups (default `./data`). Takes precedence over `FORTENLOG_DATABASE_URL`. |
| `FORTENLOG_DATABASE_URL` | Optional path/URL (`/app/data/fortenlog.db` or `sqlite:///app/data/fortenlog.db`) whose parent directory (or the value itself if it has no `.db` extension) is used as the data directory when `FORTENLOG_DATA_DIR` is unset. |
| `FORTENLOG_ADMIN_USER`, `FORTENLOG_ADMIN_PASS` | Initial administrator credentials used on first start. |
| `FORTENLOG_TRUSTED_PROXIES` | Comma-separated IP/CIDR ranges whose forwarded client IP headers are trusted. |
| `FORTENLOG_PUBLIC_ORIGIN` | Public HTTPS origin (`https://...`) used for origin checks and Secure cookies. |
| `FORTENLOG_COOKIE_SECURE` | Force (`true`) or allow disabling (`false`) Secure cookies for local development. |
| `FORTENLOG_ADMIN_ALLOWED_IPS` | Optional admin-panel IP/CIDR allowlist (separate from public ingestion). |
| `FORTENLOG_OUTBOUND_ALLOWED_CIDRS` | Allow outbound uptime probes to otherwise blocked internal/private ranges. |
| `FORTENLOG_AUDIT_RETENTION_DAYS` | Audit log pruning window (default `90`). |
| `INGEST_CHANNEL_SIZE`, `INGEST_BATCH_SIZE`, `INGEST_BATCH_INTERVAL_SECS` | Ingestion queue and batching tuning. |
| `RUST_LOG` | Log filter (e.g. `info`). |

---

## 💻 Integration Examples

Get the project API key from the project settings in the FortenLog UI.

### React / Next.js (PostHog Analytics)

```javascript
import posthog from 'posthog-js';

posthog.init('<PROJECT_API_KEY>', {
    api_host: 'https://telemetry.example.com',
    autocapture: true
});

posthog.capture('user_purchased_item', {
    item_value: 49.99,
    category: 'electronics'
});
```

FortenLog accepts PostHog-style payloads on `/capture`, `/batch` and their trailing-slash variants.

### Node.js (Sentry Crash Tracking)

```javascript
import * as Sentry from "@sentry/node";

Sentry.init({
  dsn: "https://<PROJECT_API_KEY>@telemetry.example.com/1",
  tunnel: "https://telemetry.example.com/api/<PROJECT_ID>/envelope/?sentry_key=<PROJECT_API_KEY>",
  tracesSampleRate: 1.0,
});

throw new Error("Example exception");
```

The envelope endpoint validates `sentry_key` against the project API key and accepts either the `sentry_key` query parameter or the `X-Sentry-Auth` header. Some SDKs validate the DSN format locally; use the `tunnel` option when needed.

---

## 🔐 API Tokens (Read Only / Read & Write / Custom)

Administrators can issue scoped API tokens under **Settings → API Keys** for bots, CI/CD, external applications or automation. A token is bound to one or more projects and never grants administrative access.

- **Format:** `flpat_` followed by 64 hex characters (256-bit secret). Only a SHA-256 hash is stored; the full token is shown **once** at creation or rotation.
- **Header:** `Authorization: Bearer flpat_…` (never send tokens in query strings).
- **Presets:** *Read Only* (read scopes for selected projects), *Read & Write* (read scopes + `issues:write`), *Custom* (individual scopes).
- **Scopes:** `projects:read`, `issues:read`, `events:read`, `stats:read`, `analytics:read`, `sessions:read`, `uptime:read`, `releases:read`, `issues:write`.
- **Policy:** optional expiry in days or explicit permanent mode, optional IPv4/IPv6/CIDR allowlist, immediate revocation/rotation, per-token rate limits and audit entries that never contain the secret.
- **Writes:** `issues:write` allows only triage actions on issues in allowed projects via `PATCH /v1/projects/{project_id}/issues/{issue_id}` with a strict JSON body (`status`, `resolved_in_version`, `is_suppressed`). It does not allow deleting projects/databases, user management, settings changes, secret access, token management or arbitrary SQL.
- **Legacy compatibility:** existing tokens keep their scopes; new write scopes are never granted automatically, and old `stats:read` grants remain accepted for analytics/sessions/project listing.

Example:

```bash
export FORTENLOG_TOKEN="flpat_<your_token_here>"
BASE="https://telemetry.example.com"

# List allowed projects
curl -H "Authorization: Bearer $FORTENLOG_TOKEN" "$BASE/v1/projects"

# List issues in an allowed project
curl -H "Authorization: Bearer $FORTENLOG_TOKEN" \
  "$BASE/v1/projects/PROJECT_ID/issues?status=unhandled&limit=25"

# Resolve an issue (requires issues:write)
curl -X PATCH -H "Authorization: Bearer $FORTENLOG_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"status":"resolved"}' \
  "$BASE/v1/projects/PROJECT_ID/issues/ISSUE_ID"
```

Status codes: `200` success, `204` issue updated, `400/422` invalid input, `401` missing/expired/revoked token, `403` missing scope/project/IP permission, `404` object outside the token's projects, `429` rate limit. Never store tokens in source control, logs or shell history; use a secret manager and rotate if leaked.

---

## 🛡️ Security & Deployment Configuration

- **Sessions:** server-side absolute expiry (24 h) and idle timeout; logout, password change and account/role changes revoke sessions. Login uses Argon2id with rehashing, per-IP and per-account throttling, and uniform errors.
- **Authorization:** deny by default for all admin routes; non-admins are restricted to explicitly allowed projects; the password-change gate blocks administrative APIs until completed.
- **Browser security:** strict CSP (no inline scripts or `unsafe-eval`), DOM/escaping-based rendering, `nosniff`, anti-clickjacking, Referrer/Permissions policies, HSTS on HTTPS, `Cache-Control: no-store` on admin/v1 JSON, `X-FortenLog-Request` CSRF header plus Origin validation.
- **SQLite & files:** parameterized queries, whitelisted sort/filter fields, validated project IDs confined to the data directory, basename-validated backups/exports, no shell interpolation.
- **Outbound HTTP & uptime:** HTTP(S) only, private/loopback/link-local/metadata destinations blocked by default, redirects re-validated (max 3), bounded response size/timeouts. For legitimate internal monitoring set `FORTENLOG_OUTBOUND_ALLOWED_CIDRS` explicitly.
- **Reverse proxy IPs:** set `FORTENLOG_TRUSTED_PROXIES` to comma-separated IP/CIDR ranges of your proxy so forwarded client IP headers are trusted only from those peers. When unset, only the direct socket address is used.
- **Cookie / origin settings:** `FORTENLOG_PUBLIC_ORIGIN=https://your.domain` recommends Secure cookies and Origin validation; `FORTENLOG_COOKIE_SECURE=true|false` can force local HTTP development mode.
- **Audit retention:** `FORTENLOG_AUDIT_RETENTION_DAYS` (default 90) controls automatic pruning of old audit records. Audit logs contain masked IPs and never passwords, cookies, session secrets, full tokens or Authorization headers.
- **Containers:** non-root runtime user, read-only root filesystem, dropped capabilities, `no-new-privileges`, writable data volume for SQLite WAL and backups, and healthchecks.
- **Initial password:** installation scripts prompt for the admin password with hidden input. If left empty, a strong random password is generated and printed once at the end of a successful first install together with the username and panel URL. It is never logged, written to shell history/CI logs, or regenerated on updates.
- **Upgrades:** existing databases are migrated in place (no user data removed). Sessions may require re-login after security upgrades; `flpat_` tokens and Sentry DSN ingestion remain compatible. Keep `.env` at mode `600` and never commit it.

---

## 📚 Documentation

- [REST API v1](docs/api/REST_API.md)
- [Widget schema](docs/WIDGET_SCHEMA.md)
- [System architecture](docs/architecture/overview.md) and [architectural reference](docs/development/ARCHITECTURAL_REFERENCE.md)
- [Implementation details](docs/IMPLEMENTATION_DETAILS.md)
- [User interface guide](docs/USER_INTERFACE_GUIDE.md)
- [Security hardening](docs/security/hardening.md)
- [Backup and restore](docs/BACKUP_AND_RESTORE.md)
- [Docker deployment](docs/deployment/docker.md)

---

## License

FortenLog is licensed under the **GNU Affero General Public License v3.0**. See [LICENSE](LICENSE).
