# The web server: `nphp fpm`

Epic 8 (#8) puts nphp behind a web server. This page covers its first
part: the request lifecycle of a long-running server, the request limits,
the FastCGI server `nphp fpm` (in place of php-fpm, for nginx, Caddy or
Apache), its worker pool, the bytecode cache the workers share, and the
OPcache API on top of it. CGI (`nphp-cgi`), `nphp serve` and the
operations side (configurations for both apps, logs, reload, status) come
next.

The reference is PHP 8.5.13's php-fpm (`sapi/fpm/fpm/fpm_main.c`,
`main/fastcgi.c`) and the SAPI layer (`main/SAPI.c`, `main/main.c`,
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

## The FastCGI protocol (`fastcgi_record.rs`, `fpm_request.rs`)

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

## A request (`fpm_request.rs`)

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

## Workers (`fpm_server.rs`)

php-fpm forks worker processes. `nphp fpm` runs worker threads in one
process, so the compiled units (immutable, `Arc`ed, see
[07-compiler-and-vm.md](07-compiler-and-vm.md)) are shared, and the pool
is sized by `pm.max_children`. Every worker accepts on the same socket.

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
