#!/bin/bash
# Non-destructive production upgrade utility. Existing .env, data volume and
# admin credentials are always preserved. Never prints or regenerates passwords.
set -euo pipefail

GREEN='\033[0;32m'
YELLOW='\033[1;33m'
RED='\033[0;31m'
BLUE='\033[0;34m'
CYAN='\033[0;36m'
NC='\033[0m'

SCRIPT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
REPO_ROOT=$(cd -- "$SCRIPT_DIR/.." && pwd)
cd "$SCRIPT_DIR"

# Safely read a simple (non-secret) value from .env without sourcing/eval.
env_get_simple() {
    local file=$1 key=$2 line val
    [ -f "$file" ] || return 0
    line=$(grep -m1 -E "^${key}=" "$file" 2>/dev/null || true)
    val=${line#*=}
    case "$val" in
        \"*\") val=${val#\"}; val=${val%\"}; val=${val//\\\"/\"}; val=${val//\\\\/\\} ;;
        \'*\') val=${val#\'}; val=${val%\'} ;;
    esac
    printf '%s' "$val"
}

echo -e "${CYAN}===================================================================${NC}"
echo -e "       FORTENLOG PRODUCTION VPS CONTAINER UPGRADE UTILITY"
echo -e "${CYAN}===================================================================${NC}"
echo ""

if docker compose version >/dev/null 2>&1; then
    COMPOSE_BASE=(docker compose)
elif command -v docker-compose >/dev/null 2>&1; then
    COMPOSE_BASE=(docker-compose)
else
    echo -e "${RED}[ERROR] Docker Compose is not available.${NC}" >&2
    exit 1
fi

if [ -f .env ]; then
    COMPOSE_BASE+=(--env-file "$SCRIPT_DIR/.env")
fi
COMPOSE=("${COMPOSE_BASE[@]}" -f "$SCRIPT_DIR/docker-compose.prod.yml")

compose_project_name() {
    local pn=""
    [ -f "$SCRIPT_DIR/.env" ] && pn=$(env_get_simple "$SCRIPT_DIR/.env" COMPOSE_PROJECT_NAME)
    pn=${COMPOSE_PROJECT_NAME:-${pn:-$(basename "$SCRIPT_DIR")}}
    printf '%s' "$pn" | tr '[:upper:]' '[:lower:]' | tr -cd 'a-z0-9_-'
}

resolve_named_data_volume() {
    local existing pn
    existing=$(docker inspect -f '{{range .Mounts}}{{if eq .Destination "/app/data"}}{{.Name}}{{end}}{{end}}' fortenlog_app 2>/dev/null || true)
    if [ -n "$existing" ] && docker volume inspect "$existing" >/dev/null 2>&1; then
        printf '%s' "$existing"
        return 0
    fi
    pn=$(compose_project_name)
    if [ -n "$pn" ] && docker volume inspect "${pn}_fortenlog_data" >/dev/null 2>&1; then
        printf '%s' "${pn}_fortenlog_data"
        return 0
    fi
    return 1
}

# Older images ran as root, leaving the named data volume owned by root. The
# hardened image runs as 65534, so migrate ownership before starting it. This
# one-shot helper uses only CHOWN/DAC_OVERRIDE and never prints credentials.
migrate_data_volume_ownership() {
    local volume
    if ! volume=$(resolve_named_data_volume); then
        return 0
    fi
    echo -e "${BLUE}[INFO] Ensuring data volume $volume is owned by runtime UID 65534...${NC}"
    if ! "${COMPOSE[@]}" run --rm --no-deps --user "0:0" --cap-add CHOWN --cap-add DAC_OVERRIDE --entrypoint sh fortenlog -c 'chown -R 65534:65534 /app/data'; then
        echo -e "${RED}[ERROR] Failed to migrate data volume ownership; data was not modified.${NC}" >&2
        exit 1
    fi
}
# Ensure the optional Nginx admin allowlist mount has a directory/file present.
# Never fail an update if the directory is not writable by the current user.
if [ ! -f "$SCRIPT_DIR/nginx-admin.d/admin-allowlist.conf" ]; then
    if mkdir -p "$SCRIPT_DIR/nginx-admin.d" 2>/dev/null && : > "$SCRIPT_DIR/nginx-admin.d/admin-allowlist.conf" 2>/dev/null; then
        chmod 644 "$SCRIPT_DIR/nginx-admin.d/admin-allowlist.conf" 2>/dev/null || true
    fi
fi

echo -e "${BLUE}[1/4] Pulling latest production code from Git...${NC}"
if [ -d "$REPO_ROOT/.git" ]; then
    git -C "$REPO_ROOT" pull --ff-only
else
    echo -e "${YELLOW}[NOTE] No .git directory found; skipping git pull.${NC}"
fi

DEPLOY_MODE=$(env_get_simple "$SCRIPT_DIR/.env" DEPLOY_MODE)
DEPLOY_MODE=${DEPLOY_MODE:-standalone}
if [ "$DEPLOY_MODE" != "host-nginx" ]; then
    DEPLOY_MODE="standalone"
fi

echo -e "\n${BLUE}[2/4] Redeploying production docker compose environment (data preserved)...${NC}"
if [ ! -f .env ]; then
    echo -e "${YELLOW}[WARNING] .env not found; compose defaults will be used.${NC}"
fi

# Never pass -v here: volumes hold SQLite databases, backups and bootstrap state.
"${COMPOSE[@]}" down --remove-orphans

if ! "${COMPOSE[@]}" build fortenlog; then
    echo -e "${RED}[ERROR] Failed to build FortenLog image.${NC}" >&2
    exit 1
fi
migrate_data_volume_ownership

if [ "$DEPLOY_MODE" = "host-nginx" ]; then
    "${COMPOSE[@]}" up -d --build --pull always fortenlog
else
    "${COMPOSE[@]}" up -d --build --pull always
fi

echo -e "\n${BLUE}[3/4] Reclaiming disk space (cleaning dangling docker assets)...${NC}"
docker image prune -f || true

echo -e "\n${GREEN}[4/4] FortenLog upgraded successfully!${NC}"
echo -e "Existing data and administrator credentials were preserved."
echo -e "Your tracking server is running at maximum efficiency."
echo -e "${CYAN}===================================================================${NC}"
