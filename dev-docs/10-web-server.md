# The web server: `nphp fpm`, `nphp-cgi`, `nphp serve` and `nphp -S`

Epic 8 (#8) puts nphp behind a web server. This page covers the request
lifecycle of a long-running server, the request limits, the FastCGI
server `nphp fpm` (in place of php-fpm, for nginx, Caddy or Apache), its
worker pool, the bytecode cache the workers share and the OPcache API on
top of it (part 1); then the layer every server shares
(`crates/nphp_sapi`), `nphp-cgi` (php-cgi: CGI, and FastCGI started by
the web server), `nphp serve` (a production HTTP server) and `nphp -S`
(php's built-in server) on the same pool (part 2); then the operations
side: logs, signals and graceful reload, the status page, `nphp
serve`'s connection cap, the nginx and Caddy configurations for
WordPress and Laravel, and a browser test suite (part 3b, [Operations](#operations-part-3b)).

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
| `--max-body-size <size>` | none (nginx's `client_max_body_size`) | 512M; past it `Status: 413` (see [Request limits](#request-limits)) |
| `-y, --fpm-config <file>` | `-y` | none |
| `-c <path>`, `-n`, `-d name=value` | the same | php.ini as the CLI finds it |
| `-t` | `-t` | |

The configuration file is php-fpm's format: `[global]` (`error_log`,
`process_control_timeout`) and one pool with `listen`, `listen.mode`,
`pm.max_children`, `pm.max_requests`, `pm.status_path`,
`pm.status_listen`, `ping.path`, `ping.response`, `access.log`,
`access.format`, `access.suppress_path[]`, `slowlog`,
`request_slowlog_timeout`, `request_slowlog_trace_depth`,
`request_terminate_timeout` (see [Timeouts](#timeouts-read_pacingrs)),
`php_value[...]`, `php_admin_value[...]`, `php_flag[...]`,
`php_admin_flag[...]`, `env[...]`, `clear_env` and
`security.limit_extensions` (see [Operations](#operations-part-3b));
the other process-manager settings (`pm`,
`pm.start_servers`, `user`, ...) don't apply to a thread pool and are
read and ignored. Command-line options win over the file. The log lines
are php-fpm's (`[05-Dec-2026 15:19:15] NOTICE: ready to handle
connections`), on standard error or in `error_log`.

nginx needs nothing special: the standard `fastcgi_params` and
`fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;`, as
for php-fpm (`reference/conf/nginx-wordpress.conf`,
`reference/conf/nginx-laravel.conf`; see [the web server's
configuration](#nginx-and-caddy)).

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
  while the others go on. `memory_get_usage()` and
  `memory_get_peak_usage()` count from the size the worker's first
  request started with (`read_reported_size()`): every request of a
  worker starts at the same usage, as in php-fpm, whose heap starts each
  request empty. A thread's own count drifts (a block a connection's
  thread allocates and the worker frees, or the other way round, counts on
  one thread only: `nphp serve`'s 730 bytes a request went up before
  epic 9, part B) and includes what the worker caches between requests. The hard limit (twice `memory_limit`), which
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
| `--max-connections <count>` | 1024 (0: no limit); see [Operations](#nphp-serve-connections-and-timeouts) |
| `--request-timeout <seconds>` | 60: a request's head must arrive within it, its body within it plus a second per 500 bytes received, else 408 |
| `--max-body-size <size>` | php.ini's `post_max_size` (0: no limit); past it 413 |
| `--max-header-size <size>` | 64K; past it 431 |
| `--max-header-count <count>` | 100; past it 431 |
| `--status-path`, `--ping-path`, `--ping-response` | none, none, `pong`: php-fpm's status and ping pages |
| `--access-log <file>`, `--access-log-format common\|combined` | none, `combined` |
| `--process-control-timeout <seconds>` | 10: how long `SIGQUIT` waits for the running requests (0: no limit) |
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

## Operations (part 3b)

What running a server in production needs: logs, signals, a status page,
limits, and the web server's configuration. `nphp fpm` reads php-fpm's
settings for all of it, so a php-fpm pool file works unchanged;
`reference/conf/nphp-fpm.conf` is a production pool to start from.

### Logs

| Log | Settings | Format |
|---|---|---|
| the server's log | `[global] error_log` (standard error without it) | php-fpm's: `[05-Dec-2026 20:07:48] NOTICE: ready to handle connections` |
| PHP's errors | the `error_log` and `log_errors` INI settings (`php_admin_value[error_log]`); without `error_log`, the FastCGI error stream (nginx's error log), as php-fpm | PHP's: `[05-Dec-2026 13:13:16 UTC] PHP Warning:  ...` |
| access log | `access.log`, `access.format` (php-fpm's default `%R - %u %t "%m %r" %s`), `access.suppress_path[]` | php-fpm's `%` letters (`fpm_log.c`), all of them: `%C %d %e %f %l %m %M %n %o %p %P %q %Q %r %R %s %t %T %u` with their `{...}` modifiers; a wrong format stops the start with php-fpm's message (`wrong format for access.format '...'`) |
| slow log | `slowlog`, `request_slowlog_timeout`, `request_slowlog_trace_depth` (20) | php-fpm's: the `executing too slow` warning in the server's log, then the PHP stack trace in the slow log (below) |
| `nphp serve`'s access log | `--access-log`, `--access-log-format` | Apache's and nginx's `common` or `combined`: `127.0.0.1 - - [05/Dec/2026:20:08:33 +0700] "GET /slow.php HTTP/1.1" 200 5 "http://ref/" "ua/1"` |

The log files are opened in append mode (0600); `SIGUSR1` opens them
again by name, after logrotate moved them.

A request that runs longer than `request_slowlog_timeout` is reported as
php-fpm reports it:

```text
[05-Dec-2026 20:07:52] WARNING: [pool www] child 1806966, script '/srv/www/slow.php' (request: "GET /slow.php") executing too slow (1.069777 sec), logging
[05-Dec-2026 20:07:52] NOTICE: child 1806966 stopped for tracing
...
[05-Dec-2026 20:07:52]  [pool www] pid 1806966
script_filename = /srv/www/slow.php
[0x00007afcec00d570] usleep() /srv/www/slow.php:2
[0x00007afcec00b760] inner_wait() /srv/www/slow.php:3
[0x00007afcec00a8f0] run() /srv/www/inc.php:2
[0x00007afcec00b4e0] [INCLUDE_OR_EVAL]() /srv/www/slow.php:4
```

php-fpm's master stops the child with `ptrace` and reads its stack from
the child's memory. nphp's workers are threads: a monitor thread looks at
the scoreboard (at a third of the timeout, as php-fpm's heartbeat) and
sends the slow worker a real-time signal (`SIGRTMIN+1`) whose handler
only sets a flag in the allocation counter's state word, the same word
the time and memory limits use (`nphp_runtime::allocation_counter`). The
VM sees it at its next instruction boundary (the check it already makes
for the limits), writes the frames (innermost first, each with the line
of its call, includes as `[INCLUDE_OR_EVAL]`, the frame's address as the
pointer) and goes on (`nphp_vm::slow_trace`). A native function that
blocks (`usleep()`, a database query) is listed as the innermost frame,
as in php-fpm, but the trace is written once that call returns (php-fpm
writes it while the call blocks). "pid" is the worker thread's id
(`gettid()`).

### Signals and graceful reload

| Signal | php-fpm | `nphp fpm` and `nphp serve` |
|---|---|---|
| `SIGUSR2` | re-executes the master, which keeps the sockets; the old children get `SIGQUIT` | reads the configuration again (`nphp fpm`: the pool file and php.ini; `nphp serve`: php.ini), drops the compiled files (as a new master's empty OPcache), starts a new generation of workers on the same socket, and stops the old one: each old worker finishes the request it has, then ends; kept-alive FastCGI connections waiting for their next request are closed |
| `SIGUSR1` | reopens the error log and the access log | the same, with php-fpm's lines (`error log file re-opened`) |
| `SIGQUIT` | graceful stop: the children finish their requests, `process_control_timeout` later they get `SIGTERM` | no new connections; the running requests finish (for at most `process_control_timeout`; 0 waits for them), then `exiting, bye-bye!` |
| `SIGTERM`, `SIGINT` | stop at once | stop at once |

The handlers only write the signal's number into a pipe (async-signal
safe); the main thread reads it and acts (`nphp_sapi::server_signal`).
The listening socket never closes during a reload, so no connection is
refused. A reload that can't read the new configuration logs an error
and keeps the running pool. `listen` can't change on a reload (php-fpm
inherits the old socket too): restart for that.

Differences from php-fpm, all on the safe side: a thread can't be killed,
so a reload always lets the old workers finish (php-fpm, with its default
`process_control_timeout = 0`, cuts the running requests: we saw it
reset the connection); and `SIGQUIT` with `process_control_timeout = 0`
waits for the running requests instead of cutting them at once; with a
timeout, the process ends when it passes and the requests still running
are cut. `nphp serve`'s `--process-control-timeout` is 10 seconds by
default.

### The status page

`pm.status_path` answers php-fpm's status page (`fpm_status.c`, ported
field by field) in its five formats: text, `?json`, `?xml`, `?html` and
`?openmetrics`, each with `?full` for the workers; `ping.path` answers
`ping.response` (`pong`). The headers are php-fpm's (`Expires`,
`Cache-Control`, the content type), and `fpm_get_status()` returns
php-fpm's array (the same keys, `procs` with each worker,
`last-request-cpu` a float). The fields:

- `pool`, `process manager` (always `static`: a thread pool), `start
  time`, `start since`;
- `accepted conn`, the requests since the start or the last reload;
- `listen queue`, `max listen queue`, `listen queue len`: the socket's
  backlog, read with `TCP_INFO` (`tcpi_unacked`, `tcpi_sacked`), as
  php-fpm does; 0 on a Unix socket;
- `idle processes`, `active processes`, `total processes`, `max active
  processes`, `max children reached`;
- `slow requests` (those over `request_slowlog_timeout`), `memory peak`;
- per worker (`?full`): `pid` (the thread id), `state` (`Idle`,
  `Reading headers`, `Running`, ...), `requests`, `request duration`
  (microseconds), `request method`, `request URI`, `content length`,
  `user`, `script`, `last request cpu` (the thread's CPU time over the
  request's) and `last request memory` (the request's peak, in php-fpm's
  2 MiB chunks).

`pm.status_listen` opens a second socket served by two more workers
(php-fpm's `<pool>_status` pool) that show the main pool's scoreboard, so
the page answers even when every worker of the pool is busy. The page
says what the pool does: let the web server serve it only to the
monitoring hosts.

`nphp serve --status-path /status --ping-path /ping` answers the same
pages for its own workers (`accepted conn` counts the scripts run).

### `nphp serve`: connections and timeouts

Every connection has a light thread of its own. `--max-connections`
(1024 by default) caps them: at the cap the accept loop stops accepting,
so the next connections wait in the listening socket's backlog (the
kernel completes their handshake) and are served when a connection
closes, as nginx does when `worker_connections` is reached. Answering
503 at once was the other choice; waiting is safer (no request is
refused during a short burst, and a client that times out tries again),
and the status page's `listen queue` shows the wait.

`--request-timeout` (60 seconds) bounds the time a request's head takes
to arrive once its first byte did, and its body's (plus a second for
every 500 bytes received, so a large upload at a steady pace isn't cut):
a client that sends a byte now and then (slowloris) gets `408 Request
Timeout` and the connection closes (see [Timeouts](#timeouts-read_pacingrs)). The wait for a connection's next request is
`--keep-alive-timeout`. A request already being answered isn't cut:
that is `max_execution_time`'s job.

### nginx and Caddy

`reference/conf/` has the configurations, with comments:

| File | For |
|---|---|
| `nginx-wordpress.conf` | WordPress behind nginx: `try_files $uri $uri/ /index.php?$args`, scripts only if they exist, no PHP from `wp-content/uploads/`, hidden files refused, 64 MB uploads, long-lived static files |
| `nginx-laravel.conf` | a Laravel application: `public/` as the root, everything to `public/index.php` (Laravel's deployment guide), `$realpath_root`, every other `.php` 404, hidden files refused (not `.well-known/`) |
| `Caddyfile-wordpress`, `Caddyfile-laravel` | the same with Caddy's `php_fastcgi` |
| `nphp-fpm.conf` | the pool: a Unix socket, the status and ping pages, the access and slow logs, `process_control_timeout` |
| `nginx.conf`, `fastcgi_params` | the reference setup's nginx, which includes the two server blocks |

The nginx server blocks are the ones `reference/ref.sh` runs (`start`,
`fpm`, `browser`): its checks (W01-W12, the Laravel items) and the
browser suite pass through them, on php-fpm and on `nphp fpm`. The
Caddyfiles follow Caddy's documented `php_fastcgi` (which sets
`SCRIPT_FILENAME`, `PATH_INFO` and the index fallback); there is no
Caddy on the reference machine, so they have not been run.

### The browser suite (`tests/browser`)

A Playwright suite drives Chromium through WordPress's checklist
(W01-W12: the install wizard's form, wp-login.php, the block editor and
its REST calls, an upload through the media library of a 1600x1200 JPEG
and PNG drawn in the page's canvas, the permalink settings form, a
visitor's comment approved from the admin, search, Site Health's
JavaScript tests, the front end, WP-Cron) and the Laravel items a
browser sees (L01-L03, L07-L12, L17: routes, Blade escaping with no
alert, sessions and flash data across two browsers, the encrypted
cookie, CSRF (419 for a forged token), registration with validation
errors and old input, a form request, logout and login, a 3 MB upload
downloaded byte for byte, the production error page).

```sh
cd tests/browser && npm ci && npx playwright install chromium   # once
reference/ref.sh browser php     # php-fpm behind nginx
reference/ref.sh browser nphp    # nphp fpm behind nginx
```

`ref.sh browser` makes a fresh WordPress (its own database) and a fresh
copy of the Laravel test app (`LARAVEL_SOURCE`, with its `vendor/`) on
SQLite, starts the engine and nginx with the server blocks above, and
runs the suite with `NPHP_BROWSER_WP_URL` and
`NPHP_BROWSER_LARAVEL_URL`. W05 and W06 install from wordpress.org and
run only with `NPHP_BROWSER_NETWORK=1`. CI runs it on `nphp fpm` (the
`browser` job) with `NPHP_BROWSER_SPEED_CHECK=0`: Site Health's page-cache
check fails when the median response time is over 600 ms, and CI's
runners are slower than that allows for nphp today, so there W11 fails on
any other critical issue but only notes that one. Without the setting
(locally) W11 checks it too.

The suite found one gap in the engine: Symfony's
`Request::createFromGlobals()` reads the body of a PUT, PATCH or DELETE
with `request_parse_body()` (PHP 8.4), which nphp didn't have, so every
such request died in a fatal error (with `display_errors`, a 200 page,
where Laravel answers 405 or runs the route). nphp now has it
(`nphp_ext_standard/src/request_body_function.rs`): the urlencoded and
`multipart/form-data` bodies as php-src reads a POST's, the `$options`
limits, and php-src's exceptions (`RequestParseBodyException`) for the
limits, the boundary and an unsupported type; the multipart parts end at
`\n--boundary` as php-src's do, so a body with bare line feeds reads the
same. php-src's 18 `ext/standard/tests/http/request_parse_body` tests
pass when run through `nphp` as php-cgi, as run-tests.php runs them
(`compare_phpt.py` skips `--POST_RAW--` tests).

Results, on this machine with WordPress 7.1.5 and the Laravel test app,
W05/W06 offline:

| | php-fpm 8.5.13 | nphp fpm |
|---|---|---|
| WordPress (W01-W04, W07-W12) | 10 of 10 | 10 of 10 |
| Laravel (L01-L03, L07-L12, L17) | 9 of 9 | 9 of 9 |

## Hardening (epic 9, part A)

Part A of epic 9 (#9) checks what a client can send against PHP 8.5's
own rules (php-fpm, php-cgi, `php -S`), puts a documented limit on
everything a server reads, fuzzes the parsers and runs WordPress and
Laravel under parallel load.

### Headers and cookies (`header_function.rs`)

`header()` and `setcookie()` go through one port of php-src's
`sapi_header_op()` (`add_header_line()`):

- trailing white space (C's `isspace()`: also `\v` and `\f`) is cut;
  then any `\r`, `\n` or NUL left refuses the header with php-src's
  warning, without the function's name (`Header may not contain more
  than a single header, new line detected`, `Header may not contain NUL
  bytes`): a header can never be split into two (no response
  splitting). An empty header does nothing;
- `HTTP/...` sets the status line and the code after its first single
  space (`atoi()`, 200 without one); `Content-Type: text/...` without
  `charset=` (both compared as written) becomes `Content-type:
  ...;charset=UTF-8`; `Location:` gives 302 unless the code is already a
  3xx or 201, or 303 for a request other than GET and HEAD when the
  server knows the request is HTTP/1.1 (`php -S` and `nphp serve`; FastCGI
  and CGI leave the protocol at 1.0, as php-src does); `WWW-Authenticate:`
  gives 401;
- on the command line the headers are dropped but their response codes
  count, and "headers already sent" is checked, as in php;
- `setcookie()`/`setrawcookie()` check in php-src's order: an empty name,
  a name with `=,; \t\r\n\v\f` (up to its first NUL byte, as
  `strpbrk()` sees it), a raw value, `path` and `domain` with those
  characters, an `expires` past year 9999, `partitioned` without `secure`,
  numeric or unknown option keys, more than three arguments with an
  options array (each php's `ValueError` or `ArgumentCountError`). The
  cookie line then goes through `sapi_header_op()` like any header: a
  line break in `samesite`, or a NUL byte after the name's first one,
  gives the warning and `false`, never a second header (before, it was
  added as written);
- `http_response_code()` warns with the real place output started (it
  said `unknown:0`), and after `header('HTTP/...')` warns that it has no
  effect and keeps the status line, as PHP 8.5 does;
- `header_register_callback()` is an engine function now (it was a stub
  returning true): the callback runs once, just before the headers go
  (the first output that leaves the output buffers, `flush()` in a
  server, or the end of the request), after php-src adds the default
  content type; its own output comes first. The first output is held
  while it runs, so the callback runs with the script's frame, and an
  exception it throws surfaces at the next instruction. A callback
  registered after the headers were sent is dropped (true is returned).

### Input variables (`nphp_ext_api::sapi_request`)

`php_register_variable_ex()` and `php_default_treat_data()`, ported in
`register_request_variable()`, `parse_form_data()` and
`parse_cookie_header()`, with every limit php-src has:

| Setting | php-src's rule, as nphp does it now |
|---|---|
| `max_input_vars` (1000) | a query string (and `parse_str()`) keeps the first 1000, split at `arg_separator.input`, empty pieces skipped; a urlencoded body is split at `&` only, every piece counts and the 1001st is kept; cookies count too; a multipart field past it is dropped with one warning |
| `max_input_nesting_level` (64) | a name nested deeper removes the whole variable (the base), with the warning only when `display_errors` is off |
| `post_max_size` | the body is left out with the startup warning (`php://input` keeps it) |
| `upload_max_filesize`, `MAX_FILE_SIZE` | the file gets `UPLOAD_ERR_INI_SIZE`/`UPLOAD_ERR_FORM_SIZE` and no temporary file; `MAX_FILE_SIZE` is read with `strtoll()` |
| `max_file_uploads` (20) | the files past it are dropped, one warning |
| `max_multipart_body_parts` (-1: `max_input_vars` + `max_file_uploads`) | past it the reading stops, as on garbled part headers |

Names: leading spaces are skipped, ` ` and `.` become `_`, an unclosed
first `[` becomes `_` and keeps the rest, a deeper unclosed one drops the
tail (`a[b][c` is `a[b]`); `__Host-` and `__Secure-` names are refused at
every level (their parent arrays are still made); a multipart file whose
name has unbalanced brackets is skipped. Cookies: split at `;`, white
space trimmed, the name isn't decoded, the value is (`+` stays `+`), the
first cookie of a name wins. The order is GET, POST, then COOKIE, as in
php-src. `request_parse_body()` reads with the same code and throws
`RequestParseBodyException` at the first warning.

`max_input_time` is php-src's CPU-time limit on parsing the request's
input. nphp's servers read the body on their connection threads before a
worker runs the script, under the read deadlines below, and the parsing
itself is bounded by the limits above; the setting is kept for
`ini_get()` and isn't otherwise used.

### Request limits

| Where | Limit | Default | Option | Past it |
|---|---|---|---|---|
| `nphp serve` | the head (request line and headers) | 64 KiB | `--max-header-size` | 431 |
| `nphp serve` | header lines | 100 (Apache's `LimitRequestFields`) | `--max-header-count` | 431 |
| `nphp serve` | the body (`Content-Length` or chunked, chunk framing and trailers included) | php.ini's `post_max_size` (0: none) | `--max-body-size` | 413 |
| `nphp -S` | the body | 512 MiB | | 413 |
| `nphp fpm`, `nphp-cgi -b` | `FCGI_PARAMS` content in one request | 1 MiB | | the connection is closed |
| `nphp fpm` | the body (`CONTENT_LENGTH`, or what arrives) | 512 MiB | `--max-body-size` | `Status: 413` without running the script, then the connection closes |

php-fpm has no body limit of its own (nginx's `client_max_body_size`
is the one in front); nphp's keeps a client that talks to the socket
directly from taking a worker's memory. `nphp serve` also refuses (400)
a `Content-Length` that isn't digits or that disagrees with another one,
a `Transfer-Encoding` whose last coding isn't `chunked`, a chunk size
over 16 hex digits, and, as the production server, a method or header
name that isn't an RFC 9110 token. A body is read as it arrives: no
buffer is sized from a length the client sent.

### Timeouts (`read_pacing.rs`)

Both servers read a request in three phases, as Apache's
`mod_reqtimeout` does: waiting for its first byte (the idle timeout:
`--keep-alive-timeout` on a kept `nphp serve` connection, 5 seconds for a
new FastCGI connection as in php-src, none on a kept FastCGI
connection), its head (60 seconds from the first byte, `--request-timeout`
in `nphp serve`), and its body (the same time plus one second for every
500 bytes that arrived). A client that sends a byte now and then
(slowloris) gets `408 Request Timeout` (`nphp serve`) or a closed
connection (FastCGI), and holds no worker meanwhile in `nphp serve`;
a slow but steady upload isn't cut, however large.

Once the script runs:

- `max_execution_time` and `set_time_limit()`: CPU time, as before (see
  [The limits](#the-limits)).
- `request_terminate_timeout` (pool setting, `nphp fpm`): php-fpm's
  master logs `execution timed out (N sec), terminating` and kills the
  child. nphp's monitor thread (`slow_log::spawn_terminate_monitor()`)
  logs the same line and signals the worker's thread
  (`slow_trace::request_thread_termination()`); the engine sees it after
  the running instruction (`sleep()` and `usleep()` wake for it) and
  unwinds with `RequestTermination`: no shutdown function, no
  `FCGI_END_REQUEST`, the connection closes (nginx answers 502, as with
  php-fpm), the worker logs `child N exited on signal 15 (SIGTERM) after
  N seconds from start` and a new worker takes its place. A request
  blocked in another built-in function (a database query) is ended when
  that function returns.

### Fuzzing (`crates/nphp_sapi/tests/parser_fuzz_test.rs`)

A deterministic fuzz test on stable Rust, part of `cargo test`: a seeded
SplitMix64 generator mutates valid inputs (flipped bits, cut, repeated
and spliced pieces, length fields at their extremes, random bytes) for
six targets: `read_incoming_request()` (several FastCGI requests on one
connection, then `init_request_info()`), `parse_name_value_items()`,
`read_http_request()` (both flavors, pipelined),
`parse_form_data()` and `parse_cookie_header()`, and
`read_multipart_form()` with `read_boundary_parameter()`. Every input
must be read without a panic, without taking over 20 seconds (a
watchdog thread) and without an allocation over 64 MiB (a counting
global allocator), from inputs of at most 16 KiB.
`NPHP_FUZZ_ITERATIONS` sets the inputs per target (2000 by default, for
CI) and `NPHP_FUZZ_SEED` the seed; the files in
`crates/nphp_sapi/tests/fuzz_corpus/` (`<target>-<what>.bin`) run first
every time: the inputs of the bugs fixed here.

```sh
NPHP_FUZZ_ITERATIONS=2000000 cargo test --release -p nphp_sapi --test parser_fuzz_test
```

Bugs found and fixed (by review while porting, then held by the corpus):
a chunk size that overflowed when the chunk's length was added and asked
for a huge buffer; a `Content-Length` whose buffer was allocated before
any body came; a FastCGI body with no limit; `ParameterEnvironment`'s
quadratic `set_value()` with thousands of parameters; the header
injection through `setcookie()`'s `samesite` and `setrawcookie()`. The
fuzzing itself (12 million inputs, then more with other seeds; see
[Results](#part-a-of-epic-9-december-2026)) found no panic, hang or large
allocation after these.

### Concurrency

- Sessions: the files handler holds `flock(LOCK_EX)` on the session's file
  from `session_start()` until the session is written and closed
  (`session_write_close()`, or the request's end), tried again when a
  signal interrupts the wait, as php-src's `ps_files_open()`; with
  `session.lazy_write` an unchanged session is only touched. Two requests
  with one session id run one after the other.
- `tools/concurrency_check.py` (`reference/ref.sh concurrency
  php|nphp|nphp-serve`) sends 8 requests at once for each check: WordPress
  logins (one user each: logins of one user at once overwrite each
  other's session tokens in WordPress itself, on php-fpm too), REST media
  uploads, one PHP session changed by every client (the counter must end
  at 8), Laravel registrations (database sessions on SQLite) and 1 MB
  uploads read back byte for byte. nphp's results must equal php-fpm's.
- fileinfo in parallel workers: the check found Laravel's upload failing
  now and then on `nphp fpm` (`finfo::file(): Stream does not support
  seeking`, and once the heap corrupted). The libmagic shim
  (`crates/nphp_libmagic_sys/shim/php_shim.c`) kept the stream libmagic
  reads and the fatal-error jump target in process-wide statics, so one
  worker's call read another's stream. They are thread-local now; the
  compiled-pattern cache is shared under a mutex (a cached pattern is
  read-only, so `pcre2_match()` shares it), the match context is made
  once (`pthread_once()`), and `magic_load()` runs one at a time (its
  type tables and parsing state are libmagic statics). php-src has no
  such problem: php-fpm's workers are processes.

## Soak tests (epic 9, part B)

`tools/soak_test.py` (`reference/ref.sh soak php|nphp|nphp-serve`) keeps
a server busy for a long time and checks that nothing fails and that
nothing grows. `ref.sh soak` starts, for WordPress and then for the
Laravel test app, a fresh site and a fresh server (php-fpm or `nphp fpm`
behind nginx with the same pool of 4 workers, or `nphp serve` alone with
4 workers), and 8 clients loop for `SOAK_DURATION` seconds (1,800 by
default) over a weighted mix:

- WordPress: the front page, a post (its permalink), search, the REST
  API, the feed, admin pages as a logged-in administrator (one user per
  client), comments, `wp-cron.php` and logins;
- Laravel: the welcome page, routes with parameters, Blade, a database
  listing, a session value written and read back, a CSRF form, a 404,
  registration, logout and login, and 64 KB uploads read back byte for
  byte. The Laravel copy uses MySQL: SQLite with 8 writers answers
  "database is locked" now and then on php-fpm as on nphp.

Every answer's status and a marker in its body are checked; a wrong
status, a missing marker, a network error or a timeout is an error. The
server's resident memory (the process and its children: php-fpm's
workers) is sampled every 5 seconds. A run passes with no error and no
memory growth: after the warm-up (a quarter of the run, at least a
minute) the samples are split in two halves, and neither the second
half's least-squares slope times its length nor the second half's peak
over the first half's may pass 5% of the median (at least 16 MiB). The
result file (`soak-<app>.json` in the site's folder) has the requests,
the errors, the latency percentiles per page and the samples.

`reference/ref.sh speed php|php-noopcache|nphp|nphp-serve` times each
main page of both apps one request at a time (`SPEED_REQUESTS`, 30 by
default, after 5 warm-up requests); `php-noopcache` is php-fpm with
`opcache.enable=0`.

CI's browser job runs `ref.sh soak nphp` for 3 minutes per app after the
browser suite.

## Tests

- Part B of epic 9: `tools/soak_test.py` (`reference/ref.sh soak
  php|nphp|nphp-serve`, and `ref.sh speed php|php-noopcache|nphp|nphp-serve`
  for the page times; see [Soak tests](#soak-tests-epic-9-part-b));
  `fpm_server_test.rs`'s `check_worker_memory_stays_flat` (one worker
  answering 300 requests that include files, `eval()`, make closures,
  generators, exceptions and sessions: its memory after warming up may not
  grow by 64 KiB, and a top-level `static` in an included file restarts
  with each request); CI's browser job runs `ref.sh soak nphp` for three
  minutes per app.
- Part A of epic 9: `parser_fuzz_test.rs` (above; with
  `check_http_limit_answer`, each HTTP regression input's status);
  `fpm_server_test.rs`'s comparison with php-fpm gained header and cookie
  injection, the cookie checks, `http_response_code()` after a status
  line, `header_register_callback()` (at the first output and at
  `flush()`), tricky query strings, cookies, nesting past
  `max_input_nesting_level`, form and multipart field names and a POST
  redirect; `check_terminate_timeout_and_body_limit` (a spinning and a
  sleeping script ended by `request_terminate_timeout`, php-fpm's log
  lines, the pool still serving, a 413); `check_session_lock_serializes_requests`
  (two requests with one session id: 1 then 2, one after the other;
  with `session_write_close()` at once); `web_server_test.rs`'s
  `check_serve_request_limits` (413 for a body by length, chunked and by
  an overflowing chunk size, 431 by size and count, 400 for conflicting
  lengths and a bad coding, 408 for a head that never ends); and the
  differential test `extension_standard/header_safety.php` (the command
  line's header rules, the cookie errors, the callback, `parse_str()`);
  `fpm_server_test.rs`'s `check_parallel_finfo_stays_per_request` (four
  workers running `finfo::file()` on 1 MiB files at once: the server
  crashed or warned before the shim's fix).
- `crates/nphp_cli/tests/server_control_test.rs` (part 3b): the status
  page in its five formats, the ping page and `fpm_get_status()`
  compared with the host's php-fpm (the headers, the labels and keys,
  the access-log line with the times masked); the slow log's trace,
  identical to php-fpm's once addresses, times and pids are masked;
  `SIGUSR2` while a 1.5-second request runs (it finishes, a new request
  is answered), `SIGUSR1` after the logs were moved (new files), and
  `SIGQUIT` while a request runs (it finishes, the server exits 0); a
  wrong `access.format` refused; `nphp serve`'s status and access log,
  its connection cap (a third connection waits for one of two to time
  out with 408) and its signals.
- `crates/nphp_cli/tests/web_server_test.rs`'s
  `check_request_parse_body` (part 3b): `request_parse_body()` for a PUT
  through `nphp` as php-cgi: a urlencoded body, a multipart body with a
  field and a file (with CRLF and with bare line feeds), the
  `max_input_vars`, `max_file_uploads` and `max_multipart_body_parts`
  options, an unsupported or missing content type, a missing and an
  unclosed boundary, `post_max_size` on a urlencoded body (a warning),
  and the `$options` errors, each with php-cgi 8.5's answer.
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
- `nphp serve` has no TLS, HTTP/2 or compression (a proxy in front
  does them), and serves `index.php`/`index.html` only; its access log,
  connection cap and graceful reload came with part 3b.
- php-cgi's `.user.ini` files, `cgi.nph`, `cgi.rfc2616_headers` and
  `cgi.check_shebang_line=0` aren't read.

### Part A of epic 9 (December 2026)

Fuzzing (release build, 2 million inputs for each of the six targets):
12 million inputs with seed 20261206 and 12 million with seed 777123,
about 16 seconds each, without a panic, a hang or an allocation over
64 MiB.

`reference/ref.sh concurrency` (8 clients at once per check, 4 workers,
WordPress 7.1.5 and the Laravel 13 skeleton, on this machine's 12 cores):

| Check | php-fpm 8.5.13 | `nphp fpm` | `nphp serve` |
|---|---|---|---|
| wp-login (8 users) | 8 of 8, 5.8 s | 8 of 8, 9.1 s | 8 of 8, 9.9 s |
| wp-upload (REST media) | 8 of 8, 0.3 s | 8 of 8, 1.1 s | 8 of 8, 1.2 s |
| php-session (one session, counter ends at 8) | 8 of 8, 0.8 s | 8 of 8, 0.8 s | 8 of 8, 0.8 s |
| laravel-register | 8 of 8, 1.0 s | 8 of 8, 2.1 s | 8 of 8, 1.8 s |
| laravel-upload (1 MB, read back) | 8 of 8, 0.3 s | 8 of 8, 1.1 s | 8 of 8, 1.3 s |

Before the libmagic shim's fix (see [Concurrency](#concurrency)),
`nphp fpm`'s laravel-upload failed for one client in eight, and a
FastCGI client sending `finfo::file()` requests from 8 threads crashed the
server within 320 requests; after it, 1,680 such requests gave the right
type every time.

### Part B of epic 9 (December 2026)

Soak tests (`reference/ref.sh soak`, 8 clients, 4 workers, WordPress 7.1.5
and the Laravel test app on MySQL, on this machine's 12 cores; the first
`nphp fpm` WordPress run shared the machine with a release build and a
PHPUnit run, so its latencies are higher than they would be alone):

| Server, app | Length | Requests | Errors | Latency p50 / p95 | RSS after warm-up, end | Second-half slope |
|---|---|---|---|---|---|---|
| php-fpm 8.5.13, WordPress | 10 min | 29,668 (49.4/s) | 0 | 137 / 334 ms | 277, 284 MB | 7.9 MB/h |
| php-fpm 8.5.13, Laravel | 10 min | 114,082 (190/s) | 0 | 26 / 219 ms | 266, 271 MB | 1.0 MB/h |
| `nphp fpm`, WordPress | 30 min | 8,866 (4.9/s) | 0 | 1,553 / 2,688 ms | 389, 387 MB | 5.8 MB/h |
| `nphp fpm`, Laravel | 30 min | 40,737 (22.6/s) | 0 | 330 / 563 ms | 333, 333 MB | 0.0 MB/h |
| `nphp serve`, WordPress | 10 min | 4,010 (6.7/s) | 0 | 1,214 / 1,749 ms | 375, 379 MB | 18.7 MB/h |
| `nphp serve`, Laravel | 10 min | 13,691 (22.8/s) | 0 | 328 / 561 ms | 254, 260 MB | 20.0 MB/h |

Every run passed (a slope times the half's length stays far under the
limit: 1 to 3 MB against 16 to 19 MB). `nphp serve`'s 10-minute runs end
on a slower climb that the 30-minute `nphp fpm` runs don't show once
warm; worth a longer run when `nphp serve` gets one. The first 30-minute
Laravel run on `nphp fpm` (39,964 requests) had one error: an upload of
64 KB of random bytes that libmagic took for an Amiga font (php's finfo
says the same of that file), a type with no extension, so Laravel stored
it without one and the download route (which wants one) answered 404.
The soak tool now uploads text; the run above is the rerun. CI's
3-minute run (`SOAK_DURATION=180 ref.sh soak nphp`) passed here too:
WordPress 1,215 requests and Laravel 3,927, no error, 1 MB and 0.2 MB
projected growth against limits of 20 and 17 MB.

Long-running CLI scripts, compared with php 8.5.13 (see
[07-compiler-and-vm.md](07-compiler-and-vm.md#long-running-scripts-epic-9-part-b)):

| Script | php | nphp before | nphp after |
|---|---|---|---|
| 1 million rounds of every cycle shape (objects, arrays, closures binding `$this`, generators, `yield from`, fibers, `SplObjectStorage`, `WeakMap`, exceptions with traces) | flat, RSS 26.8 MB, 29 s | past `memory_limit` (generator cycles never collected) | flat (usage between 2 and 15 MB), RSS 46 MB, 64 s |
| `artisan queue:work`, one job class (SQLite queue) | 20,000 jobs: RSS 77.4 to 78.1 MB | | 6,000 jobs: RSS 127.1 to 127.7 MB, 595 s |
| Laravel booted again and again in one script | 27 KB a boot | 818 KB a boot | 20 KB a boot |
| The test app's suite 41 times in one PHPUnit run (2,050 tests) | `memory_get_usage()` 111 to 147 MB (18 KB a test), RSS 177 to 215 MB, 57 s | 1 MB a test, past 128M | 303 to 346 MB (23 KB a test), RSS 457 MB at the end, 721 s |

PHPUnit keeps every test's result and the test objects, so both grow by
the same order; nphp's resident memory grows more than its usage
(allocator fragmentation), and it is 12 times slower (no JIT yet).

Page times, one request at a time after 5 warm-up requests, 30 timed
(`reference/ref.sh speed`, same pool and nginx), median / p95 in ms:

| Page | php-fpm, OPcache | php-fpm, no OPcache | `nphp fpm` |
|---|---|---|---|
| WordPress front page | 69 / 106 | 196 / 204 | 568 / 615 |
| WordPress post | 73 / 115 | 198 / 212 | 546 / 648 |
| WordPress search | 80 / 105 | 204 / 226 | 612 / 656 |
| WordPress REST posts | 48 / 76 | 176 / 196 | 366 / 392 |
| WordPress RSS feed | 40 / 58 | 162 / 194 | 223 / 238 |
| `wp-login.php` | 15 / 22 | 155 / 167 | 163 / 183 |
| Admin dashboard | 67 / 100 | 213 / 229 | 520 / 565 |
| Admin posts list | 99 / 121 | 221 / 233 | 613 / 642 |
| Block editor (`post-new.php`) | 131 / 153 | 293 / 319 | 1,359 / 1,438 |
| Laravel welcome | 10 / 15 | 99 / 123 | 116 / 139 |
| Laravel route with a parameter | 8 / 9 | 94 / 109 | 115 / 129 |
| Laravel Blade view | 9 / 12 | 100 / 112 | 118 / 139 |
| Laravel posts (database) | 15 / 25 | 101 / 115 | 140 / 161 |
| Laravel session read | 17 / 25 | 93 / 105 | 112 / 136 |
| Laravel login form | 9 / 14 | 98 / 109 | 118 / 138 |
| Laravel dashboard (logged in) | 12 / 27 | 100 / 105 | 151 / 172 |

The one page over a second is the block editor. Timing its phases with
a must-use plugin (php -S with OPcache against `nphp serve`, same site)
showed nothing out of line: every phase takes 10 to 11 times php's
(loading to `wp_loaded` 97 ms against 9 ms; the REST preload and the
editor's settings, up to `admin_enqueue_scripts`, 850 ms against 80 ms;
sending the 720 KB page 140 ms against 10 ms), the same ratio as the
other admin pages. It is the engine's speed, for roadmap step 7, not a
slow path to fix here.

Bugs found and fixed by part B: cycles through generators, fibers,
`SplObjectStorage` and `WeakMap` never collected; the collector's
threshold growing when destructors freed the garbage; every `include`
and `eval()` of the same code kept as a new unit until the request
ended; a server's cached file included twice in a request keeping its
top-level `static` variables; `memory_get_usage()` drifting in server
workers (blocks freed on another thread: about 730 bytes a request up
on `nphp serve`), which now starts each request at the same size; the
soak tool's random uploads.
