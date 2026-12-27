#!/bin/bash
# Run as the backup directory owner (typically root), with Docker access.
# Restore system.db and projects/ together with FortenLog stopped.
set -euo pipefail
umask 077

container="${FORTENLOG_CONTAINER:-fortenlog_app}"
dest="${BACKUP_DIR:-/var/backups/fortenlog}"
retention_days="${BACKUP_RETENTION_DAYS:-14}"

if ! command -v docker >/dev/null 2>&1; then
    echo "Error: docker CLI not found; cannot snapshot FortenLog container." >&2
    exit 1
fi

if ! [[ "$retention_days" =~ ^[0-9]+$ ]] || [ "$retention_days" -lt 1 ]; then
    echo "Error: BACKUP_RETENTION_DAYS must be a positive integer." >&2
    exit 1
fi

container_running() {
    local state
    state=$(docker inspect -f '{{.State.Running}}' "$1" 2>/dev/null || true)
    [ "$state" = "true" ]
}

if ! container_running "$container"; then
    # Support the development compose service container name as a fallback.
    if [ -z "${FORTENLOG_CONTAINER:-}" ] && container_running fortenlog_server; then
        container=fortenlog_server
    else
        echo "Error: FortenLog container '$container' is not running or not accessible." >&2
        exit 1
    fi
fi

if ! mkdir -p "$dest" 2>/dev/null; then
    echo "Error: cannot create backup directory '$dest' (check permissions)." >&2
    exit 1
fi

tmp=$(mktemp "$dest/.fortenlog.XXXXXXXX")
trap 'rm -f -- "$tmp"' EXIT
chmod 600 "$tmp"

# SQLite snapshots are consistent per database, not across databases.
# Keep stdout exclusively for the archive; no pseudo-terminal in cron.
# All container-side temporary files stay inside the writable /app/data volume,
# which keeps this compatible with a read_only root filesystem.
if ! docker exec -i "$container" sh -eu > "$tmp" <<'SNAPSHOT'
umask 077
command -v sqlite3 >/dev/null 2>&1 || { echo 'sqlite3 CLI not available inside container' >&2; exit 1; }
command -v tar >/dev/null 2>&1 || { echo 'tar not available inside container' >&2; exit 1; }
data_dir="${FORTENLOG_DATA_DIR:-}"
if [ -z "$data_dir" ] && [ -n "${FORTENLOG_DATABASE_URL:-}" ]; then
    raw="${FORTENLOG_DATABASE_URL#sqlite://}"
    case "$raw" in
        *.db) data_dir="${raw%/*}"; [ -n "$data_dir" ] || data_dir='/' ;;
        *) data_dir="$raw" ;;
    esac
fi
data_dir="${data_dir:-/app/data}"
case "$data_dir" in /*) ;; *) echo "Data directory must be absolute: $data_dir" >&2; exit 1 ;; esac
cd "$data_dir"
[ ! -L projects ] || exit 1
[ ! -e projects ] || [ -d projects ] || exit 1
stage=$(mktemp -d "./.snapshot.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/projects"
found=0
for db in system.db projects/*.db; do
    if [ "$db" = 'projects/*.db' ] && [ ! -e "$db" ]; then continue; fi
    case "$db" in
        system.db|projects/*.db) ;;
        *) echo "Unexpected database path: $db" >&2; exit 1 ;;
    esac
    case "${db##*/}" in
        ''|.*|*[!A-Za-z0-9_.-]*) echo "Unsafe database filename: $db" >&2; exit 1 ;;
    esac
    case "$db" in *..*) echo "Unexpected database path: $db" >&2; exit 1 ;; esac
    if [ ! -s "$db" ] || [ -L "$db" ]; then
        echo "Missing, empty or linked database: $db" >&2
        exit 1
    fi
    found=1
    # Use fixed temporary names so database filenames never enter SQL.
    # Open the live DB read/write so SQLite can use the existing WAL/SHM safely;
    # the snapshot copy itself is integrity-checked read-only below.
    sqlite3 -bail -cmd '.timeout 10000' "$db" ".backup $stage/snapshot.db"
    # Open the private snapshot read/write so SQLite can create WAL/shm
    # sidecars inside the staging dir if the source database uses WAL.
    if [ "$(sqlite3 -bail "$stage/snapshot.db" 'PRAGMA integrity_check;')" != ok ]; then
        echo "Integrity check failed: $db" >&2
        exit 1
    fi
    mv "$stage/snapshot.db" "$stage/$db"
done
[ "$found" = 1 ] || { echo "No databases found to back up" >&2; exit 1; }
tar -czf - -C "$stage" system.db projects
SNAPSHOT
then
    echo "Error: failed to create snapshot from container '$container'." >&2
    exit 1
fi

if ! gzip -t "$tmp" 2>/dev/null; then
    echo "Error: snapshot archive failed gzip integrity check." >&2
    exit 1
fi
if ! tar -tzf "$tmp" system.db projects/ >/dev/null 2>&1; then
    echo "Error: snapshot archive is missing expected database entries." >&2
    exit 1
fi

suffix=${tmp##*.}
if ! [[ "$suffix" =~ ^[A-Za-z0-9]+$ ]]; then
    echo "Error: unexpected temporary filename suffix." >&2
    exit 1
fi

archive="$dest/fortenlog_$(date +%Y%m%d_%H%M%S)_${suffix}.tar.gz"
chmod 640 "$tmp"
mv -- "$tmp" "$archive"
echo "Backup saved: $archive"

# Retention: only prune our own archive naming pattern in the destination root.
find "$dest" -maxdepth 1 -type f -name 'fortenlog_*.tar.gz' -mtime +"$retention_days" -delete
