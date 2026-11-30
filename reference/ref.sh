#!/usr/bin/env bash
# The reference setup: WordPress and the Laravel test app on real PHP 8.5
# (php-fpm) behind nginx, with MySQL. nphp's results are compared with it.
#
# Everything runs as your own user: no root, no system services touched.
# See dev-docs/04-reference-setup.md.
#
#   reference/ref.sh setup    download and install everything (run once)
#   reference/ref.sh start    start MySQL, php-fpm and nginx
#   reference/ref.sh check    run the automated acceptance checks
#   reference/ref.sh status   show what is running and where
#   reference/ref.sh stop     stop everything
#   reference/ref.sh reset    stop, then delete all state (databases, logs)

set -euo pipefail

# ---- Pinned targets (keep in sync with dev-docs/00-overview.md) ----
WP_VERSION=7.1.5
WP_SHA1=f79cd80a8f8152edd88ef9be859ae765f2ec6c36

# ---- Settings (override with environment variables) ----
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
STATE="${NPHP_REF_STATE:-/tmp/nphp-ref-$(id -u)}"
WP_PORT="${NPHP_REF_WP_PORT:-8086}"
LARAVEL_PORT="${NPHP_REF_LARAVEL_PORT:-8085}"
DB_PORT="${NPHP_REF_DB_PORT:-3386}"
PHP="${PHP:-php8.5}"
PHP_FPM="${PHP_FPM:-php-fpm8.5}"
NGINX="${NGINX:-nginx}"
MYSQLD="${MYSQLD:-mysqld}"
MYSQL="${MYSQL:-mysql}"
COMPOSER="${COMPOSER:-$(command -v composer || true)}"

WORDPRESS="$HERE/wordpress"
LARAVEL="$HERE/laravel-app"
WP_URL="http://127.0.0.1:$WP_PORT"
LARAVEL_URL="http://127.0.0.1:$LARAVEL_PORT"
DB_USER=nphp
DB_PASSWORD=nphp
WP_ADMIN=admin

# State lives under /tmp by default: Ubuntu's AppArmor profile only lets
# mysqld write there, and socket paths must stay short (about 100 bytes).

log() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

# ---- Prerequisites ----

WP_EXTENSIONS=(mysqli curl dom exif fileinfo hash intl mbstring openssl pcre xml zip)
LARAVEL_EXTENSIONS=(ctype curl dom fileinfo filter hash mbstring openssl pcre PDO pdo_sqlite pdo_mysql session tokenizer xml)

check_tools() {
    local missing=()
    for tool in "$PHP" "$PHP_FPM" "$NGINX" "$MYSQLD" "$MYSQL" curl tar sha1sum; do
        command -v "$tool" >/dev/null || missing+=("$tool")
    done
    [ -n "$COMPOSER" ] || missing+=(composer)
    [ ${#missing[@]} -eq 0 ] || die "missing tools: ${missing[*]} (see dev-docs/04-reference-setup.md)"

    local version
    version="$("$PHP" -r 'echo PHP_MAJOR_VERSION, ".", PHP_MINOR_VERSION;')"
    [ "$version" = 8.5 ] || die "$PHP is PHP $version; the reference is PHP 8.5"

    # The CLI and php-fpm load extensions separately: check both.
    local sapi binary modules
    for sapi in cli fpm; do
        binary="$PHP"; [ $sapi = fpm ] && binary="$PHP_FPM"
        modules="$("$binary" -m | tr '[:upper:]' '[:lower:]')"
        missing=()
        for ext in "${WP_EXTENSIONS[@]}" "${LARAVEL_EXTENSIONS[@]}"; do
            grep -qx "$(tr '[:upper:]' '[:lower:]' <<<"$ext")" <<<"$modules" || missing+=("$ext")
        done
        grep -qxE 'imagick|gd' <<<"$modules" || missing+=("imagick or gd")
        [ ${#missing[@]} -eq 0 ] || die "PHP $sapi is missing extensions: $(printf '%s\n' "${missing[@]}" | sort -u | tr '\n' ' ')"
    done
}

# ---- setup ----

setup_wordpress() {
    if [ -f "$WORDPRESS/wp-includes/version.php" ]; then
        grep -q "wp_version = '$WP_VERSION'" "$WORDPRESS/wp-includes/version.php" \
            || die "$WORDPRESS is not WordPress $WP_VERSION; delete it and run setup again"
        log "WordPress $WP_VERSION: already downloaded"
    else
        log "WordPress $WP_VERSION: downloading"
        local tarball="$STATE/wordpress-$WP_VERSION.tar.gz"
        mkdir -p "$STATE"
        curl -sSfL -o "$tarball" "https://wordpress.org/wordpress-$WP_VERSION.tar.gz"
        echo "$WP_SHA1  $tarball" | sha1sum -c --quiet - || die "checksum mismatch for $tarball"
        tar -xzf "$tarball" -C "$HERE"
        rm "$tarball"
    fi

    # wp-config.php is the site's own configuration, not a change to
    # WordPress. Written once, with fresh secret keys.
    if [ ! -f "$WORDPRESS/wp-config.php" ]; then
        log "WordPress: writing wp-config.php"
        "$PHP" -r '
            $keys = "";
            foreach (["AUTH_KEY", "SECURE_AUTH_KEY", "LOGGED_IN_KEY", "NONCE_KEY",
                      "AUTH_SALT", "SECURE_AUTH_SALT", "LOGGED_IN_SALT", "NONCE_SALT"] as $k) {
                $keys .= sprintf("define(%s, %s);\n", var_export($k, true), var_export(bin2hex(random_bytes(32)), true));
            }
            [, $port, $user, $password] = $argv;
            echo "<?php\n// Written by reference/ref.sh.\n",
                "define(\"DB_NAME\", \"wordpress\");\n",
                "define(\"DB_USER\", ", var_export($user, true), ");\n",
                "define(\"DB_PASSWORD\", ", var_export($password, true), ");\n",
                "define(\"DB_HOST\", \"127.0.0.1:$port\");\n",
                "define(\"DB_CHARSET\", \"utf8mb4\");\n",
                "define(\"DB_COLLATE\", \"\");\n",
                $keys,
                "\$table_prefix = \"wp_\";\n",
                "define(\"WP_DEBUG\", false);\n",
                "if (!defined(\"ABSPATH\")) {\n    define(\"ABSPATH\", __DIR__ . \"/\");\n}\n",
                "require_once ABSPATH . \"wp-settings.php\";\n";
        ' -- "$DB_PORT" "$DB_USER" "$DB_PASSWORD" > "$WORDPRESS/wp-config.php"
    fi
}

setup_laravel() {
    log "Laravel test app: installing dependencies from composer.lock"
    (cd "$LARAVEL" && "$PHP" "$COMPOSER" install --no-interaction --no-progress --quiet)
    if [ ! -f "$LARAVEL/.env" ]; then
        log "Laravel test app: writing .env"
        sed -e "s|^APP_URL=.*|APP_URL=$LARAVEL_URL|" "$LARAVEL/.env.example" > "$LARAVEL/.env"
        (cd "$LARAVEL" && "$PHP" artisan key:generate --no-interaction --quiet)
    fi
    touch "$LARAVEL/database/database.sqlite"
}

cmd_setup() {
    check_tools
    setup_wordpress
    setup_laravel
    log "setup done; now run: reference/ref.sh start"
}

# ---- start / stop ----

render() { # template -> output, replacing the @NAME@ placeholders
    sed -e "s|@STATE@|$STATE|g" -e "s|@WORDPRESS@|$WORDPRESS|g" -e "s|@LARAVEL@|$LARAVEL|g" \
        -e "s|@WP_PORT@|$WP_PORT|g" -e "s|@LARAVEL_PORT@|$LARAVEL_PORT|g" "$1" > "$2"
}

running() { # pidfile
    [ -f "$1" ] && kill -0 "$(cat "$1" 2>/dev/null)" 2>/dev/null
}

wait_for() { # description, test command...
    local what="$1"; shift
    for _ in $(seq 1 60); do
        "$@" && return 0
        sleep 0.5
    done
    die "$what did not start; see the logs in $STATE"
}

sql() {
    "$MYSQL" --no-defaults -uroot --socket="$STATE/mysql.sock" -e "$1"
}

start_mysql() {
    if running "$STATE/mysqld.pid"; then return; fi
    if [ ! -d "$STATE/mysql" ]; then
        log "MySQL: creating a new data directory"
        "$MYSQLD" --no-defaults --initialize-insecure --datadir="$STATE/mysql" \
            --log-error="$STATE/mysqld.log"
    fi
    log "MySQL: starting on 127.0.0.1:$DB_PORT"
    nohup "$MYSQLD" --no-defaults --datadir="$STATE/mysql" --socket="$STATE/mysql.sock" \
        --port="$DB_PORT" --bind-address=127.0.0.1 --mysqlx=OFF \
        --pid-file="$STATE/mysqld.pid" --log-error="$STATE/mysqld.log" >/dev/null 2>&1 &
    wait_for MySQL sql "DO 1" 2>/dev/null
    sql "CREATE DATABASE IF NOT EXISTS wordpress; CREATE DATABASE IF NOT EXISTS laravel;
         CREATE USER IF NOT EXISTS '$DB_USER'@'%' IDENTIFIED BY '$DB_PASSWORD';
         GRANT ALL ON wordpress.* TO '$DB_USER'@'%'; GRANT ALL ON laravel.* TO '$DB_USER'@'%';"
}

start_php_fpm() {
    if running "$STATE/php-fpm.pid"; then return; fi
    log "php-fpm: starting"
    render "$HERE/conf/php-fpm.conf" "$STATE/php-fpm.conf"
    "$PHP_FPM" --fpm-config "$STATE/php-fpm.conf" --prefix "$STATE"
    wait_for php-fpm test -S "$STATE/php-fpm.sock"
}

start_nginx() {
    if running "$STATE/nginx.pid"; then return; fi
    log "nginx: starting (WordPress on $WP_URL, Laravel on $LARAVEL_URL)"
    mkdir -p "$STATE/nginx-tmp"
    render "$HERE/conf/nginx.conf" "$STATE/nginx.conf"
    cp "$HERE/conf/fastcgi_params" "$STATE/fastcgi_params"
    "$NGINX" -p "$STATE" -c "$STATE/nginx.conf" -e "$STATE/nginx-error.log"
    wait_for nginx running "$STATE/nginx.pid"
}

cmd_start() {
    [ -f "$WORDPRESS/wp-config.php" ] && [ -d "$LARAVEL/vendor" ] || die "run reference/ref.sh setup first"
    mkdir -p "$STATE"
    start_mysql
    start_php_fpm
    start_nginx
    (cd "$LARAVEL" && "$PHP" artisan migrate --force --no-interaction --quiet)
    log "running: WordPress $WP_URL  Laravel $LARAVEL_URL  MySQL 127.0.0.1:$DB_PORT"
}

stop_one() { # name pidfile [command that asks it to stop]
    if running "$2"; then
        log "$1: stopping"
        if [ $# -gt 2 ]; then "${@:3}"; else kill "$(cat "$2")"; fi
        for _ in $(seq 1 60); do running "$2" || return 0; sleep 0.5; done
        die "$1 did not stop"
    fi
}

cmd_stop() {
    stop_one nginx "$STATE/nginx.pid"
    stop_one php-fpm "$STATE/php-fpm.pid"
    # AppArmor may forbid signalling mysqld, so ask it over its socket.
    stop_one MySQL "$STATE/mysqld.pid" sql "SHUTDOWN"
}

cmd_status() {
    local name pidfile
    for name in nginx php-fpm mysqld; do
        pidfile="$STATE/$name.pid"
        if running "$pidfile"; then log "$name: running (pid $(cat "$pidfile"))"; else log "$name: stopped"; fi
    done
    log "WordPress: $WP_URL  Laravel: $LARAVEL_URL  MySQL: 127.0.0.1:$DB_PORT"
    log "state and logs: $STATE"
}

cmd_reset() {
    cmd_stop
    log "deleting $STATE"
    rm -rf "$STATE"
}

# ---- check ----

PASSED=0
FAILED=0
pass() { log "PASS $1"; PASSED=$((PASSED + 1)); }
fail() { log "FAIL $1"; FAILED=$((FAILED + 1)); }

http() { # url [curl args...]: prints the status code; the body goes to $STATE/body
    local url="$1"; shift
    curl -sS -o "$STATE/body" -w '%{http_code}' "$@" "$url"
}

check_laravel() {
    if [ "$(http "$LARAVEL_URL/")" = 200 ] && grep -q Laravel "$STATE/body" \
        && (cd "$LARAVEL" && "$PHP" artisan about >/dev/null); then
        pass "L01 Laravel boots and renders the welcome page"
    else
        fail "L01 Laravel boots and renders the welcome page"
    fi
    if (cd "$LARAVEL" && "$PHP" artisan test >"$STATE/artisan-test.log" 2>&1); then
        pass "L16 php artisan test"
    else
        fail "L16 php artisan test (output in $STATE/artisan-test.log)"
    fi
}

wp_install() {
    local password_file="$STATE/wp-admin-password"
    if [ ! -f "$password_file" ]; then
        (umask 077; "$PHP" -r 'echo bin2hex(random_bytes(12));' > "$password_file")
    fi
    local password
    password="$(cat "$password_file")"
    http "$WP_URL/wp-admin/install.php?step=2" \
        --data-urlencode "weblog_title=nphp reference" \
        --data-urlencode "user_name=$WP_ADMIN" \
        --data-urlencode "admin_password=$password" \
        --data-urlencode "admin_password2=$password" \
        --data-urlencode "admin_email=admin@example.com" \
        --data-urlencode "blog_public=0" \
        --data-urlencode "language=" >/dev/null
}

check_wordpress() {
    # W01: install through the wizard if the database is empty.
    local status
    status="$(http "$WP_URL/wp-admin/install.php")"
    if grep -q '<form id="setup"' "$STATE/body"; then
        wp_install
    fi
    status="$(http "$WP_URL/")"
    if [ "$status" = 200 ] && grep -q "nphp reference" "$STATE/body"; then
        pass "W01 install wizard, then the front page"
    else
        fail "W01 install wizard, then the front page (status $status)"
        return
    fi

    # W02: log in, see the dashboard, log out; a wrong password is rejected.
    local jar="$STATE/wp-cookies" password
    password="$(cat "$STATE/wp-admin-password")"
    rm -f "$jar"
    http "$WP_URL/wp-login.php" -c "$jar" >/dev/null
    local login_args=(-b "$jar" -c "$jar" --data-urlencode "log=$WP_ADMIN" --data-urlencode "testcookie=1"
        --data-urlencode "redirect_to=$WP_URL/wp-admin/" --data-urlencode "wp-submit=Log In")
    status="$(http "$WP_URL/wp-login.php" "${login_args[@]}" --data-urlencode "pwd=wrong-$password")"
    local rejected=no
    [ "$status" = 200 ] && grep -q 'id="login_error"' "$STATE/body" && rejected=yes
    status="$(http "$WP_URL/wp-login.php" "${login_args[@]}" --data-urlencode "pwd=$password")"
    local dashboard=no logout_url="" logged_out=no
    if [ "$status" = 302 ] && [ "$(http "$WP_URL/wp-admin/" -b "$jar")" = 200 ] \
        && grep -q '<h1>Dashboard</h1>' "$STATE/body"; then
        dashboard=yes
        logout_url="$(grep -oE 'wp-login\.php\?action=logout&(amp;|#038;)_wpnonce=[0-9a-f]+' "$STATE/body" \
            | head -1 | sed -E 's/&(amp;|#038;)/\&/' || true)"
    fi
    if [ -n "$logout_url" ]; then
        http "$WP_URL/$logout_url" -b "$jar" -c "$jar" >/dev/null
        [ "$(http "$WP_URL/wp-admin/" -b "$jar")" = 302 ] && logged_out=yes
    fi
    if [ $rejected = yes ] && [ $dashboard = yes ] && [ $logged_out = yes ]; then
        pass "W02 login, dashboard, wrong password rejected, logout"
    else
        fail "W02 login (wrong password rejected: $rejected, dashboard: $dashboard, logged out: $logged_out)"
    fi
}

cmd_check() {
    running "$STATE/nginx.pid" || die "not running; run reference/ref.sh start first"
    check_laravel
    check_wordpress
    log "$PASSED passed, $FAILED failed (items not listed have no automated check yet)"
    [ "$FAILED" -eq 0 ]
}

case "${1:-}" in
    setup) cmd_setup ;;
    start) cmd_start ;;
    stop) cmd_stop ;;
    status) cmd_status ;;
    check) cmd_check ;;
    reset) cmd_reset ;;
    *) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
