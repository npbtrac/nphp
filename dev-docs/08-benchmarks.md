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

Recorded on Dec 20, 2026, after improvement 16.2 (#208), on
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
cross. Of 33 parts, 11 meet every goal, 3 more meet them at the edge,
and 19 miss at least one; no part misses a memory goal but `eval`. The
whole scripts were measured after improvement 16.1, and the parts
after improvement 16.2. A part no improvement touched moves by about
2% from one build to the next, as the code is laid out anew: on Dec
20, `string-joins` took 471 to 484 ms in both builds, which is 49.4% to
50.8% of PHP's time.

### Epic 12: numbers, loops, `echo` (`comparison/parts-epic-12/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `rand()` and `=` (`random-numbers.php`) | 155 ms, 16,706 KiB | 22.0 ms (14.2%), 2,814 KiB (16.8%) | 7.9 ms (5.1%), 172 KiB (1.0%) | met |
| `+` in every case (`plus-sums.php`) | 532 ms, 16,744 KiB | 99.3 ms (18.7%), 2,838 KiB (16.9%) | 28.4 ms (5.3%), 188 KiB (1.1%) | met |
| `++` (`plus-steps.php`) | 49.1 ms, 16,716 KiB | 21.6 ms (44.0%), 2,808 KiB (16.8%) | 4.1 ms (8.4%), 172 KiB (1.0%) | met |
| `for` and `<` (`for-loops.php`) | 454 ms, 16,756 KiB | 223 ms (49.2%), 2,836 KiB (16.9%) | 70.9 ms (15.6%), 184 KiB (1.1%) | interpreted time at the edge |
| `echo`, and text outside the tags (`echo-text.php`) | 875 ms, 16,718 KiB | 84.3 ms (9.6%), 2,876 KiB (17.2%) | 32.7 ms (3.7%), 240 KiB (1.4%) | met |

### Epic 13: floats, strings, comparisons, `if`, `while` (`comparison/parts-epic-13/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `-`, `*`, `/`, `%`, `--` on whole numbers (`whole-operators.php`) | 140 ms, 16,792 KiB | 72.4 ms (**51.8%**), 2,828 KiB (16.8%) | 29.7 ms (21.3%), 188 KiB (1.1%) | interpreted time missed |
| floats (`float-numbers.php`) | 199 ms, 16,832 KiB | 140 ms (**70.5%**), 2,832 KiB (16.8%) | 71.7 ms (**36.0%**), 184 KiB (1.1%) | interpreted time missed, compiled time missed |
| strings and `.` (`string-joins.php`) | 953 ms, 16,780 KiB | 478 ms (**50.1%**), 2,840 KiB (16.9%) | 324 ms (**34.0%**), 188 KiB (1.1%) | interpreted time missed, compiled time missed |
| strings that are numbers (`numeric-strings.php`) | 210 ms, 16,816 KiB | 93.3 ms (44.4%), 2,824 KiB (16.8%) | 61.7 ms (**29.4%**), 184 KiB (1.1%) | compiled time missed |
| comparisons, `!`, `&&`, `\|\|` (`value-comparisons.php`) | 364 ms, 16,894 KiB | 250 ms (**68.7%**), 2,840 KiB (16.8%) | 165 ms (**45.4%**), 192 KiB (1.1%) | interpreted time missed, compiled time missed |
| `if`, `elseif`, `else` (`if-branches.php`) | 137 ms, 16,852 KiB | 79.8 ms (**58.2%**), 2,832 KiB (16.8%) | 38.2 ms (**27.9%**), 188 KiB (1.1%) | interpreted time missed, compiled time missed |
| `while` (`while-loops.php`) | 163 ms, 16,832 KiB | 93.5 ms (**57.4%**), 2,832 KiB (16.8%) | 39.0 ms (23.9%), 184 KiB (1.1%) | interpreted time missed, compiled time at the edge |
| `echo` with four values (`echo-values.php`) | 2,126 ms, 16,748 KiB | 280 ms (13.2%), 2,888 KiB (17.2%) | 172 ms (8.1%), 252 KiB (1.5%) | met |

### Epic 14: functions (`comparison/parts-epic-14/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| calls with up to three values, a call in a call (`whole-calls.php`) | 165 ms, 16,832 KiB | 63.6 ms (38.6%), 2,944 KiB (17.5%) | 9.7 ms (5.9%), 196 KiB (1.2%) | met |
| `return` of every type (`typed-returns.php`) | 282 ms, 16,856 KiB | 131 ms (46.3%), 2,952 KiB (17.5%) | 68.1 ms (24.1%), 194 KiB (1.2%) | compiled time at the edge |
| names in another case, extra values (`call-names.php`) | 239 ms, 16,772 KiB | 89.3 ms (37.4%), 2,940 KiB (17.5%) | 28.4 ms (11.9%), 200 KiB (1.2%) | met |
| parameters are copies (`copied-parameters.php`) | 70.3 ms, 16,822 KiB | 29.5 ms (42.0%), 2,944 KiB (17.5%) | 4.4 ms (6.3%), 192 KiB (1.1%) | met |
| functions that call themselves and each other (`recursive-calls.php`) | 337 ms, 16,772 KiB | 654 ms (**194.1%**), 2,940 KiB (17.5%) | 175 ms (**51.9%**), 196 KiB (1.2%) | interpreted time missed, compiled time missed |
| `return` inside `if`, `while`, `for` (`inner-returns.php`) | 177 ms, 16,742 KiB | 126 ms (**71.3%**), 2,944 KiB (17.6%) | 26.6 ms (15.0%), 196 KiB (1.2%) | interpreted time missed |
| `echo` with a call (`echo-call.php`) | 1,118 ms, 16,764 KiB | 160 ms (14.3%), 3,004 KiB (17.9%) | 95.5 ms (8.5%), 256 KiB (1.5%) | met |

### Epic 15: names, constants, `eval`, places (`comparison/parts-epic-15/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `function_exists`, `is_callable` (`function-checks.php`) | 220 ms, 16,780 KiB | 177 ms (**80.4%**), 2,944 KiB (17.5%) | 86.7 ms (**39.4%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `define`, `defined`, `constant` (`defined-constants.php`) | 297 ms, 16,804 KiB | 224 ms (**75.5%**), 2,952 KiB (17.6%) | 130 ms (**43.7%**), 388 KiB (2.3%) | interpreted time missed, compiled time missed |
| `$$name`, `${...}` (`variables-by-name.php`) | 170 ms, 16,774 KiB | 129 ms (**75.5%**), 2,940 KiB (17.5%) | 76.9 ms (**45.1%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `$name()`, `call_user_func`, `func_get_arg` (`calls-by-name.php`) | 330 ms, 16,846 KiB | 286 ms (**86.5%**), 2,944 KiB (17.5%) | 138 ms (**42.0%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `eval` of new code, and its `return` (`eval-code.php`) | 2,081 ms, 16,794 KiB | 1,408 ms (**67.6%**), 3,620 KiB (**21.6%**) | 798 ms (**38.4%**), 2,836 KiB (**16.9%**) | interpreted time missed, interpreted memory missed, compiled time missed, compiled memory missed |
| `__FILE__`, `__DIR__`, `__LINE__` (`place-constants.php`) | 21.2 ms, 16,762 KiB | 16.3 ms (**76.9%**), 2,936 KiB (17.5%) | 7.5 ms (**35.4%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `echo` with four values (`echo-values.php`) | 1,745 ms, 16,778 KiB | 158 ms (9.1%), 3,000 KiB (17.9%) | 81.3 ms (4.7%), 448 KiB (2.7%) | met |

### Epic 16: messages, handlers, settings, limits (`comparison/parts-epic-16/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| PHP's own warning, read with `@` and without (`own-warnings.php`) | 739 ms, 16,870 KiB | 373 ms (**50.5%**), 3,016 KiB (17.9%) | 124 ms (16.8%), 460 KiB (2.7%) | interpreted time missed |
| `trigger_error`, `user_error`, `display_errors` (`script-messages.php`) | 1,336 ms, 16,752 KiB | 569 ms (42.6%), 3,020 KiB (18.0%) | 332 ms (24.9%), 464 KiB (2.8%) | compiled time at the edge |
| `error_reporting`, and a notice it leaves out (`error-reporting.php`) | 732 ms, 16,740 KiB | 383 ms (**52.3%**), 3,016 KiB (18.0%) | 237 ms (**32.4%**), 464 KiB (2.8%) | interpreted time missed, compiled time missed |
| a handler set and given back around one call (`handler-swaps.php`) | 538 ms, 16,776 KiB | 264 ms (49.0%), 3,024 KiB (18.0%) | 225 ms (**41.9%**), 468 KiB (2.8%) | interpreted time at the edge, compiled time missed |
| `ini_*`, `set_time_limit`, memory in use (`setting-calls.php`) | 1,102 ms, 16,776 KiB | 755 ms (**68.5%**), 2,972 KiB (17.7%) | 416 ms (**37.7%**), 396 KiB (2.4%) | interpreted time missed, compiled time missed |
| `echo` with three values (`echo-values.php`) | 1,240 ms, 16,746 KiB | 91.4 ms (7.4%), 3,012 KiB (18.0%) | 45.2 ms (3.6%), 452 KiB (2.7%) | met |

The cost of nphp before a script does anything:

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| an empty script (`<?php` only) | 7.7 ms, 16,728 KiB | 0.8 ms, 2,740 KiB (16.4%) | 0.3 ms, 168 KiB (1.0%) |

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

What improvement 16.2 changed, in the parts of epic 16 (10 rounds before,
10 after; nphp's time against PHP's of the same run, interpreter mode,
then compiled):

| Part | Before | After |
|---|---|---|
| `handler-swaps.php` | 567 ms, 272 ms (106.0%, 50.9%) | 264 ms, 225 ms (49.0%, 41.9%) |
| `script-messages.php` | 690 ms, 328 ms (52.1%, 24.8%) | 569 ms, 332 ms (42.6%, 24.9%) |
| `error-reporting.php` | 500 ms, 237 ms (68.8%, 32.6%) | 383 ms, 237 ms (52.3%, 32.4%) |
| `own-warnings.php` | 413 ms, 127 ms (56.0%, 17.2%) | 373 ms, 124 ms (50.5%, 16.8%) |
| `setting-calls.php` | 796 ms, 420 ms (72.2%, 38.1%) | 755 ms, 416 ms (68.5%, 37.7%) |

Single lines of `handler-swaps.php`, 1,000,000 turns each (the middle
of 7 runs):

| Line | PHP | Interpreter mode, before and after | Compiler mode, before and after |
|---|---|---|---|
| `set_error_handler('count_notice', E_USER_NOTICE); restore_error_handler();` | 63 ms | 112 ms, 46 ms | 70 ms, 44 ms |
| four `get_error_handler()` | 54 ms | 127 ms, 31 ms | 84 ms, 48 ms |
| `trigger_error('counted', E_USER_NOTICE)` to a handler that gives `true` | 133 ms | 235 ms, 130 ms | 116 ms, 117 ms |
| `trigger_error('counted', E_USER_NOTICE)` that `error_reporting` leaves out, no handler | 71 ms | 116 ms, 27 ms | 68 ms, 21 ms |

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
2. **Error handlers in compiler mode.** `handler-swaps` is at 42%
   compiled (49% interpreted since improvement 16.2). A message that
   goes to a handler costs about 110 ns in a compiled program against
   PHP's 120 ns: the message is copied into a block made for the
   messages that wait (`keep_message`) and again into a string for the
   handler, and both blocks are made and freed each time, since the
   program's data has no field left to keep one for the next message;
   then the handler is called through the routine for calls by number.
   A block kept from one message to the next, the script's string
   passed as it is, and a call made the way of a direct call would
   bring it near the goal.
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
7. **Interpreter mode's memory floor.** An empty script holds 2,740 KiB,
   16.4% of PHP's, before the script does anything: every part is at
   about 18% against a goal of 20%. About 2,240 KiB of it is nphp's own
   code, counted once its pages are read. A smaller program, or fewer
   pages read at start, helps every part.
8. **`__FILE__`, `__DIR__`, `__LINE__`** (73% and 36%): the part is
   short (22 ms in PHP), so nphp's start is a large share of it.
9. **The web page**: `script-web.php` has no numbers yet. A benchmark of
   requests per second and memory behind nginx and Apache, against
   PHP-FPM, would fill the gap.
