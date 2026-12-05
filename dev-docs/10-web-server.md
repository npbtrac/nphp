# The web server: `nphp fpm`, `nphp-cgi`, `nphp serve` and `nphp -S`

Epic 8 (#8) puts nphp behind a web server. This page covers the request
lifecycle of a long-running server, the request limits, the FastCGI
server `nphp fpm` (in place of php-fpm, for nginx, Caddy or Apache), its
worker pool, the bytecode cache the workers share and the OPcache API on
top of it (part 1); then the layer every server shares
(`crates/nphp_sapi`), `nphp-cgi` (php-cgi: CGI, and FastCGI started by
the web server), `nphp serve` (a production HTTP server) and `nphp -S`
(php's built-in server) on the same pool (part 2). The operations side
(configurations for both apps, logs, graceful reload, status) comes
next.

The reference is PHP 8.5.13's php-fpm (`sapi/fpm/fpm/fpm_main.c`,
`main/fastcgi.c`), php-cgi (`sapi/cgi/cgi_main.c`), php's built-in
server (`sapi/cli/php_cli_server.c`) and the SAPI layer (`main/SAPI.c`, `main/main.c`,
`main/php_variables.c`, `main/rfc1867.c`), and every answer is compared
with the host's `php-fpm8.5` byte for byte.

## Running it

```sh
cargo build --release
target/release/nphp fpm --listen 127.0.0.1:9000           # or /run/nphp.sock
target/release/nphp fpm -y /etc/nphp/fpm.conf -c /etc/php/8.5/fpm/php.ini
```

| Option | php-fpm's | Default |
|---|---|---|
| `--listen <addr>` | `listen` | `127.0.0.1:9000`; a bare port listens on every address; a path is a Unix socket |
| `--workers <n>` | `pm.max_children` | 5 |
| `--max-requests <n>` | `pm.max_requests` | 0 (never) |
| `-y, --fpm-config <file>` | `-y` | none |
| `-c <path>`, `-n`, `-d name=value` | the same | php.ini as the CLI finds it |
| `-t` | `-t` | |

The configuration file is php-fpm's format: `[global]` (`error_log`) and
one pool with `listen`, `listen.mode`, `pm.max_children`,
`pm.max_requests`, `php_value[...]`, `php_admin_value[...]`,
`php_flag[...]`, `php_admin_flag[...]`, `env[...]`, `clear_env` and
`security.limit_extensions`; the other process-manager settings (`pm`,
`pm.start_servers`, `user`, ...) don't apply to a thread pool and are
read and ignored. Command-line options win over the file. The log lines
are php-fpm's (`[05-Dec-2026 15:19:15] NOTICE: ready to handle
connections`), on standard error or in `error_log`.

nginx needs nothing special: the standard `fastcgi_params` and
`fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;`, as
for php-fpm (`reference/conf/nginx.conf`).

## The FastCGI protocol (`fastcgi_record.rs`, `fastcgi_connection.rs`)

As php-fpm speaks it:

- records are read and written with php-src's framing (8-byte header,
  content up to 65535 bytes, padding to 8); parameters use the 1- or
  4-byte lengths; a malformed record or parameter ends the connection, as
  php-src's `fcgi_read_request()` does (hostile input never panics: the
  parser checks every length);
- one request at a time per connection (`FCGI_MPXS_CONNS` is 0). With
  `FCGI_KEEP_CONN` (nginx's `fastcgi_keep_conn on`) the connection stays
  open for the next request, else it is shut down after the answer and
  what the web server still sends is drained;
- `FCGI_GET_VALUES` gets `FCGI_MAX_CONNS`, `FCGI_MAX_REQS` (the worker
  count) and `FCGI_MPXS_CONNS`, in php-src's order;
- roles: `RESPONDER`, `AUTHORIZER` and `FILTER` set `FCGI_ROLE`, as
  php-fpm does; other roles end the connection;
- the answer is `FCGI_STDOUT` (the CGI headers, then the body),
  `FCGI_STDERR` for what php-fpm tells the web server's error log
  (`Primary script unknown`, `Access to the script ... has been denied`,
  `Unable to open primary script: ...`, and with `log_errors` and no
  `error_log`, `PHP message: PHP Warning:  ...`, joined with `; `), and
  `FCGI_END_REQUEST` (no empty `FCGI_STDOUT` record, as php-fpm).

## A request (`cgi_gateway.rs`, `response_channel.rs`)

1. **The script.** `init_request_info()` is ported line by line: with
   `cgi.fix_pathinfo=1` (the default) a `SCRIPT_FILENAME` that doesn't
   exist is cut back to the script (`/info.php/extra` gives `PATH_INFO`
   `/extra` and `PATH_TRANSLATED`), the variables it changes keep their
   old values as `ORIG_*`, Apache's `proxy:fcgi://` names are handled,
   and a path with a `..` segment is refused. No script: `404` and `File
   not found.`; a script whose name doesn't end in
   `security.limit_extensions` (`.php .phar`): `403` and `Access denied.`;
   one that can't be read: `403`/`404` with php-fpm's texts. `PHP_VALUE`
   and `PHP_ADMIN_VALUE` parameters set INI values for the request.
2. **The variables.** `$_SERVER` is the worker's environment (with
   `clear_env`, the default, only `env[...]`, `USER` and `HOME`), then the
   FastCGI parameters in php-fpm's order (newest first: the order of
   php-src's `fcgi_hash` list, with a re-set name keeping its place), then
   `PHP_SELF` (`SCRIPT_NAME` plus `PATH_INFO`), `PHP_AUTH_USER` and
   `PHP_AUTH_PW` for `Authorization: Basic`, and the request times.
   `$_ENV` is a copy of `$_SERVER`, as php-fpm's
   `cgi_php_import_environment_variables()` makes it. `getenv('X')` reads
   the parameters first (`sapi_getenv()`), then the worker's environment;
   `putenv()` changes a copy that belongs to the request (the process's
   environment is shared by every worker thread). `apache_request_headers()`
   and `getallheaders()` rebuild the headers from the `HTTP_*`
   parameters.
3. **Running.** With `output_buffering` set (distributions' php.ini set
   4096), the request starts inside a "default output handler" buffer, as
   php-src's `php_request_startup()` does (the CLI forces it off). The
   script runs from its own folder (each worker thread
   has its own working folder and file mask: `unshare(CLONE_FS)`), through
   the shared bytecode cache.
4. **Output** goes to the connection as it is written: the headers first
   (at the first output that leaves the output buffers, at `flush()`, or
   at the end), then the body in 8 KiB records, as php-src's FastCGI
   buffer sends it. The headers are php-fpm's `sapi_cgi_send_headers()`:
   `Status: 404 Not Found` first when the code isn't 200 (unless the
   script set a `Status:` header), `X-Powered-By` (with `expose_php`),
   the script's headers in order, then `Content-type: text/html;
   charset=UTF-8` when it set none (not for a 304). After `flush()` the
   headers are sent even without output, and `header()` warns
   `Cannot modify header information - headers already sent`.
5. **`fastcgi_finish_request()`** flushes and closes every output buffer,
   sends the headers, the output and `FCGI_END_REQUEST`, and closes the
   connection (unless it is kept); the script goes on, and what it writes
   goes nowhere. A second call returns false.
6. **A client that went away.** A write that fails marks the connection
   aborted: `connection_aborted()` and `connection_status()` return 1.
   Without `ignore_user_abort(true)` the script stops at that write;
   with it, it goes on. (php-src also runs the shutdown functions of a
   stopped script; nphp doesn't yet.)
7. **The end** is php-src's request shutdown (the shutdown functions,
   destructors, output buffers, the session written), then the uploaded
   files the script didn't move are deleted, the file mask and a locale
   `setlocale()` changed are put back.
8. **A fatal error** with `display_errors` off answers `500 Internal
   Server Error` when nothing was sent yet (php-src's `php_error_cb()`);
   with it on, the message is in the page, in HTML (`html_errors` is on
   for a server, as in php-fpm).

## The limits

- **`memory_limit`** is counted per worker thread: the allocator's
  counters (`nphp_runtime::allocation_counter`) are thread-local, so a
  request's `memory_get_usage()` and its limit see only its own thread's
  allocations, and a request over its limit stops with PHP's fatal error
  while the others go on. The hard limit (twice `memory_limit`), which
  php-src enforces by killing the process, still ends the whole server:
  a Rust allocator can't unwind. It is reached only by a single built-in
  function allocating far past the limit without returning.
- **`max_execution_time`** (`set_time_limit()`, `ini_set()`) counts CPU
  time, as php-src does on Linux with `setitimer(ITIMER_PROF)`: nphp
  uses the per-thread equivalent of php-src's thread-safe build, a POSIX
  timer on the thread's CPU clock (`CLOCK_THREAD_CPUTIME_ID`) that signals
  that thread only (`nphp_vm::execution_timer`). The handler marks the
  thread's counters; the engine checks the mark after every instruction
  and on every backward jump of its fast loop, and stops the script with
  `Fatal error: Maximum execution time of 30 seconds exceeded` and the
  whole stack trace; the shutdown functions still run (no hard timeout, as
  in php-src's thread-safe build). Waiting (`sleep()`, a database) doesn't
  count. The CLI's default is 0, as php's; `set_time_limit()` works there
  too.
- **`post_max_size`**: a larger body gives `PHP Request Startup: POST
  Content-Length of N bytes exceeds the limit of M bytes` (shown before
  `X-Powered-By` is added, as in php-fpm), empty `$_POST` and `$_FILES`;
  `php://input` still has the body.
- **`max_input_vars`**: `PHP Request Startup: Input variables exceeded
  1000. ...`; a query string keeps the first 1000, a form body 1001, as
  php-src counts.
- **Uploads**: past `max_file_uploads` the files are dropped (one warning);
  a file over `upload_max_filesize` or the form's `MAX_FILE_SIZE` gets
  `UPLOAD_ERR_INI_SIZE`/`UPLOAD_ERR_FORM_SIZE`, no temporary file and
  size 0; `file_uploads=0` drops them all.

## Workers (`worker_pool.rs`)

php-fpm forks worker processes. `nphp fpm` runs worker threads in one
process, so the compiled units (immutable, `Arc`ed, see
[07-compiler-and-vm.md](07-compiler-and-vm.md)) are shared, and the pool
is sized by `pm.max_children`. Every worker accepts on the same socket
(`nphp serve` and `nphp -S` hand requests to their workers instead).

- **Isolation.** A request runs on a fresh engine (`run_script()` builds
  a new `ScriptRunner`): no globals, statics, functions, classes,
  constants, INI changes, output buffers, session, error handlers,
  autoloaders or headers of an earlier request. The thread-local state of
  the runtime and the extensions (object ids, resources, the cycle
  collector, the allocation counters) is reset at request start, as the
  `nphp -S` workers already did. Per thread: the working folder and file
  mask (`unshare(CLONE_FS)`), the timer; per request: the environment
  copy. `check_request_state_never_leaks` runs a script that changes every
  one of these, then checks the next request on the same worker sees a
  fresh state.
- **Panics.** A request runs inside `catch_unwind`. A Rust panic (an nphp
  bug) closes that connection without `FCGI_END_REQUEST` (nginx answers
  502, as for a crashed php-fpm child), the worker thread ends (its state
  goes with it) and the supervisor starts a new one, logging
  `WARNING: [pool www] worker 0 panicked (...)`. The other workers never
  stop. `NPHP_FPM_TEST_HOOKS=1` adds `nphp_fpm_test_panic()` for the
  tests.
- **`pm.max_requests`**: a worker that served that many requests is
  replaced.
- **Known differences from php-fpm.** php-fpm leaks a `PHP_VALUE` into the
  worker's later requests (a long-standing php-fpm bug); nphp doesn't.
  `php_admin_value` is applied, but not locked against `ini_set()`. The C
  library's locale belongs to the process: a script's `setlocale()` is
  undone when its request ends, but while it runs, requests on other
  workers see it (nphp's own string functions don't depend on it).

## The server layer (`crates/nphp_sapi`)

Every server runs its requests through the same crate; a front end only
reads its requests and provides a `ResponseSink`:

| Module | What it does |
|---|---|
| `worker_pool.rs` | the worker threads: each takes jobs (a FastCGI connection, or an HTTP request), with its own engine setting, working folder and file mask; a panic or the request limit replaces it (`PoolWork`) |
| `request_runner.rs` | a script run from the shared bytecode cache, from its own folder, the uploads it left deleted |
| `response_channel.rs` | the response on its way: the headers before the first output that leaves the output buffers (or at `flush()`, or the end), 8 KiB of output kept, `fastcgi_finish_request()`, `connection_aborted()`/`ignore_user_abort()`, `HEAD` (php-src's `headers_only`: the headers go, the body doesn't), log messages |
| `cgi_gateway.rs` | a request as php-fpm and php-cgi see it: `init_request_info()`, `$_SERVER`, `PHP_SELF`, Basic auth, the CGI head (`Status:` first, a `header("HTTP/1.1 ...")` line, no `Content-Type` for a 304) |
| `fastcgi_record.rs`, `fastcgi_connection.rs` | the FastCGI protocol, for `nphp fpm` and `nphp-cgi -b` |
| `http_server.rs` | HTTP/1.1, for `nphp serve` and `nphp -S` |
| `sapi_module.rs` | each server's own functions (`fastcgi_finish_request()`, `apache_request_headers()`, `apache_response_headers()`, `apache_child_terminate()`, `fpm_get_status()`) |
| `script_preparation.rs` | parsing and compiling a script, with PHP's parse and compile errors (the command line uses it too) |

PHP's `flush()` is php-src's `sapi_flush()`: the engine asks the request's
connection (`SapiConnection::flush_response()`) when there is one, so the
end of a script (where the engine flushes its output) doesn't send
anything early: an HTTP response whose script wrote all its output gets
a `Content-Length`, and a router that returns `false` without output can
still decline.

## `nphp-cgi` (`crates/nphp_cli/src/cgi_main.rs`)

`nphp` is php-cgi when it is called `nphp-cgi` or `php-cgi` (a link:
`ln -s nphp php-cgi`), or as `nphp cgi ...`. As php-src's
`sapi/cgi/cgi_main.c`:

- **A CGI program**, when a web server runs it with `SERVER_SOFTWARE`,
  `SERVER_NAME`, `GATEWAY_INTERFACE` or `REQUEST_METHOD` in its
  environment: the request's variables are the environment (in its
  order, changed in place by `cgi.fix_pathinfo` as php-cgi's `setenv()`
  does, so `getenv()` sees the changes), the body is `CONTENT_LENGTH`
  bytes of standard input, the answer is the CGI head and the body on
  standard output, log messages go to standard error, and the exit
  status is the script's. `cgi.force_redirect` (on by default) refuses
  to run without `REDIRECT_STATUS` (or the variable
  `cgi.redirect_status_env` names): the "Security Alert!" text, without
  headers (php-cgi writes it before the request starts), and status
  255. A query string without `=` that starts with `-` once decoded
  (Apache passes such a query as arguments) turns the options off.
- **A FastCGI server**, when standard input is a listening socket (the
  web server started it: lighttpd, Apache's mod_fcgid; TCP or Unix) or
  with `-b <address:port>|<port>|<path>`: `PHP_FCGI_CHILDREN` workers
  (`FCGI_MAX_CONNS` and `FCGI_MAX_REQS` say so; unset, one), each
  replaced after `PHP_FCGI_MAX_REQUESTS` requests (500 by default; 0:
  never). Without `PHP_FCGI_CHILDREN`, php-cgi is a single process that
  ends after `PHP_FCGI_MAX_REQUESTS`, and so does `nphp-cgi` (the web
  server starts a new one). `FCGI_WEB_SERVER_ADDRS` lists the only
  clients accepted ("Connection disallowed: IP address '...' has been
  dropped." for the others). `fastcgi.logging` (on) sends log messages
  to the web server on `FCGI_STDERR`. A missing script answers 404 "No
  input file specified." (php-fpm's "File not found." and "Primary
  script unknown" are php-fpm's own).
- **From a shell**: `nphp-cgi [options] <file> [args...]` runs the file
  with the CGI head before its output, from the file's folder. As
  php-cgi does, the arguments from the file on (the file's own name
  too) are joined with `&` into the query string: `nphp-cgi t.php a=1`
  has `$_GET` `["t_php" => "", "a" => "1"]`. Without a file the script
  is read from standard input.

| Option | |
|---|---|
| `-c <path>`, `-n`, `-d name=value` | the configuration (`php-cgi-fcgi.ini`, then `php.ini`) |
| `-b <address>` | a FastCGI server on that address |
| `-q` | no CGI head |
| `-f <file>` | run the file (no head) |
| `-C` | don't change to the script's folder |
| `-l` | check the file, then each argument; a file that can't be opened stops it ("No input file specified.", 255) |
| `-v`, `-m`, `-i`, `-h` | the version (`PHP 8.5.13 (cgi-fcgi) ...`), the modules (with `cgi-fcgi`), `phpinfo()`, php-cgi's usage |
| `-T <count>` or `-T <warmup>,<count>` | run the request that many times and print `Elapsed time: ...` on standard error |
| `-a`, `-e` | "Interactive mode enabled", and nothing |
| `-s`, `-w` | not supported yet (as `nphp -s`/`-w`): exit status 3 |

`php_sapi_name()` is `cgi-fcgi`; `apache_request_headers()` (and
`getallheaders()`), `apache_response_headers()` and
`apache_child_terminate()` (nothing to end: a worker's state is fresh
for every request) are php-cgi's.

nphp's threads differ from php-cgi's processes where a process is
visible: `PHP_FCGI_CHILDREN` children are threads (`getmypid()` is the
same in all of them), and `putenv()` changes only the request's copy of
the environment.

## `nphp serve` (`crates/nphp_cli/src/cli_server.rs`)

A production HTTP/1.1 server, no web server in front:

```sh
nphp serve --listen 0.0.0.0:8080 --root /var/www/site/public --workers 8
nphp serve --root public --router public/index.php   # every request through the router
```

| Option | Default |
|---|---|
| `--listen <address>` | `127.0.0.1:8080`; a bare port listens on every address |
| `--root <dir>` | the current folder |
| `--router <file>` | none: as `php -S`'s router, every request runs it first, and the file is served when it returns `false` |
| `--workers <count>` | the number of CPUs (at least 2) |
| `--max-requests <count>` | 0 (never) |
| `--keep-alive-timeout <seconds>` | 5 |
| `--quiet` | a line per request in the log on standard error |
| `-c <path>`, `-n`, `-d name=value` | php.ini as the CLI finds it (`php-nphp-serve.ini`, then `php.ini`) |

How it works (`crates/nphp_sapi/src/http_server.rs`): every connection
gets a light thread that reads its requests and sends static files; a
request for a script goes to the worker pool, and the worker writes the
response to the connection as the script writes it. A connection
waiting for its next request (keep-alive) or for a static file holds no
worker, so a script that calls its own server (WordPress's WP-Cron spawn,
Site Health's loopback and REST tests) gets a free worker as long as
there is more than one; a pool of one worker would wait for itself, as a
single php-fpm child would.

- **Paths** are resolved as `php -S` resolves them: the decoded path
  without `.`, `..` and repeated slashes; a folder's `index.php` or
  `index.html`; a path that doesn't exist goes up, folder by folder, to
  the first index file, the rest becoming `PATH_INFO` (so WordPress's
  and Laravel's front controllers answer pretty URLs with no rewrite
  rules). `.php` files run; anything else is sent as it is.
- **Responses** are HTTP/1.1. A response whose script ended before
  anything was sent has a `Content-Length`; one that `flush()`ed or
  outgrew the 8 KiB buffer is sent with chunked transfer encoding (an
  HTTP/1.0 client gets it until the connection closes). Connections are
  kept alive unless the client or the script (`Connection: close`) says
  otherwise. `HEAD` sends the headers only. `Expect: 100-continue` is
  answered before the body is read; request bodies may be chunked; up to
  512 MB are read.
- **Static files** stream from the disk with php-src's MIME types,
  `Last-Modified` and an `ETag` (nginx's: `"<mtime hex>-<size hex>"`);
  `If-None-Match` and `If-Modified-Since` answer 304; one `Range` answers
  206 (and 416 when it can't be satisfied; `If-Range` is honoured);
  methods other than `GET` and `HEAD` get 405. Hidden files and folders
  (`.env`, `.git/`, `.htaccess`) are never sent (403); `.well-known/` is.
- **The script** sees the variables of `php -S` (`SERVER_SOFTWARE` is
  `nphp/0.1.0`), `php_sapi_name()` is `nphp-serve`, and it has
  `fastcgi_finish_request()` (the response ends and the connection is
  freed, the script goes on), `apache_request_headers()` and
  `apache_response_headers()`. A client that goes away is seen at the
  next write (`connection_aborted()`); a panic closes the connection and
  replaces the worker.
- The log on standard error: a start line, and `[time] address [status]:
  METHOD /uri` per request (not with `--quiet`), and what workers went
  through (panics).

## `nphp -S`

`nphp -S <addr>:<port> [-t docroot] [router.php]` is php's built-in
server on the same code, in its `php -S` flavour: one request per
connection (`Connection: close`), the body as the script writes it (no
`Content-Length` for a script, files whole), php's log lines (`Accepted`,
`[200]: GET /`, `Closing`, with the process id in front when there are
several workers, as php's), php's error pages, `cli-server`, and
`apache_request_headers()`/`apache_response_headers()`. Answers are
php's byte for byte (`check_request_runner_matches_php_server`).

`PHP_CLI_SERVER_WORKERS` keeps its meaning, the number of workers (php
forks that many processes, each with its own OPcache; nphp runs that many
threads with one cache); below 2, php's "number of workers must be
larger than 1" and one worker. Laravel's `php artisan serve` starts
`PHP_BINARY -S 127.0.0.1:8000 .../server.php` (with
`PHP_CLI_SERVER_WORKERS` from its `--workers` or the environment), and
under nphp `PHP_BINARY` is nphp: `nphp artisan serve` works, and its log
parsing understands nphp's lines. `nphp request -S ...` (the tests'
request runner) answers one request from standard input through the
same code.

## The bytecode cache and the OPcache API

`nphp_vm::unit_cache` is shared by every worker of the process (a
mutex-guarded map of `Arc<CompiledScript>` by real path). It follows
OPcache's settings, read at startup:

| Setting | Default | What it does |
|---|---|---|
| `opcache.enable` | 1 | off: nothing is cached and the API answers false |
| `opcache.validate_timestamps` | 1 | check the file's `stat()` (device, inode, size, modification and change times) before using its unit |
| `opcache.revalidate_freq` | 2 | check at most once in that many seconds per file (0: every time) |
| `opcache.file_update_protection` | 2 | don't cache a file changed less than that many seconds ago |
| `opcache.memory_consumption` | 128 (MB) | the cache's size; a unit counts what compiling it kept allocated, divided by 8 (nphp's units are about 8 times OPcache's: WordPress's 508 files take 72 MB, 9 MB in OPcache), so the setting holds as many files as in PHP |
| `opcache.max_accelerated_files` | 10000 | the most files |
| `opcache.max_wasted_percentage` | 5 | when the cache is full and more than this share of it belongs to dropped units, it starts over (OPcache's restart) |

The `Zend OPcache` extension (`crates/nphp_ext_opcache`, feature
`ext-opcache`) answers PHP's functions from it:

- `opcache_invalidate($file, $force)` drops the file's unit when forced,
  when timestamps aren't checked, or when the file changed; false when it
  isn't cached (WordPress calls it after every update, Laravel after it
  rewrites a file);
- `opcache_get_status($include_scripts)` has php-src's fields:
  `opcache_enabled`, `cache_full`, `memory_usage` (`used_memory`,
  `free_memory`, `wasted_memory`), `interned_strings_usage` (the buffer
  as configured; nphp doesn't intern strings in it),
  `opcache_statistics` (cached scripts, hits, misses, restarts,
  `opcache_hit_rate`), `scripts` and `jit` (off);
- `opcache_reset()`, `opcache_compile_file()` (compiles into the cache
  without running), `opcache_is_script_cached()`,
  `opcache_get_configuration()` (php-src's 54 directives with their types,
  `version`, `blacklist`), `opcache_jit_blacklist()` and
  `opcache_is_script_cached_in_file_cache()` (false: no file cache);
- `opcache.restrict_api` limits the API to scripts under a path, with
  PHP's warning;
- the `opcache.*` settings exist with php-src's defaults and access
  levels; `extension_loaded('Zend OPcache')` is true, `nphp -m` lists it
  under `[PHP Modules]` and `[Zend Modules]`, and `nphp -v` says `with
  Zend OPcache`.

On the command line there is no running cache, as PHP's
`opcache.enable_cli=0`: every function returns false and
`opcache_compile_file()` gives PHP's notice. `nphp -S` runs the cache, as
php's OPcache does for the `cli-server` API.

## Tests

- `crates/nphp_cli/tests/fpm_server_test.rs` starts `nphp fpm` (on TCP
  and on a Unix socket) and drives it with a FastCGI client: 30 requests
  (headers, codes, cookies, redirects, 304, `Status:`, an uncaught
  exception, a fatal error with `display_errors=0`,
  `fastcgi_finish_request()`, `apache_request_headers()`, `getenv()`,
  `log_errors`, `flush()`, a missing script, a `.txt` file, `PATH_INFO`,
  Basic auth, no `REQUEST_METHOD`, `max_input_vars` for GET and POST,
  `post_max_size`, 22 uploads with one too large) are also sent to the
  host's `php-fpm8.5` (started as the user, on a free port) and the
  answers must be identical, record by record (only the request times
  are masked). Then: keep-conn and `FCGI_GET_VALUES`; the state-leak test;
  panics; `pm.max_requests`; `max_execution_time`, `sleep()` and
  `memory_limit` in one request while the others carry on; `flush()` and
  `fastcgi_finish_request()` reaching the client before the script ends;
  a client that goes away (`connection_aborted()`); four requests in
  parallel; and the issue's cache test: a file changed while the server
  runs is run as it is now, with `revalidate_freq=0`, with
  `validate_timestamps=0` and `opcache_invalidate()`, and within
  `revalidate_freq` with `opcache_invalidate()` not forced.
  `NPHP_REQUIRE_PHP_FPM=1` makes a missing php-fpm a failure.
- Differential tests: `extension_bundled/opcache_function.php` (the API
  on the command line) and `language_memory_limit/limit_execution_time.php`.
- `reference/ref.sh fpm php|nphp` runs WordPress's checklist (W01-W12)
  behind nginx on php-fpm and on `nphp fpm`, with the same pool and nginx
  configuration, and with `WP_LATENCY_REQUESTS=N` times the front page.
- `crates/nphp_cli/tests/web_server_test.rs`: `nphp-cgi` as a CGI
  program (Apache's variables, a POST body, `PATH_INFO`,
  `getallheaders()`, `cgi.force_redirect` with and without
  `REDIRECT_STATUS`, a missing script, a query string that would be
  options), from a shell (the query string from the arguments, `-q`,
  `-C`, `-f`, standard input, `-v`, `-l`, `-m`, a bad option), as a
  FastCGI server with `-b` (`PHP_FCGI_CHILDREN` workers answering at the
  same time, `PHP_FCGI_MAX_REQUESTS`, `FCGI_GET_VALUES`, a missing
  script) and on a listening socket given as standard input (the single
  process ends after `PHP_FCGI_MAX_REQUESTS`, `FCGI_WEB_SERVER_ADDRS`);
  `nphp serve` (a kept-alive connection carrying a script with
  `PATH_INFO`, a chunked POST body, a streamed response, a file, 304 for
  `If-None-Match` and `If-Modified-Since`, 206 and 416, `HEAD`, a hidden
  file, `.well-known/`, 405, `Expect: 100-continue`, HTTP/1.0);
  `flush()` and `fastcgi_finish_request()` reaching the client before the
  script ends, a client that goes away (`connection_aborted()`), a panic
  that ends only its worker; a script that calls its own server while
  four other connections sit idle with two workers; and `nphp -S` with
  `PHP_CLI_SERVER_WORKERS=3` answering three slow requests at once, and
  its router.
- `crates/nphp_cli/tests/php_cli_test.rs` (unchanged) compares `nphp -S`
  with `php -S` byte for byte through `nphp request`, and checks its
  loopback with `PHP_CLI_SERVER_WORKERS`.
- php-src's `sapi/cgi/tests` (in CI's `PHP_SRC_TEST_DIRS`: the tests run
  `php-cgi` from beside the php they are given, so CI links
  `target/docker/release/php-cgi` to `nphp`), and `sapi/cli/tests`
  (php -S).
- `reference/ref.sh serve` runs WordPress's checklist on `nphp serve`
  alone (no nginx), with the same PHP settings as `ref.sh fpm`'s pool;
  `reference/ref.sh artisan-serve php|nphp` serves a fresh copy of the
  Laravel skeleton with `php artisan serve` run by php and by nphp
  (`PHP_CLI_SERVER_WORKERS=4`) and compares the answers.

## Results (December 2026)

On this machine (12 cores, loaded by other builds), behind nginx with the
same pool (4 workers) and nginx configuration:

| | php-fpm 8.5.13 (OPcache on) | nphp fpm |
|---|---|---|
| WordPress checklist (`ref.sh fpm`, W05/W06 offline) | 10 of 10 | 9 of 10: W11's page-cache test wants a median under 600 ms |
| WordPress front page, warm cache (50 requests) | median 46 ms, p90 59 ms | median 662 ms, p90 999 ms |
| Laravel 13 skeleton: `/`, `/up`, a 404, `HEAD /`, a `POST` | | the same status, headers and bodies (only dates, cookie values and "rendered in N ms" differ) |
| Laravel welcome page, warm (50 requests) | median 14 ms | median 128 ms |

Samples of a busy worker show the time in the engine's frame loop and
calls, not in the server (no JIT yet: roadmap step 7).

Part 3a made the engine's hot paths cheaper (see
[07-compiler-and-vm.md](07-compiler-and-vm.md#the-hot-paths-epic-8-part-3a)):
the front page through `nphp fpm` went from a median of 594 ms (p90
640 ms) to 493 ms (p90 515 ms), measured the same day with the same
`ref.sh fpm nphp`, and the checklist is now 12 of 12 (W11 included, and
W05/W06 online); `ref.sh serve` from 595 ms to 501 ms.

### Part 2 (December 2026)

WordPress 7.1.5's checklist on each server, on this machine (12 cores,
load around 5 from other builds), 4 workers, W05/W06 (wordpress.org)
left out offline:

| Server | Checklist | Front page, warm (30 requests) |
|---|---|---|
| `nphp fpm` behind nginx (`ref.sh fpm nphp`) | 9 of 10 | |
| `nphp-cgi -b` behind nginx (`ref.sh fpm nphp-cgi`) | 9 of 10 | |
| `nphp serve` alone (`ref.sh serve`) | 9 of 10, W10 and W11's loopback tests pass | median 658 ms, p90 870 ms |
| `nphp -S`, `PHP_CLI_SERVER_WORKERS=4` (`ref.sh builtin nphp`, W04 left out) | 9 of 10, and C01 | median 634-699 ms (the forked workers before: 598-696 ms) |

The one failure everywhere is W11's page-cache test, which wants a
median under 600 ms: the engine's speed, not the server's (no JIT yet:
roadmap step 7). The threads of `nphp -S` answer as fast as the forked
processes did, within this machine's noise.

Laravel 13's skeleton under `php artisan serve` (`ref.sh artisan-serve`,
`PHP_CLI_SERVER_WORKERS=4`): php and nphp give the same status, content
type and start of the body for `/`, `/up`, `/favicon.ico`, `/robots.txt`,
a 404, a query string, `HEAD /` and a `POST`, and Laravel reads nphp's
log lines (`artisan serve` prints each request).

php-src's `sapi/cgi/tests`: 12 of the 17 that run pass (8 are skipped:
they need run-tests.php's own CGI sections). The 5 others: `-s` and `-w`
(highlighting and stripping source, not supported yet, as for `nphp`),
and three engine messages (a parse error's wording, a static property's
error). There is no php-cgi on this machine to compare with byte for
byte; the CGI head and the request variables are the code php-fpm's
answers are compared with (`fpm_server_test.rs`), and php-cgi's own
differences are ported from `cgi_main.c`.

Known differences and gaps:

- `register_argc_argv`: no server API makes `$_SERVER['argv']` from the
  query string (php-cgi, php-fpm and php -S do when it is on).
- `nphp serve` has no access log file, TLS, HTTP/2, compression,
  connection limit or graceful reload yet (part 3), and serves
  `index.php`/`index.html` only.
- php-cgi's `.user.ini` files, `cgi.nph`, `cgi.rfc2616_headers` and
  `cgi.check_shebang_line=0` aren't read.
