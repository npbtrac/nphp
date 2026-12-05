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
#   reference/ref.sh builtin php|nphp
#                             WordPress's checks on the built-in web server
#                             (php -S or nphp -S): a fresh copy, a fresh
#                             database, then W01-W12
#   reference/ref.sh fpm php|nphp|nphp-cgi
#                             The same behind nginx, on php-fpm, nphp fpm
#                             or nphp-cgi -b
#   reference/ref.sh serve    The same on nphp serve, with no nginx
#   reference/ref.sh console php|nphp
#                             Both apps from the command line: WordPress
#                             installed and run as scripts, the Laravel
#                             test app's artisan commands (C01-C08)
#   reference/ref.sh artisan-serve php|nphp
#                             Laravel's skeleton under php artisan serve
#   reference/ref.sh browser php|nphp
#                             WordPress and Laravel in Chromium (Playwright,
#                             tests/browser), on php-fpm or nphp fpm behind
#                             nginx
#   reference/ref.sh concurrency php|nphp|nphp-serve
#                             Parallel logins, uploads and sessions on
#                             WordPress and Laravel (tools/concurrency_check.py),
#                             compared with php-fpm's results
#   reference/ref.sh soak php|nphp|nphp-serve
#                             Sustained mixed load on WordPress, then on
#                             Laravel (tools/soak_test.py): no error, and
#                             the server's memory must stay flat
#   reference/ref.sh speed php|php-noopcache|nphp|nphp-serve
#                             The median and p95 of the main pages of both
#                             apps, one request at a time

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
        # Production mode, as a real server runs it.
        sed -e "s|^APP_URL=.*|APP_URL=$LARAVEL_URL|" -e "s|^APP_ENV=.*|APP_ENV=production|" \
            -e "s|^APP_DEBUG=.*|APP_DEBUG=false|" "$LARAVEL/.env.example" > "$LARAVEL/.env"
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
        --port="$DB_PORT" --bind-address=127.0.0.1 --mysqlx=OFF --disable-log-bin \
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

# nginx's configuration in $STATE: nginx.conf and the WordPress and
# Laravel server blocks it includes (the ones dev-docs/10-web-server.md
# documents), with fastcgi_params.
render_nginx() {
    mkdir -p "$STATE/nginx-tmp"
    render "$HERE/conf/nginx.conf" "$STATE/nginx.conf"
    render "$HERE/conf/nginx-wordpress.conf" "$STATE/nginx-wordpress.conf"
    render "$HERE/conf/nginx-laravel.conf" "$STATE/nginx-laravel.conf"
    cp "$HERE/conf/fastcgi_params" "$STATE/fastcgi_params"
}

start_nginx() {
    if running "$STATE/nginx.pid"; then return; fi
    log "nginx: starting (WordPress on $WP_URL, Laravel on $LARAVEL_URL)"
    render_nginx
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

# check() ok-condition label: records one checklist item.
check() {
    if [ "$1" = yes ]; then pass "$2"; else fail "$2"; fi
}

# Prints the CSRF token in the last page fetched.
csrf_token() {
    grep -o 'name="_token" value="[^"]*"' "$STATE/body" | head -1 | sed 's/.*value="//; s/"$//' || true
}

body_is() { [ "$(cat "$STATE/body")" = "$1" ]; }

laravel_tests() { # label, then extra environment: runs the PHPUnit suite
    local log="$STATE/artisan-test-$1.log"
    shift
    (cd "$LARAVEL" && env "$@" "$PHP" artisan test >"$log" 2>&1)
}

check_laravel() {
    local ok jar="$STATE/laravel-cookies" token
    rm -f "$jar"

    ok=no
    [ "$(http "$LARAVEL_URL/")" = 200 ] && grep -q Laravel "$STATE/body" \
        && (cd "$LARAVEL" && "$PHP" artisan about >/dev/null) && ok=yes
    check $ok "L01 Laravel boots and renders the welcome page"

    # L07: a value stored in one request is read in the next; flash data
    # lives for exactly one request; another browser sees nothing.
    ok=no
    http "$LARAVEL_URL/session/put/apple" -b "$jar" -c "$jar" >/dev/null
    if http "$LARAVEL_URL/session/get" -b "$jar" -c "$jar" >/dev/null && body_is apple \
        && http "$LARAVEL_URL/session/get" >/dev/null && body_is none \
        && http "$LARAVEL_URL/session/flash/hi" -b "$jar" -c "$jar" >/dev/null \
        && http "$LARAVEL_URL/session/flash-read" -b "$jar" -c "$jar" >/dev/null && body_is hi \
        && http "$LARAVEL_URL/session/flash-read" -b "$jar" -c "$jar" >/dev/null && body_is none; then
        ok=yes
    fi
    check $ok "L07 sessions and flash data across requests"

    # L08: the cookie is encrypted on the wire, decrypted by the app, and a
    # forged one is ignored.
    ok=no
    http "$LARAVEL_URL/cookie/set" -b "$jar" -c "$jar" >/dev/null
    if grep -q 'nphp_demo' "$jar" && ! grep 'nphp_demo' "$jar" | grep -q secret-value \
        && http "$LARAVEL_URL/cookie/get" -b "$jar" >/dev/null && body_is secret-value \
        && http "$LARAVEL_URL/cookie/get" -b "nphp_demo=secret-value" >/dev/null && body_is none; then
        ok=yes
    fi
    check $ok "L08 encrypted cookies"

    # L09: a POST with the form's token succeeds; without it, 419.
    ok=no
    http "$LARAVEL_URL/csrf" -b "$jar" -c "$jar" >/dev/null
    token="$(csrf_token)"
    if [ -n "$token" ] \
        && [ "$(http "$LARAVEL_URL/csrf" -b "$jar" -c "$jar" --data-urlencode "_token=$token")" = 200 ] && body_is "csrf ok" \
        && [ "$(http "$LARAVEL_URL/csrf" -b "$jar" -c "$jar" --data "x=1")" = 419 ]; then
        ok=yes
    fi
    check $ok "L09 CSRF: accepted with the token, 419 without"

    # L11 over real HTTP: register, see the dashboard, log out, get sent to
    # the login page. (Login, remember me and password reset: PHPUnit.)
    ok=no
    local email password
    email="check-$(date +%s)-$RANDOM@example.com"
    password="$("$PHP" -r 'echo bin2hex(random_bytes(8));')"
    rm -f "$jar"
    http "$LARAVEL_URL/register" -b "$jar" -c "$jar" >/dev/null
    token="$(csrf_token)"
    if [ "$(http "$LARAVEL_URL/register" -b "$jar" -c "$jar" --data-urlencode "_token=$token" \
            --data-urlencode "name=Checker" --data-urlencode "email=$email" \
            --data-urlencode "password=$password" --data-urlencode "password_confirmation=$password")" = 302 ] \
        && [ "$(http "$LARAVEL_URL/dashboard" -b "$jar" -c "$jar")" = 200 ] && grep -q 'Logged in as Checker' "$STATE/body"; then
        token="$(csrf_token)"
        if [ "$(http "$LARAVEL_URL/logout" -b "$jar" -c "$jar" --data-urlencode "_token=$token")" = 302 ] \
            && [ "$(curl -sS -o /dev/null -w '%{http_code} %{redirect_url}' -b "$jar" "$LARAVEL_URL/dashboard")" \
                = "302 $LARAVEL_URL/login" ]; then
            ok=yes
        fi
    fi
    check $ok "L11 register, dashboard, logout over HTTP"

    # L12: a 3 MB upload through nginx is stored and downloaded byte for byte.
    ok=no
    local upload="$STATE/upload.bin" sha name
    head -c 3145728 /dev/urandom > "$upload"
    sha="$(sha1sum "$upload" | cut -d' ' -f1)"
    http "$LARAVEL_URL/csrf" -b "$jar" -c "$jar" >/dev/null
    token="$(csrf_token)"
    if [ "$(http "$LARAVEL_URL/upload" -b "$jar" -c "$jar" -H 'Accept: application/json' \
            --form-string "_token=$token" -F "file=@$upload")" = 200 ] \
        && grep -q "\"sha1\":\"$sha\"" "$STATE/body"; then
        name="$(sed 's/.*"name":"\([^"]*\)".*/\1/' "$STATE/body")"
        if [ "$(http "$LARAVEL_URL/uploads/$name")" = 200 ] \
            && [ "$(sha1sum "$STATE/body" | cut -d' ' -f1)" = "$sha" ]; then
            ok=yes
        fi
    fi
    rm -f "$upload"
    check $ok "L12 3 MB upload through nginx, downloaded byte for byte"

    # L17: production mode hides the message and logs the stack trace.
    ok=no
    local id="check$RANDOM$RANDOM"
    if [ "$(http "$LARAVEL_URL/boom?id=$id")" = 500 ] && grep -q 'Server Error' "$STATE/body" \
        && ! grep -q "nphp boom" "$STATE/body" \
        && grep -A2 "nphp boom $id" "$LARAVEL/storage/logs/laravel.log" | grep -q '^#0 '; then
        ok=yes
    fi
    check $ok "L17 500 page in production mode, exception logged"

    # The PHPUnit suite, on SQLite and then on MySQL.
    if laravel_tests sqlite; then pass "L16 php artisan test (SQLite)"; else
        fail "L16 php artisan test (output in $STATE/artisan-test-sqlite.log)"; fi
    if laravel_tests mysql DB_CONNECTION=mysql DB_HOST=127.0.0.1 DB_PORT="$DB_PORT" \
        DB_DATABASE=laravel DB_USERNAME="$DB_USER" DB_PASSWORD="$DB_PASSWORD"; then
        pass "L05 php artisan test on MySQL"
    else
        fail "L05 php artisan test on MySQL (output in $STATE/artisan-test-mysql.log)"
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
    # Under the built-in server, mail() goes to a fake sendmail that keeps
    # each message in $WP_MAIL_DIR: "Lost your password?" must send the
    # reset link, and the link must open the reset form.
    local reset_mail=skipped
    if [ -n "${WP_MAIL_DIR:-}" ]; then
        reset_mail=no
        rm -f "$WP_MAIL_DIR"/*.eml
        status="$(http "$WP_URL/wp-login.php?action=lostpassword" --data-urlencode "user_login=$WP_ADMIN" \
            --data-urlencode "redirect_to=" --data-urlencode "wp-submit=Get New Password")"
        local mail_file reset_url
        mail_file="$(ls "$WP_MAIL_DIR"/*.eml 2>/dev/null | head -1 || true)"
        if [ "$status" = 302 ] && [ -n "$mail_file" ] && grep -q '^To: admin@example.com' "$mail_file"; then
            reset_url="$(tr -d '\r' < "$mail_file" | grep -oE "$WP_URL/wp-login\.php\?login=$WP_ADMIN&key=[A-Za-z0-9]+&action=rp" | head -1 || true)"
            rm -f "$STATE/wp-reset-cookies"
            if [ -n "$reset_url" ] && [ "$(http "$reset_url" -c "$STATE/wp-reset-cookies")" = 302 ] \
                && [ "$(http "$WP_URL/wp-login.php?action=rp" -b "$STATE/wp-reset-cookies")" = 200 ] \
                && grep -q 'name="pass1"' "$STATE/body"; then
                reset_mail=yes
            fi
        fi
    fi
    if [ $rejected = yes ] && [ $dashboard = yes ] && [ $logged_out = yes ] && [ $reset_mail != no ]; then
        pass "W02 login, dashboard, wrong password rejected, logout${WP_MAIL_DIR:+, password reset e-mail}"
    else
        fail "W02 login (wrong password rejected: $rejected, dashboard: $dashboard, logged out: $logged_out, reset e-mail: $reset_mail)"
    fi
}

# ---- WordPress checks W03 to W12, logged in as the admin ----

WP_JAR="$STATE/wp-admin-cookies"
REST_NONCE=""
RUN=""          # unique per run, so checks never collide with earlier runs
POST_ID=""      # the block post made in W03, reused by later checks
POST_LINK=""
PAGE_ID=""

wp_login() {
    rm -f "$WP_JAR"
    http "$WP_URL/wp-login.php" -c "$WP_JAR" >/dev/null
    [ "$(http "$WP_URL/wp-login.php" -b "$WP_JAR" -c "$WP_JAR" --data-urlencode "log=$WP_ADMIN" \
        --data-urlencode "pwd=$(cat "$STATE/wp-admin-password")" --data-urlencode "testcookie=1")" = 302 ] || return 1
    http "$WP_URL/wp-admin/admin-ajax.php?action=rest-nonce" -b "$WP_JAR" >/dev/null
    REST_NONCE="$(cat "$STATE/body")"
    [ -n "$REST_NONCE" ] && [ "$REST_NONCE" != 0 ]
}

wp_admin() { # path [curl args...]: a request as the logged-in admin
    local path="$1"; shift
    http "$WP_URL/$path" -b "$WP_JAR" -c "$WP_JAR" "$@"
}

rest() { # method route [json]: a REST API request as the admin
    local method="$1" route="$2"; shift 2
    local args=(-X "$method" -b "$WP_JAR" -H "X-WP-Nonce: $REST_NONCE")
    if [ $# -gt 0 ]; then args+=(-H 'Content-Type: application/json' --data "$1"); fi
    http "$WP_URL/?rest_route=$route" "${args[@]}"
}

json() { # dotted.path: prints a value from the JSON in the last response
    "$PHP" -r '
        $d = json_decode(file_get_contents($argv[1]), true);
        foreach (explode(".", $argv[2]) as $k) { $d = is_array($d) ? ($d[$k] ?? null) : null; }
        echo is_bool($d) ? ($d ? "true" : "false") : (is_array($d) ? json_encode($d) : (string) $d);
    ' "$STATE/body" "$1"
}

html_url() { # pattern: the first admin URL matching it in the last page, &amp; decoded
    grep -oE "$1" "$STATE/body" | head -1 | sed -E 's/&(amp;|#038;)/\&/g' || true
}

updates_nonce() { # the nonce admin-ajax.php wants for installs and deletions
    grep -o '_wpUpdatesSettings = {"ajax_nonce":"[0-9a-f]*"' "$STATE/body" | grep -o '[0-9a-f]\{10\}' || true
}

check_wp_editor() { # W03
    local ok=no block='<!-- wp:paragraph --><p>zebra'"$RUN"' %s</p><!-- /wp:paragraph -->'
    if [ "$(wp_admin wp-admin/post-new.php)" = 200 ] && grep -q 'initializeEditor' "$STATE/body" \
        && [ "$(rest POST /wp/v2/posts "{\"title\":\"nphp check $RUN\",\"status\":\"draft\",\"content\":\"$(printf "$block" draft)\"}")" = 201 ]; then
        POST_ID="$(json id)"
        if [ "$(rest POST "/wp/v2/posts/$POST_ID" "{\"status\":\"publish\",\"content\":\"$(printf "$block" published)\"}")" = 200 ] \
            && [ "$(rest GET "/wp/v2/posts/$POST_ID&context=edit")" = 200 ] \
            && [ "$(json status)" = publish ] && json content.raw | grep -q "<!-- wp:paragraph --><p>zebra$RUN published</p>"; then
            POST_LINK="$(json link)"
            [ "$(http "$POST_LINK")" = 200 ] && grep -q "zebra$RUN published" "$STATE/body" && ok=yes
        fi
    fi
    check $ok "W03 block editor loads; a block post is created, published and rendered"
}

check_wp_media() { # W04
    local ok=yes kind file nonce id missing
    for kind in jpeg png; do
        file="$STATE/photo-$RUN.$kind"
        "$PHP" -r '
            $im = imagecreatetruecolor(1600, 1200);
            for ($x = 0; $x < 1600; $x += 100) {
                imagefilledrectangle($im, $x, 0, $x + 99, 1199, imagecolorallocate($im, $x % 256, 120, 255 - $x % 256));
            }
            $argv[2] === "png" ? imagepng($im, $argv[1]) : imagejpeg($im, $argv[1], 85);
        ' "$file" "$kind"
        wp_admin wp-admin/media-new.php >/dev/null
        nonce="$(grep -o '"multipart_params":{[^}]*"_wpnonce":"[0-9a-f]*"' "$STATE/body" | grep -o '[0-9a-f]\{10\}"$' | tr -d '"' || true)"
        missing=upload
        if [ -n "$nonce" ] && [ "$(wp_admin wp-admin/async-upload.php -F "async-upload=@$file" \
                --form-string "name=photo-$RUN.$kind" --form-string "action=upload-attachment" \
                --form-string "_wpnonce=$nonce")" = 200 ] && [ "$(json success)" = true ]; then
            id="$(json data.id)"
            rest GET "/wp/v2/media/$id" >/dev/null
            # Every size WordPress generates for a 1600x1200 image must be
            # listed and exist on disk.
            missing="$("$PHP" -r '
                $m = json_decode(file_get_contents($argv[1]), true)["media_details"] ?? [];
                $out = [];
                foreach (["thumbnail", "medium", "medium_large", "large", "1536x1536", "full"] as $size) {
                    $s = $m["sizes"][$size] ?? null;
                    $path = $s ? $argv[2] . "/" . substr($s["source_url"], strlen($argv[3]) + 1) : "";
                    if (!$s || !is_file($path) || getimagesize($path)[0] !== $s["width"]) { $out[] = $size; }
                }
                echo implode(" ", $out);
            ' "$STATE/body" "$WORDPRESS" "$WP_URL")"
            # What `builtin` compares between php and nphp: each size's
            # dimensions, type and file name, the image metadata, and
            # (reported apart) the decoded pixels and the files' bytes.
            "$PHP" -r '
                [, $body, $root, $url, $run] = $argv;
                $m = json_decode(file_get_contents($body), true)["media_details"] ?? [];
                $sizes = $m["sizes"] ?? [];
                ksort($sizes);
                foreach ($sizes as $name => $s) {
                    $data = @file_get_contents($root . "/" . substr($s["source_url"], strlen($url) + 1));
                    $im = $data === false ? false : @imagecreatefromstring($data);
                    $pixels = "";
                    for ($y = 0; $im && $y < imagesy($im); $y++) {
                        for ($x = 0; $x < imagesx($im); $x++) { $pixels .= pack("N", imagecolorat($im, $x, $y)); }
                    }
                    printf("size %s %dx%d %s %s pixels=%s\n", $name, $s["width"], $s["height"], $s["mime_type"],
                        str_replace($run, "RUN", $s["file"]), md5($pixels));
                    printf("bytes %s %s %d\n", $name, $data === false ? "-" : sha1($data), $s["filesize"] ?? -1);
                }
                printf("full %dx%d %s\n", $m["width"] ?? 0, $m["height"] ?? 0, str_replace($run, "RUN", $m["file"] ?? ""));
                $meta = $m["image_meta"] ?? [];
                ksort($meta);
                echo "meta ", json_encode($meta), "\n";
            ' "$STATE/body" "$WORDPRESS" "$WP_URL" "$RUN" > "$STATE/w04-$kind.txt"
        fi
        rm -f "$file"
        if [ -n "$missing" ]; then
            ok=no
            log "     $kind: missing $missing"
        fi
    done
    check $ok "W04 JPEG and PNG uploads with every thumbnail size"
}

check_wp_plugin() { # W05
    local ok=no nonce url route=/wp/v2/plugins/classic-editor/classic-editor
    # Leftovers from an interrupted run.
    if [ "$(rest GET "$route")" = 200 ]; then
        rest POST "$route" '{"status":"inactive"}' >/dev/null
        rest DELETE "$route" >/dev/null
    fi
    if [ "$(wp_admin "wp-admin/plugin-install.php?s=classic+editor&tab=search&type=term")" = 200 ] \
        && grep -q 'data-slug="classic-editor"' "$STATE/body"; then
        nonce="$(updates_nonce)"
        if [ "$(wp_admin wp-admin/admin-ajax.php --data "action=install-plugin&slug=classic-editor&_ajax_nonce=$nonce")" = 200 ] \
            && [ "$(json success)" = true ]; then
            url="$(json data.activateUrl)"
            if [ "$(wp_admin "${url#"$WP_URL"/}")" = 302 ] \
                && rest GET "$route" >/dev/null && [ "$(json status)" = active ] \
                && rest POST "$route" '{"status":"inactive"}' >/dev/null && [ "$(json status)" = inactive ] \
                && [ "$(wp_admin wp-admin/admin-ajax.php --data "action=delete-plugin&plugin=classic-editor/classic-editor.php&slug=classic-editor&_ajax_nonce=$nonce")" = 200 ] \
                && [ "$(json success)" = true ] && [ ! -d "$WORDPRESS/wp-content/plugins/classic-editor" ]; then
                ok=yes
            fi
        fi
    fi
    check $ok "W05 plugin from wordpress.org: search, install, activate, deactivate, delete"
}

check_wp_theme() { # W06
    local ok=no nonce url default theme=twentytwenty
    rest GET "/wp/v2/themes&status=active" >/dev/null
    default="$(json 0.stylesheet)"
    wp_admin wp-admin/theme-install.php >/dev/null
    nonce="$(updates_nonce)"
    if [ -d "$WORDPRESS/wp-content/themes/$theme" ]; then
        wp_admin wp-admin/admin-ajax.php --data "action=delete-theme&slug=$theme&_ajax_nonce=$nonce" >/dev/null
    fi
    if [ -n "$default" ] && [ "$(wp_admin wp-admin/admin-ajax.php --data "action=install-theme&slug=$theme&_ajax_nonce=$nonce")" = 200 ] \
        && [ "$(json success)" = true ]; then
        url="$(json data.activateUrl)"
        if [ "$(wp_admin "${url#"$WP_URL"/}")" = 302 ] \
            && rest GET "/wp/v2/themes&status=active" >/dev/null && [ "$(json 0.stylesheet)" = $theme ] \
            && wp_admin wp-admin/themes.php >/dev/null; then
            url="$(html_url "themes\.php\?action=activate&(amp;|#038;)stylesheet=$default&(amp;|#038;)_wpnonce=[0-9a-f]+")"
            if [ -n "$url" ] && [ "$(wp_admin "wp-admin/$url")" = 302 ] \
                && rest GET "/wp/v2/themes&status=active" >/dev/null && [ "$(json 0.stylesheet)" = "$default" ] \
                && [ "$(wp_admin wp-admin/admin-ajax.php --data "action=delete-theme&slug=$theme&_ajax_nonce=$nonce")" = 200 ] \
                && [ "$(json success)" = true ] && [ ! -d "$WORDPRESS/wp-content/themes/$theme" ]; then
                ok=yes
            fi
        fi
    fi
    check $ok "W06 theme from wordpress.org: install, activate, switch back, delete"
}

check_wp_permalinks() { # W07
    local ok=no nonce page_link
    # Like a browser: save the form, then load the screen it redirects to.
    # WordPress rebuilds its rewrite rules when that screen loads.
    wp_admin wp-admin/options-permalink.php >/dev/null
    nonce="$(grep -o 'name="_wpnonce" value="[0-9a-f]*"' "$STATE/body" | head -1 | grep -o '[0-9a-f]\{10\}' || true)"
    if [ -n "$nonce" ] && [ "$(wp_admin wp-admin/options-permalink.php --data-urlencode "_wpnonce=$nonce" \
            --data-urlencode "_wp_http_referer=/wp-admin/options-permalink.php" \
            --data-urlencode "selection=/%postname%/" --data-urlencode "permalink_structure=/%postname%/")" = 302 ] \
        && [ "$(wp_admin "wp-admin/options-permalink.php?settings-updated=true")" = 200 ] \
        && [ "$(rest POST /wp/v2/pages "{\"title\":\"nphp page $RUN\",\"status\":\"publish\",\"content\":\"A page.\"}")" = 201 ]; then
        PAGE_ID="$(json id)"
        page_link="$(json link)"
        rest GET "/wp/v2/posts/$POST_ID" >/dev/null
        POST_LINK="$(json link)"
        if [ "$POST_LINK" = "$WP_URL/nphp-check-$RUN/" ] && [ "$page_link" = "$WP_URL/nphp-page-$RUN/" ] \
            && [ "$(http "$POST_LINK")" = 200 ] && grep -q "zebra$RUN" "$STATE/body" \
            && [ "$(http "$page_link")" = 200 ] && grep -q "nphp page $RUN" "$STATE/body" \
            && [ "$(http "$WP_URL/category/uncategorized/")" = 200 ] \
            && [ "$(http "$WP_URL/wp-json/")" = 200 ] && grep -q '"namespaces"' "$STATE/body" \
            && [ "$(http "$WP_URL/no-such-page-$RUN/")" = 404 ] && grep -q 'nphp reference' "$STATE/body"; then
            ok=yes
        fi
    fi
    check $ok "W07 post-name permalinks: posts, pages, categories, REST, 404"
}

check_wp_comments() { # W08
    local ok=no id text="Nice post $RUN"
    # A visitor with no cookies; a first-time author is held for moderation.
    if [ "$(http "$WP_URL/wp-comments-post.php" --data-urlencode "comment_post_ID=$POST_ID" \
            --data-urlencode "author=Visitor $RUN" --data-urlencode "email=visitor$RUN@example.com" \
            --data-urlencode "comment=$text")" = 302 ] \
        && rest GET "/wp/v2/comments&post=$POST_ID&status=hold" >/dev/null && grep -q "$text" "$STATE/body"; then
        id="$(json 0.id)"
        if [ "$(http "$POST_LINK")" = 200 ] && ! grep -q "$text" "$STATE/body" \
            && [ "$(rest POST "/wp/v2/comments/$id" '{"status":"approved"}')" = 200 ] \
            && [ "$(http "$POST_LINK")" = 200 ] && grep -q "$text" "$STATE/body"; then
            ok=yes
        fi
    fi
    check $ok "W08 comment held for moderation, approved, then shown"
}

check_wp_search() { # W09
    local ok=no
    # The search page also lists recent posts in the theme's own sections, so
    # the results are read from the search's RSS feed, which holds exactly the
    # main query.
    if [ "$(rest POST /wp/v2/posts "{\"title\":\"nphp other $RUN\",\"status\":\"publish\",\"content\":\"Nothing to find.\"}")" = 201 ] \
        && [ "$(http "$WP_URL/?s=zebra$RUN")" = 200 ] && grep -q "nphp check $RUN" "$STATE/body" \
        && [ "$(http "$WP_URL/?s=zebra$RUN&feed=rss2")" = 200 ] \
        && [ "$(grep -c '<item>' "$STATE/body")" = 1 ] && grep -q "<title>nphp check $RUN</title>" "$STATE/body"; then
        ok=yes
    fi
    check $ok "W09 search finds the matching post only"
}

# W10 in two halves. WordPress only schedules a post that is at least a
# minute in the future, so it is scheduled first and checked last.
CRON_POST_ID=""
CRON_DUE=0

schedule_wp_cron() {
    local when
    CRON_DUE=$(($(date +%s) + 65))
    when="$("$PHP" -r 'echo gmdate("Y-m-d\TH:i:s", (int) $argv[1]);' "$CRON_DUE")"
    if [ "$(rest POST /wp/v2/posts "{\"title\":\"nphp future $RUN\",\"status\":\"publish\",\"date_gmt\":\"$when\",\"content\":\"Later.\"}")" = 201 ] \
        && [ "$(json status)" = future ]; then
        CRON_POST_ID="$(json id)"
    fi
}

check_wp_cron() {
    local ok=no wait
    if [ -n "$CRON_POST_ID" ]; then
        wait=$((CRON_DUE - $(date +%s) + 1))
        if [ $wait -gt 0 ]; then
            log "     (waiting ${wait}s for the scheduled post to fall due)"
            sleep $wait
        fi
        for _ in $(seq 1 10); do
            http "$WP_URL/wp-cron.php?doing_wp_cron=$("$PHP" -r 'echo sprintf("%.22F", microtime(true));')" >/dev/null
            rest GET "/wp/v2/posts/$CRON_POST_ID&context=edit" >/dev/null
            if [ "$(json status)" = publish ]; then ok=yes; break; fi
            sleep 1
        done
    fi
    check $ok "W10 WP-Cron publishes a scheduled post"
}

check_wp_site_health() { # W11
    local ok=no critical=""
    if [ "$(wp_admin wp-admin/site-health.php)" = 200 ]; then
        # The page carries the direct tests' results and the URLs of the
        # REST tests; run those as the page's JavaScript would.
        local tests
        tests="$("$PHP" -r '
            preg_match("/var SiteHealth = (\{.*?\});\n/s", file_get_contents($argv[1]), $m);
            $d = json_decode($m[1] ?? "null", true) ?? exit(1);
            foreach ($d["site_status"]["direct"] as $t) {
                if ($t["status"] === "critical") { fwrite(STDERR, "direct:" . $t["test"] . " "); }
            }
            foreach ($d["site_status"]["async"] as $t) {
                echo $t["test"], "\t", implode("\t", array_map(fn ($k, $v) => "$k: $v", array_keys($t["headers"] ?: []), $t["headers"] ?: [])), "\n";
            }
        ' "$STATE/body" 2>"$STATE/critical")" && ok=yes
        critical="$(cat "$STATE/critical")"
        local url headers
        while IFS=$'\t' read -r url headers; do
            [ -n "$url" ] || continue
            local args=(-b "$WP_JAR" -H "X-WP-Nonce: $REST_NONCE")
            [ -n "$headers" ] && args+=(-H "$headers")
            if [ "$(http "$url" "${args[@]}")" != 200 ]; then
                critical+="${url##*/}:status "
            elif [ "$(json status)" = critical ]; then
                critical+="${url##*/} "
            fi
        done <<<"$tests"
    fi
    [ -z "$critical" ] || ok=no
    check $ok "W11 Site Health: no critical issues${critical:+ (critical: $critical)}"
}

check_wp_front_end() { # W12
    local ok=no
    if [ "$(http "$WP_URL/")" = 200 ] && grep -q 'nphp reference' "$STATE/body" \
        && [ "$(http "$POST_LINK")" = 200 ] && grep -q "nphp check $RUN" "$STATE/body" \
        && [ "$(http "$WP_URL/nphp-page-$RUN/")" = 200 ] \
        && [ "$(http "$WP_URL/category/uncategorized/")" = 200 ] && grep -q "nphp check $RUN" "$STATE/body" \
        && [ "$(curl -sS -o "$STATE/body" -w '%{http_code} %{content_type}' "$WP_URL/feed/")" = "200 application/rss+xml; charset=UTF-8" ] \
        && grep -q '<rss' "$STATE/body" && grep -q "nphp check $RUN" "$STATE/body"; then
        ok=yes
    fi
    check $ok "W12 front page, post, page, category archive and RSS feed"
}

# Items left out of this run (WP_SKIP_ITEMS="W04 W05"), reported as SKIP.
WP_SKIP_ITEMS="${WP_SKIP_ITEMS:-}"

skip_item() { # id: true when the item is left out
    case " $WP_SKIP_ITEMS " in *" $1 "*) log "SKIP $1"; return 0 ;; esac
    return 1
}

check_wordpress_admin() {
    RUN="$(date +%s)$RANDOM"
    if ! wp_login; then
        fail "W03-W12 cannot log in as the admin"
        return
    fi
    schedule_wp_cron
    check_wp_editor
    skip_item W04 || check_wp_media
    skip_item W05 || check_wp_plugin
    skip_item W06 || check_wp_theme
    check_wp_permalinks
    check_wp_comments
    check_wp_search
    check_wp_site_health
    check_wp_front_end
    check_wp_cron
}

cmd_check() {
    running "$STATE/nginx.pid" || die "not running; run reference/ref.sh start first"
    check_laravel
    check_wordpress
    check_wordpress_admin
    log "$PASSED passed, $FAILED failed"
    [ "$FAILED" -eq 0 ]
}

# ---- builtin: WordPress on the built-in web server ----
#
# The same WordPress checks with PHP's built-in web server in place of
# nginx and php-fpm, so php and nphp run them the same way: `php -S` (php
# started with -n and only the extensions nphp has) or `nphp -S`, with
# PHP_CLI_SERVER_WORKERS so WordPress can call itself (WP-Cron's spawn,
# Site Health's loopback and REST tests). Each engine gets its own copy of
# WordPress, its own database and its own port; MySQL is the one `start`
# runs. W05 and W06 install a plugin and a theme from wordpress.org, so
# they need the network (WP_SKIP_ITEMS="W05 W06" leaves them out offline).
# Under nphp, W04's uploads are also compared with the last php run.

NPHP="${NPHP:-$HERE/../target/release/nphp}"

builtin_engine_command() { # engine: prints the server command's words, one per line
    case "$1" in
        nphp) printf '%s\n' "$NPHP" ;;
        php)
            printf '%s\n' "$PHP" -n
            # The extensions nphp has that php -n lacks, as shared modules.
            local have wanted name
            have="$("$PHP" -n -m | tr '[:upper:]' '[:lower:]')"
            wanted="$("$NPHP" -m | tr '[:upper:]' '[:lower:]' | grep -v '^\[' | grep -v '^$')"
            local loaded=()
            for name in mysqlnd pdo $wanted; do
                if ! grep -qx "$name" <<<"$have"$'\n'"$(printf '%s\n' "${loaded[@]}")" \
                    && "$PHP" -n "${loaded[@]/#/-dextension=}" -d "extension=$name" -m 2>/dev/null \
                        | tr '[:upper:]' '[:lower:]' | grep -qx "$name"; then
                    loaded+=("$name")
                fi
            done
            printf -- '-dextension=%s\n' "${loaded[@]}"
            ;;
        *) die "builtin: the engine is php or nphp" ;;
    esac
}

# C01: WordPress's scripts from the command line, with the engine (and
# settings) the server ran with: wp-load.php in a script, and wp-cron.php
# running a due event. What they print must also be what php printed (in
# the last `builtin php` run, when there is one).
check_wp_console() { # engine command...
    local ok=no output_file="$STATE/console.txt"
    (cd "$WORDPRESS" && {
        # The scripts don't spawn WP-Cron themselves (DISABLE_WP_CRON),
        # which would take its lock; the lock a page load took is removed.
        "$@" -r '
            define("WP_USE_THEMES", false);
            define("DISABLE_WP_CRON", true);
            require "wp-load.php";
            delete_transient("doing_cron");
            wp_clear_scheduled_hook("nphp_console_event");
            wp_schedule_single_event(time() - 60, "nphp_console_event");
            echo "blog: ", get_option("blogname"), "\n";
            echo "scheduled: ", wp_next_scheduled("nphp_console_event") ? "yes" : "no", "\n";
            echo "home: ", home_url("/"), "\n";
            echo "posts: ", count(get_posts(["numberposts" => 1])), "\n";
        '
        echo "wp-cron.php exit: $("$@" wp-cron.php >/dev/null 2>&1; echo $?)"
        "$@" -r '
            define("WP_USE_THEMES", false);
            define("DISABLE_WP_CRON", true);
            require "wp-load.php";
            echo "after cron, scheduled: ", wp_next_scheduled("nphp_console_event") ? "yes" : "no", "\n";
        '
    }) >"$output_file" 2>&1 || true
    sed -i "s#$WP_URL#WP_URL#g" "$output_file"
    if grep -q '^blog: nphp reference$' "$output_file" && grep -q '^scheduled: yes$' "$output_file" \
        && grep -q '^wp-cron.php exit: 0$' "$output_file" && grep -q '^after cron, scheduled: no$' "$output_file"; then
        ok=yes
    fi
    local php_output
    php_output="${WP_CONSOLE_PHP_OUTPUT:-$(dirname "$STATE")/builtin-php/console.txt}"
    if [ "$output_file" != "$php_output" ] && [ -f "$php_output" ] && ! diff -q "$php_output" "$output_file" >/dev/null; then
        ok=no
        log "     C01: the output differs from php's (diff $php_output $output_file)"
    fi
    check $ok "C01 console: wp-load.php in a script and wp-cron.php from the command line"
}

# W04 under nphp against the last php run (`builtin php` first): every
# size WordPress made has the same dimensions, type and file name, and
# the image metadata is the same. Whether the decoded pixels and the
# files' bytes are the same too is reported apart: they can differ where
# php's libgd does (Ubuntu's and Debian's PHP link the system's libgd
# 2.3.3, whose imagecopyresampled() computes in float where the libgd PHP
# bundles, and nphp, use double; and the JPEG comment names the libjpeg
# API version).
compare_builtin_media() { # php site, nphp site
    local kind same=yes same_pixels=yes same_bytes=yes
    local strip_pixels='s/ pixels=[0-9a-f]*$//'
    for kind in jpeg png; do
        if [ ! -s "$1/w04-$kind.txt" ] || [ ! -s "$2/w04-$kind.txt" ]; then
            log "     W04 $kind: no result to compare (run reference/ref.sh builtin php first)"
            same=no
            continue
        fi
        if ! diff <(grep -v '^bytes ' "$1/w04-$kind.txt" | sed "$strip_pixels") \
            <(grep -v '^bytes ' "$2/w04-$kind.txt" | sed "$strip_pixels") >"$2/w04-$kind.diff"; then
            same=no
            log "     W04 $kind: differs from php (see $2/w04-$kind.diff)"
        fi
        if ! diff <(grep '^size ' "$1/w04-$kind.txt") <(grep '^size ' "$2/w04-$kind.txt") >"$2/w04-$kind-pixels.diff"; then
            same_pixels=no
            log "     W04 $kind: decoded pixels differ from php's for some sizes (see $2/w04-$kind-pixels.diff)"
        fi
        if ! diff <(grep '^bytes ' "$1/w04-$kind.txt") <(grep '^bytes ' "$2/w04-$kind.txt") >/dev/null; then
            same_bytes=no
        fi
    done
    log "     W04 decoded pixels the same as php's: $same_pixels; files byte for byte: $same_bytes"
    check $same "W04 every size and the image metadata as under php"
}

# A fresh copy of WordPress in $2/wordpress with its own database $3, a
# wp-config.php, and a fake sendmail that keeps each message in $2/mail
# (W02's password reset). $1 is the WordPress to copy, $4 the command
# name for the comments.
prepare_wordpress_site() { # source site database command
    local source="$1" site="$2" database="$3" command_name="$4"
    log "WordPress: fresh copy in $site, database $database"
    rm -rf "${site:?}"
    mkdir -p "$site"
    cp -R "$source" "$site/wordpress"
    rm -f "$site/wordpress/wp-config.php"
    sql "DROP DATABASE IF EXISTS $database; CREATE DATABASE $database;
         CREATE USER IF NOT EXISTS '$DB_USER'@'%' IDENTIFIED BY '$DB_PASSWORD';
         GRANT ALL ON $database.* TO '$DB_USER'@'%';"
    "$PHP" -r '
        [, $port, $user, $password, $database, $command_name] = $argv;
        $keys = "";
        foreach (["AUTH_KEY", "SECURE_AUTH_KEY", "LOGGED_IN_KEY", "NONCE_KEY",
                  "AUTH_SALT", "SECURE_AUTH_SALT", "LOGGED_IN_SALT", "NONCE_SALT"] as $k) {
            $keys .= sprintf("define(%s, %s);\n", var_export($k, true), var_export(bin2hex(random_bytes(32)), true));
        }
        echo "<?php\n// Written by reference/ref.sh $command_name.\n",
            "define(\"DB_NAME\", ", var_export($database, true), ");\n",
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
    ' -- "$DB_PORT" "$DB_USER" "$DB_PASSWORD" "$database" "$command_name" > "$site/wordpress/wp-config.php"
    mkdir -p "$site/mail"
    printf '#!/bin/sh\n# Keeps the message mail() sends (reference/ref.sh %s).\ncat > "%s/$(date +%%s%%N).eml"\n' "$command_name" "$site/mail" > "$site/fake-sendmail"
    chmod +x "$site/fake-sendmail"
}

cmd_builtin() {
    local engine="${1:-}"
    [ "$engine" = php ] || [ "$engine" = nphp ] || die "usage: reference/ref.sh builtin php|nphp"
    [ "$engine" = php ] || [ -x "$NPHP" ] || die "no nphp at $NPHP (cargo build --release, or set NPHP)"
    local source="${WP_SOURCE:-$WORDPRESS}"
    [ -f "$source/wp-includes/version.php" ] || die "no WordPress in $source (reference/ref.sh setup, or set WP_SOURCE)"
    mkdir -p "$STATE"
    start_mysql
    local port database
    if [ "$engine" = php ]; then port="${NPHP_REF_PHP_PORT:-8087}"; else port="${NPHP_REF_NPHP_PORT:-8088}"; fi
    database="wp_builtin_$engine"
    local site="${NPHP_REF_SITE_ROOT:-$STATE}/builtin-$engine"
    prepare_wordpress_site "$source" "$site" "$database" builtin
    local mail_dir="$site/mail"
    local server_command=()
    mapfile -t server_command < <(builtin_engine_command "$engine")
    server_command+=(-d "sendmail_path=$site/fake-sendmail")
    log "$engine: serving on http://127.0.0.1:$port (${server_command[*]})"
    (cd "$site/wordpress" && PHP_CLI_SERVER_WORKERS="${PHP_CLI_SERVER_WORKERS:-4}" \
        exec "${server_command[@]}" -S "127.0.0.1:$port" -t "$site/wordpress") \
        >"$site/server.log" 2>&1 &
    local server_pid=$!
    # The checks below write their files here.
    STATE="$site"
    WORDPRESS="$site/wordpress"
    WP_URL="http://127.0.0.1:$port"
    WP_JAR="$STATE/wp-admin-cookies"
    WP_MAIL_DIR="$mail_dir"
    local started=no
    for _ in $(seq 1 60); do
        if curl -s -o /dev/null "$WP_URL/wp-includes/images/blank.gif"; then started=yes; break; fi
        sleep 0.5
    done
    if [ $started = yes ]; then
        check_wordpress
        check_wordpress_admin
    else
        fail "W01 the $engine server did not start (see $site/server.log)"
    fi
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
    if [ $started = yes ]; then
        check_wp_console "${server_command[@]}"
    fi
    if [ "$engine" = nphp ] && [ $started = yes ] && ! skip_item W04 >/dev/null; then
        compare_builtin_media "$(dirname "$site")/builtin-php" "$site"
    fi
    log "$engine: $PASSED passed, $FAILED failed (server log: $site/server.log)"
    [ "$FAILED" -eq 0 ]
}

# ---- console: both apps from the command line ----
#
# The console items, with no web server: WordPress is installed from the
# command line (C02), then C01; the Laravel test app (a fresh copy of
# LARAVEL_SOURCE, by default reference/laravel-app, with its vendor/
# folder, on SQLite) runs artisan's everyday commands (C03-C08). The engine
# is `php -n` with only the extensions nphp has (as `builtin php`) or nphp.
# Each command's output is kept in the site's folder; `console nphp`
# compares C01's output with the last `console php` run's.

check_wp_console_install() { # engine command...
    local ok=no output_file="$STATE/console-install.txt"
    (cd "$WORDPRESS" && "$@" -r '
        [, $url, $password] = $argv;
        define("WP_INSTALLING", true);
        require "wp-load.php";
        require_once ABSPATH . "wp-admin/includes/upgrade.php";
        $result = wp_install("nphp reference", "admin", "admin@example.com", false, "", $password);
        update_option("siteurl", $url);
        update_option("home", $url);
        echo "installed: ", is_blog_installed() ? "yes" : "no", "\n";
        echo "admin: ", get_userdata($result["user_id"])->user_login, "\n";
        echo "password: ", wp_check_password($password, get_userdata($result["user_id"])->user_pass) ? "ok" : "wrong", "\n";
    ' -- "$WP_URL" "$("$PHP" -r 'echo bin2hex(random_bytes(12));')") >"$output_file" 2>&1 || true
    if grep -q '^installed: yes$' "$output_file" && grep -q '^admin: admin$' "$output_file" \
        && grep -q '^password: ok$' "$output_file"; then
        ok=yes
    fi
    check $ok "C02 console: WordPress installed from the command line (wp_install)"
}

# run_artisan name engine command... -- arguments: runs `artisan arguments`
# in the Laravel copy, its output in $STATE/console-<name>.txt; true when
# it exits with 0. (artisan test hands its options to PHPUnit, so it gets
# no --no-interaction.)
run_artisan() {
    local name="$1"
    shift
    local engine_command=()
    while [ "$1" != -- ]; do engine_command+=("$1"); shift; done
    shift
    local interaction_option=(--no-interaction)
    [ "$1" = test ] && interaction_option=()
    (cd "$STATE/laravel" && "${engine_command[@]}" artisan "$@" "${interaction_option[@]}") \
        >>"$STATE/console-$name.txt" 2>&1
}

check_laravel_console() { # engine command...
    local ok output
    ok=no
    output="$STATE/console-about.txt"
    if run_artisan about "$@" -- about && grep -q 'Laravel Version' "$output" \
        && run_artisan about "$@" -- inspire && run_artisan about "$@" -- list && grep -q 'queue:work' "$output"; then
        ok=yes
    fi
    check $ok "C03 artisan about, inspire and list"

    ok=no
    output="$STATE/console-migrate.txt"
    if run_artisan migrate "$@" -- migrate:fresh --seed --force \
        && run_artisan migrate "$@" -- migrate:rollback --force \
        && run_artisan migrate "$@" -- migrate --force \
        && run_artisan migrate "$@" -- migrate:status && grep -q 'create_users_table.*Ran' "$output" \
        && ! grep -q Pending "$output"; then
        ok=yes
    fi
    check $ok "C04 artisan migrate:fresh --seed, migrate:rollback, migrate, migrate:status"

    ok=no
    output="$STATE/console-queue.txt"
    if run_artisan queue "$@" -- visit:queue console-check \
        && run_artisan queue "$@" -- queue:work database --once \
        && run_artisan queue "$@" -- visit:list && grep -qx 'console-check' "$output"; then
        ok=yes
    fi
    check $ok "C05 a job queued from the command line, run by artisan queue:work --once"

    ok=no
    output="$STATE/console-cache.txt"
    if run_artisan cache "$@" -- config:cache && run_artisan cache "$@" -- route:cache \
        && run_artisan cache "$@" -- view:cache && run_artisan cache "$@" -- event:cache \
        && run_artisan cache "$@" -- route:list --path=dashboard && grep -q 'dashboard' "$output" \
        && run_artisan cache "$@" -- optimize:clear; then
        ok=yes
    fi
    check $ok "C06 artisan config:cache, route:cache, view:cache, event:cache, route:list, optimize:clear"

    ok=no
    output="$STATE/console-make.txt"
    if run_artisan make "$@" -- make:controller ConsoleCheckController \
        && run_artisan make "$@" -- make:model ConsoleCheck --migration \
        && [ -f "$STATE/laravel/app/Http/Controllers/ConsoleCheckController.php" ] \
        && [ -f "$STATE/laravel/app/Models/ConsoleCheck.php" ] \
        && run_artisan make "$@" -- migrate --force && grep -q 'create_console_checks_table' "$output"; then
        ok=yes
    fi
    check $ok "C07 artisan make:controller and make:model --migration, then migrate"

    ok=no
    if run_artisan test "$@" -- test; then ok=yes; fi
    check $ok "C08 artisan test: the test app's whole suite (output in $STATE/console-test.txt)"
}

cmd_console() {
    local engine="${1:-}"
    [ "$engine" = php ] || [ "$engine" = nphp ] || die "usage: reference/ref.sh console php|nphp"
    [ "$engine" = php ] || [ -x "$NPHP" ] || die "no nphp at $NPHP (cargo build --release, or set NPHP)"
    local source="${WP_SOURCE:-$WORDPRESS}"
    [ -f "$source/wp-includes/version.php" ] || die "no WordPress in $source (reference/ref.sh setup, or set WP_SOURCE)"
    mkdir -p "$STATE"
    start_mysql
    local site="${NPHP_REF_SITE_ROOT:-$STATE}/console-$engine"
    prepare_wordpress_site "$source" "$site" "wp_console_$engine" console
    prepare_laravel_site "${LARAVEL_SOURCE:-$LARAVEL}" "$site" "http://127.0.0.1:8099"
    local engine_command=()
    mapfile -t engine_command < <(builtin_engine_command "$engine")
    engine_command+=(-d "sendmail_path=$site/fake-sendmail")
    log "$engine: console checks in $site (${engine_command[*]})"
    STATE="$site"
    WORDPRESS="$site/wordpress"
    WP_URL="http://127.0.0.1:8099"
    check_wp_console_install "${engine_command[@]}"
    WP_CONSOLE_PHP_OUTPUT="$(dirname "$site")/console-php/console.txt" \
        check_wp_console "${engine_command[@]}"
    check_laravel_console "${engine_command[@]}"
    log "$engine: $PASSED passed, $FAILED failed (outputs: $site/console-*.txt)"
    [ "$FAILED" -eq 0 ]
}

# ---- fpm: WordPress behind nginx, on php-fpm or nphp fpm ----
#
# The WordPress checks with nginx in front of a FastCGI server: php-fpm
# (started with -n and only the extensions nphp has, as `builtin php`) or
# `nphp fpm`, with the same pool configuration and nginx configuration
# (conf/nginx.conf, conf/fastcgi_params): only the upstream changes. Each
# engine gets its own copy of WordPress, database, socket and port. With
# WP_LATENCY_REQUESTS=N, the front page is then requested N times (the
# bytecode cache warm) and the median and 90th percentile times printed.
# `fpm nphp-cgi` puts `nphp-cgi -b` (php-cgi's FastCGI server, with
# PHP_FCGI_CHILDREN workers and the pool's settings as -d) in its place.

fpm_engine_command() { # engine site: prints the FastCGI server's command words
    case "$1" in
        nphp) printf '%s\n' "$NPHP" fpm --fpm-config "$2/fpm.conf" ;;
        nphp-cgi)
            printf '%s\n' env "PHP_FCGI_CHILDREN=${FPM_WORKERS:-4}" PHP_FCGI_MAX_REQUESTS=0 \
                "$NPHP" cgi -b "$2/php-fpm.sock" -d upload_max_filesize=64M -d post_max_size=64M \
                -d memory_limit=256M -d "sendmail_path=$2/fake-sendmail"
            ;;
        php)
            local word first=yes
            while IFS= read -r word; do
                if [ $first = yes ]; then printf '%s\n' "$PHP_FPM"; first=no; else printf '%s\n' "$word"; fi
            done < <(builtin_engine_command php)
            printf '%s\n' -F --fpm-config "$2/fpm.conf" --prefix "$2"
            ;;
        *) die "fpm: the engine is php, nphp or nphp-cgi" ;;
    esac
}

# The pool both engines run (php-fpm's syntax), with its access log and
# slow log in the site's folder.
write_fpm_pool() { # site command
    cat > "$1/fpm.conf" <<EOF
; Written by reference/ref.sh $2: the same pool for php-fpm and nphp fpm.
[global]
error_log = $1/fpm.log
daemonize = no

[www]
listen = $1/php-fpm.sock
pm = static
pm.max_children = ${FPM_WORKERS:-4}
access.log = $1/fpm-access.log
access.format = "%R - %u %t \"%m %r%Q%q\" %s %f %{mili}d %{kilo}M %C%%"
slowlog = $1/fpm-slow.log
request_slowlog_timeout = 10s
php_admin_value[upload_max_filesize] = 64M
php_admin_value[post_max_size] = 64M
php_admin_value[memory_limit] = 256M
php_admin_value[sendmail_path] = $1/fake-sendmail
EOF
}

# Prints the median and 90th percentile of N requests' times.
measure_latency() { # url count
    local url="$1" count="$2" times_file="$STATE/latency.txt"
    : > "$times_file"
    for _ in $(seq 1 5); do curl -s -o /dev/null "$url"; done
    for _ in $(seq 1 "$count"); do
        curl -s -o /dev/null -w '%{time_total}\n' "$url" >> "$times_file"
    done
    "$PHP" -r '
        $times = array_map("floatval", file($argv[1], FILE_IGNORE_NEW_LINES | FILE_SKIP_EMPTY_LINES));
        sort($times);
        $count = count($times);
        printf("latency of %s: median %.1f ms, p90 %.1f ms over %d requests\n", $argv[2],
            $times[intdiv($count, 2)] * 1000, $times[(int) floor($count * 0.9)] * 1000, $count);
    ' -- "$times_file" "$url"
}

cmd_fpm() {
    local engine="${1:-}"
    [ "$engine" = php ] || [ "$engine" = nphp ] || [ "$engine" = nphp-cgi ] \
        || die "usage: reference/ref.sh fpm php|nphp|nphp-cgi"
    [ "$engine" = php ] || [ -x "$NPHP" ] || die "no nphp at $NPHP (cargo build --release, or set NPHP)"
    local source="${WP_SOURCE:-$WORDPRESS}"
    [ -f "$source/wp-includes/version.php" ] || die "no WordPress in $source (reference/ref.sh setup, or set WP_SOURCE)"
    mkdir -p "$STATE"
    start_mysql
    local port
    case "$engine" in
        php) port="${NPHP_REF_FPM_PHP_PORT:-8089}" ;;
        nphp) port="${NPHP_REF_FPM_NPHP_PORT:-8090}" ;;
        *) port="${NPHP_REF_FPM_CGI_PORT:-8094}" ;;
    esac
    local site="${NPHP_REF_SITE_ROOT:-$STATE}/fpm-$engine"
    prepare_wordpress_site "$source" "$site" "wp_fpm_${engine//-/_}" fpm
    write_fpm_pool "$site" fpm
    local server_command=()
    mapfile -t server_command < <(fpm_engine_command "$engine" "$site")
    log "$engine: FastCGI on $site/php-fpm.sock (${server_command[*]})"
    ("${server_command[@]}") >"$site/server.log" 2>&1 &
    local server_pid=$!
    wait_for "$engine's FastCGI server" test -S "$site/php-fpm.sock"
    STATE="$site" WORDPRESS="$site/wordpress" WP_PORT="$port" LARAVEL_PORT="$((port + 100))" \
        render_nginx
    "$NGINX" -p "$site" -c "$site/nginx.conf" -e "$site/nginx-error.log"
    wait_for nginx running "$site/nginx.pid"
    log "$engine: nginx on http://127.0.0.1:$port"
    STATE="$site"
    WORDPRESS="$site/wordpress"
    WP_URL="http://127.0.0.1:$port"
    WP_JAR="$STATE/wp-admin-cookies"
    WP_MAIL_DIR="$site/mail"
    check_wordpress
    check_wordpress_admin
    if [ -n "${WP_LATENCY_REQUESTS:-}" ]; then
        measure_latency "$WP_URL/" "$WP_LATENCY_REQUESTS"
    fi
    kill "$(cat "$site/nginx.pid")" 2>/dev/null || true
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
    log "$engine: $PASSED passed, $FAILED failed (logs: $site/server.log, $site/nginx-error.log)"
    [ "$FAILED" -eq 0 ]
}

# ---- serve: WordPress on nphp serve ----
#
# The WordPress checks with `nphp serve` alone, no nginx: its HTTP/1.1
# server sends the static files and runs the scripts on its worker pool
# (the same pool and bytecode cache as `nphp fpm`), with the same PHP
# settings as `fpm`'s pool. WordPress's cron and Site Health call the site
# from inside a request (W10, W11): the pool must not wait for itself.
# With WP_LATENCY_REQUESTS=N, the front page is then timed as in `fpm`.

cmd_serve() {
    [ -x "$NPHP" ] || die "no nphp at $NPHP (cargo build --release, or set NPHP)"
    local source="${WP_SOURCE:-$WORDPRESS}"
    [ -f "$source/wp-includes/version.php" ] || die "no WordPress in $source (reference/ref.sh setup, or set WP_SOURCE)"
    mkdir -p "$STATE"
    start_mysql
    local port="${NPHP_REF_SERVE_PORT:-8091}"
    local site="${NPHP_REF_SITE_ROOT:-$STATE}/serve-nphp"
    prepare_wordpress_site "$source" "$site" wp_serve_nphp serve
    local server_command=("$NPHP" serve --listen "127.0.0.1:$port" --root "$site/wordpress"
        --workers "${SERVE_WORKERS:-4}" -d upload_max_filesize=64M -d post_max_size=64M
        -d memory_limit=256M -d "sendmail_path=$site/fake-sendmail")
    log "nphp: serving on http://127.0.0.1:$port (${server_command[*]})"
    ("${server_command[@]}") >"$site/server.log" 2>&1 &
    local server_pid=$!
    STATE="$site"
    WORDPRESS="$site/wordpress"
    WP_URL="http://127.0.0.1:$port"
    WP_JAR="$STATE/wp-admin-cookies"
    WP_MAIL_DIR="$site/mail"
    local started=no
    for _ in $(seq 1 60); do
        if curl -s -o /dev/null "$WP_URL/wp-includes/images/blank.gif"; then started=yes; break; fi
        sleep 0.5
    done
    if [ $started = yes ]; then
        check_wordpress
        check_wordpress_admin
        if [ -n "${WP_LATENCY_REQUESTS:-}" ]; then
            measure_latency "$WP_URL/" "$WP_LATENCY_REQUESTS"
        fi
    else
        fail "W01 nphp serve did not start (see $site/server.log)"
    fi
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
    log "nphp serve: $PASSED passed, $FAILED failed (server log: $site/server.log)"
    [ "$FAILED" -eq 0 ]
}

# ---- browser: WordPress and Laravel in Chromium, behind nginx ----
#
# The Playwright suite in tests/browser (W01-W12 and the Laravel items a
# browser sees) against php-fpm or nphp fpm behind nginx, with the server
# blocks of conf/nginx-wordpress.conf and conf/nginx-laravel.conf. Each
# engine gets a fresh WordPress (its own database) and a fresh copy of the
# Laravel test app (LARAVEL_SOURCE, by default reference/laravel-app; it
# needs its vendor/ folder) on SQLite. W05 and W06 reach wordpress.org:
# NPHP_BROWSER_NETWORK=1 runs them. The suite needs Node.js:
# `npm ci && npx playwright install chromium` in tests/browser first.

# A fresh copy of the Laravel test app in $2/laravel, in production mode on
# SQLite, migrated. Its .env is written from .env.example (the source's own
# .env is never copied).
prepare_laravel_site() { # source site url
    local source="$1" site="$2" url="$3"
    [ -f "$source/artisan" ] && [ -d "$source/vendor" ] || die "no Laravel app with vendor/ in $source (set LARAVEL_SOURCE)"
    log "Laravel: fresh copy of $source in $site/laravel"
    rm -rf "${site:?}/laravel"
    mkdir -p "$site/laravel"
    tar -C "$source" --exclude=./.env --exclude=./node_modules --exclude='./storage/logs/*' \
        --exclude='./storage/framework/sessions/*' --exclude='./storage/framework/views/*' \
        --exclude='./storage/framework/cache/data/*' --exclude=./database/database.sqlite \
        -cf - . | tar -C "$site/laravel" -xf -
    sed -e "s|^APP_URL=.*|APP_URL=$url|" -e "s|^APP_ENV=.*|APP_ENV=production|" \
        -e "s|^APP_DEBUG=.*|APP_DEBUG=false|" -e "s|^DB_CONNECTION=.*|DB_CONNECTION=sqlite|" \
        "$site/laravel/.env.example" > "$site/laravel/.env"
    touch "$site/laravel/database/database.sqlite"
    (
        cd "$site/laravel"
        "$PHP" artisan key:generate --force --no-interaction --quiet
        "$PHP" artisan migrate --force --no-interaction --quiet
    ) || die "the Laravel copy could not be prepared"
}

cmd_browser() {
    local engine="${1:-}"
    [ "$engine" = php ] || [ "$engine" = nphp ] || die "usage: reference/ref.sh browser php|nphp"
    [ "$engine" = php ] || [ -x "$NPHP" ] || die "no nphp at $NPHP (cargo build --release, or set NPHP)"
    local source="${WP_SOURCE:-$WORDPRESS}"
    [ -f "$source/wp-includes/version.php" ] || die "no WordPress in $source (reference/ref.sh setup, or set WP_SOURCE)"
    local suite="$HERE/../tests/browser"
    [ -d "$suite/node_modules/@playwright/test" ] \
        || die "the browser suite isn't installed: cd tests/browser && npm ci && npx playwright install chromium"
    mkdir -p "$STATE"
    start_mysql
    local port
    if [ "$engine" = php ]; then port="${NPHP_REF_BROWSER_PHP_PORT:-8095}"; else port="${NPHP_REF_BROWSER_NPHP_PORT:-8096}"; fi
    local laravel_port=$((port + 100))
    local site="${NPHP_REF_SITE_ROOT:-$STATE}/browser-$engine"
    prepare_wordpress_site "$source" "$site" "wp_browser_$engine" browser
    prepare_laravel_site "${LARAVEL_SOURCE:-$LARAVEL}" "$site" "http://127.0.0.1:$laravel_port"
    write_fpm_pool "$site" browser
    local server_command=()
    mapfile -t server_command < <(fpm_engine_command "$engine" "$site")
    log "$engine: FastCGI on $site/php-fpm.sock (${server_command[*]})"
    ("${server_command[@]}") >"$site/server.log" 2>&1 &
    local server_pid=$!
    wait_for "$engine's FastCGI server" test -S "$site/php-fpm.sock"
    STATE="$site" WORDPRESS="$site/wordpress" LARAVEL="$site/laravel" WP_PORT="$port" \
        LARAVEL_PORT="$laravel_port" render_nginx
    "$NGINX" -p "$site" -c "$site/nginx.conf" -e "$site/nginx-error.log"
    wait_for nginx running "$site/nginx.pid"
    log "$engine: WordPress on http://127.0.0.1:$port, Laravel on http://127.0.0.1:$laravel_port"
    local status=0
    (
        cd "$suite"
        NPHP_BROWSER_WP_URL="http://127.0.0.1:$port" \
            NPHP_BROWSER_LARAVEL_URL="http://127.0.0.1:$laravel_port" \
            "${NPX:-npx}" playwright test --output "$site/playwright-results"
    ) 2>&1 | tee "$site/browser.log" || status=$?
    kill "$(cat "$site/nginx.pid")" 2>/dev/null || true
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
    log "$engine: browser suite $(grep -Eo '[0-9]+ (passed|failed|skipped|flaky)' "$site/browser.log" | paste -sd ' ' -) (log: $site/browser.log, server log: $site/server.log)"
    return $status
}

# ---- concurrency: parallel logins, uploads and sessions ----
#
# tools/concurrency_check.py against WordPress and the Laravel test app,
# fresh copies as in `browser`: on php-fpm or nphp fpm behind nginx, or on
# `nphp serve` alone (WordPress on one server, Laravel through a router on
# a second). Each check sends 8 requests at once (CONCURRENCY_CLIENTS):
# logins, REST media uploads and one PHP session changed by every client
# (the files handler's lock) on WordPress; registrations and 1 MB uploads
# on Laravel. The results are written to concurrency.json in the site's
# folder; with php's run already done, nphp's are compared with it.

write_session_counter() { # wordpress folder
    cat > "$1/nphp-session-counter.php" <<'EOF'
<?php
// Written by reference/ref.sh concurrency: the session's file is locked
// while the script runs, so parallel requests count one at a time.
session_start();
$_SESSION['count'] = ($_SESSION['count'] ?? 0) + 1;
usleep(100000);
echo $_SESSION['count'];
EOF
}

cmd_concurrency() {
    local engine="${1:-}"
    case "$engine" in php|nphp|nphp-serve) ;; *) die "usage: reference/ref.sh concurrency php|nphp|nphp-serve" ;; esac
    [ "$engine" = php ] || [ -x "$NPHP" ] || die "no nphp at $NPHP (cargo build --release, or set NPHP)"
    local source="${WP_SOURCE:-$WORDPRESS}"
    [ -f "$source/wp-includes/version.php" ] || die "no WordPress in $source (reference/ref.sh setup, or set WP_SOURCE)"
    mkdir -p "$STATE"
    start_mysql
    local port
    case "$engine" in
        php) port="${NPHP_REF_CONCURRENCY_PHP_PORT:-8097}" ;;
        nphp) port="${NPHP_REF_CONCURRENCY_NPHP_PORT:-8098}" ;;
        *) port="${NPHP_REF_CONCURRENCY_SERVE_PORT:-8099}" ;;
    esac
    local laravel_port=$((port + 100))
    local site="${NPHP_REF_SITE_ROOT:-$STATE}/concurrency-$engine"
    prepare_wordpress_site "$source" "$site" "wp_concurrency_${engine//-/_}" concurrency
    prepare_laravel_site "${LARAVEL_SOURCE:-$LARAVEL}" "$site" "http://127.0.0.1:$laravel_port"
    write_session_counter "$site/wordpress"
    mkdir -p "$site/sessions"
    local server_pid laravel_pid=""
    if [ "$engine" = nphp-serve ]; then
        printf '%s\n' '<?php' \
            '// Written by reference/ref.sh concurrency: Laravel'"'"'s front controller.' \
            '$public_path = __DIR__ . "/laravel/public";' \
            '$uri = urldecode(parse_url($_SERVER["REQUEST_URI"], PHP_URL_PATH) ?? "");' \
            'if ($uri !== "/" && file_exists($public_path . $uri)) { return false; }' \
            'require $public_path . "/index.php";' > "$site/laravel-router.php"
        local php_options=(-d upload_max_filesize=64M -d post_max_size=64M -d memory_limit=256M
            -d "sendmail_path=$site/fake-sendmail" -d "session.save_path=$site/sessions")
        ("$NPHP" serve --listen "127.0.0.1:$port" --root "$site/wordpress" --workers "${SERVE_WORKERS:-4}" \
            "${php_options[@]}") >"$site/server.log" 2>&1 &
        server_pid=$!
        ("$NPHP" serve --listen "127.0.0.1:$laravel_port" --root "$site/laravel/public" \
            --router "$site/laravel-router.php" --workers "${SERVE_WORKERS:-4}" "${php_options[@]}") \
            >"$site/laravel-server.log" 2>&1 &
        laravel_pid=$!
        wait_for "nphp serve" curl -s -o /dev/null "http://127.0.0.1:$port/wp-includes/images/blank.gif"
        wait_for "nphp serve (Laravel)" curl -s -o /dev/null "http://127.0.0.1:$laravel_port/up"
    else
        write_fpm_pool "$site" concurrency
        printf 'php_admin_value[session.save_path] = %s\n' "$site/sessions" >> "$site/fpm.conf"
        local server_command=()
        mapfile -t server_command < <(fpm_engine_command "$engine" "$site")
        log "$engine: FastCGI on $site/php-fpm.sock (${server_command[*]})"
        ("${server_command[@]}") >"$site/server.log" 2>&1 &
        server_pid=$!
        wait_for "$engine's FastCGI server" test -S "$site/php-fpm.sock"
        STATE="$site" WORDPRESS="$site/wordpress" LARAVEL="$site/laravel" WP_PORT="$port" \
            LARAVEL_PORT="$laravel_port" render_nginx
        "$NGINX" -p "$site" -c "$site/nginx.conf" -e "$site/nginx-error.log"
        wait_for nginx running "$site/nginx.pid"
    fi
    log "$engine: WordPress on http://127.0.0.1:$port, Laravel on http://127.0.0.1:$laravel_port"
    STATE="$site"
    WP_URL="http://127.0.0.1:$port"
    wp_install
    local status=0
    "${PYTHON:-python3}" -I "$HERE/../tools/concurrency_check.py" --wp-url "$WP_URL" --wp-user "$WP_ADMIN" \
        --wp-password-file "$site/wp-admin-password" --laravel-url "http://127.0.0.1:$laravel_port" \
        --parallel "${CONCURRENCY_CLIENTS:-8}" --result-file "$site/concurrency.json" \
        2>&1 | tee "$site/concurrency.log" || status=$?
    [ -f "$site/nginx.pid" ] && kill "$(cat "$site/nginx.pid")" 2>/dev/null || true
    kill "$server_pid" $laravel_pid 2>/dev/null || true
    wait "$server_pid" $laravel_pid 2>/dev/null || true
    local php_result
    php_result="$(dirname "$site")/concurrency-php/concurrency.json"
    if [ "$engine" != php ] && [ -f "$php_result" ]; then
        if diff "$php_result" "$site/concurrency.json" >"$site/concurrency.diff"; then
            log "$engine: the same results as php-fpm"
        else
            log "$engine: the results differ from php-fpm's (diff in $site/concurrency.diff)"
            status=1
        fi
    fi
    log "$engine: concurrency checks done (log: $site/concurrency.log, server log: $site/server.log)"
    return $status
}

# ---- soak: sustained mixed load, errors and memory ----
#
# tools/soak_test.py against WordPress, then against the Laravel test app
# (SOAK_APPS), each on a freshly started server: php-fpm or nphp fpm
# behind nginx, or nphp serve alone (Laravel through a router). For
# SOAK_DURATION seconds (1800 by default) SOAK_CLIENTS clients (8) loop
# over a mix of pages, logged-in admin pages, comments, wp-cron, sessions,
# registrations, logins and uploads, and the server's resident memory (the
# process and its children) is sampled every 5 seconds. A run passes with
# no error and no memory growth after the warm-up (see the tool's
# docstring). The results are in soak-<app>.json in the site's folder.
# With SOAK_SPEED_REQUESTS=N each main page is first timed N times, one
# request at a time; `speed` does only that (SPEED_REQUESTS, 30), and its
# php-noopcache engine is php-fpm with opcache.enable=0.

start_soak_server() { # engine site app port: starts the server, sets SOAK_SERVER_PID
    local engine="$1" site="$2" app="$3" port="$4"
    if [ "$engine" = nphp-serve ]; then
        local root="$site/wordpress" router_options=()
        if [ "$app" = laravel ]; then
            root="$site/laravel/public"
            router_options=(--router "$site/laravel-router.php")
        fi
        ("$NPHP" serve --listen "127.0.0.1:$port" --root "$root" "${router_options[@]}" \
            --workers "${SERVE_WORKERS:-4}" --quiet -d upload_max_filesize=64M -d post_max_size=64M \
            -d memory_limit=256M -d "sendmail_path=$site/fake-sendmail") >"$site/server-$app.log" 2>&1 &
        SOAK_SERVER_PID=$!
        local probe_path=/wp-includes/images/blank.gif
        [ "$app" = laravel ] && probe_path=/up
        wait_for "nphp serve" curl -s -o /dev/null "http://127.0.0.1:$port$probe_path"
        return
    fi
    write_fpm_pool "$site" soak
    local server_command=()
    if [ "$engine" = php-noopcache ]; then
        mapfile -t server_command < <(fpm_engine_command php "$site")
        server_command+=(-d opcache.enable=0)
    else
        mapfile -t server_command < <(fpm_engine_command "$engine" "$site")
    fi
    log "$engine: FastCGI on $site/php-fpm.sock (${server_command[*]})"
    rm -f "$site/php-fpm.sock"
    ("${server_command[@]}") >"$site/server-$app.log" 2>&1 &
    SOAK_SERVER_PID=$!
    wait_for "$engine's FastCGI server" test -S "$site/php-fpm.sock"
    local wp_port="$port" laravel_port="$port"
    if [ "$app" = laravel ]; then wp_port=$((port + 100)); else laravel_port=$((port + 100)); fi
    STATE="$site" WORDPRESS="$site/wordpress" LARAVEL="$site/laravel" WP_PORT="$wp_port" \
        LARAVEL_PORT="$laravel_port" render_nginx
    "$NGINX" -p "$site" -c "$site/nginx.conf" -e "$site/nginx-error.log"
    wait_for nginx running "$site/nginx.pid"
}

stop_soak_server() { # site
    if [ -f "$1/nginx.pid" ]; then
        kill "$(cat "$1/nginx.pid")" 2>/dev/null || true
        for _ in $(seq 1 20); do running "$1/nginx.pid" || break; sleep 0.5; done
    fi
    kill "$SOAK_SERVER_PID" 2>/dev/null || true
    wait "$SOAK_SERVER_PID" 2>/dev/null || true
}

cmd_soak() {
    local engine="${1:-}"
    case "$engine" in php|php-noopcache|nphp|nphp-serve) ;;
        *) die "usage: reference/ref.sh soak|speed php|php-noopcache|nphp|nphp-serve" ;; esac
    [ "${engine%-noopcache}" = php ] || [ -x "$NPHP" ] || die "no nphp at $NPHP (cargo build --release, or set NPHP)"
    local source="${WP_SOURCE:-$WORDPRESS}"
    [ -f "$source/wp-includes/version.php" ] || die "no WordPress in $source (reference/ref.sh setup, or set WP_SOURCE)"
    mkdir -p "$STATE"
    start_mysql
    local port
    case "$engine" in
        php) port="${NPHP_REF_SOAK_PHP_PORT:-8110}" ;;
        php-noopcache) port="${NPHP_REF_SOAK_NOOPCACHE_PORT:-8113}" ;;
        nphp) port="${NPHP_REF_SOAK_NPHP_PORT:-8111}" ;;
        *) port="${NPHP_REF_SOAK_SERVE_PORT:-8112}" ;;
    esac
    local site="${NPHP_REF_SITE_ROOT:-$STATE}/soak-$engine"
    local status=0 app
    for app in ${SOAK_APPS:-wordpress laravel}; do
        local app_options=()
        if [ "$app" = wordpress ]; then
            prepare_wordpress_site "$source" "$site" "wp_soak_${engine//-/_}" soak
            app_options=(--wp-url "http://127.0.0.1:$port" --wp-user "$WP_ADMIN"
                --wp-password-file "$site/wp-admin-password")
        elif [ "$app" = laravel ]; then
            mkdir -p "$site"
            prepare_laravel_site "${LARAVEL_SOURCE:-$LARAVEL}" "$site" "http://127.0.0.1:$port"
            if [ "${SOAK_LARAVEL_DB:-mysql}" = mysql ]; then
                # SQLite under 8 concurrent writers answers "database is
                # locked" now and then on any engine (a deferred transaction
                # that must upgrade its lock fails at once); production runs
                # on a server database.
                local laravel_database="laravel_soak_${engine//-/_}"
                sql "DROP DATABASE IF EXISTS $laravel_database; CREATE DATABASE $laravel_database;
                     GRANT ALL ON $laravel_database.* TO '$DB_USER'@'%';"
                sed -i -e 's|^DB_CONNECTION=.*|DB_CONNECTION=mysql|' -e "s|^# DB_HOST=.*|DB_HOST=127.0.0.1|" \
                    -e "s|^# DB_PORT=.*|DB_PORT=$DB_PORT|" -e "s|^# DB_DATABASE=.*|DB_DATABASE=$laravel_database|" \
                    -e "s|^# DB_USERNAME=.*|DB_USERNAME=$DB_USER|" -e "s|^# DB_PASSWORD=.*|DB_PASSWORD=$DB_PASSWORD|" \
                    "$site/laravel/.env"
                (cd "$site/laravel" && "$PHP" artisan migrate --force --no-interaction --quiet) \
                    || die "the Laravel copy could not be migrated on MySQL"
            fi
            printf '%s\n' '<?php' \
                '// Written by reference/ref.sh soak: Laravel'"'"'s front controller.' \
                '$public_path = __DIR__ . "/laravel/public";' \
                '$uri = urldecode(parse_url($_SERVER["REQUEST_URI"], PHP_URL_PATH) ?? "");' \
                'if ($uri !== "/" && file_exists($public_path . $uri)) { return false; }' \
                'require $public_path . "/index.php";' > "$site/laravel-router.php"
            app_options=(--laravel-url "http://127.0.0.1:$port")
        else
            die "soak: SOAK_APPS lists wordpress and laravel"
        fi
        start_soak_server "$engine" "$site" "$app" "$port"
        log "$engine: $app on http://127.0.0.1:$port for ${SOAK_DURATION:-1800} s, server pid $SOAK_SERVER_PID"
        if [ "$app" = wordpress ]; then
            (STATE="$site" WP_URL="http://127.0.0.1:$port" wp_install)
        fi
        "${PYTHON:-python3}" -I "$HERE/../tools/soak_test.py" --app "$app" "${app_options[@]}" \
            --concurrency "${SOAK_CLIENTS:-8}" --duration "${SOAK_DURATION:-1800}" \
            --speed-requests "${SOAK_SPEED_REQUESTS:-0}" \
            --memory-pid "$SOAK_SERVER_PID" --result-file "$site/soak-$app.json" \
            2>&1 | tee "$site/soak-$app.log" || status=$?
        stop_soak_server "$site"
    done
    log "$engine: soak done (logs: $site/soak-*.log, results: $site/soak-*.json)"
    return $status
}

# ---- artisan-serve: Laravel's `php artisan serve` on php or nphp ----
#
# A fresh copy of the Laravel skeleton (LARAVEL_SKELETON, by default
# corpus/laravel) served by `artisan serve` run with the engine: Laravel
# starts `PHP_BINARY -S host:port server.php`, so under nphp it is
# `nphp -S` that answers. The answers to a few requests (status, content
# type, the start of the body) must be php's; with
# PHP_CLI_SERVER_WORKERS (set below) the server runs workers.

cmd_artisan_serve() {
    local engine="${1:-}"
    [ "$engine" = php ] || [ "$engine" = nphp ] || die "usage: reference/ref.sh artisan-serve php|nphp"
    local skeleton="${LARAVEL_SKELETON:-$HERE/../corpus/laravel}"
    [ -f "$skeleton/artisan" ] && [ -d "$skeleton/vendor" ] || die "no Laravel skeleton in $skeleton (set LARAVEL_SKELETON)"
    local engine_binary="$PHP"
    [ "$engine" = nphp ] && engine_binary="$NPHP"
    local port
    if [ "$engine" = php ]; then port="${NPHP_REF_ARTISAN_PHP_PORT:-8092}"; else port="${NPHP_REF_ARTISAN_NPHP_PORT:-8093}"; fi
    local site="${NPHP_REF_SITE_ROOT:-$STATE}/artisan-serve-$engine"
    log "Laravel: fresh copy of $skeleton in $site"
    rm -rf "${site:?}"
    mkdir -p "$site"
    cp -R "$skeleton" "$site/laravel"
    (
        cd "$site/laravel"
        [ -f .env ] || cp .env.example .env
        sed -i -e 's/^DB_CONNECTION=.*/DB_CONNECTION=sqlite/' -e 's/^APP_DEBUG=.*/APP_DEBUG=false/' .env
        rm -f database/database.sqlite
        touch database/database.sqlite
        "$engine_binary" artisan key:generate --force --no-interaction >/dev/null
        "$engine_binary" artisan migrate --force --no-interaction >/dev/null
    ) || die "Laravel could not be prepared with $engine"
    log "$engine: php artisan serve on http://127.0.0.1:$port"
    (cd "$site/laravel" && PHP_CLI_SERVER_WORKERS="${PHP_CLI_SERVER_WORKERS:-4}" \
        exec "$engine_binary" artisan serve --host=127.0.0.1 --port="$port" --no-reload) \
        >"$site/server.log" 2>&1 &
    local server_pid=$!
    STATE="$site"
    local url="http://127.0.0.1:$port" started=no
    for _ in $(seq 1 60); do
        if curl -s -o /dev/null "$url/favicon.ico"; then started=yes; break; fi
        sleep 0.5
    done
    local answers="$site/answers.txt" path
    : > "$answers"
    if [ $started = yes ]; then
        for path in / /up /favicon.ico /robots.txt /missing-page "/?a=1&b[]=2"; do
            curl -sS -o "$site/body" -w "$path %{http_code} %{content_type}" "$url$path" >> "$answers"
            printf ' %s\n' "$(head -c 200 "$site/body" | tr -d '\r\n' | sed -E 's/[0-9]+ ?ms//g; s/[0-9]{2}:[0-9]{2}:[0-9]{2}//g' | head -c 60)" >> "$answers"
        done
        curl -sS -o "$site/body" -w "HEAD / %{http_code}\n" -I "$url/" >> "$answers"
        curl -sS -o "$site/body" -w "POST /up %{http_code}\n" --data 'x=1' "$url/up" >> "$answers"
        check yes "A01 artisan serve started with $engine"
        local ok=yes
        grep -q '^/ 200 text/html' "$answers" || ok=no
        grep -q '^/up 200 text/html' "$answers" || ok=no
        grep -q '^/missing-page 404 ' "$answers" || ok=no
        check $ok "A02 the welcome page, /up and a 404"
        local php_answers
        php_answers="$(dirname "$site")/artisan-serve-php/answers.txt"
        if [ "$engine" = nphp ] && [ -f "$php_answers" ]; then
            if diff "$php_answers" "$answers" >"$site/answers.diff"; then
                check yes "A03 the same answers as php artisan serve"
            else
                check no "A03 the same answers as php artisan serve (diff in $site/answers.diff)"
            fi
        fi
    else
        fail "A01 artisan serve did not start with $engine (see $site/server.log)"
    fi
    pkill -P "$server_pid" 2>/dev/null || true
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
    log "$engine: $PASSED passed, $FAILED failed (server log: $site/server.log)"
    [ "$FAILED" -eq 0 ]
}

case "${1:-}" in
    builtin) cmd_builtin "${2:-}" ;;
    fpm) cmd_fpm "${2:-}" ;;
    serve) cmd_serve ;;
    artisan-serve) cmd_artisan_serve "${2:-}" ;;
    browser) cmd_browser "${2:-}" ;;
    concurrency) cmd_concurrency "${2:-}" ;;
    setup) cmd_setup ;;
    start) cmd_start ;;
    stop) cmd_stop ;;
    status) cmd_status ;;
    check) cmd_check ;;
    reset) cmd_reset ;;
    soak) cmd_soak "${2:-}" ;;
    console) cmd_console "${2:-}" ;;
    speed) SOAK_DURATION=0 SOAK_SPEED_REQUESTS="${SPEED_REQUESTS:-30}" cmd_soak "${2:-}" ;;
    *) sed -n '2,42p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
