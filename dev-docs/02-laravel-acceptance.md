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
names. **Checked by** says how the item is verified: a PHPUnit test in the
test app (`php artisan test`), an HTTP check in `reference/ref.sh check`,
or both. Items still marked *planned* have no check yet.

## The checklist

| ID | Feature | What must work | Checked by |
|---|---|---|---|
| L01 | Boot | `GET /` returns 200 and renders the welcome page. `php artisan about` runs. | `ref.sh check` |
| L02 | Routing | Route parameters, optional parameters, named routes and `route()`, route groups with prefixes and middleware, resource controllers, route model binding, 404 for unknown routes, 405 for a wrong method. | planned |
| L03 | Blade | Layouts and `@extends`/`@section`/`@yield`, components (class and anonymous) with slots and attributes, `@if`/`@foreach`/`@forelse`, `{{ }}` escaping and `{!! !!}`, `@include`, `@csrf`, `@error`. Compiled views are cached and re-compiled when the template changes. | planned |
| L04 | Eloquent on SQLite | Create, read, update, delete; `hasMany`/`belongsTo`/`belongsToMany` relations; eager loading; query scopes; casts (dates, enums, JSON); accessors and mutators; pagination; soft deletes; transactions with rollback. | planned |
| L05 | Eloquent on MySQL | The same as L04, against MySQL 8. | planned |
| L06 | Migrations | `migrate`, `migrate:rollback`, `migrate:fresh --seed`, with factories and seeders, on SQLite and MySQL. | planned |
| L07 | Sessions | Values written in one request are read in the next (file and database drivers). Flash data lives for exactly one request. | planned |
| L08 | Encrypted cookies | A cookie set by the app is encrypted in the response and decrypted on the next request; a tampered cookie is ignored. | planned |
| L09 | CSRF | A POST form with `@csrf` succeeds. The same POST without the token returns 419. | planned |
| L10 | Validation | Form requests and `$request->validate()`: errors are flashed and shown with `@error`, old input is kept, JSON requests get a 422 with error messages. Rules include `required`, `email`, `unique`, `confirmed`, `min`/`max`, `in`, `date`, `file`, `image`. | planned |
| L11 | Login | Register, log in, log out, "remember me", and password reset, using the authentication of an official Laravel starter kit. Pages behind the `auth` middleware redirect guests to the login page. | planned |
| L12 | File uploads | A multipart upload is validated, stored with `Storage` on the local disk, and downloaded back byte for byte, including a file larger than 2 MB. | planned |
| L13 | Cache | `Cache::put`/`get`/`remember`/`forget`, expiry, and atomic `increment`, with the file and database stores. | planned |
| L14 | Queue | A job dispatched to the database queue is run by `php artisan queue:work --once`; a failing job is retried and then recorded in `failed_jobs`. | planned |
| L15 | Mail | A mailable rendered from a Blade template is "sent" with the `log` driver and appears in `storage/logs/laravel.log`. | planned |
| L16 | Test suite | `php artisan test` runs the test app's whole PHPUnit suite, and every test passes. | `php artisan test` |
| L17 | Errors | An exception in a controller returns a 500 page in production mode and logs the exception with its stack trace. | planned |

## Not in the first goal

These are real Laravel features but not needed for the first goal. They
become checklist items later:

- Octane, Horizon, Reverb (WebSockets), Redis drivers, PostgreSQL.
- Front-end builds (Vite). The test app's pages work without built assets.
- Broadcasting, notifications other than mail, scheduled tasks
  (`schedule:run`).
