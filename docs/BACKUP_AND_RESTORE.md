# FortenLog Backup & Restore Guide

FortenLog stores data in SQLite; a backup is a set of `.db` snapshots: `system.db` plus the per-project databases under `projects/`. Backups should always be copied off-host because everything under the data directory (including `backups/`) lives on the same disk.

## Data layout

By default the data directory is `./data` (Docker image: `/app/data`), overridden by `FORTENLOG_DATA_DIR` or derived from `FORTENLOG_DATABASE_URL` (for example `sqlite:///app/data/fortenlog.db` or `/app/data`).

```
<data_dir>/
├── system.db                # users, projects, settings, audit logs, uptime, AI config
├── projects/<id>.db         # isolated per-project telemetry database
├── backups/                 # snapshot files (mode 700)
│   ├── system_<ts>.db
│   └── <project_id>_<ts>.db
└── .initial_admin_password  # only when an initial password was generated
```

In `deployment/docker-compose.prod.yml` the directory is a named volume `fortenlog_data` mounted at `/app/data`; the container runs as UID/GID `65534:65534` with a read-only root filesystem.

## Application-level backups

All backup operations use SQLite's online backup mechanisms (`VACUUM INTO` for manual/API snapshots, `rusqlite::backup` for restores and the maintenance worker), so they are safe while the server is running. Backup files are written with mode `600`; the `backups/` directory is created with mode `700`.

### Admin API endpoints

These routes require an authenticated **admin session** (cookie) and the `X-FortenLog-Request` header for state-changing methods. They do **not** accept personal access tokens.

| Method | Path | Purpose |
| :--- | :--- | :--- |
| `GET` | `/api/system/backups` | List `.db` files in `data/backups/` with filename, size, created time, type (`system` or `project`) and id. |
| `POST` | `/api/system/backup` | Hot snapshot of `system.db` via `VACUUM INTO`. |
| `POST` | `/api/system/backups/:filename/restore` | Restore `system_*.db` into the live system DB, or `<project_id>_<ts>.db` into that project. |
| `DELETE` | `/api/system/backups/:filename` | Delete a snapshot file. |
| `GET` | `/api/settings/storage` | Storage overview: total size, per-project sizes and event counts, free disk space, `last_vacuum`. |
| `POST` | `/api/settings/storage/:id/backup` | Hot snapshot of a single project database (`<id>_<ts>.db`). |
| `POST` | `/api/system/vacuum` | `VACUUM` the system DB and all project DBs. |
| `POST` | `/api/settings/storage/:id/vacuum` | `VACUUM` one project DB. |

Filename validation only allows `.db` names made of ASCII alphanumerics, `_`, `-` and `.` (no path separators or `..`). Every create/delete/restore action writes an audit log entry.

Example (session cookie + CSRF header):

```bash
curl -X POST \
  -H "Cookie: session=<your-session-cookie>" \
  -H "X-FortenLog-Request: 1" \
  https://fortenlog.example.com/api/system/backup
```

Restore behavior:

- `system_*.db` is restored into the live system database using SQLite's backup API.
- `<project_id>_*.db` is validated, copied to `<project_id>.db.restore.tmp`, stale `-wal`/`-shm` sidecars are removed, and the file is atomically renamed over the project database.

### Automated maintenance backups

The background maintenance worker checks `system_settings`:

- `auto_backup_enabled` — `"true"` enables scheduled snapshots (default `"false"`).
- `backup_schedule` — `hourly`, `twice_daily`, `three_times_weekly`, `weekly`, or `daily` (default).
- `backup_retention_limit` — how many snapshots to keep **per database** (default `2`).
- `last_backup_timestamp` — RFC3339 timestamp updated after a successful run.

When a backup is due, it snapshots `system.db` and every project database into `data/backups/` using `rusqlite::backup`, then prunes older snapshots beyond the retention limit. These settings are stored in the `system_settings` table (`INSERT OR REPLACE INTO system_settings (key, value) ...`) — they are not currently exposed as a dedicated form in the admin UI.

## Host-level backups with `deployment/backup.sh`

[`deployment/backup.sh`](../../deployment/backup.sh) produces a consistent, compressed archive of the whole data directory from a running container:

1. Runs inside the container as the data volume owner and checks that `sqlite3` and `tar` exist.
2. Resolves the data directory from `FORTENLOG_DATA_DIR` / `FORTENLOG_DATABASE_URL` (default `/app/data`) and refuses symlinked or unexpected paths.
3. Backs up `system.db` and every `projects/*.db` with `sqlite3 ".backup"`, verifies each snapshot with `PRAGMA integrity_check`, and packs them into a staging directory inside the writable `/app/data` volume (safe with a read-only root filesystem).
4. Streams a `tar.gz` archive to the host, checks gzip and archive contents, writes it as `fortenlog_<YYYYMMDD_HHMMSS>_<rand>.tar.gz` (`chmod 640`) into `${BACKUP_DIR:-/var/backups/fortenlog}`, and prunes archives older than `${BACKUP_RETENTION_DAYS:-14}` days.

Notes:

- The script requires `docker` and access to the container (typically root). Use `FORTENLOG_CONTAINER` (default `fortenlog_app`, with `fortenlog_server` as a fallback) and `BACKUP_DIR` to override defaults.
- SQLite snapshots are consistent per database, not across databases.
- Run it from cron, for example:

```cron
0 2 * * * /opt/fortenlog/deployment/backup.sh >> /var/log/fortenlog_backup.log 2>&1
```

Copy resulting archives off-host (object storage, another server, etc.).

## Manual hot backup

```bash
# System DB and a single project DB inside the running container
docker exec fortenlog_app sh -c '
  sqlite3 /app/data/system.db "VACUUM INTO /app/data/backups/manual_system.db" &&
  sqlite3 /app/data/projects/my-project.db "VACUUM INTO /app/data/backups/manual_my-project.db"
'
docker cp fortenlog_app:/app/data/backups/manual_system.db ./manual_system.db
docker cp fortenlog_app:/app/data/backups/manual_my-project.db ./manual_my-project.db
docker exec fortenlog_app rm -f /app/data/backups/manual_system.db /app/data/backups/manual_my-project.db
```

If `sqlite3` is not present in the image, use the admin API (`POST /api/system/backup` and `POST /api/settings/storage/:id/backup`) instead.

## Disaster recovery

### Restore via API (server running)

1. Ensure the backup files are in `data/backups/` (or restore project files manually as below).
2. Restore `system_<ts>.db` first if the system database is affected, then each `<project_id>_<ts>.db` snapshot through `POST /api/system/backups/:filename/restore`.
3. Verify in the UI that projects, issues and dashboards are present.

### Restore from a host archive (server stopped)

1. Stop FortenLog and its reverse proxy:

   ```bash
   cd /opt/fortenlog/deployment
   docker compose -f docker-compose.prod.yml down
   ```

   If you run without Compose, stop the `forten_log` process/container.

2. Extract the archive into a temporary directory:

   ```bash
   mkdir -p /tmp/fortenlog-restore
   tar -xzf /var/backups/fortenlog/fortenlog_20260101_020000_ab12cd.tar.gz -C /tmp/fortenlog-restore
   ```

   The archive contains `system.db` and `projects/*.db`.

3. Copy the files into the data directory. With Compose, the volume is mounted at `/app/data`; use a short-lived helper container that mounts the same volume:

   ```bash
   docker run --rm \
     -v deployment_fortenlog_data:/data \
     -v /tmp/fortenlog-restore:/restore:ro \
     alpine sh -c '
       rm -f /data/system.db-wal /data/system.db-shm /data/projects/*.db-wal /data/projects/*.db-shm
       cp /restore/system.db /data/system.db
       mkdir -p /data/projects
       cp /restore/projects/*.db /data/projects/
       chown -R 65534:65534 /data
       chmod 600 /data/system.db /data/projects/*.db
     '
   ```

   Adjust the volume name (`docker volume ls`) if your Compose project name differs.

4. Start FortenLog:

   ```bash
   docker compose -f docker-compose.prod.yml up -d
   ```

5. Check health (`GET /api/system/health`), logs (`docker logs fortenlog_app`) and the UI.

### Restore without Docker (bare-metal)

Stop the service, replace `<data_dir>/system.db` and `<data_dir>/projects/*.db` with the extracted files, remove stale `-wal`/`-shm` sidecars next to them, keep ownership for the service user, and start the service again.

## Verification checklist

- `sqlite3 system.db 'PRAGMA integrity_check;'` returns `ok`.
- Same check for each restored project database.
- The admin can log in and recent events/issues are visible.
- AI settings, dashboards and API keys are present (they live in `system.db`/project DBs).
