# Laravel acceptance checklist

This is what "Laravel works on nphp" means. The first goal is reached for
Laravel when every item below passes on nphp exactly as it does on real
PHP 8.5.

Pinned versions are in [00-overview.md](00-overview.md#pinned-targets).

## How the checklist is used

1. **On real PHP first.** Every item must pass on the
   [reference setup](04-reference-setup.md): the Laravel test app in
   `reference/laravel-app/`, served by php-fpm 8.5 behind nginx. An item
   that fails there is a bug in the test app or the checklist, not in nphp.
2. **Then on nphp.** The same app and the same checks run with nphp in
   place of php-fpm (from roadmap step 6). An item passes when the result
   matches real PHP: same status codes, same rendered pages (apart from
   times, tokens and other values that change on every request), same
   database contents, same log lines.

Each item has an ID (`L01`, ...) for use in issues, commits and test
names. **Checked by** says how the item is verified:

- **PHPUnit:** tests in `reference/laravel-app/tests/Feature/`, one file
  per item (`L02RoutingTest.php`, ...), each in a PHPUnit group named after
  the item. Run one item with `php8.5 artisan test --group=L02`.
- **`ref.sh check`:** an HTTP check through the real web server. It covers
  what PHPUnit can't: cookies and sessions across real requests, CSRF
  (Laravel turns it off in PHPUnit tests), uploads through nginx, and the
  production error page. It also runs the whole PHPUnit suite on SQLite
  (L16) and again on MySQL (L05).

## The checklist

| ID | Feature | What must work | Checked by |
|---|---|---|---|
| L01 | Boot | `GET /` returns 200 and renders the welcome page. `php artisan about` runs. | `ref.sh check`, PHPUnit |
| L02 | Routing | Route parameters, optional parameters, named routes and `route()`, route groups with prefixes and middleware, resource controllers, route model binding, 404 for unknown routes, 405 for a wrong method. | PHPUnit |
| L03 | Blade | Layouts and `@extends`/`@section`/`@yield`, components (class and anonymous) with slots and attributes, `@if`/`@foreach`/`@forelse`, `{{ }}` escaping and `{!! !!}`, `@include`, `@csrf`, `@error`. Compiled views are cached and re-compiled when the template changes. | PHPUnit |
| L04 | Eloquent on SQLite | Create, read, update, delete; `hasMany`/`belongsTo`/`belongsToMany` relations; eager loading; query scopes; casts (dates, enums, JSON); accessors and mutators; pagination; soft deletes; transactions with rollback. | PHPUnit |
| L05 | Eloquent on MySQL | The same as L04, against MySQL 8. | `ref.sh check` (the PHPUnit suite on MySQL) |
| L06 | Migrations | `migrate`, `migrate:rollback`, `migrate:fresh --seed`, with factories and seeders, on SQLite and MySQL. | PHPUnit |
| L07 | Sessions | Values written in one request are read in the next (file and database drivers). Flash data lives for exactly one request. | PHPUnit, `ref.sh check` |
| L08 | Encrypted cookies | A cookie set by the app is encrypted in the response and decrypted on the next request; a tampered cookie is ignored. | PHPUnit, `ref.sh check` |
| L09 | CSRF | A POST form with `@csrf` succeeds. The same POST without the token returns 419. | `ref.sh check` |
| L10 | Validation | Form requests and `$request->validate()`: errors are flashed and shown with `@error`, old input is kept, JSON requests get a 422 with error messages. Rules include `required`, `email`, `unique`, `confirmed`, `min`/`max`, `enum`, `date`, `file`, `image` (the `image` rule's test makes its PNG with gd, built since epic 7). | PHPUnit |
| L11 | Login | Register, log in, log out, "remember me", and password reset, using [Laravel Fortify](https://github.com/laravel/fortify), the authentication backend of the official starter kits. Pages behind the `auth` middleware redirect guests to the login page. | PHPUnit, `ref.sh check` |
| L12 | File uploads | A multipart upload is validated, stored with `Storage` on the local disk, and downloaded back byte for byte, including a file larger than 2 MB. | PHPUnit, `ref.sh check` |
| L13 | Cache | `Cache::put`/`get`/`remember`/`forget`, expiry, and atomic `increment`, with the file and database stores. | PHPUnit |
| L14 | Queue | A job dispatched to the database queue is run by `php artisan queue:work --once`; a failing job is retried and then recorded in `failed_jobs`. | PHPUnit |
| L15 | Mail | A mailable rendered from a Blade template is "sent" with the `log` driver and appears in `storage/logs/laravel.log`. | PHPUnit |
| L16 | Test suite | `php artisan test` runs the test app's whole PHPUnit suite, and every test passes, on SQLite and on MySQL. | `ref.sh check` |
| L17 | Errors | An exception in a controller returns a 500 page in production mode and logs the exception with its stack trace. | PHPUnit, `ref.sh check` |

## The console items

`reference/ref.sh console php|nphp` runs the Laravel test app's artisan
commands (and WordPress's command-line items, C01 and C02 in
[the WordPress checklist](03-wordpress-acceptance.md#the-console-items))
with no web server: a fresh copy of the app on SQLite, the engine started
as `php -n` with only the extensions nphp has, or as nphp. CI's
"Console check" job runs it on a clean runner, after `ref.sh setup`, under
php and then nphp. Each command's output is kept in
`/tmp/nphp-ref-$(id -u)/console-<engine>/console-*.txt`.

| ID | What must work |
|---|---|
| C03 | `artisan about`, `inspire` and `list` |
| C04 | `artisan migrate:fresh --seed`, `migrate:rollback`, `migrate`, then `migrate:status` shows every migration ran |
| C05 | A job queued from the command line (`artisan visit:queue`, in `routes/console.php`) is run by `artisan queue:work database --once` |
| C06 | `artisan config:cache`, `route:cache`, `view:cache`, `event:cache`, `route:list`, `optimize:clear` |
| C07 | `artisan make:controller` and `make:model --migration` write their files, and the new migration runs |
| C08 | `artisan test`: the test app's whole PHPUnit suite passes |

Results (2026-12-06, PHP 8.5.13): every item passes under php and under
nphp.

## The laravel/framework test suite

Epic 6 also runs the framework's own PHPUnit suite under nphp and under
php on the same machine, and compares the results test by test.

**How it was run** (2026-12-06, epic 9): `tools/run_laravel_framework_suite.sh`,
on laravel/framework v13.44.1 with PHPUnit 13.4.8, installed with
`composer install --no-scripts --no-plugins`. Each directory under
`tests/` (and each directory under `tests/Integration/`) runs as one
`vendor/bin/phpunit --log-junit` call, and
`tools/compare_phpunit_results.py` compares the logs test by test. Both
engines start with `-n`; php 8.5.13 then loads, as shared extensions, only
the ones nphp has (this build of php also has pcntl, sodium and opcache
built in). Tests that need services that weren't running (Redis,
Memcached, DynamoDB, a MySQL or PostgreSQL server) skip under both.

| | Tests | Pass | Fail | Error | Skip |
|---|---|---|---|---|---|
| php 8.5.13 | 16788 | 15955 | 2 | 6 | 825 |
| nphp | 16783 | 15948 | 3 | 5 | 827 |

The tests that fail under php fail under nphp too, apart from
`FilesystemTest::testSharedGet` (see below). They fail for reasons
outside the engine: this machine, missing services, or optional packages.

The 2026-12-04 run (epic 6) started php with a fixed list of extensions
without intl. With intl, the e-mail validation rules `email:spoof` and
`email:dns` run too: they needed intl's `Spoofchecker` and
`dns_get_record()`, which epic 9 added, and
`Validation\ValidationEmailRuleTest` now passes under both engines.

**Exclusion list.** Every remaining difference comes from **pcntl**, which
this php has built in and nphp doesn't have (process control is not part
of the first goal), or from **AVIF**, which this php's gd reads and writes
and nphp's gd doesn't (its libgd is built without libavif, which would
mean vendoring libavif and its codecs):

| Test | php | nphp | Why |
|---|---|---|---|
| `Queue\QueueWorkerTest::testInterruptibleJobIsNotifiedWhenTheJobTimesOut`, `::testTimeoutIsStillHandledWhenNotifyingTheJobFails` | pass | skip | `#[RequiresPhpExtension('pcntl')]` |
| `Foundation\Cloud\QueueTest::testItExitsWithTheTimedOutExitCodeWhenKilledForManagedQueues` | pass | skip | needs pcntl |
| `Console\Scheduling\ScheduleWorkCommandTest::test_stop_signal_marks_the_worker_to_quit` | pass | skip | needs pcntl |
| `Filesystem\FilesystemTest::testSharedGet` | error | skip | needs pcntl (it forks) |
| `Integration\Database\Queue\QueueTransactionTest::testItCanHandleTimeoutJob` (4 data sets), `BatchableTransactionTest::testItCanHandleTimeoutJob` | skip | not run | the class requires pcntl, so PHPUnit leaves the test out entirely |
| `Foundation\FoundationDevCommandsTest::testRegisterDefaultsRegistersExpectedCommands` | pass | fail | `DevCommands::registerDefaults()` adds `pail` only when `pcntl_fork()` exists, so nphp registers 3 commands instead of 4 |
| `Image\Drivers\GdDriverTest::test_processes_avif_input`, `::test_processes_optimize_to_avif` | pass | skip | AVIF: `imageavif()` and `imagecreatefromavif()` aren't in nphp's gd |

The engine fixes this comparison led to are in the epic 6 pull requests,
each with a differential test in `tests/differential_run/`.

## Not in the first goal

These are real Laravel features but not needed for the first goal. They
become checklist items later:

- Octane, Horizon, Reverb (WebSockets), Redis drivers, PostgreSQL.
- Front-end builds (Vite). The test app's pages work without built assets.
- Broadcasting, notifications other than mail, scheduled tasks
  (`schedule:run`).
