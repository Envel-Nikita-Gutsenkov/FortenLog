#!/usr/bin/env bash
# FortenLog Interactive Setup Script
set -euo pipefail

SCRIPT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
cd "$SCRIPT_DIR"

# Escape values for Docker Compose .env syntax. Compose decodes \\ -> \, \" -> "
# and \$ -> $ inside double quotes. Backticks are literal in Compose dotenv, so
# prefer single quotes when only backticks are present (also safe if sourced).
env_quote() {
    if [[ "$1" == *'`'* && "$1" != *"'"* ]]; then
        printf "'%s'" "$1"
    else
        printf '"%s"' "$(printf '%s' "$1" | sed 's/[\\"$]/\\&/g')"
    fi
}

env_key_has_value() {
    local file=$1 key=$2 line val
    [ -f "$file" ] || return 1
    line=$(grep -m1 -E "^${key}=" "$file" 2>/dev/null || true)
    [ -n "$line" ] || return 1
    val=${line#*=}
    case "$val" in
        \"*\") val=${val#\"}; val=${val%\"} ;;
        \'*\') val=${val#\'}; val=${val%\'} ;;
    esac
    [ -n "$val" ]
}

env_get_simple() {
    local file=$1 key=$2 line val
    [ -f "$file" ] || return 0
    line=$(grep -m1 -E "^${key}=" "$file" 2>/dev/null || true)
    val=${line#*=}
    case "$val" in
        \"*\")
            val=${val#\"}
            val=${val%\"}
            val=${val//\\\"/\"}
            val=${val//\\\\/\\}
            ;;
        \'*\')
            val=${val#\'}
            val=${val%\'}
            ;;
    esac
    printf '%s' "$val"
}

generate_password() {
    local pass
    if command -v openssl >/dev/null 2>&1; then
        pass=$(openssl rand -base64 24 2>/dev/null | tr -d '\n')
    else
        pass=$(head -c 24 /dev/urandom | base64 | tr -d '\n=')
    fi
    [ "${#pass}" -ge 24 ] || return 1
    printf '%s' "$pass"
}

is_valid_port() {
    case "$1" in
        ''|*[!0-9]*) return 1 ;;
    esac
    [ "$1" -ge 1 ] && [ "$1" -le 65535 ]
}

is_valid_domain() {
    local d=$1
    [ -n "$d" ] && [ "${#d}" -le 253 ] || return 1
    case "$d" in
        *[!A-Za-z0-9.-]*|.*|-*|*..*) return 1 ;;
    esac
    return 0
}

echo "--------------------------------------------------"
echo "   FortenLog Infrastructure Setup Engine v1.0"
echo "--------------------------------------------------"

DEFAULT_PORT=3000
DEFAULT_DOMAIN="localhost"
DEFAULT_ADMIN="admin"
GENERATED_PASS=false
ADMIN_PASS=""

INTERACTIVE=true
if [ ! -t 0 ] || [ -n "${CI:-}" ]; then
    INTERACTIVE=false
fi
prompt() {
    local __var=$1 __text=$2 __default=${3:-} __value=""
    if [ "$INTERACTIVE" = true ]; then
        read -r -p "$__text" __value || __value=""
    fi
    if [ -z "$__value" ]; then
        __value=$__default
    fi
    printf -v "$__var" '%s' "$__value"
}

# Fresh install vs update: existing data, an existing data volume, or an .env
# with an admin account means this is an update. Never regenerate/overwrite
# credentials on an update.
IS_FRESH=true
if [ -f .env ] && { env_key_has_value .env FORTENLOG_ADMIN_PASS || env_key_has_value .env FORTENLOG_ADMIN_USER || env_key_has_value .env ADMIN_PASS || env_key_has_value .env ADMIN_USER; }; then
    IS_FRESH=false
fi
if [ -f data/system.db ] || [ -f data/fortenlog.db ]; then
    IS_FRESH=false
fi
if [ "$IS_FRESH" = true ] && command -v docker >/dev/null 2>&1; then
    # Check the volume mounted by an existing app container, then this Compose
    # project's expected data volume (never match unrelated projects by suffix).
    existing_mount=$(docker inspect -f '{{range .Mounts}}{{if eq .Destination "/app/data"}}{{.Name}}{{end}}{{end}}' fortenlog_server 2>/dev/null || true)
    if [ -n "$existing_mount" ] && docker volume inspect "$existing_mount" >/dev/null 2>&1; then
        IS_FRESH=false
    else
        env_project_name=""
        [ -f .env ] && env_project_name=$(env_get_simple .env COMPOSE_PROJECT_NAME)
        project_name=${COMPOSE_PROJECT_NAME:-${env_project_name:-$(basename "$SCRIPT_DIR")}}
        project_name=$(printf '%s' "$project_name" | tr '[:upper:]' '[:lower:]' | tr -cd 'a-z0-9_-')
        if [ -n "$project_name" ] && docker volume inspect "${project_name}_fortenlog_data" >/dev/null 2>&1; then
            IS_FRESH=false
        fi
    fi
fi

if [ "$IS_FRESH" = true ]; then
    prompt PORT "Enter Deployment Port [$DEFAULT_PORT]: " "$DEFAULT_PORT"
    if ! is_valid_port "$PORT"; then
        echo "Invalid port: $PORT" >&2
        exit 1
    fi

    prompt DOMAIN "Enter Domain/Hostname [$DEFAULT_DOMAIN]: " "$DEFAULT_DOMAIN"
    if ! is_valid_domain "$DOMAIN"; then
        echo "Invalid domain: $DOMAIN" >&2
        exit 1
    fi

    prompt ADMIN "Enter Initial Admin Username [$DEFAULT_ADMIN]: " "$DEFAULT_ADMIN"

    if [ "$INTERACTIVE" = true ]; then
        IFS= read -rs -p "Enter Initial Admin Password (leave blank to generate): " ADMIN_PASS || ADMIN_PASS=""
        printf '\n'
    else
        ADMIN_PASS=${FORTENLOG_ADMIN_PASS:-}
    fi
    if [ -z "$ADMIN_PASS" ]; then
        GENERATED_PASS=true
        ADMIN_PASS=$(generate_password) || { echo "Failed to generate admin password" >&2; exit 1; }
    fi
    case "${ADMIN}${DOMAIN}${ADMIN_PASS}" in
        *$'\n'*|*$'\r'*) echo "Credentials must not contain newlines." >&2; exit 1 ;;
    esac

    # Create .env atomically with mode 600 from the start.
    tmp=$(umask 077; mktemp ./.env.XXXXXXXX) || { echo "Failed to create temporary .env" >&2; exit 1; }
    trap 'rm -f -- "$tmp"' EXIT
    chmod 600 "$tmp"
    cat > "$tmp" <<EOF
PORT=$PORT
DOMAIN=$(env_quote "$DOMAIN")
FORTENLOG_ADMIN_USER=$(env_quote "$ADMIN")
FORTENLOG_ADMIN_PASS=$(env_quote "$ADMIN_PASS")
RUST_LOG=info
EOF
    mv -f -- "$tmp" .env
    chmod 600 .env
    trap - EXIT
    echo "Configuration saved to .env (mode 600)."
    # Manually entered passwords are not needed after the file is written.
    if [ "$GENERATED_PASS" != true ]; then
        unset ADMIN_PASS
    fi
else
    echo "Existing installation detected; preserving .env and data."
    GENERATED_PASS=false
    chmod 600 .env 2>/dev/null || true
    PORT=$(env_get_simple .env PORT); PORT=${PORT:-$DEFAULT_PORT}
    DOMAIN=$(env_get_simple .env DOMAIN); DOMAIN=${DOMAIN:-$DEFAULT_DOMAIN}
    ADMIN=$(env_get_simple .env FORTENLOG_ADMIN_USER); ADMIN=${ADMIN:-$DEFAULT_ADMIN}
fi

echo "--------------------------------------------------"
echo "Deploying via Docker Compose..."
echo "--------------------------------------------------"

if docker compose version >/dev/null 2>&1; then
    COMPOSE_CMD=(docker compose)
elif command -v docker-compose >/dev/null 2>&1; then
    COMPOSE_CMD=(docker-compose)
else
    echo "Docker Compose is not available (install Docker Compose plugin)." >&2
    exit 1
fi

compose_project_name() {
    local pn=""
    [ -f .env ] && pn=$(env_get_simple .env COMPOSE_PROJECT_NAME)
    pn=${COMPOSE_PROJECT_NAME:-${pn:-$(basename "$SCRIPT_DIR")}}
    printf '%s' "$pn" | tr '[:upper:]' '[:lower:]' | tr -cd 'a-z0-9_-'
}

resolve_named_data_volume() {
    local existing pn
    existing=$(docker inspect -f '{{range .Mounts}}{{if eq .Destination "/app/data"}}{{.Name}}{{end}}{{end}}' fortenlog_server 2>/dev/null || true)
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

# Dev compose now uses a named volume so the non-root runtime user owns data.
# Preserve an existing host ./data bind: first non-destructively copy it into
# the named volume if the volume has no database, then migrate ownership of the
# volume to the runtime UID. The one-shot helper runs as root with only CHOWN
# and DAC_OVERRIDE so it can read host files and chown the volume; the long-lived
# app container remains non-root with all capabilities dropped.
migrate_dev_data_volume() {
    local volume host_data=false
    if [ -f data/system.db ] || [ -f data/fortenlog.db ]; then
        host_data=true
    fi
    if ! volume=$(resolve_named_data_volume) && [ "$host_data" != true ]; then
        return 0
    fi
    if [ "$host_data" = true ] && [ -n "${volume:-}" ]; then
        echo "[INFO] Existing host ./data detected; checking named data volume for migration..."
    fi
    local host_mount=()
    local migrate_cmd='chown -R 65534:65534 /app/data'
    if [ "$host_data" = true ]; then
        host_mount=(-v "$SCRIPT_DIR/data:/host-data:ro")
        migrate_cmd='if [ ! -e /app/data/system.db ] && [ ! -e /app/data/fortenlog.db ]; then cp -a /host-data/. /app/data/; else echo "Existing named volume already has data; host ./data was not copied." >&2; fi; chown -R 65534:65534 /app/data'
    fi
    if ! "${COMPOSE_CMD[@]}" run --rm --no-deps --user "0:0" --cap-add CHOWN --cap-add DAC_OVERRIDE --entrypoint sh "${host_mount[@]}" fortenlog -c "$migrate_cmd"; then
        echo "Error: failed to prepare the FortenLog data volume for UID 65534." >&2
        exit 1
    fi
}

echo "--------------------------------------------------"
echo "Building FortenLog image..."
echo "--------------------------------------------------"
if ! "${COMPOSE_CMD[@]}" build fortenlog; then
    echo "Build failed." >&2
    exit 1
fi
migrate_dev_data_volume

if ! "${COMPOSE_CMD[@]}" up -d --no-build; then
    echo "Deployment failed." >&2
    exit 1
fi

echo ""
echo "Deployment Successful!"
echo "--------------------------------------------------"
if [ "$IS_FRESH" = false ]; then
    echo "Access Platform at: http://$DOMAIN:$PORT"
    echo "Admin username: $ADMIN"
    echo "Existing credentials were preserved (not displayed)."
elif [ "$GENERATED_PASS" = true ] && [ -t 1 ] && [ -t 0 ] && [ -z "${CI:-}" ]; then
    echo "A random initial admin password was generated and stored in .env (mode 600)."
    echo "It is shown once below; save it now."
    echo "Access Platform at: http://$DOMAIN:$PORT"
    echo "Admin username: $ADMIN"
    printf 'Generated initial admin password (shown once): %s\n' "$ADMIN_PASS"
else
    echo "Access Platform at: http://$DOMAIN:$PORT"
    echo "Admin username: $ADMIN"
    if [ "$GENERATED_PASS" = true ]; then
        echo "A random admin password was generated and stored in .env (mode 600); not displayed in a non-interactive session."
    else
        echo "Admin password was stored in .env (mode 600); it is not displayed."
    fi
fi
unset ADMIN_PASS
