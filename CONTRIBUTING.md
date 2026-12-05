# Contributing to nphp

Thank you for helping. nphp is a PHP engine, so it has stricter rules than
most projects: one wrong token or one missing warning breaks real
applications. You don't need to have built a compiler before. You do need
to check everything against real PHP.

Start with these:

- [dev-docs/00-overview.md](dev-docs/00-overview.md): the design, the
  pinned target versions and the roadmap.
- [dev-docs/01-how-to-start.md](dev-docs/01-how-to-start.md): install the
  tools, build, run the tests and find your way around the code.

## The rules

### 1. PHP is always right

nphp must behave exactly like PHP 8.5: the same tokens, the same syntax
errors and, later, the same output, warnings and deprecations, byte for
byte. Never write behavior from memory of how PHP "should" work. Ask PHP:

```bash
php8.5 -l test.php
```

```bash
php8.5 -r 'var_dump(token_get_all("<?php \$a?->b;"));'
```

Make nphp agree, then add a test that proves it. If you think PHP itself is
wrong, nphp still copies it; report it to PHP instead.

PHP rejects some programs while *parsing* ("Parse error") and others while
*compiling* ("Fatal error", for example `abstract final class`). The first
kind belongs in the parser, the second in the compiler (roadmap step 2).

### 2. Follow the roadmap

Work happens in the order of the
[roadmap](dev-docs/00-overview.md#roadmap-to-the-first-goal): each step
builds on the one before. Ideas for later steps (the web server, the JIT,
more extensions) are welcome as issues, but please don't build them early.
A pull request for a later step will be asked to wait.

### 3. Every change comes with a test

| Change | Test |
|---|---|
| A bug fix | first a test that fails without the fix, then the fix |
| New syntax | a snippet in `crates/nphp_syntax/tests/syntax_vs_php.rs`, plus an S-expression test in `php_parser/tests.rs` if precedence or structure matters |
| `nphp run` runs something new | a script in `tests/differential_run/` that real PHP and nphp must run identically, and the php-src tests it makes pass added to `tests/phpt_pass_list.txt` (see [05-test-harness.md](dev-docs/05-test-harness.md)) |
| A runtime rule (conversion, comparison, arrays, objects) | a unit test in its module in `crates/nphp_runtime/src/`, written from what `php8.5` prints; for conversions and comparisons, a sample value in `crates/nphp_runtime/tests/php_truth_table_test.rs` |
| A new fixture | a runnable `.php` file in `tests/fixtures/php85/`, then `UPDATE_SNAPSHOTS=1 cargo test` to create its `.tokens` snapshot |
| A reference check | a PHPUnit test in `reference/laravel-app/tests/Feature/` or a `check_...` step in `reference/ref.sh` (see [04-reference-setup.md](dev-docs/04-reference-setup.md#adding-a-check)) |

Read every new or changed `.tokens` snapshot before committing. An
unexpected change there is a bug, not noise.

### 4. Hostile input must never crash nphp

nphp will run behind web servers, so any input must give an error, never
a panic, a stack overflow or a hang. Think about deep nesting, huge files,
truncated input and invalid UTF-8. Recursion goes through the depth guards
in `crates/nphp_syntax/src/php_parser/mod.rs` (`enter_nesting`/`leave_nesting`, `grow_stack`).

### 5. No changes to the applications

WordPress and Laravel must run **unmodified**. A fix in nphp never patches
them, adds must-use plugins or changes their settings to make a check
pass. The same goes for the acceptance checks in `reference/`.

### 6. Pinned versions change on purpose

The versions in [00-overview.md](dev-docs/00-overview.md#pinned-targets)
(PHP 8.5, WordPress 7.1.5, Laravel 13) change only in a commit of their
own, with every result measured again. The exact PHP and Rust versions
the tests run with are pinned in [`docker/Dockerfile`](docker/Dockerfile).

### 7. Names and member order

Every name you add or change follows four rules, in Rust, PHP, Python and
shell alike. The details, examples and exceptions are in
[.claude/skills/nphp-code-style/SKILL.md](.claude/skills/nphp-code-style/SKILL.md),
which AI coding agents also load ([AGENTS.md](AGENTS.md)).

1. **Functions and methods start with a verb:** `parse_statement`,
   `find_operator_precedence`, `is_keyword`.
2. **Every name has at least two words:** `byte_offset`, not `pos`;
   `char_index`, not `i`.
3. **No irregular plural nouns.** A plural that is the singular plus `s`
   is fine (`tokens`, `shards`, `list_shards`). Any other plural, or a
   noun with no plural of its own, becomes the singular noun plus `_items`
   (preferred), `_elements` or `_map`: `product_category_items`, not
   `product_categories`; `news_items`, not `news`; `child_node_items`, not
   `children`.
4. **Members in order of visibility:** public, then protected
   (`pub(crate)` in Rust), then private, with constants before methods in
   each group.

Names fixed by something outside our control (trait and interface methods,
Rust's `new`, framework conventions, names copied from PHP) are left as
they are. Older code is renamed when it is touched, not in bulk.

## Before you open a pull request

```bash
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && NPHP_REQUIRE_PHP=1 cargo test
```

`NPHP_REQUIRE_PHP=1` makes the tests that compare nphp with PHP fail
instead of skip when PHP 8.5 isn't installed, so you know they really ran.

To get exactly what CI gets (the same PHP, Rust and Python), run the same
commands in the test environment image with Docker:

```bash
tools/run_in_docker.sh sh -c 'cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test'
```

When a test passes on your machine but fails in CI (or the other way
round), run it this way first. See
[05-test-harness.md](dev-docs/05-test-harness.md#the-test-environment-image).

If you changed the parser, also run the real-world corpus (step 6 of
[01-how-to-start.md](dev-docs/01-how-to-start.md#6-optional-the-real-world-corpus)):
WordPress and Laravel must still parse with 0 errors, and
`tools/compare_phpt.py` must still report 0 parser bugs.

If you changed `reference/`, run `reference/ref.sh check` and make sure
every item passes.

## What CI checks

Every pull request runs [`.github/workflows/ci.yml`](.github/workflows/ci.yml)
when it is opened or reopened and after every push to it; a push to a
branch without a pull request runs nothing. To run every job again
without pushing, comment on the pull request with:

```
/run-ci
```

The comment re-runs the pull request's latest CI run (owner, members and
collaborators only; [`.github/workflows/ci-comment.yml`](.github/workflows/ci-comment.yml)),
and its results show in the pull request's checks. CI can also be started
by hand from the Actions tab.


| Job | What it checks |
|---|---|
| Rust tests (vs PHP 8.5) | `cargo fmt --check`, clippy with warnings as errors, and `cargo test` in the test environment image (`docker/Dockerfile`), so every comparison with PHP runs, including the differential tests |
| Builds on Rust 1.88 | the oldest supported Rust (`rust-version` in `Cargo.toml`) still builds nphp |
| Static musl build | nphp builds as a static Linux binary (no shared libraries, for shared hosting) and prints what PHP prints for `tests/static_build/smoke_test.php` |
| Real-world corpus | in the same image: the pinned WordPress and Laravel parse with no errors; nphp agrees with PHP 8.5 on every program in php-src's `Zend/tests` |
| php-src tests N | one job per shard of at most 3000 of php-src's tests, all at the same time: every test of the shard in `tests/phpt_pass_list.txt` still passes with `nphp run`, also from saved and loaded units |
| php-src tests summary | the pass rate per folder of all the shards, in the job summary |
| Database drivers (MySQL and PostgreSQL) | with MySQL 8.4 and PostgreSQL 18 service containers: every test of `tests/phpt_server_pass_list.txt` (php-src's `ext/pdo_mysql` and `ext/pdo_pgsql` tests) still passes, the differential tests that need a server (`NPHP_TEST_MYSQL_*`, `NPHP_TEST_PGSQL_*`) match PHP, and nphp runs the Laravel test app's whole PHPUnit suite on SQLite, MySQL and PostgreSQL |
| Reference setup | `reference/ref.sh check`: every item of the [Laravel](dev-docs/02-laravel-acceptance.md) and [WordPress](dev-docs/03-wordpress-acceptance.md) checklists passes on real PHP behind nginx with MySQL |
| Browser suite (nphp fpm behind nginx) | `reference/ref.sh browser nphp`: the Playwright suite in `tests/browser` drives Chromium through WordPress's checklist (W05 and W06 left out, as offline) and the Laravel items a browser sees, on `nphp fpm` behind nginx with the server blocks of `reference/conf/` ([10-web-server.md](dev-docs/10-web-server.md#the-browser-suite-testsbrowser)) |

No CI checks the title and commit messages: the [pull request
template](.github/pull_request_template.md) lists the rules below, and
the author and the reviewer check them.

## Commits and pull requests

Every change starts from an issue (see [Opening an issue](#opening-an-issue)).
Its number is the **ticket alias**: `#12` for issue 12.

### Commit messages

```
[#<issue>] <type>(<module or section>): <short description of what the commit does>
```

- `<type>` is one of:
  - `feature`: new behavior;
  - `improvement`: better existing behavior, docs, tests, CI or tooling;
  - `refactor`: a change with no change in behavior;
  - `bugfix`: a fix for wrong behavior.
- `<module or section>` is the part of the project changed, in lower case:
  a crate or module (`lexer`, `parser`, `cli`), or a section (`reference`,
  `laravel-app`, `ci`, `docs`, `github`). It is never empty: when a
  change has no specific module or section, use `project`, as in
  `[#2] improvement(project): Add the contribution rules`.
- The description is short, in the imperative, and says what the commit
  does. The body (after a blank line) says *why*.

Examples:

```
[#2] feature(parser): Parse PHP 8.5 pipe operator chains
[#7] bugfix(lexer): Lex `?->` inside strings like PHP does
[#2] improvement(ci): Run the acceptance checks on every push
[#2] refactor(parser): Rename local names to the code style
[#2] improvement(project): Update the README and contribution guide
```

### Pull requests

- One topic per pull request. Small is better: a parser fix, a new
  fixture, one checklist item.
- The **title** has the same format as a commit message:

  ```
  [#<issue>] <type>(<module or section>): <short description of what the pull request does>
  ```

  for example `[#2] feature(ci): Add CI that compares nphp with PHP 8.5`,
  or `[#2] improvement(project): Add commit, pull request and merge rules`
  when it has no specific module.
- Fill in the pull request template, including what PHP does, and link
  the issue it closes.
- Mention checklist items by ID (`L07`, `W03`) and issues by number.

### Merging

- A pull request needs an **approval from the repository owner**, or is
  merged by the owner. [`CODEOWNERS`](.github/CODEOWNERS) requests the
  owner's review automatically.
- Every CI job must pass.
- Pull requests are merged with **Squash and merge** only. The squashed
  commit on `main` takes the pull request's title, so `main` reads as one
  `[#<issue>] <type>(<module>): ...` line per pull request.

## Opening an issue

Every issue uses the **Ticket** form, which has these sections:

| Section | What goes in it |
|---|---|
| Goals | the main things the ticket must achieve |
| Scenarios | the current situation, and why and how the ticket is needed |
| User Stories | one story per action, with its detailed behavior; an epic has many, a ticket or a bug has one |
| Implementation Notes | high-level technical and non-technical notes |
| Acceptance Criteria (A/C) | checkable conditions for "done" |
| Automatic Testing Notes | which automatic tests prove it |
| Manual Testing Notes | steps a reviewer runs by hand, with the expected result |

Write "n/a" where a section doesn't apply.

**Reporting a difference from PHP:** choose the type *Bug*, and put the
smallest PHP program that shows the difference in **Scenarios**, with what
`php8.5` does, what nphp does, and both versions. A one-line program is
worth more than a whole application.

## License

By contributing, you agree that your contributions are licensed under the
project's [BSD 3-Clause License](LICENSE).
