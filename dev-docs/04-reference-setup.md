# The reference setup

nphp is always compared with real PHP. The reference setup is real PHP
serving the two first-goal applications, exactly as a production server
would:

- **WordPress 7.1.5**, unmodified;
- the **Laravel test app** in `reference/laravel-app/` (Laravel 13, see
  below);
- served by **php-fpm 8.5** behind **nginx**, with **MySQL 8**.

The acceptance checklists ([Laravel](02-laravel-acceptance.md),
[WordPress](03-wordpress-acceptance.md)) must pass here first. Later, the
same apps and the same checks run with nphp in place of php-fpm.

Everything runs as your own user: nothing needs root, and no system
service (including any MySQL or nginx you already run) is touched.

## Install the tools

| Tool | Notes |
|---|---|
| PHP 8.5 CLI and php-fpm 8.5 | with the extensions listed below |
| nginx | any recent version |
| MySQL server and client | 8.0 or newer |
| Composer, curl, tar, sha1sum | |

On Ubuntu/Debian, with the [ondrej/php PPA](https://launchpad.net/~ondrej/+archive/ubuntu/php)
added (see [01-how-to-start.md](01-how-to-start.md)):

```bash
sudo apt install php8.5-cli php8.5-fpm php8.5-mysql php8.5-sqlite3 php8.5-curl php8.5-xml php8.5-mbstring php8.5-intl php8.5-zip php8.5-gd nginx mysql-server mysql-client composer
```

You don't need the system nginx, php-fpm or MySQL services to be running:
the setup starts its own copies. If you like, turn the system ones off with
`sudo systemctl disable --now nginx php8.5-fpm mysql`.

On macOS with Homebrew, `brew install php nginx mysql composer`, then tell
the script the binary names:

```bash
export PHP=php PHP_FPM=php-fpm
```

`ref.sh setup` checks that both the PHP CLI and php-fpm load every
extension WordPress and Laravel need, and names any that are missing.

## Use it

```bash
reference/ref.sh setup
```

Run once. It downloads WordPress 7.1.5 into `reference/wordpress/`
(checking its SHA-1), writes its `wp-config.php`, and installs the Laravel
test app's dependencies from its `composer.lock`.

```bash
reference/ref.sh start
```

starts MySQL, php-fpm and nginx:

| What | Address |
|---|---|
| WordPress | http://127.0.0.1:8086 |
| Laravel test app | http://127.0.0.1:8085 |
| MySQL | 127.0.0.1:3386, user `nphp`, password `nphp` |

```bash
reference/ref.sh check
```

runs the acceptance checks for every item of both checklists and prints
`PASS` or `FAIL` for each. It takes about a minute and a half, most of it
waiting for a scheduled post to fall due (W10), and needs internet access
for the wordpress.org items (W05, W06, W11). It can be run again and again:
each run creates its own posts, and the plugin and theme it installs are
deleted again.

On a fresh database it installs WordPress through the install wizard (item
W01); the admin user is `admin`, and its random password is saved in
`/tmp/nphp-ref-<your uid>/wp-admin-password`. Later checks switch the
site to "Post name" permalinks (W07).

```bash
reference/ref.sh builtin php
reference/ref.sh builtin nphp
```

run WordPress's checks on PHP's built-in web server instead, under php and
under nphp, each on a fresh copy of WordPress and a fresh database (see
[03-wordpress-acceptance.md](03-wordpress-acceptance.md#running-the-checklist-on-the-built-in-web-server)).
Only MySQL needs to be running for them.

```bash
reference/ref.sh stop
```

stops everything. `reference/ref.sh status` shows what is running, and
`reference/ref.sh reset` stops everything and deletes all state, so the
next `start` begins with empty databases.

### Where things are

- `reference/ref.sh`: the script; the pinned WordPress version and its
  checksum are at its top.
- `reference/conf/`: the nginx and php-fpm configuration templates.
- `reference/laravel-app/`: the Laravel test app (in Git).
- `reference/wordpress/`: WordPress (downloaded, ignored by Git).
- `/tmp/nphp-ref-<your uid>/`: the state: MySQL data, sockets, pid files
  and every log (`nginx-error.log`, `php-fpm.log`, `php-errors.log`,
  `mysqld.log`). It lives in `/tmp` because Ubuntu's AppArmor profile
  only lets `mysqld` write there, and because socket paths must stay
  short. MySQL runs without binary logs (`--disable-log-bin`): nothing
  replicates from it, and `/tmp` is often small. A reboot clears it; `start` then recreates the databases, and
  `check` reinstalls WordPress.

### Settings

Set these environment variables to change the defaults:

| Variable | Default |
|---|---|
| `NPHP_REF_STATE` | `/tmp/nphp-ref-<uid>` |
| `NPHP_REF_WP_PORT` | `8086` |
| `NPHP_REF_LARAVEL_PORT` | `8085` |
| `NPHP_REF_DB_PORT` | `3386` |
| `PHP`, `PHP_FPM`, `NGINX`, `MYSQLD`, `MYSQL`, `COMPOSER` | `php8.5`, `php-fpm8.5`, `nginx`, `mysqld`, `mysql`, `composer` |

## The Laravel test app

`reference/laravel-app/` started as the `laravel/laravel` v13.11.0
skeleton; its `composer.lock` pins `laravel/framework` v13.44.1 and every
other package. It has a route, a page or a test for every item of the
[Laravel checklist](02-laravel-acceptance.md), so one app exercises them
all:

- a small blog (`Post`, `Tag`, `Comment`) for Eloquent, migrations,
  factories, the resource controller and validation;
- [Laravel Fortify](https://github.com/laravel/fortify) with plain Blade
  pages for registration, login and password reset (no JavaScript build);
- demo routes in `routes/web.php` for routing, Blade, sessions, cookies,
  CSRF, uploads and errors, each marked with its checklist item;
- two queued jobs and a mailable.

Changes from the skeleton: its AI-agent guidance (`AGENTS.md`,
`CLAUDE.md`) is removed, as it is not part of the app, and its example
tests are replaced by one test file per checklist item. `ref.sh setup`
writes a `.env` in production mode (`APP_DEBUG=false`), as a real server
runs it.

Its tests run with:

```bash
cd reference/laravel-app && php8.5 artisan test
```

They use an in-memory SQLite database. `ref.sh check` runs them a second
time against the reference MySQL (item L05).

## Adding a check

1. Find the item in the checklist and make it pass by hand on the
   reference setup.
2. Automate it: a PHPUnit test in the Laravel test app, or a
   `check_...` step in `ref.sh` for things that need the real web server
   (WordPress, cookies across requests, uploads through nginx).
3. For a Laravel item, list the check in its **Checked by** column.
