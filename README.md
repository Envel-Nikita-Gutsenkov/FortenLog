<div align="center">
  <img src="docs/assets/screenshots/logo.png" alt="FortenLog Logo" width="200" style="border-radius: 12px; margin-bottom: 16px;">
  <h1>FortenLog</h1>
  <p><b>The Ultimate Telemetry, Analytics & Crash Reporting Engine.</b></p>
  <p><i>Zero-bloat. Phenomenal throughput. Drop-in compatibility.</i></p>

  <p>
    <a href="#features"><img src="https://img.shields.io/badge/Architecture-Rust-f74c00?style=for-the-badge&logo=rust" alt="Rust"></a>
    <a href="#compatibility"><img src="https://img.shields.io/badge/SDKs-Sentry%20%7C%20PostHog-6f42c1?style=for-the-badge&logo=sentry" alt="SDKs"></a>
    <a href="#license"><img src="https://img.shields.io/badge/License-AGPLv3-blue?style=for-the-badge" alt="License"></a>
  </p>
</div>

> [!WARNING]
> **Public Beta Notice**
> FortenLog is currently in public Beta. While it is stable and highly optimized, breaking changes to the API or storage engine may still occur. Use in production with caution.

---

## 📸 Screenshots

<p align="center">
  <b>Issues Feed & Error Tracking</b><br>
  <img src="docs/assets/screenshots/issues_dark.png" width="800" alt="Issues Feed" />
</p>

<p align="center">
  <b>Analytics & Telemetry Dashboard</b><br>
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
        <b>Uptime Monitoring Probes</b><br>
        <img src="docs/assets/screenshots/uptime_dark.png" width="100%" alt="Uptime Monitoring" />
      </td>
    </tr>
    <tr>
      <td align="center" width="50%">
        <b>Issue Details (Highlights)</b><br>
        <img src="docs/assets/screenshots/issue_info_main_dark.png" width="100%" alt="Issue Details Overview" />
      </td>
      <td align="center" width="50%">
        <b>Issue Details (Stack Trace)</b><br>
        <img src="docs/assets/screenshots/issue_info_stacktrace_dark.png" width="100%" alt="Issue Details Stack Trace" />
      </td>
    </tr>
    <tr>
      <td align="center" width="50%">
        <b>Global Events Explorer</b><br>
        <img src="docs/assets/screenshots/events_dark.png" width="100%" alt="Events Log" />
      </td>
      <td align="center" width="50%">
        <b>Payload Inspector</b><br>
        <img src="docs/assets/screenshots/events_inspector_dark.png" width="100%" alt="Event Inspector" />
      </td>
    </tr>
    <tr>
      <td align="center" width="50%">
        <b>Storage Management & Compaction</b><br>
        <img src="docs/assets/screenshots/storage_dark.png" width="100%" alt="Storage and Backups" />
      </td>
      <td align="center" width="50%">
        <b>User Administration</b><br>
        <img src="docs/assets/screenshots/users_dark.png" width="100%" alt="User Management" />
      </td>
    </tr>
    <tr>
      <td align="center" width="50%">
        <b>Sleek Light Theme support</b><br>
        <img src="docs/assets/screenshots/issues_light.png" width="100%" alt="Issues Light Theme" />
      </td>
      <td align="center" width="50%">
        <!-- Empty cell to balance layout -->
      </td>
    </tr>
  </table>
</div>

---

## 🛑 The Problem with Modern Telemetry
If you are building software today, you have two bad choices for telemetry:
1. **The Industrial Behemoths:** They consume dozens of gigabytes of RAM, require complex Elasticsearch/Kafka clusters to maintain, take days to deploy, and cost a fortune to run.
2. **The "Simple" Loggers:** They provide just an elementary log viewer with no real analytical depth. They lack custom dashboards and proper SDK integrations. In contrast, FortenLog offers deep, Sentry-like analytics and extensive features, all while consuming drastically fewer hardware resources (both memory and disk space) than anything else on the market.

## ⚡ The FortenLog Solution
FortenLog is built from the ground up in **async Rust** to solve both problems simultaneously. It is an enterprise-grade observability suite packaged into a **single, incredibly optimized binary**. 

### 🌍 Built for Total Control & Compliance
* **Runs Anywhere:** From the most powerful dedicated servers down to the **cheapest, smallest VPS** with just 2GB of RAM.
* **Perfect for Any Scale:** Excellent for small and medium-sized projects that don't want to pay massive SaaS telemetry fees, while scaling flawlessly for larger traffic spikes.
* **Strict Privacy Laws (GDPR/HIPAA):** Because you self-host FortenLog entirely on your own infrastructure, no third-party ever sees your user data. It is the perfect solution for countries with data residency and privacy laws. **You own your data, you control the infrastructure.**

By stripping away JVM, Kafka, and Elasticsearch dependencies, FortenLog is **up to 100x more resource-efficient and economical** than self-hosting traditional Sentry or PostHog clusters, while providing flawless drop-in compatibility for their SDKs. It provides industrial-scale crash reporting, deep custom analytics, and server uptime monitoring—all while consuming a fraction of the hardware resources.

---

## ✨ Why FortenLog? (Key Capabilities)

### 1. 🔌 Native Drop-In Sentry & PostHog Compatibility
You do **not** need to rewrite your application or use experimental SDKs. FortenLog natively speaks the ingestion protocols of standard industry SDKs.
* **Crash Reporting:** Point your official `sentry-sdk` (Node, Python, Java, Rust, Electron) to your FortenLog server. It automatically parses Sentry envelopes, intercepts unhandled exceptions, and captures local stack traces.
* **Custom Analytics:** Point `posthog-js` or `posthog-node` to FortenLog. It captures pageviews, tracks custom button clicks, and stores deeply nested analytical properties with zero extra configuration.

### 2. 🚀 Phenomenal Performance & Resource Efficiency
FortenLog processes massive amounts of data on hardware that would normally choke other systems.
* **Asynchronous Queues:** HTTP requests are absorbed instantly (`200 OK`) and pushed into a Tokio MPSC channel buffer. Spikes of 10,000+ RPS are absorbed without breaking a sweat.
* **Batched Disk I/O:** The background worker groups hundreds of events into a single SQLite transaction. This minimizes raw disk operations, maximizing NVMe throughput.
* **High-Speed Reads:** The analytical dashboard utilizes Write-Ahead Logging (WAL) and targeted indexing. Even complex aggregations over millions of rows render in the dashboard instantaneously.

**Observed Scaling Behavior:**
* 🟢 **Idle State:** Negligible system footprint with near-zero background CPU and RAM consumption.
* 🟡 **Sustained Traffic:** Batch transactions collapse hundreds of disk writes into a single commit, keeping overall system resource usage extremely low.
* 🔴 **Massive Spikes:** High-capacity memory buffers absorb heavy client traffic spikes without exhausting host server memory, maintaining sub-millisecond API response times.

### 3. 🛡️ Absolute Data Isolation (Per-Project Resources)
We do not dump all your logs into one massive, slow database table. 
Every project in FortenLog receives its own **physically isolated SQLite database file**. 
* **Zero Cross-Talk:** An aggressive analytical query in Project A will never lock up or slow down the ingestion queue of Project B.
* **Dynamic Connection Pools:** Project pools are loaded into memory dynamically on-demand and cached securely.

### 4. 🧹 Automatic GDPR-Compliant Storage Policies
You don't need to write manual cron jobs to prevent your disks from filling up. FortenLog implements a highly intelligent storage engine:
* **Sensitive Data Purging:** By default, PII (IP addresses, specific user agents, deep crash diagnostics) are scrubbed after **14 days**.
* **Statistical Rollups:** When raw data is deleted, the statistical aggregations (daily active users, crash counts, browser distributions) are strictly preserved! You keep your long-term analytical trends forever, without paying the storage cost of keeping millions of raw rows.
* **Background Compaction:** A dedicated background worker continuously `VACUUM`s and compresses historical data.

### 5. ⏱️ 60-Second Deployment
Deploying FortenLog is laughably simple. No external database servers to set up. No Kafka. No Redis. Just one binary.

---

## 🛠️ Production Deployment

FortenLog is designed to be easily deployed on any virtual private server (VPS) or cloud node. Below are the two primary deployment workflows.

### Method 1: Manual Docker Compose (Recommended for Custom Architectures)
This is the simplest way to run FortenLog using standard container tools. You can orchestrate the platform using the built-in `docker-compose.yml` config and handle SSL termination using Caddy, Nginx, or an upstream load balancer.

1. **Clone the repository on your server:**
   ```bash
   git clone https://github.com/FortenLog/FortenLog.git
   cd FortenLog
   ```

2. **Configure environment variables:**
   Create a `.env` file in the project root:
   ```env
   FORTENLOG_ADMIN_USER=admin
   FORTENLOG_ADMIN_PASS=secure_password_123_change_me
   PORT=3000
   ```

3. **Start the containers:**
   ```bash
   docker compose up -d
   ```
   The application server is now running locally on port `3000`. You can proxy public traffic to it using your favorite reverse proxy.

   **Caddyfile Example (Automatic SSL):**
   ```caddyfile
   telemetry.yourdomain.com {
       reverse_proxy 127.0.0.1:3000
   }
   ```

   **Nginx Configuration:**
   ```nginx
   server {
       listen 80;
       server_name telemetry.yourdomain.com;
       location / {
           proxy_pass http://127.0.0.1:3000;
           proxy_set_header Host $host;
           proxy_set_header X-Real-IP $remote_addr;
           proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
       }
   }
   ```

---

### Method 2: Automated Production VPS Deployer (Batteries Included)
For a fully automated, production-hardened setup, we provide an interactive deployment script that installs all dependencies, configures Let's Encrypt certificates, sets up a secure reverse proxy, and implements DDoS protection.

1. **Navigate to the deployment suite:**
   ```bash
   cd deployment
   chmod +x prod_deploy.sh prod_update.sh
   ```

2. **Execute the interactive deployer:**
   ```bash
   ./prod_deploy.sh
   ```

**What this script does automatically:**
- **System Dependency Checker:** Verifies or installs Docker and Docker Compose on the host.
- **SSL Automation:** Configures automated HTTP Let's Encrypt certificates or allows self-signed certificates for intranet/air-gapped networks.
- **Nginx Rate Limiting:** Sets up Nginx reverse-proxy rules to block ingestion bursts and protect against brute-forcing.
- **Hardened Security Policies:** Restricts `.env` and volume access permissions on the host system.

---

### 🔄 Updating FortenLog

To update your installation to the latest version without losing any analytical records:

* **If using Method 1:**
  ```bash
  git pull
  docker compose down
  docker compose up -d --build
  ```

* **If using Method 2:**
  ```bash
  cd deployment
  ./prod_update.sh
  ```

---

## 💻 Integration Examples

Integrating FortenLog into your apps is completely painless.

### React / Next.js (PostHog Analytics)
```javascript
import posthog from 'posthog-js';

// FortenLog natively understands PostHog SDK payloads!
posthog.init('fl_project_api_key_123', {
    api_host: 'https://telemetry.yourdomain.com',
    autocapture: true // Automatically tracks clicks and pageviews
});

// Track custom interactions
posthog.capture('user_purchased_item', {
    item_value: 49.99,
    category: 'electronics'
});
```

### Node.js / Python (Sentry Crash Tracking)
```javascript
import * as Sentry from "@sentry/node";

// ⚠️ Use a numerical ID in the DSN to bypass Sentry's local regex validation
// Route the actual data using the tunnel option
Sentry.init({
  dsn: "https://[API_KEY]@telemetry.yourdomain.com/1",
  tunnel: "https://telemetry.yourdomain.com/api/[PROJECT_ID]/envelope/?sentry_key=[API_KEY]",
  tracesSampleRate: 1.0,
});

try {
  throw new Error("Critical database failure!");
} catch (e) {
  Sentry.captureException(e);
}
```

---

## 🔐 API Tokens (Read Only / Read & Write / Custom)

Administrators can issue scoped API tokens under **Settings → API Keys** for bots, CI/CD, external applications or AI agents. A token is bound to one or more projects and never grants administrative access.

- **Format:** `flpat_` followed by 64 hex characters (256-bit secret). Only a SHA-256 hash is stored; the full token is shown **once** at creation or rotation.
- **Header:** `Authorization: Bearer flpat_…` (never send tokens in query strings).
- **Presets:** *Read Only* (all read scopes for selected projects), *Read & Write* (read scopes + `issues:write`), *Custom* (individual scopes).
- **Scopes:** `projects:read`, `issues:read`, `events:read`, `stats:read`, `analytics:read`, `sessions:read`, `uptime:read`, `releases:read`, `issues:write`.
- **Policy:** optional expiry in days or explicit permanent mode, optional IPv4/IPv6/CIDR allowlist, immediate revocation/rotation, per-token rate limits and audit entries that never contain the secret.
- **Writes:** `issues:write` allows only triage actions on issues in allowed projects via `PATCH /v1/projects/{project_id}/issues/{issue_id}` with a strict JSON body (`status`, `resolved_in_version`, `is_suppressed`). It does not allow deleting projects/databases, user management, settings changes, secret access, token management or arbitrary SQL.
- **Legacy compatibility:** existing tokens keep their scopes; new write scopes are never granted automatically, and old `stats:read` grants remain accepted for analytics/sessions/project listing.

Example:

```bash
export FORTENLOG_TOKEN="flpat_your_token_here"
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
- **Browser security:** strict CSP (no inline scripts or `unsafe-eval`), migrated event handlers, `nosniff`, anti-clickjacking, Referrer/Permissions policies, HSTS on HTTPS, `Cache-Control: no-store` on admin/v1 JSON, `X-FortenLog-Request` CSRF header plus Origin validation.
- **SQLite & files:** parameterized queries, whitelisted sort/filter fields, validated project IDs confined to the data directory, basename-validated backups/exports, no shell interpolation.
- **Outbound HTTP & uptime:** HTTP(S) only, private/loopback/link-local/metadata destinations blocked by default, redirects re-validated (max 3), bounded response size/timeouts. For legitimate internal monitoring set `FORTENLOG_OUTBOUND_ALLOWED_CIDRS` explicitly.
- **Reverse proxy IPs:** set `FORTENLOG_TRUSTED_PROXIES` to comma-separated IP/CIDR ranges of your proxy (for example your Docker bridge subnet) so forwarded client IP headers are trusted only from those peers. When unset, only the direct socket address is used.
- **Cookie / origin settings:** `FORTENLOG_PUBLIC_ORIGIN=https://your.domain` recommends Secure cookies and Origin validation; `FORTENLOG_COOKIE_SECURE=true|false` can force local HTTP development mode. `FORTENLOG_BIND_ADDR` and `PORT` control the listen address.
- **Admin allowlist / stealth:** optional Nginx IP/CIDR restriction for the admin panel does not affect Sentry ingestion; server-side login throttling and uniform errors prevent account enumeration.
- **Audit retention:** `FORTENLOG_AUDIT_RETENTION_DAYS` (default 90) controls automatic pruning of old audit records. Audit logs contain masked IPs and never passwords, cookies, session secrets, full tokens or Authorization headers.
- **Containers:** non-root runtime user, read-only root filesystem, dropped capabilities, `no-new-privileges`, writable data volume for SQLite WAL and backups, and healthchecks.
- **Initial password:** installation scripts prompt for the admin password with hidden input. If left empty, a strong random password is generated and printed once at the end of a successful first install together with the username and panel URL. It is never logged, written to shell history/CI logs, or regenerated on updates.
- **Upgrades:** existing databases are migrated in place (no user data removed). Sessions may require re-login after security upgrades; `flpat_` tokens and Sentry DSN ingestion remain compatible. Keep `.env` at mode `600` and never commit it.

---

## 🧩 Industrial Feature Suite

Despite its minimal footprint, FortenLog replaces a massive stack of observability tools:

- 📊 **Custom Dashboard Builder:** Create visual bar charts, line graphs, and tables based on any schemaless JSON property sent by your clients.
- 🚦 **Uptime Monitoring:** Configure HTTP/TCP probes to constantly ping your external microservices. Get SSL expiration warnings and latency graphs directly in the dashboard.
- 🚨 **Crash Triage:** Manage intercepted stack traces just like you would in Sentry. Mark issues as resolved, assign priority, and monitor regressions.
- 🔔 **Alerting & Webhooks (Coming Soon):** Dispatch automated alerts to Slack or Discord when a service drops or error rates spike.
- 🔐 **Hardened Security:** Built-in Argon2id password hashing, active session management, strict IP-binding, and WebAuthn (YubiKey) 2FA support (Coming Soon).

---

## 📚 Deep-Dive Documentation

Want to understand the inner workings? Check out our detailed documentation:
- [Architectural Overview](docs/architecture/overview.md) - Deep dive into our MPSC channels, SQLite WAL optimizations, and rollups.
- [Security Hardening](docs/security/hardening.md) - Details on CSRF defense, Stealth Mode, and GDPR compliance.
- [Implementation Details](docs/IMPLEMENTATION_DETAILS.md) - Handlers, database schemas, and data flow.

---
