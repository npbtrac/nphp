---
name: nphp-benchmarks
description: How nphp is benchmarked against PHP, and the goals each part must meet (the owner's rules, 2026-12-19). Use when writing an epic or an improvement ticket, adding or changing a comparison script (`comparison/script-epic-N.php`, `script-overall.php`, `script-epic-12-include.php`, `comparison/parts-epic-N/`), making something faster or smaller, or writing a pull request's numbers.
---

# Benchmarks against PHP

The owner's rules (2026-12-19): **be greedy**. Each part of what an
epic built is measured alone against PHP 8.5.13 (`php -n`), in both
modes, and must reach the goals below. Since 2026-12-22 the whole
scripts have the same goals as the limits CI checks (in
[dev-docs/00-overview.md](../../../dev-docs/00-overview.md#the-targets)).

## The goals of each part

| | Time | Memory |
|---|---|---|
| Interpreter mode | below **50%** of PHP's | below **20%** of PHP's |
| Compiler mode | below **25%** of PHP's | below **10%** of PHP's |
| `eval` and `include`, interpreter mode | below **70%** of PHP's | below **20%** of PHP's |
| `eval` and `include`, compiler mode | below **30%** of PHP's | below **10%** of PHP's |

- A part that misses a goal is listed as missing it, with its numbers,
  in [dev-docs/08-benchmarks.md](../../../dev-docs/08-benchmarks.md) and
  in the pull request, until it meets it. Never call a goal met on a gap
  smaller than the spread of the runs.
- Memory matters most: a change never trades memory for time without
  saying so, and why, in its pull request.

## The scripts

Each epic has:

- **`comparison/script-epic-N.php`**: everything the epic built, all
  its parts, in one loop of 1,000,000 turns. Totals that must be equal
  are counted in two ways and printed in pairs.
- **`comparison/parts-epic-N/*.php`**: each part of that script alone,
  in its own loop. A part sets in its loop every value the other parts
  gave it in the whole script; otherwise it measures PHP's warnings.
  Check that `php -n` prints no warning for a part, unless warnings are
  what it measures.
- **Its lines in `comparison/script-overall.php`**: some of what the
  epic built, next to the other epics' lines. `script-overall.php` has
  no `include`.
- `include` and `require` have one script, `script-epic-12-include.php`,
  which runs once, with no loop; a later epic adds its lines to the
  files it includes.
- **`comparison/parts-epic-N-large/*.php`** (epic 18, since improvement
  18.3): the same kinds of statements on arrays of 10,000 and 100,000
  elements. They are measured by hand and not in CI (the owner,
  2026-12-24): `compare_parts.py` measures them only when they are
  named. Their time goals are those of every part; for memory, the
  array's own (a part's peak less the peak of `empty-script.php`) is
  not more than PHP's. Nothing nphp keeps of the places of keys may
  have as many places as a large part has keys.

## Different inputs, never the same one again

Every value a part works on comes from `rand()`: numbers, the strings
made from them, names, pieces of code, files, levels, settings. So no
turn can use what another turn found.

What nphp keeps between calls (a cache: of code, of names, of files, of
`eval` or `include`) is measured on **different inputs**, never on the
same input many times: different random strings, different names,
different files, each included once. A loop that repeats one input
measures the cache, not the work. Every cache is listed in the pull
request and in the overview's "What nphp keeps" table: what it keeps,
how much memory, when it is emptied or looks again, and what it saves.

## How to measure

- PHP, interpreter mode and the compiled program run **in turn**, many
  rounds (10; 4 for very slow parts), and each number is the middle run.
  Runs on one machine move by 5 to 10%, so one run of each says little.
- Time is the whole process; memory is its peak resident memory
  (`VmHWM`), read when it is about to exit. Both from outside the
  process, the same way for PHP and nphp.
- A timed run prints to `/dev/null`, never into a pipe: `php -n` makes
  one write for each `echo`, and a pipe's reader would count as PHP's
  time. What a program prints is checked in a run that is not timed.
- The parts: `PHP_BINARY=/usr/bin/php8.5 python3 comparison/compare_parts.py comparison/parts-epic-N/*.php`.
- The whole scripts: `cargo test --release --test php_comparison_test -- --ignored --nocapture`.
- nphp is built with a profile of itself
  (`crates/nphp/build_profile.profdata`): after a change to the code
  interpreter mode spends its time in, run
  `sh crates/nphp/write_build_profile.sh` and build again before
  measuring, and commit the profile with the change. A function changed
  since the profile was written is built without it, so an old profile
  shows a change as slower than it is.
- A compiled program reads `__DIR__` where it runs: time a script that
  includes files by worked-out paths with the program next to them.

## Where the numbers go

Every part's time and memory, for PHP and both modes, with the share of
PHP's, goes in [dev-docs/08-benchmarks.md](../../../dev-docs/08-benchmarks.md),
with the date, the machine and PHP's version, and the list of what to
look at next. A pull request that changes speed or memory updates it,
and gives PHP's and nphp's numbers as absolute numbers, before and
after.
