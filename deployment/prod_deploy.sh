#!/bin/bash
# FortenLog production deployer (host-Nginx integration or standalone Docker).
# Security notes:
#  - Never prints a password except a freshly generated one, once, at the very
#    end of a successful interactive fresh installation.
#  - Writes .env atomically with mode 600 and never passes secrets on argv.
#  - Updates preserve existing .env credentials and Docker volumes (no -v).
set -euo pipefail

# Continue safely if launched from another working directory.
SCRIPT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
cd "$SCRIPT_DIR"

RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
MAGENTA='\033[0;35m'
CYAN='\033[0;36m'
NC='\033[0m'

# Interactive only when stdin is a terminal and CI is not set.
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

prompt_secret() {
    local __var=$1 __text=$2 __value=""
    if [ "$INTERACTIVE" = true ]; then
        IFS= read -rs -p "$__text" __value || __value=""
        printf '\n'
    fi
    printf -v "$__var" '%s' "$__value"
}

# Encode values for Docker Compose .env syntax. Compose decodes \\ -> \, \" -> "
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
        *[!A-Za-z0-9.-]*|.*|*.|-*|*-|*..*) return 1 ;;
    esac
    return 0
}

write_env() {
    local tmp
    tmp=$(umask 077; mktemp ./.env.XXXXXXXX) || {
        echo -e "${RED}[ERROR] Failed to create temporary .env${NC}" >&2
        exit 1
    }
    chmod 600 "$tmp" || { rm -f -- "$tmp"; exit 1; }
    if ! cat > "$tmp" || ! mv -f -- "$tmp" .env; then
        rm -f -- "$tmp"
        echo -e "${RED}[ERROR] Failed to write .env atomically${NC}" >&2
        exit 1
    fi
    chmod 600 .env || exit 1
}

is_port_in_use() {
    local port=$1 out
    if command -v ss >/dev/null 2>&1; then
        out=$(ss -tln 2>/dev/null || true)
        grep -q -E "[:.]${port}[[:space:]]" <<< "$out"
    elif command -v netstat >/dev/null 2>&1; then
        out=$(netstat -tuln 2>/dev/null || true)
        grep -q -E "[:.]${port}[[:space:]]" <<< "$out"
    else
        return 1
    fi
}

find_free_port() {
    local port=$1
    while is_port_in_use "$port"; do
        port=$((port + 1))
    done
    echo "$port"
}

echo -e "${CYAN}===================================================================${NC}"
echo -e "${MAGENTA}       FORTENLOG ENTERPRISE PRODUCTION DEPLOYER & WIZARD     ${NC}"
echo -e "${CYAN}===================================================================${NC}"
echo "This interactive installer will configure your secure production VPS."
echo -e "Fully compatible with ${GREEN}Ubuntu / Debian / CentOS / RedHat / Rocky Linux${NC}."
echo ""

# 1. Detect host OS
if [ -f /etc/os-release ]; then
    # shellcheck disable=SC1091
    . /etc/os-release
    OS_ID=${ID:-unknown}
    OS_NAME=${NAME:-$OS_ID}
else
    OS_ID=$(uname -s)
    OS_NAME=$OS_ID
fi
echo -e "Host System Detected: ${BLUE}${OS_NAME}${NC} (ID: ${OS_ID})"

# 2. Check for Docker and Docker Compose (v2 plugin or legacy)
compose_available() {
    if docker compose version >/dev/null 2>&1; then
        COMPOSE_KIND=v2
        return 0
    fi
    if command -v docker-compose >/dev/null 2>&1; then
        COMPOSE_KIND=v1
        return 0
    fi
    return 1
}

DOCKER_FOUND=true
command -v docker >/dev/null 2>&1 || DOCKER_FOUND=false
COMPOSE_KIND=""
if ! compose_available; then
    if [ "$DOCKER_FOUND" = false ]; then
        echo -e "${YELLOW}[WARNING] Docker was not found on this VPS!${NC}"
    elif [ "$COMPOSE_KIND" = "" ]; then
        echo -e "${YELLOW}[WARNING] Docker Compose was not found on this VPS!${NC}"
    fi
    prompt INSTALL_DOCKER "Would you like this script to install Docker & Compose automatically? (y/n): " "n"
    if [[ "$INSTALL_DOCKER" =~ ^[Yy]$ ]]; then
        if [ "$INTERACTIVE" != true ]; then
            echo -e "${RED}[ERROR] Automated installation requires an interactive session.${NC}" >&2
            exit 1
        fi
        echo -e "${BLUE}[INFO] Installing Docker Engine & Docker Compose plugin...${NC}"
        if [ "$OS_ID" = "ubuntu" ] || [ "$OS_ID" = "debian" ]; then
            sudo apt-get update -y
            sudo apt-get install -y apt-transport-https ca-certificates curl gnupg lsb-release
            sudo mkdir -p /etc/apt/keyrings
            curl -fsSL "https://download.docker.com/linux/$OS_ID/gpg" | sudo gpg --dearmor --yes -o /etc/apt/keyrings/docker.gpg
            echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/docker.gpg] https://download.docker.com/linux/$OS_ID $(lsb_release -cs) stable" | sudo tee /etc/apt/sources.list.d/docker.list > /dev/null
            sudo apt-get update -y
            sudo apt-get install -y docker-ce docker-ce-cli containerd.io docker-compose-plugin
            sudo systemctl enable --now docker
        elif [ "$OS_ID" = "centos" ] || [ "$OS_ID" = "rocky" ] || [ "$OS_ID" = "rhel" ]; then
            sudo dnf install -y yum-utils
            sudo dnf config-manager --add-repo https://download.docker.com/linux/centos/docker-ce.repo
            sudo dnf install -y docker-ce docker-ce-cli containerd.io docker-compose-plugin
            sudo systemctl enable --now docker
        else
            echo -e "${RED}[ERROR] Automated installation is not supported on $OS_NAME.${NC}" >&2
            echo "Please install docker and the docker compose plugin manually, then rerun this script." >&2
            exit 1
        fi
        echo -e "${GREEN}[SUCCESS] Docker and Compose installed successfully!${NC}"
    else
        echo -e "${RED}[ERROR] Installation aborted. Docker and Compose are required to deploy FortenLog.${NC}" >&2
        exit 1
    fi
else
    echo -e "${GREEN}[OK] Docker and Docker Compose are active.${NC}"
fi

compose_available || {
    echo -e "${RED}[ERROR] Docker Compose is not available.${NC}" >&2
    exit 1
}
if [ "$COMPOSE_KIND" = "v2" ]; then
    COMPOSE_BASE=(docker compose)
else
    COMPOSE_BASE=(docker-compose)
fi
COMPOSE=("${COMPOSE_BASE[@]}" --env-file "$SCRIPT_DIR/.env" -f "$SCRIPT_DIR/docker-compose.prod.yml")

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
# hardened runtime runs as UID 65534, so migrate ownership before starting it.
# This one-shot helper needs only CHOWN/DAC_OVERRIDE and never touches credentials.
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

is_safe_ssl_path() {
    local p=$1
    [ -n "$p" ] && [ "${#p}" -le 4096 ] || return 1
    case "$p" in
        /*) ;;
        *) return 1 ;;
    esac
    case "$p" in
        *..*|*[!A-Za-z0-9._/-]*) return 1 ;;
    esac
    return 0
}

# 3. Fresh install vs upgrade detection (before asking for credentials).
# Existing data/DB/volume or an existing .env admin account means NOT fresh.
EXISTING_ADMIN_USER_LINE=""
EXISTING_ADMIN_PASS_LINE=""
EXISTING_ALLOW_CIDR=""
EXISTING_EXTRA_LINES=""
EXISTING_DEPLOY_MODE=""
EXISTING_APP_PORT=""
EXISTING_HTTP_PORT=""
EXISTING_HTTPS_PORT=""
EXISTING_SSL_MODE=""
EXISTING_DOMAIN=""

if [ -f .env ]; then
    while IFS= read -r raw_line || [ -n "$raw_line" ]; do
        case "$raw_line" in ''|\#*) continue ;; esac
        key=${raw_line%%=*}
        [ "$key" = "$raw_line" ] && continue
        case "$key" in
            *[!A-Za-z0-9_]*|'') continue ;;
        esac
        case "$key" in
            ADMIN_USER)
                [ -n "$EXISTING_ADMIN_USER_LINE" ] || EXISTING_ADMIN_USER_LINE=$raw_line
                ;;
            ADMIN_PASS)
                [ -n "$EXISTING_ADMIN_PASS_LINE" ] || EXISTING_ADMIN_PASS_LINE=$raw_line
                ;;
            FORTENLOG_ADMIN_USER)
                # Convert legacy/setup.sh keys to the ADMIN_* keys used by prod compose.
                [ -n "$EXISTING_ADMIN_USER_LINE" ] || EXISTING_ADMIN_USER_LINE="ADMIN_USER=${raw_line#*=}"
                ;;
            FORTENLOG_ADMIN_PASS)
                [ -n "$EXISTING_ADMIN_PASS_LINE" ] || EXISTING_ADMIN_PASS_LINE="ADMIN_PASS=${raw_line#*=}"
                ;;
            ADMIN_ALLOW_CIDR)
                EXISTING_ALLOW_CIDR=$(env_get_simple .env ADMIN_ALLOW_CIDR)
                ;;
            DOMAIN) EXISTING_DOMAIN=$(env_get_simple .env DOMAIN) ;;
            DEPLOY_MODE) EXISTING_DEPLOY_MODE=$(env_get_simple .env DEPLOY_MODE) ;;
            APP_PORT) EXISTING_APP_PORT=$(env_get_simple .env APP_PORT) ;;
            HTTP_PORT) EXISTING_HTTP_PORT=$(env_get_simple .env HTTP_PORT) ;;
            HTTPS_PORT) EXISTING_HTTPS_PORT=$(env_get_simple .env HTTPS_PORT) ;;
            SSL_MODE) EXISTING_SSL_MODE=$(env_get_simple .env SSL_MODE) ;;
            APP_BIND_IP) ;;
            *) EXISTING_EXTRA_LINES+="$raw_line"$'\n' ;;
        esac
    done < .env
fi

EXISTING_ENV_ACCOUNT=false
if [ -f .env ] && { env_key_has_value .env ADMIN_USER || env_key_has_value .env ADMIN_PASS || env_key_has_value .env FORTENLOG_ADMIN_USER || env_key_has_value .env FORTENLOG_ADMIN_PASS; }; then
    EXISTING_ENV_ACCOUNT=true
fi
EXISTING_DB=false
if [ -f data/system.db ] || [ -f data/fortenlog.db ] || [ -f ../data/system.db ] || [ -f ../data/fortenlog.db ]; then
    EXISTING_DB=true
fi
EXISTING_VOLUME=false
if [ "$DOCKER_FOUND" = true ]; then
    # Prefer the volume actually mounted by an existing app container, then the
    # Compose project volume for this directory. Avoid matching an unrelated
    # project's data volume by suffix alone.
    existing_mount=$(docker inspect -f '{{range .Mounts}}{{if eq .Destination "/app/data"}}{{.Name}}{{end}}{{end}}' fortenlog_app 2>/dev/null || true)
    if [ -n "$existing_mount" ] && docker volume inspect "$existing_mount" >/dev/null 2>&1; then
        EXISTING_VOLUME=true
    else
        env_project_name=""
        [ -f .env ] && env_project_name=$(env_get_simple .env COMPOSE_PROJECT_NAME)
        project_name=${COMPOSE_PROJECT_NAME:-${env_project_name:-$(basename "$SCRIPT_DIR")}}
        project_name=$(printf '%s' "$project_name" | tr '[:upper:]' '[:lower:]' | tr -cd 'a-z0-9_-')
        if [ -n "$project_name" ] && docker volume inspect "${project_name}_fortenlog_data" >/dev/null 2>&1; then
            EXISTING_VOLUME=true
        fi
    fi
fi
IS_FRESH=true
if [ "$EXISTING_ENV_ACCOUNT" = true ] || [ "$EXISTING_DB" = true ] || [ "$EXISTING_VOLUME" = true ]; then
    IS_FRESH=false
fi

echo ""
echo -e "${CYAN}--- Configuration parameters ---${NC}"
if [ "$IS_FRESH" = true ]; then
    echo -e "${BLUE}[INFO] Fresh installation detected.${NC}"
else
    echo -e "${BLUE}[INFO] Existing installation detected; admin credentials and data will be preserved.${NC}"
fi

# Domain selection (preserve existing domain as default).
DEFAULT_DOMAIN=${EXISTING_DOMAIN:-${DOMAIN:-localhost}}
prompt DOMAIN "Enter your target subdomain (e.g. log.mycompany.com) [$DEFAULT_DOMAIN]: " "$DEFAULT_DOMAIN"
if ! is_valid_domain "$DOMAIN"; then
    echo -e "${RED}[ERROR] Invalid domain name: $DOMAIN${NC}" >&2
    exit 1
fi

# Admin configuration: prompt/regenerate ONLY on a fresh installation.
ADMIN_ALLOW_CIDRS=()
GENERATED_PASS=false
ADMIN_USER_LINE=""
ADMIN_PASS_LINE=""
if [ "$IS_FRESH" = true ]; then
    prompt ADMIN_USER "Enter production admin username (default: admin): " "${FORTENLOG_ADMIN_USER:-admin}"
    if [ -z "$ADMIN_USER" ]; then
        echo -e "${RED}[ERROR] Admin username cannot be empty.${NC}" >&2
        exit 1
    fi
    if [ "$INTERACTIVE" = true ]; then
        prompt_secret ADMIN_PASS "Enter production admin password (Enter to generate): "
    else
        ADMIN_PASS=${FORTENLOG_ADMIN_PASS:-}
    fi
    if [ -z "$ADMIN_PASS" ]; then
        GENERATED_PASS=true
        ADMIN_PASS=$(generate_password) || {
            echo -e "${RED}[ERROR] Failed to generate admin password${NC}" >&2
            exit 1
        }
    fi
    case "${ADMIN_USER}${ADMIN_PASS}" in
        *$'\n'*|*$'\r'*) echo -e "${RED}[ERROR] Admin credentials must not contain newlines.${NC}" >&2; exit 1 ;;
    esac
    ADMIN_USER_LINE="ADMIN_USER=$(env_quote "$ADMIN_USER")"
    ADMIN_PASS_LINE="ADMIN_PASS=$(env_quote "$ADMIN_PASS")"
    if [ "$GENERATED_PASS" != true ]; then
        unset ADMIN_PASS
    fi
else
    GENERATED_PASS=false
    ADMIN_PASS=""
    ADMIN_USER=$(env_get_simple .env ADMIN_USER 2>/dev/null || true)
    if [ -z "$ADMIN_USER" ]; then
        ADMIN_USER=$(env_get_simple .env FORTENLOG_ADMIN_USER 2>/dev/null || true)
    fi
    [ -n "$ADMIN_USER" ] || ADMIN_USER="admin"
    if [ -n "$EXISTING_ADMIN_USER_LINE" ]; then
        ADMIN_USER_LINE=$EXISTING_ADMIN_USER_LINE
    else
        ADMIN_USER_LINE="ADMIN_USER=$(env_quote "$ADMIN_USER")"
    fi
    if [ -n "$EXISTING_ADMIN_PASS_LINE" ]; then
        ADMIN_PASS_LINE=$EXISTING_ADMIN_PASS_LINE
    else
        ADMIN_PASS_LINE='ADMIN_PASS=""'
    fi
fi

# Optional admin /api/system/* allowlist (comma-separated IPs/CIDRs).
# Environment variable ADMIN_ALLOW_CIDR overrides the existing value; empty or
# "*" disables the allowlist. This never affects public ingestion endpoints.
if [ "${ADMIN_ALLOW_CIDR+x}" = x ]; then
    EFFECTIVE_ADMIN_ALLOW_CIDR=$ADMIN_ALLOW_CIDR
else
    EFFECTIVE_ADMIN_ALLOW_CIDR=${EXISTING_ALLOW_CIDR:-}
fi
if [ "$EFFECTIVE_ADMIN_ALLOW_CIDR" = "*" ]; then
    EFFECTIVE_ADMIN_ALLOW_CIDR=""
fi
if [ -n "$EFFECTIVE_ADMIN_ALLOW_CIDR" ]; then
    IFS=',' read -r -a _raw_allow_cidrs <<< "$EFFECTIVE_ADMIN_ALLOW_CIDR"
    for entry in "${_raw_allow_cidrs[@]}"; do
        entry=$(printf '%s' "$entry" | tr -d '[:space:]')
        [ -z "$entry" ] && continue
        if ! printf '%s' "$entry" | grep -Eq '^([0-9]{1,3}\.){3}[0-9]{1,3}(/[0-9]{1,2})?$|^[0-9A-Fa-f:]+(/[0-9]{1,3})?$'; then
            echo -e "${RED}[ERROR] Invalid ADMIN_ALLOW_CIDR entry: $entry${NC}" >&2
            exit 1
        fi
        ADMIN_ALLOW_CIDRS+=("$entry")
    done
fi
ADMIN_ALLOW_LINE="ADMIN_ALLOW_CIDR=$(env_quote "$EFFECTIVE_ADMIN_ALLOW_CIDR")"
ADMIN_ALLOW_BLOCK=""
if [ "${#ADMIN_ALLOW_CIDRS[@]}" -gt 0 ]; then
    for cidr in "${ADMIN_ALLOW_CIDRS[@]}"; do
        ADMIN_ALLOW_BLOCK+="        allow ${cidr};"$'\n'
    done
    ADMIN_ALLOW_BLOCK+="        deny all;"$'\n'
fi

write_admin_allowlist() {
    mkdir -p nginx-admin.d || return 1
    chmod 755 nginx-admin.d 2>/dev/null || true
    local tmp
    tmp=$(umask 077; mktemp nginx-admin.d/.allowlist.XXXXXXXX) || return 1
    if [ "${#ADMIN_ALLOW_CIDRS[@]}" -gt 0 ]; then
        for cidr in "${ADMIN_ALLOW_CIDRS[@]}"; do
            printf 'allow %s;\n' "$cidr" >> "$tmp"
        done
        printf 'deny all;\n' >> "$tmp"
    fi
    chmod 644 "$tmp" || { rm -f -- "$tmp"; return 1; }
    mv -f -- "$tmp" nginx-admin.d/admin-allowlist.conf
}

# 4. Detect port conflicts / host Nginx and choose deployment mode.
PORT_80_IN_USE=false
PORT_443_IN_USE=false
HOST_NGINX_RUNNING=false
is_port_in_use 80 && PORT_80_IN_USE=true
is_port_in_use 443 && PORT_443_IN_USE=true
if systemctl is-active --quiet nginx >/dev/null 2>&1 || [ "$PORT_80_IN_USE" = true ]; then
    HOST_NGINX_RUNNING=true
fi

DEPLOY_MODE="standalone"
HTTP_PORT=80
HTTPS_PORT=443
APP_PORT=3000
APP_BIND_IP="127.0.0.1"
SSL_MODE=1
CONFIGURE_SSL="y"
HOST_SSL_CERT=""
HOST_SSL_KEY=""
DISPLAY_URL=""

if [ "$HOST_NGINX_RUNNING" = true ]; then
    echo -e "\n${YELLOW}[WARNING] A web server appears to be running on the host (ports 80/443 in use).${NC}"
    echo "To avoid port conflicts and keep existing sites running, you should integrate with the host's Nginx."
    echo ""
    echo "Choose deployment mode:"
    echo "  1) Host Nginx Integration (Recommended - runs app in Docker, routes traffic via host Nginx)"
    echo "  2) Standalone Docker (Runs Nginx/Certbot inside Docker on custom ports, e.g. 25080/25443)"
    DEFAULT_MODE_CHOICE="1"
    if [ "$EXISTING_DEPLOY_MODE" = "standalone" ]; then
        DEFAULT_MODE_CHOICE="2"
    fi
    prompt MODE_CHOICE "Select choice (1-2, default $DEFAULT_MODE_CHOICE): " "$DEFAULT_MODE_CHOICE"
    if [ "$MODE_CHOICE" = "2" ]; then
        DEPLOY_MODE="standalone"
    else
        DEPLOY_MODE="host-nginx"
    fi
elif [ "$EXISTING_DEPLOY_MODE" = "host-nginx" ]; then
    DEPLOY_MODE="host-nginx"
elif [ "$EXISTING_DEPLOY_MODE" = "standalone" ]; then
    DEPLOY_MODE="standalone"
fi

if [ "$DEPLOY_MODE" = "host-nginx" ]; then
    echo -e "\n${BLUE}[INFO] Host Nginx Integration Mode Selected.${NC}"

    SUGGESTED_APP_PORT=""
    if [ -n "$EXISTING_APP_PORT" ] && is_valid_port "$EXISTING_APP_PORT"; then
        SUGGESTED_APP_PORT=$EXISTING_APP_PORT
        echo -e "${BLUE}[INFO] Reusing existing port from .env: ${GREEN}$SUGGESTED_APP_PORT${NC}"
    else
        SUGGESTED_APP_PORT=$(find_free_port 3000)
        if [ "$SUGGESTED_APP_PORT" != "3000" ]; then
            echo -e "${YELLOW}[NOTE] Default port 3000 is already in use by another process.${NC}"
        fi
    fi

    prompt APP_PORT "Enter local port to bind the app to (default $SUGGESTED_APP_PORT): " "$SUGGESTED_APP_PORT"
    if ! is_valid_port "$APP_PORT"; then
        echo -e "${RED}[ERROR] Invalid application port: $APP_PORT${NC}" >&2
        exit 1
    fi
    HTTP_PORT=25080
    HTTPS_PORT=25443
    SSL_MODE=0

    {
        printf 'DOMAIN=%s\n' "$DOMAIN"
        printf '%s\n' "$ADMIN_USER_LINE"
        printf '%s\n' "$ADMIN_PASS_LINE"
        printf '%s\n' "$ADMIN_ALLOW_LINE"
        printf 'DEPLOY_MODE=%s\n' "$DEPLOY_MODE"
        printf 'APP_BIND_IP=%s\n' "$APP_BIND_IP"
        printf 'APP_PORT=%s\n' "$APP_PORT"
        printf 'HTTP_PORT=%s\n' "$HTTP_PORT"
        printf 'HTTPS_PORT=%s\n' "$HTTPS_PORT"
        printf 'SSL_MODE=%s\n' "$SSL_MODE"
        if [ -n "$EXISTING_EXTRA_LINES" ]; then
            printf '%s' "$EXISTING_EXTRA_LINES"
        fi
    } | write_env
    echo -e "${GREEN}[OK] Written local credential secrets to .env (mode 600)${NC}"

    # Generate host Nginx configuration.
    echo -e "${BLUE}[INFO] Generating host Nginx configuration...${NC}"

    HOST_LOG_FORMAT="fortenlog_$(printf '%s' "$DOMAIN" | tr -c 'A-Za-z0-9' '_')"
    prompt CONFIGURE_SSL "Do you want to configure SSL (HTTPS, port 443) for host Nginx? (y/n, default y): " "y"
    if [[ "$CONFIGURE_SSL" =~ ^[Yy]$ ]]; then
        HOST_SSL_CERT_DEFAULT="/etc/letsencrypt/live/$DOMAIN/fullchain.pem"
        HOST_SSL_KEY_DEFAULT="/etc/letsencrypt/live/$DOMAIN/privkey.pem"
        prompt HOST_SSL_CERT "Enter path to SSL certificate (default: $HOST_SSL_CERT_DEFAULT): " "$HOST_SSL_CERT_DEFAULT"
        prompt HOST_SSL_KEY "Enter path to SSL certificate key (default: $HOST_SSL_KEY_DEFAULT): " "$HOST_SSL_KEY_DEFAULT"
        if ! is_safe_ssl_path "$HOST_SSL_CERT" || ! is_safe_ssl_path "$HOST_SSL_KEY"; then
            echo -e "${RED}[ERROR] Invalid SSL certificate/key path.${NC}" >&2
            exit 1
        fi

        cat <<EOF > fortenlog.host.nginx.conf
# FortenLog Host Nginx Configuration (HTTPS)
# Generated by deployment/prod_deploy.sh. Put this in your host Nginx http
# context (e.g. /etc/nginx/sites-available/ or /etc/nginx/conf.d/).
# Security headers (CSP, HSTS, X-Frame-Options, etc.) are emitted by the app;
# HSTS is only sent by the app over HTTPS. Do not add a weaker CSP here.
server_tokens off;

# Restore the real client IP behind Cloudflare (otherwise the proxied client
# address is an edge IP that changes between requests and breaks IP-bound
# sessions).
set_real_ip_from 103.21.244.0/22;
set_real_ip_from 103.22.200.0/22;
set_real_ip_from 103.31.4.0/22;
set_real_ip_from 104.16.0.0/13;
set_real_ip_from 104.24.0.0/14;
set_real_ip_from 108.162.192.0/18;
set_real_ip_from 131.0.72.0/22;
set_real_ip_from 141.101.64.0/18;
set_real_ip_from 162.158.0.0/15;
set_real_ip_from 172.64.0.0/13;
set_real_ip_from 173.245.48.0/20;
set_real_ip_from 188.114.96.0/20;
set_real_ip_from 190.93.240.0/20;
set_real_ip_from 197.234.240.0/22;
set_real_ip_from 198.41.128.0/17;
set_real_ip_from 2400:cb00::/32;
set_real_ip_from 2606:4700::/32;
set_real_ip_from 2803:f800::/32;
set_real_ip_from 2a06:98c0::/29;
set_real_ip_from 2c0f:f248::/32;
real_ip_header CF-Connecting-IP;

limit_req_zone \$binary_remote_addr zone=fortenlog_ingest:10m rate=120r/s;
limit_req_zone \$binary_remote_addr zone=fortenlog_admin_login:10m rate=10r/m;
limit_req_zone \$binary_remote_addr zone=fortenlog_admin_api:10m rate=30r/s;
limit_req_zone \$binary_remote_addr zone=fortenlog_api_v1:10m rate=60r/s;
log_format $HOST_LOG_FORMAT '\$remote_addr - \$remote_user [\$time_local] "\$request_method \$uri \$server_protocol" '
                           '\$status \$body_bytes_sent rt=\$request_time "\$http_user_agent"';

server {
    listen 80;
    server_name $DOMAIN;

    location ^~ /.well-known/acme-challenge/ {
        root /var/www/certbot;
    }

    location / {
        return 301 https://\$host\$request_uri;
    }
}

server {
    # Old-style listen flag keeps compatibility with older host Nginx builds.
    listen 443 ssl http2;
    server_name $DOMAIN;
    server_tokens off;

    ssl_certificate $HOST_SSL_CERT;
    ssl_certificate_key $HOST_SSL_KEY;
    ssl_protocols TLSv1.2 TLSv1.3;
    ssl_prefer_server_ciphers off;
    ssl_ciphers 'ECDHE-ECDSA-AES128-GCM-SHA256:ECDHE-RSA-AES128-GCM-SHA256:ECDHE-ECDSA-AES256-GCM-SHA384:ECDHE-RSA-AES256-GCM-SHA384:ECDHE-ECDSA-CHACHA20-POLY1305:ECDHE-RSA-CHACHA20-POLY1305';
    ssl_session_cache shared:fortenlog_ssl:10m;
    ssl_session_timeout 1d;
    ssl_session_tickets off;

    limit_req_status 429;
    client_max_body_size 50M;
    access_log /var/log/nginx/$HOST_LOG_FORMAT.access.log $HOST_LOG_FORMAT;

    proxy_http_version 1.1;
    proxy_set_header Host \$http_host;
    proxy_set_header X-Real-IP \$remote_addr;
    proxy_set_header X-Forwarded-For \$remote_addr;
    proxy_set_header X-Forwarded-Proto \$scheme;
    proxy_set_header X-Forwarded-Host \$host;
    proxy_set_header X-Forwarded-Port \$server_port;
    proxy_connect_timeout 5s;
    proxy_send_timeout 60s;
    proxy_read_timeout 60s;

    # Deny sensitive files/directories.
    location ~ /\\.(?!well-known/) { return 404; }
    location ~* \\.(db|db-wal|db-shm|sqlite|sqlite3|bak|backup|tar|tgz|gz|zip)\$ { return 404; }
    location ~* ^/(backups?|data|\\.git|\\.agent)(/|\$) { return 404; }

    location = /api/system/health {
        client_max_body_size 1k;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    location ~ ^/api/system/(login|webauthn/login/(start|finish))/?\$ {
${ADMIN_ALLOW_BLOCK}        limit_req zone=fortenlog_admin_login burst=5 nodelay;
        client_max_body_size 8k;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    location /api/system/ {
${ADMIN_ALLOW_BLOCK}        limit_req zone=fortenlog_admin_api burst=60 nodelay;
        client_max_body_size 10M;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    location ~ ^/api/(?!system/)[^/]+/(envelope|store|batch)/?\$ {
        limit_req zone=fortenlog_ingest burst=200 nodelay;
        client_max_body_size 10M;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    location ~ ^/(capture|batch)/?\$ {
        limit_req zone=fortenlog_ingest burst=200 nodelay;
        client_max_body_size 10M;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    location ^~ /v1/ {
        limit_req zone=fortenlog_api_v1 burst=120 nodelay;
        client_max_body_size 10M;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    # AI assistant: provider calls and multi-round tool loops can run for
    # minutes, well beyond the 60s default read timeout.
    location ^~ /api/ai/ {
        limit_req zone=fortenlog_admin_api burst=60 nodelay;
        client_max_body_size 10M;
        proxy_read_timeout 600s;
        proxy_send_timeout 600s;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    location /api/ {
        limit_req zone=fortenlog_admin_api burst=60 nodelay;
        client_max_body_size 10M;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    location / {
        proxy_pass http://127.0.0.1:$APP_PORT;
    }
}
EOF
        DISPLAY_URL="https://$DOMAIN"
    else
        cat <<EOF > fortenlog.host.nginx.conf
# FortenLog Host Nginx Configuration (HTTP only)
# Generated by deployment/prod_deploy.sh.
server_tokens off;

# Restore the real client IP behind Cloudflare (otherwise the proxied client
# address is an edge IP that changes between requests and breaks IP-bound
# sessions).
set_real_ip_from 103.21.244.0/22;
set_real_ip_from 103.22.200.0/22;
set_real_ip_from 103.31.4.0/22;
set_real_ip_from 104.16.0.0/13;
set_real_ip_from 104.24.0.0/14;
set_real_ip_from 108.162.192.0/18;
set_real_ip_from 131.0.72.0/22;
set_real_ip_from 141.101.64.0/18;
set_real_ip_from 162.158.0.0/15;
set_real_ip_from 172.64.0.0/13;
set_real_ip_from 173.245.48.0/20;
set_real_ip_from 188.114.96.0/20;
set_real_ip_from 190.93.240.0/20;
set_real_ip_from 197.234.240.0/22;
set_real_ip_from 198.41.128.0/17;
set_real_ip_from 2400:cb00::/32;
set_real_ip_from 2606:4700::/32;
set_real_ip_from 2803:f800::/32;
set_real_ip_from 2a06:98c0::/29;
set_real_ip_from 2c0f:f248::/32;
real_ip_header CF-Connecting-IP;

limit_req_zone \$binary_remote_addr zone=fortenlog_ingest:10m rate=120r/s;
limit_req_zone \$binary_remote_addr zone=fortenlog_admin_login:10m rate=10r/m;
limit_req_zone \$binary_remote_addr zone=fortenlog_admin_api:10m rate=30r/s;
limit_req_zone \$binary_remote_addr zone=fortenlog_api_v1:10m rate=60r/s;
log_format $HOST_LOG_FORMAT '\$remote_addr - \$remote_user [\$time_local] "\$request_method \$uri \$server_protocol" '
                           '\$status \$body_bytes_sent rt=\$request_time "\$http_user_agent"';

server {
    listen 80;
    server_name $DOMAIN;
    server_tokens off;

    location ^~ /.well-known/acme-challenge/ {
        root /var/www/certbot;
    }

    limit_req_status 429;
    client_max_body_size 50M;
    access_log /var/log/nginx/$HOST_LOG_FORMAT.access.log $HOST_LOG_FORMAT;

    proxy_http_version 1.1;
    proxy_set_header Host \$http_host;
    proxy_set_header X-Real-IP \$remote_addr;
    proxy_set_header X-Forwarded-For \$remote_addr;
    proxy_set_header X-Forwarded-Proto \$scheme;
    proxy_set_header X-Forwarded-Host \$host;
    proxy_set_header X-Forwarded-Port \$server_port;
    proxy_connect_timeout 5s;
    proxy_send_timeout 60s;
    proxy_read_timeout 60s;

    location ~ /\\.(?!well-known/) { return 404; }
    location ~* \\.(db|db-wal|db-shm|sqlite|sqlite3|bak|backup|tar|tgz|gz|zip)\$ { return 404; }
    location ~* ^/(backups?|data|\\.git|\\.agent)(/|\$) { return 404; }

    location = /api/system/health {
        client_max_body_size 1k;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    location ~ ^/api/system/(login|webauthn/login/(start|finish))/?\$ {
${ADMIN_ALLOW_BLOCK}        limit_req zone=fortenlog_admin_login burst=5 nodelay;
        client_max_body_size 8k;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    location /api/system/ {
${ADMIN_ALLOW_BLOCK}        limit_req zone=fortenlog_admin_api burst=60 nodelay;
        client_max_body_size 10M;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    location ~ ^/api/(?!system/)[^/]+/(envelope|store|batch)/?\$ {
        limit_req zone=fortenlog_ingest burst=200 nodelay;
        client_max_body_size 10M;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    location ~ ^/(capture|batch)/?\$ {
        limit_req zone=fortenlog_ingest burst=200 nodelay;
        client_max_body_size 10M;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    location ^~ /v1/ {
        limit_req zone=fortenlog_api_v1 burst=120 nodelay;
        client_max_body_size 10M;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    # AI assistant: provider calls and multi-round tool loops can run for
    # minutes, well beyond the 60s default read timeout.
    location ^~ /api/ai/ {
        limit_req zone=fortenlog_admin_api burst=60 nodelay;
        client_max_body_size 10M;
        proxy_read_timeout 600s;
        proxy_send_timeout 600s;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    location /api/ {
        limit_req zone=fortenlog_admin_api burst=60 nodelay;
        client_max_body_size 10M;
        proxy_pass http://127.0.0.1:$APP_PORT;
    }

    location / {
        proxy_pass http://127.0.0.1:$APP_PORT;
    }
}
EOF
        DISPLAY_URL="http://$DOMAIN"
    fi
    echo -e "${GREEN}[OK] Created configuration at: $SCRIPT_DIR/fortenlog.host.nginx.conf${NC}"

    # Offer to install host Nginx configuration (interactive only; never modify
    # the host config automatically in non-interactive runs).
    INSTALL_NGINX="n"
    if [ -d /etc/nginx/sites-available ]; then
        prompt INSTALL_NGINX "Would you like to install the host Nginx config automatically? (Requires sudo) (y/n): " "n"
        if [[ "$INSTALL_NGINX" =~ ^[Yy]$ ]]; then
            echo -e "${BLUE}[INFO] Copying Nginx configuration and reloading...${NC}"
            sudo cp fortenlog.host.nginx.conf "/etc/nginx/sites-available/$DOMAIN"
            sudo mkdir -p /etc/nginx/sites-enabled
            sudo ln -sf "/etc/nginx/sites-available/$DOMAIN" "/etc/nginx/sites-enabled/$DOMAIN"
            if sudo nginx -t; then
                sudo systemctl reload nginx
                echo -e "${GREEN}[SUCCESS] Host Nginx configuration installed and reloaded!${NC}"
                if [[ "$CONFIGURE_SSL" =~ ^[Yy]$ ]] && command -v certbot >/dev/null 2>&1; then
                    RUN_CERTBOT="n"
                    prompt RUN_CERTBOT "Certbot detected. Would you like to run it now to get SSL certificates? (y/n): " "n"
                    if [[ "$RUN_CERTBOT" =~ ^[Yy]$ ]]; then
                        sudo certbot --nginx -d "$DOMAIN"
                    fi
                fi
            else
                echo -e "${RED}[ERROR] Nginx test failed; config not reloaded. Check /etc/nginx/sites-available/$DOMAIN${NC}" >&2
                exit 1
            fi
        fi
    elif [ -d /etc/nginx/conf.d ]; then
        prompt INSTALL_NGINX "Would you like to install the host Nginx config automatically into /etc/nginx/conf.d? (Requires sudo) (y/n): " "n"
        if [[ "$INSTALL_NGINX" =~ ^[Yy]$ ]]; then
            echo -e "${BLUE}[INFO] Copying Nginx configuration and reloading...${NC}"
            sudo cp fortenlog.host.nginx.conf "/etc/nginx/conf.d/$DOMAIN.conf"
            if sudo nginx -t; then
                sudo systemctl reload nginx
                echo -e "${GREEN}[SUCCESS] Host Nginx configuration installed and reloaded!${NC}"
            else
                echo -e "${RED}[ERROR] Nginx test failed; config not reloaded. Check /etc/nginx/conf.d/$DOMAIN.conf${NC}" >&2
                exit 1
            fi
        fi
    else
        echo -e "${YELLOW}[NOTE] Nginx config directories not found. Install fortenlog.host.nginx.conf manually.${NC}"
    fi

else
    # Standalone mode (Nginx + Certbot in Docker).
    echo ""
    echo "Select SSL Mode:"
    echo "  1) Let's Encrypt (Automated, free production certificates. Requires port 80/443 open to internet)"
    echo "  2) Self-Signed (Generate immediate local certificates for sandboxed/local test environments)"
    echo "  3) HTTP Only (Disabled SSL, running behind a pre-existing upstream load balancer/proxy)"
    prompt SSL_MODE "Select choice (1-3, default 1): " "${EXISTING_SSL_MODE:-1}"
    case "$SSL_MODE" in
        1|2|3) ;;
        *)
            echo -e "${RED}[ERROR] Invalid SSL mode: $SSL_MODE${NC}" >&2
            exit 1
            ;;
    esac

    if [ "$PORT_80_IN_USE" = true ] || [ "$PORT_443_IN_USE" = true ]; then
        echo -e "\n${YELLOW}[WARNING] Port 80 or 443 is already in use on this server!${NC}"
        prompt HTTP_PORT "Enter custom host HTTP port to bind (default 25080): " "${EXISTING_HTTP_PORT:-25080}"
        prompt HTTPS_PORT "Enter custom host HTTPS port to bind (default 25443): " "${EXISTING_HTTPS_PORT:-25443}"
    else
        echo ""
        prompt HTTP_PORT "Enter host HTTP port to bind (default 80): " "${EXISTING_HTTP_PORT:-80}"
        prompt HTTPS_PORT "Enter host HTTPS port to bind (default 443): " "${EXISTING_HTTPS_PORT:-443}"
    fi
    if ! is_valid_port "$HTTP_PORT" || ! is_valid_port "$HTTPS_PORT"; then
        echo -e "${RED}[ERROR] Invalid HTTP/HTTPS port.${NC}" >&2
        exit 1
    fi
    APP_PORT=3000
    APP_BIND_IP="127.0.0.1"

    {
        printf 'DOMAIN=%s\n' "$DOMAIN"
        printf '%s\n' "$ADMIN_USER_LINE"
        printf '%s\n' "$ADMIN_PASS_LINE"
        printf '%s\n' "$ADMIN_ALLOW_LINE"
        printf 'DEPLOY_MODE=%s\n' "$DEPLOY_MODE"
        printf 'APP_BIND_IP=%s\n' "$APP_BIND_IP"
        printf 'APP_PORT=%s\n' "$APP_PORT"
        printf 'HTTP_PORT=%s\n' "$HTTP_PORT"
        printf 'HTTPS_PORT=%s\n' "$HTTPS_PORT"
        printf 'SSL_MODE=%s\n' "$SSL_MODE"
        if [ -n "$EXISTING_EXTRA_LINES" ]; then
            printf '%s' "$EXISTING_EXTRA_LINES"
        fi
    } | write_env
    echo -e "${GREEN}[OK] Written local credential secrets to .env (mode 600)${NC}"

    # Resolve Nginx template config.
    echo -e "${BLUE}[INFO] Resolving Nginx proxy templates...${NC}"
    cp nginx.conf.template nginx.conf
    sed -i "s|\${DOMAIN}|$DOMAIN|g" nginx.conf

    if [ "$SSL_MODE" = "1" ] || [ "$SSL_MODE" = "2" ]; then
        # Ensure the host certificate directory exists; compose shares it via
        # the certbot_certs volume seeded from this host path below.
        sudo mkdir -p "/etc/letsencrypt/live/$DOMAIN"
    fi

    if [ "$SSL_MODE" = "1" ]; then
        CERT_FILE="/etc/letsencrypt/live/$DOMAIN/fullchain.pem"
        KEY_FILE="/etc/letsencrypt/live/$DOMAIN/privkey.pem"
        if sudo test -s "$CERT_FILE" && sudo test -s "$KEY_FILE"; then
            echo -e "${GREEN}[OK] Reusing existing Let's Encrypt certificate for $DOMAIN.${NC}"
        else
            echo -e "${BLUE}[INFO] Fetching Let's Encrypt SSL certificates...${NC}"
            prompt SSL_EMAIL "Enter alert email for Let's Encrypt (required): " ""
            if [ -z "$SSL_EMAIL" ]; then
                echo -e "${RED}[ERROR] Email is required for Let's Encrypt validation.${NC}" >&2
                exit 1
            fi

            mkdir -p certbot_webroot
            ACME_CONTAINER="fortenlog-acme-$$"
            cleanup_acme() {
                docker rm -f "$ACME_CONTAINER" >/dev/null 2>&1 || true
                rm -rf -- "$SCRIPT_DIR/certbot_webroot"
            }
            trap cleanup_acme EXIT

            echo "Starting temporary Nginx webserver to perform ACME challenge..."
            if ! docker run -d --rm --name "$ACME_CONTAINER" -p 80:80 \
                --security-opt no-new-privileges:true \
                -v "$SCRIPT_DIR/certbot_webroot:/usr/share/nginx/html:ro" nginx:alpine >/dev/null; then
                echo -e "${RED}[ERROR] Could not start temporary ACME webserver on port 80.${NC}" >&2
            else
                docker run --rm --name "fortenlog-certbot-$$" \
                    --security-opt no-new-privileges:true \
                    -v /etc/letsencrypt:/etc/letsencrypt \
                    -v "$SCRIPT_DIR/certbot_webroot:/var/www/certbot" \
                    certbot/certbot certonly --webroot -w /var/www/certbot \
                    -d "$DOMAIN" --email "$SSL_EMAIL" --agree-tos --no-eff-email --non-interactive || true
            fi
            cleanup_acme
            trap - EXIT

            if ! sudo test -s "$CERT_FILE" || ! sudo test -s "$KEY_FILE"; then
                echo -e "${RED}[ERROR] Let's Encrypt verification failed!${NC}" >&2
                echo "Ensure your domain DNS points to this server's public IP and ports 80/443 are open." >&2
                FALLBACK="n"
                prompt FALLBACK "Would you like to fallback to a Self-Signed certificate for testing? (y/n): " "n"
                if [[ "$FALLBACK" =~ ^[Yy]$ ]]; then
                    SSL_MODE="2"
                    sed -i "s|^SSL_MODE=.*|SSL_MODE=2|" .env
                    chmod 600 .env
                else
                    exit 1
                fi
            else
                echo -e "${GREEN}[SUCCESS] Let's Encrypt SSL active!${NC}"
            fi
        fi
    fi

    if [ "$SSL_MODE" = "2" ]; then
        echo -e "${BLUE}[INFO] Issuing secure Self-Signed TLS certificates (Local OpenSSL)...${NC}"
        sudo openssl req -x509 -nodes -days 365 -newkey rsa:2048 \
            -keyout "/etc/letsencrypt/live/$DOMAIN/privkey.pem" \
            -out "/etc/letsencrypt/live/$DOMAIN/fullchain.pem" \
            -subj "/CN=$DOMAIN/O=FortenLog/C=US"
        echo -e "${GREEN}[SUCCESS] Self-Signed SSL keys written!${NC}"
    fi

    if [ "$SSL_MODE" = "3" ]; then
        echo -e "${YELLOW}[INFO] HTTP Only Mode Selected. Writing Nginx proxy configuration...${NC}"
        cat <<EOF > nginx.conf
user nginx;
worker_processes auto;
error_log /var/log/nginx/error.log warn;
pid /var/run/nginx.pid;
events { worker_connections 1024; }
http {
    include /etc/nginx/mime.types;
    default_type application/octet-stream;
    server_tokens off;

    # Restore the real client IP behind Cloudflare (otherwise the proxied client
    # address is an edge IP that changes between requests and breaks IP-bound
    # sessions).
    set_real_ip_from 103.21.244.0/22;
    set_real_ip_from 103.22.200.0/22;
    set_real_ip_from 103.31.4.0/22;
    set_real_ip_from 104.16.0.0/13;
    set_real_ip_from 104.24.0.0/14;
    set_real_ip_from 108.162.192.0/18;
    set_real_ip_from 131.0.72.0/22;
    set_real_ip_from 141.101.64.0/18;
    set_real_ip_from 162.158.0.0/15;
    set_real_ip_from 172.64.0.0/13;
    set_real_ip_from 173.245.48.0/20;
    set_real_ip_from 188.114.96.0/20;
    set_real_ip_from 190.93.240.0/20;
    set_real_ip_from 197.234.240.0/22;
    set_real_ip_from 198.41.128.0/17;
    set_real_ip_from 2400:cb00::/32;
    set_real_ip_from 2606:4700::/32;
    set_real_ip_from 2803:f800::/32;
    set_real_ip_from 2a06:98c0::/29;
    set_real_ip_from 2c0f:f248::/32;
    real_ip_header CF-Connecting-IP;

    log_format main '\$remote_addr - \$remote_user [\$time_local] "\$request_method \$uri \$server_protocol" '
                    '\$status \$body_bytes_sent rt=\$request_time "\$http_user_agent"';
    access_log /var/log/nginx/access.log main;
    sendfile on;
    keepalive_timeout 65;
    client_max_body_size 50M;
    client_body_timeout 30s;
    client_header_timeout 15s;
    send_timeout 60s;

    limit_req_zone \$binary_remote_addr zone=ingest_limit:10m rate=120r/s;
    limit_req_zone \$binary_remote_addr zone=admin_login_limit:10m rate=10r/m;
    limit_req_zone \$binary_remote_addr zone=admin_api_limit:10m rate=30r/s;
    limit_req_zone \$binary_remote_addr zone=api_v1_limit:10m rate=60r/s;
    limit_req_status 429;

    server {
        listen 80;
        server_name $DOMAIN;
        server_tokens off;

        proxy_http_version 1.1;
        proxy_set_header Host \$http_host;
        proxy_set_header X-Real-IP \$remote_addr;
        proxy_set_header X-Forwarded-For \$remote_addr;
        proxy_set_header X-Forwarded-Proto \$scheme;
        proxy_set_header X-Forwarded-Host \$host;
        proxy_set_header X-Forwarded-Port \$server_port;
        proxy_connect_timeout 5s;
        proxy_send_timeout 60s;
        proxy_read_timeout 60s;

        location ~ /\\.(?!well-known/) { return 404; }
        location ~* \\.(db|db-wal|db-shm|sqlite|sqlite3|bak|backup|tar|tgz|gz|zip)\$ { return 404; }
        location ~* ^/(backups?|data|\\.git|\\.agent)(/|\$) { return 404; }

        location = /api/system/health {
            client_max_body_size 1k;
            proxy_pass http://fortenlog:3000;
        }

        location ~ ^/api/system/(login|webauthn/login/(start|finish))/?\$ {
            include /etc/nginx/fortenlog-admin.d/*.conf;
            limit_req zone=admin_login_limit burst=5 nodelay;
            client_max_body_size 8k;
            proxy_pass http://fortenlog:3000;
        }

        location /api/system/ {
            include /etc/nginx/fortenlog-admin.d/*.conf;
            limit_req zone=admin_api_limit burst=60 nodelay;
            client_max_body_size 10M;
            proxy_pass http://fortenlog:3000;
        }

        location ~ ^/api/(?!system/)[^/]+/(envelope|store|batch)/?\$ {
            limit_req zone=ingest_limit burst=200 nodelay;
            client_max_body_size 10M;
            proxy_pass http://fortenlog:3000;
        }

        location ~ ^/(capture|batch)/?\$ {
            limit_req zone=ingest_limit burst=200 nodelay;
            client_max_body_size 10M;
            proxy_pass http://fortenlog:3000;
        }

        location ^~ /v1/ {
            limit_req zone=api_v1_limit burst=120 nodelay;
            client_max_body_size 10M;
            proxy_pass http://fortenlog:3000;
        }

        # AI assistant: provider calls and multi-round tool loops can run for
        # minutes, well beyond the 60s default read timeout.
        location ^~ /api/ai/ {
            limit_req zone=admin_api_limit burst=60 nodelay;
            client_max_body_size 10M;
            proxy_read_timeout 600s;
            proxy_send_timeout 600s;
            proxy_pass http://fortenlog:3000;
        }

        location /api/ {
            limit_req zone=admin_api_limit burst=60 nodelay;
            client_max_body_size 10M;
            proxy_pass http://fortenlog:3000;
        }

        location / {
            proxy_pass http://fortenlog:3000;
        }
    }
}
EOF
    fi

    # Standalone mode keeps the original certbot_certs named volume. Seed a
    # missing domain certificate from the host-issued store without overwriting
    # already-routed volume certificates (preserves Let's Encrypt renewals).
    if [ "$DEPLOY_MODE" != "host-nginx" ] && [ "$SSL_MODE" != "3" ]; then
        if [ ! -d /etc/letsencrypt ]; then
            echo -e "${RED}[ERROR] /etc/letsencrypt does not exist.${NC}" >&2
            exit 1
        fi
        echo -e "${BLUE}[INFO] Ensuring certificate volume contains the $DOMAIN certificate...${NC}"
        if ! "${COMPOSE[@]}" run --rm --no-deps --user 0:0 --entrypoint sh \
            --volume /etc/letsencrypt:/host-certs:ro certbot -c "
                if [ ! -s '/etc/letsencrypt/live/$DOMAIN/fullchain.pem' ]; then
                    mkdir -p /etc/letsencrypt
                    cp -an /host-certs/. /etc/letsencrypt/
                fi
            " >/dev/null; then
            echo -e "${RED}[ERROR] Failed to seed the certbot_certs volume from /etc/letsencrypt.${NC}" >&2
            exit 1
        fi
    fi

    if [ "$DEPLOY_MODE" = "host-nginx" ]; then
        if [[ "$CONFIGURE_SSL" =~ ^[Yy]$ ]]; then
            DISPLAY_URL="https://$DOMAIN"
        else
            DISPLAY_URL="http://$DOMAIN"
        fi
    elif [ "$SSL_MODE" = "3" ]; then
        DISPLAY_URL="http://$DOMAIN"
        [ "$HTTP_PORT" = "80" ] || DISPLAY_URL="$DISPLAY_URL:$HTTP_PORT"
    else
        DISPLAY_URL="https://$DOMAIN"
        [ "$HTTPS_PORT" = "443" ] || DISPLAY_URL="$DISPLAY_URL:$HTTPS_PORT"
    fi
fi

# Write the optional admin allowlist fragment mounted by the Nginx container.
if ! write_admin_allowlist; then
    echo -e "${RED}[ERROR] Failed to write nginx-admin.d/admin-allowlist.conf${NC}" >&2
    exit 1
fi

# 5. Deploy containers (non-destructive: never remove named volumes/data).
echo -e "\n${BLUE}[INFO] Building and starting production environment containers...${NC}"

# Remove an unmanaged container with the same name (preserves Docker volumes).
if docker ps -a --format '{{.Names}}' 2>/dev/null | grep -qx 'fortenlog_app'; then
    docker rm -f fortenlog_app >/dev/null 2>&1 || true
fi

"${COMPOSE[@]}" down --remove-orphans >/dev/null 2>&1 || true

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

# 6. Print confirmation. Only a newly generated password for a fresh install is
# ever displayed, once, at the very end and only on an interactive terminal.
echo ""
echo -e "${GREEN}===================================================================${NC}"
echo -e "      FORTENLOG SECURE PRODUCTION DEPLOYMENT COMPLETED!"
echo -e "${GREEN}===================================================================${NC}"
echo " Your log analytics workspace is now active, isolated, and secure!"
echo ""
echo -e " URL:             ${CYAN}${DISPLAY_URL}${NC}"
echo -e " Admin Username:  ${GREEN}${ADMIN_USER}${NC}"
SHOW_PASSWORD=""
if [ "$IS_FRESH" = true ] && [ "$GENERATED_PASS" = true ]; then
    if [ -t 1 ] && [ -t 0 ] && [ -z "${CI:-}" ]; then
        SHOW_PASSWORD=$ADMIN_PASS
        echo " Admin password:  a random password was generated and stored in .env (mode 600)."
        echo "                  It is shown once at the end of this output together with the URL and username; save it now."
    else
        echo " Admin password:  a random password was generated and stored in .env (mode 600);"
        echo "                  not displayed because this session is non-interactive."
    fi
elif [ "$IS_FRESH" = true ]; then
    echo " Admin password:  stored in .env (mode 600); it is not displayed."
else
    echo " Admin credentials were preserved from the existing installation (not displayed)."
fi
echo ""
echo " Keep your credentials safe. To upgrade without downtime, run:"
echo -e "   ${BLUE}./prod_update.sh${NC} inside this directory."
echo -e "${GREEN}===================================================================${NC}"

# Drop secrets from shell memory; only a fresh generated password is shown once.
unset ADMIN_PASS ADMIN_PASS_LINE
if [ -n "$SHOW_PASSWORD" ]; then
    printf '\n Admin username:  %s\n' "$ADMIN_USER"
    printf ' Panel URL:       %s\n' "$DISPLAY_URL"
    printf ' Generated initial admin password (shown once): %s\n' "$SHOW_PASSWORD"
    unset SHOW_PASSWORD
fi
