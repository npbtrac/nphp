# Contributing to nphp

Thank you for helping. nphp is a PHP engine, so it has stricter rules than
most projects: what it prints must be what PHP prints. You don't need to
have built a compiler before. You do need to check everything against real
PHP.

nphp is being rebuilt from nothing (epic 12, #79): it runs what its
list says, in two modes, and refuses everything else. Start with
[dev-docs/00-overview.md](dev-docs/00-overview.md): the
complete list of what nphp understands, the two modes, the speed targets
and the roadmap.

## The rules

### 1. PHP is always right

For what nphp runs, it must behave exactly like PHP 8.5.13: the same
output, byte for byte. Never write behavior from memory of how PHP
"should" work. Ask PHP:

```bash
php -n script.php
```

Make nphp agree, then add a test that proves it. If you think PHP itself is
wrong, nphp still copies it; report it to PHP instead. The few places
where this epic stops on purpose instead (an addition that overflows, a
variable read before it has a value) are listed in the overview.

### 2. Follow the roadmap

Work happens in the order of the
[roadmap](dev-docs/00-overview.md#roadmap-epic-12s-stories): each story
builds on the one before. nphp understands only what is on the
[list](dev-docs/00-overview.md#what-nphp-understands); everything else is
refused with a clear message. Ideas for more (strings, `if`, functions,
frameworks) are welcome as issues, but please don't build them in this
epic: each one costs speed and has to be added without losing the
targets.

An epic that brings a part of the language (arrays, classes,
exceptions, built-in functions, settings, request data) resolves the
entries of [what can block compiler mode](dev-docs/04-compiler-blockers.md)
that wait for it, in both modes, by [their ways](dev-docs/05-compiler-ways.md),
and is not closed with one of them open.

### 3. Every change comes with a test

| Change | Test |
|---|---|
| A bug fix | first a test that fails without the fix, then the fix |
| Something nphp now understands or refuses | a test in `crates/nphp/tests/` that runs the built `nphp` on a script, in both modes once both exist |
| The command line | a test in `crates/nphp/tests/command_line_test.rs` |

CI also checks the speed and memory targets: its comparison job runs
`crates/nphp/tests/php_comparison_test.rs` in the comparison image, and a
pull request must pass it like the tests. Run it by hand with:

```bash
cargo test --release --test php_comparison_test -- --ignored --nocapture
```

It also checks that `comparison/script-web.php` behind nginx and Apache answers as PHP-FPM
8.5.13 does behind the same web server, byte for byte:
`crates/nphp/tests/web_server_comparison_test.rs`, which needs PHP-FPM
8.5.13, nginx and Apache (all in the comparison image). By hand:

```bash
cargo test --release --test web_server_comparison_test -- --ignored --nocapture
```

### 4. Hostile input must never crash nphp

nphp and the programs it compiles will run behind web servers, so any
input must give an error, never a panic, a stack overflow or a hang.
Think about deep nesting, huge files, truncated requests and invalid
UTF-8.

### 5. Nothing beyond the list

A script that uses anything not on the list is refused before any of it
runs, naming the file, the line and what is not supported. Never guess:
something half-supported is worse than something refused.

### 6. Pinned versions change on purpose

The Rust nphp is built with is pinned in `rust-toolchain.toml`. PHP
8.5.13 and the web servers the comparison uses are pinned in
[`docker/Dockerfile`](docker/Dockerfile) and checked by
`comparison/check_image.sh` ([01-comparison-image.md](dev-docs/01-comparison-image.md)). A pinned version changes only in a commit of its
own, with every number measured again.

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

### 8. Two modes, two promises

- **Interpreter mode is the flexible one.** It behaves as `php` does,
  also where PHP decides something while a script runs (a file changed on
  the disk, a setting given when the script starts). Never make it less
  flexible than PHP to gain speed.
- **Compiler mode is the optimised one.** It may decide once, when it
  compiles, what describes the site's code and its settings, when that
  makes the program faster or smaller. Every such trade-off is a line in
  the table of
  [which mode to choose](dev-docs/00-overview.md#which-mode-to-choose):
  add the line in the pull request that adds the trade-off.
- **A compiled program is built in one place and runs in another.** What
  describes the place and the moment it runs is read when it runs,
  never written in when compiling: where the site is (`__FILE__`,
  `__DIR__`), how it was started, the files it reads and writes, the
  environment, the machine, the clock and the request. The
  [list](dev-docs/00-overview.md#what-a-compiled-program-reads-when-it-runs)
  is in the overview; a test of such a thing compiles in one folder and
  runs the program in another.
- **Both modes must be faster than PHP and hold less memory**
  ([the targets](dev-docs/00-overview.md#the-targets)). Memory matters
  most: nphp is written in Rust to hold far less memory than PHP, not
  just to stay under the limit. A change that makes nphp hold more memory
  says why in its pull request, even when the limit still holds.

## Before you open a pull request

```bash
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test
```

After a change to the code interpreter mode spends its time in (its
loops of steps, arrays, strings, calls), write the build's profile again
and commit it with the change:

```bash
rustup component add llvm-tools   # once
sh crates/nphp/write_build_profile.sh
```

It builds nphp so that it counts the branches it takes, runs every
script of `comparison/` in interpreter mode and writes
`crates/nphp/build_profile.profdata`, which every build then reads
(`.cargo/config.toml`). A function changed after the profile was written
is built with no profile: nothing breaks, it is only laid out as it was
before there was one, so measure a change on a build whose profile was
written after it.

## What CI checks

Every pull request runs [`.github/workflows/ci.yml`](.github/workflows/ci.yml)
when it is opened or reopened and after every push to it; a push to a
branch without a pull request runs nothing. CI can also be started by
hand from the Actions tab.

| Job | What it checks |
|---|---|
| Rust (fmt, clippy, tests) | with the Rust of `rust-toolchain.toml`: `cargo fmt --check`, clippy with warnings as errors, and `cargo test` |
| Comparison with PHP 8.5.13 (both nPHP modes) | in the comparison image: every script in `comparison/same_output` prints the same bytes in both modes as with `php -n` (`same_output_test`), the functions of epic 16 take their parameters as PHP's Reflection gives them (`function_parameter_test`), every function and class of PHP's core is marked in [the list of what can block compiler mode](dev-docs/04-compiler-blockers.md) (`blocker_marks_test`), every test of PHP's own on [the list of passing tests](comparison/php_tests/passing_tests.txt) passes in both modes (`php_tests_test`, [PHP's own tests](dev-docs/07-php-tests.md)), [`nphp check`](dev-docs/09-site-check.md) reads files and knows names as PHP does and prints the lists kept for WordPress and Laravel (`site_token_test`, `php_name_test`, `site_list_test`), calls of [extensions'](dev-docs/10-extensions.md) functions have PHP's answers and the checks of every extension find what breaks them (`extension_test`), and the speed and memory comparison (`php_comparison_test`) |
| script-web.php behind nginx and Apache, the same answers as PHP-FPM 8.5.13 | in the comparison image: each answer of nphp behind nginx and Apache, over FastCGI and plain HTTP, in both modes, against PHP-FPM's behind the same web server (`web_server_comparison_test`) |
| Comparison image builds and checks out | only when `docker/`, `comparison/` or its workflow change: builds the image and runs `comparison/check_image.sh` (the pinned versions, and right answers from PHP) |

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
  a crate or module (`lexer`, `parser`, `cli`), or a section (`ci`,
  `docs`, `docker`, `github`). It is never empty: when a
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
  the issue it closes or is part of.
- Mention issues by number.

### Merging

- A pull request needs an **approval from the repository owner**, or is
  merged by the owner. [`CODEOWNERS`](.github/CODEOWNERS) requests the
  owner's review automatically.
- Every CI job must pass.
- **Squash and merge** is the default: the squashed commit on `main`
  takes the pull request's title, so `main` reads as one
  `[#<issue>] <type>(<module>): ...` line per pull request.
- A normal **merge commit** is allowed too, when a pull request's own
  commits are worth keeping on `main`. The merge commit also takes the
  pull request's title, so every commit on the branch must follow the
  commit-message format as well. Rebase merging is off.
- Never squash, amend or force-push a pull request's branch to tidy it:
  add commits. The merge method decides what `main` keeps.
- A pull request's branch is deleted when it is merged (GitHub does it).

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
