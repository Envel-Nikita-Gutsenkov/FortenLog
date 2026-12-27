# Deployment (Docker and VPS)

FortenLog ships a hardened Docker setup and helper scripts in `deployment/`.

## Files

- `deployment/docker-compose.prod.yml` — `fortenlog` app container, optional `nginx` reverse proxy and `certbot` renewal container.
- `deployment/Dockerfile` (repo root `Dockerfile`) — multi-stage build, runs as UID/GID `65534:65534` with a read-only root filesystem, dropped capabilities, healthcheck at `/api/system/health`, and `/app/data` as the data volume.
- `deployment/nginx.conf.template` — hardened Nginx config (TLS headers, rate limits, static/database path blocks, reverse proxy to `fortenlog:3000`).
- `deployment/prod_deploy.sh` — interactive installer for Ubuntu/Debian/CentOS/RHEL/Rocky hosts.
- `deployment/prod_update.sh` — non-destructive update: `git pull --ff-only`, rebuild, recreate containers, preserve volumes and `.env`, and fix data volume ownership to UID `65534`.
- `deployment/backup.sh` — host-level snapshot script (see [BACKUP_AND_RESTORE.md](../BACKUP_AND_RESTORE.md)).

## Quick production install

```bash
cd deployment
chmod +x prod_deploy.sh prod_update.sh backup.sh
./prod_deploy.sh
```

The installer:

1. Checks for Docker and Docker Compose and offers to install them via `apt` or `dnf` when interactive.
2. Generates or preserves `.env` (mode 600) with domain, admin credentials (random password if left empty), admin IP allowlist, and deployment mode. Existing data and credentials are preserved on re-runs.
3. Supports two deployment modes:
   - **host-nginx**: app listens on `127.0.0.1:<APP_PORT>` and the script generates `fortenlog.host.nginx.conf` for your host Nginx, with optional SSL certificate paths (defaults to `/etc/letsencrypt/live/<domain>/...`).
   - **standalone**: Compose runs the bundled `nginx` and `certbot` containers. You choose Let's Encrypt, self-signed (generated locally), or HTTP-only (`SSL_MODE=3`).
4. Ensures the named data volume (`..._fortenlog_data`) is owned by `65534:65534`.
5. Brings up the compose stack and waits for the health check.

Open the configured URL, log in with the admin credentials, and create a project to get its DSN.

## Updating

```bash
cd deployment
./prod_update.sh
```

It pulls the latest code, rebuilds the app image, migrates data volume ownership if needed, recreates containers and never removes volumes. For manual updates with Compose:

```bash
docker compose -f deployment/docker-compose.prod.yml --env-file deployment/.env build fortenlog
docker compose -f deployment/docker-compose.prod.yml --env-file deployment/.env up -d
```

## Environment variables

Application variables (all optional unless noted):

| Variable | Default | Purpose |
| :--- | :--- | :--- |
| `FORTENLOG_DATA_DIR` | parent of DB URL or `./data` | Data directory for databases and backups. |
| `FORTENLOG_DATABASE_URL` | — | If set, its parent directory is used as the data directory when `FORTENLOG_DATA_DIR` is not set. |
| `FORTENLOG_BIND_ADDR` | `0.0.0.0` | Listen address. |
| `FORTENLOG_PORT` or `PORT` | `3000` | Listen port. |
| `FORTENLOG_ADMIN_USER` | `admin` | Initial admin username (created on first start if no admin exists). |
| `FORTENLOG_ADMIN_PASS` | generated | Initial admin password; if unset/empty a random password is generated and written to `.initial_admin_password` in the data directory. |
| `FORTENLOG_ADMIN_ALLOWED_IPS` | `*` | Comma-separated CIDR allowlist for admin routes. |
| `FORTENLOG_TRUSTED_PROXIES` | — | CIDRs trusted for `X-Forwarded-*` headers. |
| `FORTENLOG_PUBLIC_ORIGIN` | — | Public origin used for origin checks/links. |
| `FORTENLOG_COOKIE_SECURE` | auto | Force/disable Secure cookies. |
| `FORTENLOG_OUTBOUND_ALLOWED_CIDRS` | — | Extra CIDRs allowed for outbound URLs (monitors, GitHub). |
| `FORTENLOG_AUDIT_RETENTION_DAYS` | 90 | Audit log retention. |
| `FORTENLOG_SESSION_IDLE_TIMEOUT_SECS` | — | Session idle timeout override. |
| `FORTENLOG_LOGIN_HISTORY_RETENTION_DAYS` | — | Login history retention override. |
| `FORTENLOG_ALLOW_MOCK_WEBAUTHN` | disabled | Allows mock WebAuthn only when set to `true`. |
| `INGEST_CHANNEL_SIZE` | 50000 | Ingest queue capacity. |
| `INGEST_BATCH_SIZE` | 500 | Flush batch size. |
| `INGEST_BATCH_INTERVAL_SECS` | 1 | Flush interval. |
| `RUST_LOG` | `info` | Tracing log filter. |

Compose-level variables (in `deployment/.env`): `DOMAIN`, `ADMIN_USER`, `ADMIN_PASS`, `FORTENLOG_TRUSTED_PROXIES`, `ADMIN_ALLOW_CIDR`, `APP_BIND_IP`, `APP_PORT`, `HTTP_PORT`, `HTTPS_PORT`, `DEPLOY_MODE`, `SSL_MODE`.

## Reverse proxy notes

- Forward `Host`, `X-Forwarded-For`, `X-Forwarded-Proto`; set `FORTENLOG_TRUSTED_PROXIES` to the proxy's addresses so client IP and secure-cookie detection work.
- The bundled Nginx template rate-limits ingestion (`limiting by IP`), `/v1`, admin APIs and login separately, blocks direct access to database/backup filenames, and adds HSTS/CSP headers. It proxies to `fortenlog:3000` inside Compose. For host Nginx, proxy to `127.0.0.1:<APP_PORT>`.
- Do not expose `/api/system/*` directly to the internet without strong admin credentials and the `FORTENLOG_ADMIN_ALLOWED_IPS` allowlist.

## Data persistence and backups

Mount a persistent volume at `/app/data` (`fortenlog_data` in Compose). The container's root filesystem is read-only; only `/app/data` and a small `/tmp` tmpfs are writable.

Use `deployment/backup.sh` from cron and copy archives off-host. See [BACKUP_AND_RESTORE.md](../BACKUP_AND_RESTORE.md).

## Health check

`GET /api/system/health` returns `{"status":"ok"}` (no authentication). Both Compose and the Dockerfile use it for health checks.
