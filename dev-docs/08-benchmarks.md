# Benchmarks: nphp against PHP

Everything nphp is measured on against PHP, with time and memory for
PHP and for both of nphp's modes, to come back to when improving speed
and memory (epic 33, #147). The limits of the whole scripts are in
[00-overview.md](00-overview.md): at most 80% of PHP's time in
interpreter mode, 50% compiled, and 25% of PHP's memory in both. Each
part, alone, has stricter goals (the owner, Dec 19, 2026: "we need to be
greedy"); the rules are in
[the benchmarks skill](../.claude/skills/nphp-benchmarks/SKILL.md):

| Each part | Time | Memory |
|---|---|---|
| interpreter mode | below 50% of PHP's | below 20% of PHP's |
| compiler mode | below 25% of PHP's | below 10% of PHP's |

Recorded on Dec 19, 2026, after improvement 16.1 (#204), on
an Intel i5-10400 with other programs running (a browser, an editor),
against PHP 8.5.14 run as `php -n` (no OPcache, no JIT). Output goes to
`/dev/null`.

## How it is measured

- **Time** is the whole process, from start to end. **Memory** is the
  most the process holds while it runs, its peak resident memory
  (`VmHWM`), read when it is about to exit. Both come from outside the
  process, the same way for PHP and nphp.
- **Whole scripts**: `php_comparison_test`, 3 rounds per script and
  mode, PHP then nphp in each round; the averages.

  ```bash
  cargo test --release --test php_comparison_test -- --ignored --nocapture
  ```

- **Parts**: each part of an epic's script alone, in its loop of
  1,000,000 turns (`comparison/parts-epic-N/`), with the values the
  other parts give it set from `rand()` in its own loop. PHP,
  interpreter mode and the compiled program run in turn, 10 rounds (4
  for `eval`), each command once timed and once for its memory; the
  middle run of each. With no files, every part of every epic:

  ```bash
  cargo build --release
  PHP_BINARY=/usr/bin/php8.5 python3 comparison/compare_parts.py
  PHP_BINARY=/usr/bin/php8.5 python3 comparison/compare_parts.py comparison/parts-epic-16/*.php
  ```

- Runs on this machine move by 5 to 10% from one to the next, so one
  run of each says little about a gap of a few percent. Runs in turn,
  and the middle one of many, do: the middle half of the runs of each
  part stayed within about 3%.
- Interpreter mode's memory depends on how Linux keeps nphp's program
  file: the same file counts up to about 1 MiB more after many runs
  than a fresh copy (see the overview). Compare memory between builds
  with fresh copies, run one after the other.

## Whole scripts

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `script-epic-12.php`, only numbers and loops | 1,051 ms, 16,743 KiB | 336 ms (31.9%), 2,873 KiB (17.2%) | 101 ms (9.6%), 212 KiB (1.3%) |
| `script-epic-12.php` | 2,433 ms, 16,696 KiB | 436 ms (17.9%), 2,933 KiB (17.6%) | 128 ms (5.3%), 280 KiB (1.7%) |
| `script-epic-12-include.php` (100 files, each included once) | 11.07 ms, 16,939 KiB | 3.72 ms (33.6%), 3,619 KiB (21.4%) | 1.86 ms (16.8%), 2,187 KiB (12.9%) |
| `script-epic-13.php` | 5,818 ms, 16,843 KiB | 1,575 ms (27.1%), 3,005 KiB (17.8%) | 1,017 ms (17.5%), 328 KiB (1.9%) |
| `script-epic-14.php` | 3,361 ms, 16,879 KiB | 1,694 ms (50.4%), 2,983 KiB (17.7%) | 440 ms (13.1%), 315 KiB (1.9%) |
| `script-epic-15.php` | 7,147 ms, 16,899 KiB | 3,130 ms (43.8%), 3,683 KiB (21.8%) | 1,717 ms (24.0%), 2,921 KiB (17.3%) |
| `script-epic-16.php` | 9,746 ms, 16,884 KiB | 3,464 ms (35.5%), 2,967 KiB (17.6%) | 1,556 ms (16.0%), 491 KiB (2.9%) |
| `script-overall.php` | 4,207 ms, 16,895 KiB | 1,820 ms (43.3%), 3,001 KiB (17.8%) | 715 ms (17.0%), 485 KiB (2.9%) |

Every script meets its limits. Before improvement 16.1,
`script-epic-16.php` took 5,341 ms in interpreter mode against PHP's
6,354 ms (84.0%), over its limit, and 2,918 ms compiled (45.9%); its
lines in `script-overall.php` took it from 2,017 to 2,894 ms in PHP.

`script-web.php` is not timed: `web_server_comparison_test` checks that
every answer nphp gives behind nginx and Apache is PHP's, byte for byte,
but measures neither time nor memory.

## Each part alone

In each table a share in **bold** misses its goal; "at the edge" is a
time within 3 points of its goal, which one run on this machine can
cross. Of 33 parts, 10 meet every goal, 5 more meet them at the edge,
and 18 miss at least one; no part misses a memory goal but `eval`.

### Epic 12: numbers, loops, `echo` (`comparison/parts-epic-12/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `rand()` and `=` (`random-numbers.php`) | 161 ms, 16,638 KiB | 23.4 ms (14.6%), 3,004 KiB (18.1%) | 8.4 ms (5.2%), 172 KiB (1.0%) | met |
| `+` in every case (`plus-sums.php`) | 553 ms, 16,644 KiB | 101 ms (18.2%), 3,028 KiB (18.2%) | 28.8 ms (5.2%), 188 KiB (1.1%) | met |
| `++` (`plus-steps.php`) | 53.3 ms, 16,662 KiB | 21.8 ms (40.9%), 3,000 KiB (18.0%) | 4.2 ms (7.9%), 172 KiB (1.0%) | met |
| `for` and `<` (`for-loops.php`) | 482 ms, 16,664 KiB | 232 ms (48.2%), 3,028 KiB (18.2%) | 72.2 ms (15.0%), 184 KiB (1.1%) | interpreted time at the edge |
| `echo`, and text outside the tags (`echo-text.php`) | 917 ms, 16,714 KiB | 93.2 ms (10.2%), 3,068 KiB (18.4%) | 32.9 ms (3.6%), 240 KiB (1.4%) | met |

### Epic 13: floats, strings, comparisons, `if`, `while` (`comparison/parts-epic-13/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `-`, `*`, `/`, `%`, `--` on whole numbers (`whole-operators.php`) | 148 ms, 16,750 KiB | 74.1 ms (**50.0%**), 3,024 KiB (18.1%) | 30.7 ms (20.7%), 188 KiB (1.1%) | interpreted time missed |
| floats (`float-numbers.php`) | 205 ms, 16,846 KiB | 151 ms (**73.9%**), 3,026 KiB (18.0%) | 73.0 ms (**35.6%**), 184 KiB (1.1%) | interpreted time missed, compiled time missed |
| strings and `.` (`string-joins.php`) | 992 ms, 16,744 KiB | 491 ms (49.5%), 3,032 KiB (18.1%) | 334 ms (**33.7%**), 188 KiB (1.1%) | interpreted time at the edge, compiled time missed |
| strings that are numbers (`numeric-strings.php`) | 219 ms, 16,730 KiB | 101 ms (46.0%), 3,016 KiB (18.0%) | 63.4 ms (**28.9%**), 184 KiB (1.1%) | compiled time missed |
| comparisons, `!`, `&&`, `\|\|` (`value-comparisons.php`) | 381 ms, 16,818 KiB | 256 ms (**67.3%**), 3,032 KiB (18.0%) | 171 ms (**44.8%**), 192 KiB (1.1%) | interpreted time missed, compiled time missed |
| `if`, `elseif`, `else` (`if-branches.php`) | 141 ms, 16,742 KiB | 81.7 ms (**57.9%**), 3,024 KiB (18.1%) | 39.0 ms (**27.7%**), 188 KiB (1.1%) | interpreted time missed, compiled time missed |
| `while` (`while-loops.php`) | 169 ms, 16,808 KiB | 97.4 ms (**57.5%**), 3,024 KiB (18.0%) | 40.0 ms (23.6%), 184 KiB (1.1%) | interpreted time missed, compiled time at the edge |
| `echo` with four values (`echo-values.php`) | 2,172 ms, 16,762 KiB | 303 ms (13.9%), 3,084 KiB (18.4%) | 180 ms (8.3%), 252 KiB (1.5%) | met |

### Epic 14: functions (`comparison/parts-epic-14/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| calls with up to three values, a call in a call (`whole-calls.php`) | 170 ms, 16,782 KiB | 69.2 ms (40.6%), 3,072 KiB (18.3%) | 9.7 ms (5.7%), 196 KiB (1.2%) | met |
| `return` of every type (`typed-returns.php`) | 289 ms, 16,772 KiB | 144 ms (49.9%), 3,080 KiB (18.4%) | 69.1 ms (23.9%), 194 KiB (1.2%) | interpreted time at the edge, compiled time at the edge |
| names in another case, extra values (`call-names.php`) | 249 ms, 16,758 KiB | 152 ms (**60.9%**), 3,068 KiB (18.3%) | 33.5 ms (13.5%), 200 KiB (1.2%) | interpreted time missed |
| parameters are copies (`copied-parameters.php`) | 72.5 ms, 16,778 KiB | 31.6 ms (43.6%), 3,072 KiB (18.3%) | 4.5 ms (6.2%), 192 KiB (1.1%) | met |
| functions that call themselves and each other (`recursive-calls.php`) | 355 ms, 16,768 KiB | 728 ms (**205.2%**), 3,068 KiB (18.3%) | 179 ms (**50.3%**), 196 KiB (1.2%) | interpreted time missed, compiled time missed |
| `return` inside `if`, `while`, `for` (`inner-returns.php`) | 184 ms, 16,810 KiB | 216 ms (**117.1%**), 3,072 KiB (18.3%) | 37.4 ms (20.3%), 192 KiB (1.1%) | interpreted time missed |
| `echo` with a call (`echo-call.php`) | 1,147 ms, 16,800 KiB | 168 ms (14.7%), 3,132 KiB (18.6%) | 97.9 ms (8.5%), 256 KiB (1.5%) | met |

### Epic 15: names, constants, `eval`, places (`comparison/parts-epic-15/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `function_exists`, `is_callable` (`function-checks.php`) | 232 ms, 16,704 KiB | 178 ms (**76.8%**), 3,020 KiB (18.1%) | 91.4 ms (**39.4%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `define`, `defined`, `constant` (`defined-constants.php`) | 311 ms, 16,820 KiB | 231 ms (**74.2%**), 3,028 KiB (18.0%) | 136 ms (**43.5%**), 386 KiB (2.3%) | interpreted time missed, compiled time missed |
| `$$name`, `${...}` (`variables-by-name.php`) | 180 ms, 16,780 KiB | 135 ms (**75.1%**), 3,016 KiB (18.0%) | 80.1 ms (**44.5%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `$name()`, `call_user_func`, `func_get_arg` (`calls-by-name.php`) | 346 ms, 16,838 KiB | 300 ms (**87.0%**), 3,020 KiB (17.9%) | 146 ms (**42.2%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `eval` of new code, and its `return` (`eval-code.php`) | 2,169 ms, 16,762 KiB | 1,498 ms (**69.0%**), 3,568 KiB (**21.3%**) | 820 ms (**37.8%**), 2,808 KiB (**16.8%**) | interpreted time missed, interpreted memory missed, compiled time missed, compiled memory missed |
| `__FILE__`, `__DIR__`, `__LINE__` (`place-constants.php`) | 22.2 ms, 16,706 KiB | 16.3 ms (**73.4%**), 3,012 KiB (18.0%) | 7.9 ms (**35.6%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `echo` with four values (`echo-values.php`) | 1,845 ms, 16,778 KiB | 170 ms (9.2%), 3,076 KiB (18.3%) | 85.4 ms (4.6%), 448 KiB (2.7%) | met |

### Epic 16: messages, handlers, settings, limits (`comparison/parts-epic-16/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| PHP's own warning, read with `@` and without (`own-warnings.php`) | 791 ms, 16,868 KiB | 444 ms (**56.1%**), 3,094 KiB (18.3%) | 133 ms (16.8%), 460 KiB (2.7%) | interpreted time missed |
| `trigger_error`, `user_error`, `display_errors` (`script-messages.php`) | 1,380 ms, 16,772 KiB | 729 ms (**52.9%**), 3,092 KiB (18.4%) | 340 ms (24.7%), 464 KiB (2.8%) | interpreted time missed, compiled time at the edge |
| `error_reporting`, and a notice it leaves out (`error-reporting.php`) | 745 ms, 16,698 KiB | 523 ms (**70.2%**), 3,094 KiB (18.5%) | 250 ms (**33.5%**), 464 KiB (2.8%) | interpreted time missed, compiled time missed |
| a handler set and given back around one call (`handler-swaps.php`) | 577 ms, 16,728 KiB | 600 ms (**104.1%**), 3,100 KiB (18.5%) | 284 ms (**49.3%**), 468 KiB (2.8%) | interpreted time missed, compiled time missed |
| `ini_*`, `set_time_limit`, memory in use (`setting-calls.php`) | 1,132 ms, 16,772 KiB | 849 ms (**75.0%**), 2,924 KiB (17.4%) | 432 ms (**38.1%**), 396 KiB (2.4%) | interpreted time missed, compiled time missed |
| `echo` with three values (`echo-values.php`) | 1,285 ms, 16,710 KiB | 97.4 ms (7.6%), 3,092 KiB (18.5%) | 47.1 ms (3.7%), 452 KiB (2.7%) | met |


The cost of nphp before a script does anything:

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| an empty script (`<?php` only) | 8.5 ms, 16,714 KiB | 0.8 ms, 2,788 KiB (16.7%) | 0.3 ms, 168 KiB (1.0%) |

Each part has what it needs from the others set in its own loop, from
`rand()`, so it prints no warning PHP wouldn't, and its totals come in
pairs that must be equal. Before Dec 19, 2026 the `echo` and `eval`
parts of epic 15 didn't, so each turn gave PHP's warnings about
variables with no value, and their numbers until then were mostly the
time to print warnings.

PHP's `echo` time is mostly PHP writing each `echo` out at once, from
the command line; nphp keeps its output in a buffer and writes it in
large pieces.

What improvement 16.1 changed, in the parts of epic 16 (10 rounds before,
10 after; interpreter mode, then compiled):

| Part | Before | After |
|---|---|---|
| `setting-calls.php` | 204.8%, 159.2% | 75.0%, 38.1% |
| `handler-swaps.php` | 128.7%, 50.4% | 104.1%, 49.3% |
| `error-reporting.php` | 72.5%, 31.6% | 70.2%, 33.5% |
| `own-warnings.php` | 55.5%, 17.1% | 56.1%, 16.8% |
| `script-messages.php` | 58.9%, 24.8% | 52.9%, 24.7% |

## What to look at next

Ordered by how far each part is from its goal, or by how much it would
bring to every script.

1. **Calls that can't be put in their caller, in interpreter mode.**
   `recursive-calls` takes 205% of PHP's time, `inner-returns` 117%, and
   `call-names` 61%. Alone, a call that recurses costs about 46 ns in
   interpreter mode against PHP's 22 ns, and 13 ns compiled: taking a
   frame, its memory count, the call record, then giving them back
   (`start_direct_call`, `leave_function`). A call nphp puts in its
   caller costs a quarter of PHP's. A frame that lives on one stack of
   slots, with no record but where to go back, would help every script
   with functions; `script-epic-14.php` is at 50.4% of PHP's time.
2. **Error handlers.** `handler-swaps` is at 104% interpreted: a message
   that goes to a handler builds its arguments, finds the function and
   calls it the long way (`call_error_handler`, `call_found_function`),
   about 250 ns against PHP's 120 ns; a message with no handler, about
   120 ns against PHP's 70 ns.
3. **Functions nphp has, called in interpreter mode.** `ini_get`,
   `error_reporting`, `memory_get_usage`, `function_exists` and
   `defined` go through the general call of a function nphp has (its
   name, its values in a list, its result): `setting-calls` 75%,
   `error-reporting` 70%, `function-checks` 77%, `defined-constants`
   74%. A step of their own for the most used, as `CheckFunctionNamed`
   is, would bring them near the goal.
4. **Names worked out while running, in both modes**: `calls-by-name`
   87% and 42%, `variables-by-name` 75% and 45%.
5. **Floats and comparisons of values of several types**:
   `float-numbers` 74% and 36%, `value-comparisons` 67% and 45%. Each
   step checks the types of its values; a float is boxed in the value
   and its checks are not folded into the step as whole numbers are.
6. **`eval`**: 69% and 38% of PHP's time, and the only part over its
   memory goal (21.3% and 16.8%). A compiled program that uses `eval`
   carries nphp's interpreter and keeps the code `eval` read (up to
   1.5 MiB; see "What nphp keeps" in the overview).
7. **Interpreter mode's memory floor.** An empty script holds 2,788 KiB,
   16.7% of PHP's, before the script does anything: every part is at
   about 18% against a goal of 20%. About 2,240 KiB of it is nphp's own
   code, counted once its pages are read. A smaller program, or fewer
   pages read at start, helps every part.
8. **`__FILE__`, `__DIR__`, `__LINE__`** (73% and 36%): the part is
   short (22 ms in PHP), so nphp's start is a large share of it.
9. **The web page**: `script-web.php` has no numbers yet. A benchmark of
   requests per second and memory behind nginx and Apache, against
   PHP-FPM, would fill the gap.
