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

Recorded on Dec 19, 2026, after improvement 14.2 (#206), on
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
cross. Of 33 parts, 11 meet every goal, 5 more meet them at the edge,
and 17 miss at least one; no part misses a memory goal but `eval`. The
whole scripts were measured after improvement 16.1, and the parts
after improvement 14.2; PHP ran about 4% faster on the day of 14.2,
so a part 14.2 left as it was can show a share a point higher.

### Epic 12: numbers, loops, `echo` (`comparison/parts-epic-12/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `rand()` and `=` (`random-numbers.php`) | 155 ms, 16,708 KiB | 22.1 ms (14.2%), 2,864 KiB (17.1%) | 8.6 ms (5.5%), 172 KiB (1.0%) | met |
| `+` in every case (`plus-sums.php`) | 530 ms, 16,780 KiB | 98.3 ms (18.6%), 2,888 KiB (17.2%) | 28.2 ms (5.3%), 188 KiB (1.1%) | met |
| `++` (`plus-steps.php`) | 49.9 ms, 16,740 KiB | 20.9 ms (41.9%), 2,860 KiB (17.1%) | 4.0 ms (8.0%), 172 KiB (1.0%) | met |
| `for` and `<` (`for-loops.php`) | 454 ms, 16,714 KiB | 223 ms (49.0%), 2,924 KiB (17.5%) | 69.9 ms (15.4%), 184 KiB (1.1%) | interpreted time at the edge |
| `echo`, and text outside the tags (`echo-text.php`) | 881 ms, 16,692 KiB | 87.0 ms (9.9%), 2,928 KiB (17.5%) | 32.7 ms (3.7%), 240 KiB (1.4%) | met |

### Epic 13: floats, strings, comparisons, `if`, `while` (`comparison/parts-epic-13/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `-`, `*`, `/`, `%`, `--` on whole numbers (`whole-operators.php`) | 141 ms, 16,802 KiB | 72.7 ms (**51.6%**), 2,880 KiB (17.1%) | 29.8 ms (21.1%), 188 KiB (1.1%) | interpreted time missed |
| floats (`float-numbers.php`) | 198 ms, 16,838 KiB | 135 ms (**68.3%**), 2,884 KiB (17.1%) | 71.1 ms (**35.9%**), 184 KiB (1.1%) | interpreted time missed, compiled time missed |
| strings and `.` (`string-joins.php`) | 956 ms, 16,806 KiB | 472 ms (49.4%), 2,928 KiB (17.4%) | 323 ms (**33.8%**), 188 KiB (1.1%) | interpreted time at the edge, compiled time missed |
| strings that are numbers (`numeric-strings.php`) | 211 ms, 16,784 KiB | 98.6 ms (46.7%), 2,876 KiB (17.1%) | 61.6 ms (**29.2%**), 184 KiB (1.1%) | compiled time missed |
| comparisons, `!`, `&&`, `\|\|` (`value-comparisons.php`) | 370 ms, 16,836 KiB | 257 ms (**69.5%**), 2,892 KiB (17.2%) | 166 ms (**44.9%**), 192 KiB (1.1%) | interpreted time missed, compiled time missed |
| `if`, `elseif`, `else` (`if-branches.php`) | 135 ms, 16,822 KiB | 78.8 ms (**58.3%**), 2,884 KiB (17.1%) | 38.7 ms (**28.6%**), 188 KiB (1.1%) | interpreted time missed, compiled time missed |
| `while` (`while-loops.php`) | 161 ms, 16,914 KiB | 91.0 ms (**56.4%**), 2,920 KiB (17.3%) | 39.1 ms (24.2%), 184 KiB (1.1%) | interpreted time missed, compiled time at the edge |
| `echo` with four values (`echo-values.php`) | 2,103 ms, 16,794 KiB | 285 ms (13.6%), 2,940 KiB (17.5%) | 172 ms (8.2%), 252 KiB (1.5%) | met |

### Epic 14: functions (`comparison/parts-epic-14/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| calls with up to three values, a call in a call (`whole-calls.php`) | 162 ms, 16,786 KiB | 63.6 ms (39.3%), 2,968 KiB (17.7%) | 9.9 ms (6.1%), 196 KiB (1.2%) | met |
| `return` of every type (`typed-returns.php`) | 284 ms, 16,854 KiB | 137 ms (48.1%), 2,976 KiB (17.7%) | 67.2 ms (23.6%), 196 KiB (1.2%) | interpreted time at the edge, compiled time at the edge |
| names in another case, extra values (`call-names.php`) | 239 ms, 16,730 KiB | 85.7 ms (35.8%), 2,964 KiB (17.7%) | 27.3 ms (11.4%), 200 KiB (1.2%) | met |
| parameters are copies (`copied-parameters.php`) | 70.4 ms, 16,788 KiB | 30.3 ms (43.0%), 2,968 KiB (17.7%) | 4.3 ms (6.1%), 192 KiB (1.1%) | met |
| functions that call themselves and each other (`recursive-calls.php`) | 336 ms, 16,764 KiB | 654 ms (**194.9%**), 3,024 KiB (18.0%) | 173 ms (**51.5%**), 196 KiB (1.2%) | interpreted time missed, compiled time missed |
| `return` inside `if`, `while`, `for` (`inner-returns.php`) | 177 ms, 16,808 KiB | 126 ms (**71.3%**), 2,970 KiB (17.7%) | 26.7 ms (15.1%), 196 KiB (1.2%) | interpreted time missed |
| `echo` with a call (`echo-call.php`) | 1,109 ms, 16,786 KiB | 165 ms (14.9%), 3,028 KiB (18.0%) | 95.4 ms (8.6%), 256 KiB (1.5%) | met |

### Epic 15: names, constants, `eval`, places (`comparison/parts-epic-15/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `function_exists`, `is_callable` (`function-checks.php`) | 219 ms, 16,790 KiB | 173 ms (**78.9%**), 2,940 KiB (17.5%) | 86.7 ms (**39.6%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `define`, `defined`, `constant` (`defined-constants.php`) | 297 ms, 16,836 KiB | 216 ms (**72.8%**), 2,948 KiB (17.5%) | 129 ms (**43.5%**), 388 KiB (2.3%) | interpreted time missed, compiled time missed |
| `$$name`, `${...}` (`variables-by-name.php`) | 171 ms, 16,722 KiB | 132 ms (**77.6%**), 2,936 KiB (17.6%) | 77.6 ms (**45.5%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `$name()`, `call_user_func`, `func_get_arg` (`calls-by-name.php`) | 328 ms, 16,856 KiB | 284 ms (**86.7%**), 2,940 KiB (17.4%) | 140 ms (**42.8%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `eval` of new code, and its `return` (`eval-code.php`) | 2,053 ms, 16,834 KiB | 1,422 ms (**69.2%**), 3,616 KiB (**21.5%**) | 799 ms (**38.9%**), 2,832 KiB (**16.8%**) | interpreted time missed, interpreted memory missed, compiled time missed, compiled memory missed |
| `__FILE__`, `__DIR__`, `__LINE__` (`place-constants.php`) | 22.1 ms, 16,792 KiB | 16.3 ms (**73.8%**), 2,932 KiB (17.5%) | 8.3 ms (**37.6%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `echo` with four values (`echo-values.php`) | 1,744 ms, 16,794 KiB | 164 ms (9.4%), 2,996 KiB (17.8%) | 81.6 ms (4.7%), 448 KiB (2.7%) | met |

### Epic 16: messages, handlers, settings, limits (`comparison/parts-epic-16/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| PHP's own warning, read with `@` and without (`own-warnings.php`) | 738 ms, 16,886 KiB | 413 ms (**56.0%**), 3,052 KiB (18.1%) | 127 ms (17.2%), 460 KiB (2.7%) | interpreted time missed |
| `trigger_error`, `user_error`, `display_errors` (`script-messages.php`) | 1,324 ms, 16,844 KiB | 690 ms (**52.1%**), 3,016 KiB (17.9%) | 328 ms (24.8%), 464 KiB (2.8%) | interpreted time missed, compiled time at the edge |
| `error_reporting`, and a notice it leaves out (`error-reporting.php`) | 726 ms, 16,818 KiB | 500 ms (**68.8%**), 3,012 KiB (17.9%) | 237 ms (**32.6%**), 464 KiB (2.8%) | interpreted time missed, compiled time missed |
| a handler set and given back around one call (`handler-swaps.php`) | 535 ms, 16,786 KiB | 567 ms (**106.0%**), 3,056 KiB (18.2%) | 272 ms (**50.9%**), 468 KiB (2.8%) | interpreted time missed, compiled time missed |
| `ini_*`, `set_time_limit`, memory in use (`setting-calls.php`) | 1,102 ms, 16,804 KiB | 796 ms (**72.2%**), 3,004 KiB (17.9%) | 420 ms (**38.1%**), 396 KiB (2.4%) | interpreted time missed, compiled time missed |
| `echo` with three values (`echo-values.php`) | 1,238 ms, 16,740 KiB | 94.1 ms (7.6%), 3,008 KiB (18.0%) | 44.5 ms (3.6%), 452 KiB (2.7%) | met |

The cost of nphp before a script does anything:

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| an empty script (`<?php` only) | 7.9 ms, 16,720 KiB | 0.8 ms, 2,716 KiB (16.2%) | 0.3 ms, 172 KiB (1.0%) |

Each part has what it needs from the others set in its own loop, from
`rand()`, so it prints no warning PHP wouldn't, and its totals come in
pairs that must be equal. Before Dec 19, 2026 the `echo` and `eval`
parts of epic 15 didn't, so each turn gave PHP's warnings about
variables with no value, and their numbers until then were mostly the
time to print warnings.

PHP's `echo` time is mostly PHP writing each `echo` out at once, from
the command line; nphp keeps its output in a buffer and writes it in
large pieces.

What improvement 14.2 changed, in the parts of epic 14 (10 rounds before,
10 after; nphp's time against PHP's of the same run, interpreter mode,
then compiled). Every other part takes the time it took, one build
against the other on the same input:

| Part | Before | After |
|---|---|---|
| `call-names.php` | 152 ms, 33.5 ms (60.9%, 13.5%) | 85.7 ms, 27.3 ms (35.8%, 11.4%) |
| `inner-returns.php` | 216 ms, 37.4 ms (117.1%, 20.3%) | 126 ms, 26.7 ms (71.3%, 15.1%) |
| `recursive-calls.php` | 728 ms, 179 ms (205.2%, 50.3%) | 654 ms, 173 ms (194.9%, 51.5%) |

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
   `recursive-calls` takes 195% of PHP's time and 52% compiled, and
   `inner-returns` 71%. Since improvement 14.2 every function of up to
   16 instructions that calls no other is put in its caller, with its
   `if`s, loops and `return`s; what is left is a function that calls
   itself, or a longer one. Such a call costs about 36 ns in
   interpreter mode against PHP's 17 ns: each frame is a list of its
   own, taken from those kept and given back, with its memory counted
   and a record of where to go back (`start_slot_call`,
   `leave_function`), and each step of the call costs about what a step
   of PHP does. A frame that lives on one stack of slots, read from
   where the frame starts, would remove most of it, but changes how
   every step reads a variable (epic 33).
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
7. **Interpreter mode's memory floor.** An empty script holds 2,716 KiB,
   16.2% of PHP's, before the script does anything: every part is at
   about 18% against a goal of 20%. About 2,240 KiB of it is nphp's own
   code, counted once its pages are read. A smaller program, or fewer
   pages read at start, helps every part.
8. **`__FILE__`, `__DIR__`, `__LINE__`** (73% and 36%): the part is
   short (22 ms in PHP), so nphp's start is a large share of it.
9. **The web page**: `script-web.php` has no numbers yet. A benchmark of
   requests per second and memory behind nginx and Apache, against
   PHP-FPM, would fill the gap.
