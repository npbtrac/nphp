# Serving an app with nphp

This page gets a WordPress site or a Laravel application running on nphp
in place of PHP 8.5: from the command line, behind nginx with `nphp fpm`,
or on its own with `nphp serve`. Every setup below is one that
`reference/ref.sh` runs and checks (see the [Laravel](02-laravel-acceptance.md)
and [WordPress](03-wordpress-acceptance.md) checklists); the details of
each server are in [the web server](10-web-server.md).

What works today: WordPress 7 and Laravel 13 with no extra plugins or
packages beyond what Laravel's skeleton installs, on PHP 8.5 code. nphp is
slower than PHP with OPcache: see [Speed](#speed) before putting a busy
site on it.

## 1. Build nphp

You need Rust 1.88 or newer and a C compiler (nphp builds the C libraries
it links, such as libgd, libxml2 and SQLite, from vendored sources):

```sh
git clone https://github.com/npbtrac/nphp.git
cd nphp
cargo build --release
target/release/nphp -v
target/release/nphp -m        # the extensions nphp has
```

`target/release/nphp` is the only file you need: copy it to
`/usr/local/bin/nphp` (and, for scripts that call `php-cgi`, link
`nphp-cgi` to it). [How to start](01-how-to-start.md) lists the build
tools for each system.

nphp reads `php.ini` as PHP does (`-c`, `-n`, `-d name=value`,
`PHPRC`, `PHP_INI_SCAN_DIR`); without one, PHP's built-in defaults apply.

## 2. From the command line

nphp takes the same arguments as `php`, so the apps' console tools run
with `nphp` in place of `php`:

```sh
cd my-laravel-app
nphp artisan about
nphp artisan migrate --force
nphp artisan queue:work --once
nphp artisan test
nphp artisan serve           # Laravel's development server, run by nphp

cd my-wordpress-site
nphp wp-cron.php             # run the due WP-Cron events
nphp -r 'require "wp-load.php"; echo get_option("blogname"), "\n";'
```

Install the dependencies with Composer under PHP, as the checks do:
Composer under nphp is not checked yet.

`reference/ref.sh console nphp` checks this list (C01-C08): WordPress
installed and run from the command line; artisan's `about`, `migrate`,
`queue:work`, the caches, `make:*` and `test`.

## 3. Behind nginx: `nphp fpm`

`nphp fpm` is a FastCGI server in place of php-fpm: it reads php-fpm's
pool file, and nginx talks to it exactly as it talks to php-fpm. One process runs a pool of worker
threads that share one bytecode cache.

1. **The pool.** Start from `reference/conf/nphp-fpm.conf` (a Unix
   socket, the status and ping pages, the access and slow logs, 64 MB
   uploads) and change the paths and `pm.max_children`:

   ```sh
   sudo mkdir -p /etc/nphp /run/nphp /var/log/nphp
   sudo cp reference/conf/nphp-fpm.conf /etc/nphp/fpm.conf
   nphp fpm -y /etc/nphp/fpm.conf -t     # check the file
   nphp fpm -y /etc/nphp/fpm.conf
   ```

   Run it as the user that owns the site's writable folders (WordPress's
   `wp-content/uploads`, Laravel's `storage/` and `bootstrap/cache/`),
   with your service manager. `kill -USR2` reloads it gracefully, `kill
   -USR1` reopens the logs, `kill -QUIT` stops it after the running
   requests finish.

2. **nginx.** Include the server block for your app in nginx's `http { }`
   block, with your port, your folder and the pool's socket in place of
   the `@...@` placeholders:

   - WordPress: `reference/conf/nginx-wordpress.conf` (pretty permalinks,
     no PHP from `wp-content/uploads/`, hidden files refused);
   - Laravel: `reference/conf/nginx-laravel.conf` (only `public/` is
     served, everything goes to `public/index.php`).

   Caddy users have `reference/conf/Caddyfile-wordpress` and
   `Caddyfile-laravel`. They follow Caddy's documented `php_fastcgi`, but
   no Caddy has run them yet.

3. **The app.** WordPress: open the site and follow its install wizard,
   as on PHP. Laravel: deploy as usual (`composer install --no-dev`,
   `.env`, `nphp artisan key:generate`, `nphp artisan migrate --force`,
   `nphp artisan optimize`).

`reference/ref.sh fpm nphp` runs WordPress's checklist through this
setup, and `reference/ref.sh browser nphp` runs both apps in Chromium
through it.

## 4. On its own: `nphp serve`

`nphp serve` is an HTTP/1.1 server with the same worker pool: no nginx,
static files sent by nphp itself. Use it where a reverse proxy (or a load
balancer) terminates TLS in front of it.

```sh
# WordPress: its index.php answers pretty URLs with no rewrite rules.
nphp serve --listen 127.0.0.1:8080 --root /var/www/wordpress --workers 8 \
    -d upload_max_filesize=64M -d post_max_size=64M -d memory_limit=256M

# Laravel: only public/ is served, through a router script.
nphp serve --listen 127.0.0.1:8080 --root /var/www/app/public \
    --router /var/www/app/nphp-router.php --workers 8
```

The Laravel router sends existing files under `public/` as they are and
everything else to the front controller (the same router
`reference/ref.sh` writes):

```php
<?php
// nphp-router.php, next to public/.
$public_path = __DIR__ . '/public';
$uri = urldecode(parse_url($_SERVER['REQUEST_URI'], PHP_URL_PATH) ?? '');
if ($uri !== '/' && file_exists($public_path . $uri)) {
    return false;
}
require $public_path . '/index.php';
```

`nphp serve --help` lists the limits (`--max-body-size`,
`--request-timeout`, `--max-connections`, ...), the status and ping pages
and the access log. Give it at least two workers: WordPress calls its own
site from inside a request (WP-Cron, Site Health), and that call needs a
free worker. `reference/ref.sh serve` runs WordPress's checklist on it.

## Measured results

Measured in December 2026 on the reference machine, against PHP 8.5.13
(details in [the web server's results](10-web-server.md#part-b-of-epic-9-december-2026)):

- **Correctness:** both acceptance checklists pass on nphp as on PHP, on
  `nphp fpm` behind nginx, on `nphp serve` and from the command line; the
  framework test suites give the same results as under PHP apart from the
  differences listed in the checklists' pages (tests that need pcntl,
  Imagick or AVIF images, which nphp doesn't have).
- **Load:** 30 minutes of mixed load (8 clients: pages, logins, comments,
  uploads, REST, the admin) on `nphp fpm` gave zero errors on both apps,
  and the server's memory stayed flat.
- **Long-running scripts:** queue workers and long PHPUnit runs keep
  their memory flat: cycles are collected as PHP collects them.

### Speed

One request at a time, the median time of a page (ms):

| Page | php-fpm + OPcache | php-fpm, no OPcache | nphp fpm |
|---|---|---|---|
| WordPress front page | 69 | 196 | 568 |
| WordPress admin dashboard | 67 | 213 | 520 |
| WordPress block editor | 131 | 293 | 1,359 |
| Laravel welcome page | 10 | 99 | 116 |
| Laravel page from the database | 15 | 101 | 140 |

Pages are usable, but nphp is 3 to 10 times slower than PHP with OPcache
today. Making it faster (inline caches, type inference, a JIT) is the
next part of the [roadmap](00-overview.md#roadmap-to-the-first-goal).

## Not supported yet

- Extensions nphp doesn't have (`nphp -m` lists the ones it has), such as
  pcntl, Imagick, Redis or Memcached, and extensions built for PHP's own
  engine (ionCube, Xdebug).
- AVIF images in gd (`imageavif()`, `imagecreatefromavif()`): WordPress
  and Laravel fall back to the other formats.
- Shared hosting from a compiled bundle (epic #20).
