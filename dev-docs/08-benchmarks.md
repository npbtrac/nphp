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
cross. Of 33 parts, 13 meet every goal, 4 more meet them at the edge,
and 16 miss at least one; no part misses a memory goal but `eval`. The
whole scripts were measured after improvement 16.1, and the parts
after improvement 16.2. A part no improvement touched moves by about
2% from one build to the next, as the code is laid out anew: on Dec
20, `string-joins` took 471 to 484 ms in both builds, which is 49.4% to
50.8% of PHP's time.

### Epic 12: numbers, loops, `echo` (`comparison/parts-epic-12/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `rand()` and `=` (`random-numbers.php`) | 156 ms, 16,684 KiB | 21.9 ms (14.0%), 2,732 KiB (16.4%) | 7.9 ms (5.1%), 172 KiB (1.0%) | met |
| `+` in every case (`plus-sums.php`) | 531 ms, 16,742 KiB | 99.6 ms (18.7%), 2,756 KiB (16.5%) | 29.0 ms (5.5%), 188 KiB (1.1%) | met |
| `++` (`plus-steps.php`) | 47.8 ms, 16,710 KiB | 20.7 ms (43.3%), 2,728 KiB (16.3%) | 3.7 ms (7.7%), 172 KiB (1.0%) | met |
| `for` and `<` (`for-loops.php`) | 456 ms, 16,718 KiB | 220 ms (48.3%), 2,756 KiB (16.5%) | 70.1 ms (15.4%), 182 KiB (1.1%) | interpreted time at the edge |
| `echo`, and text outside the tags (`echo-text.php`) | 889 ms, 16,734 KiB | 87.0 ms (9.8%), 2,796 KiB (16.7%) | 32.4 ms (3.6%), 240 KiB (1.4%) | met |

### Epic 13: floats, strings, comparisons, `if`, `while` (`comparison/parts-epic-13/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `-`, `*`, `/`, `%`, `--` on whole numbers (`whole-operators.php`) | 141 ms, 16,782 KiB | 72.0 ms (**50.9%**), 2,752 KiB (16.4%) | 30.0 ms (21.2%), 188 KiB (1.1%) | interpreted time missed |
| floats (`float-numbers.php`) | 199 ms, 16,822 KiB | 138 ms (**69.3%**), 2,752 KiB (16.4%) | 69.1 ms (**34.7%**), 184 KiB (1.1%) | interpreted time missed, compiled time missed |
| strings and `.` (`string-joins.php`) | 955 ms, 16,756 KiB | 478 ms (**50.1%**), 2,760 KiB (16.5%) | 321 ms (**33.6%**), 188 KiB (1.1%) | interpreted time missed, compiled time missed |
| strings that are numbers (`numeric-strings.php`) | 210 ms, 16,772 KiB | 93.9 ms (44.8%), 2,744 KiB (16.4%) | 59.5 ms (**28.4%**), 184 KiB (1.1%) | compiled time missed |
| comparisons, `!`, `&&`, `\|\|` (`value-comparisons.php`) | 362 ms, 16,868 KiB | 262 ms (**72.3%**), 2,764 KiB (16.4%) | 168 ms (**46.3%**), 192 KiB (1.1%) | interpreted time missed, compiled time missed |
| `if`, `elseif`, `else` (`if-branches.php`) | 151 ms, 16,864 KiB | 77.8 ms (**51.6%**), 2,756 KiB (16.3%) | 39.0 ms (**25.9%**), 192 KiB (1.1%) | interpreted time missed, compiled time missed |
| `while` (`while-loops.php`) | 162 ms, 16,786 KiB | 90.4 ms (**55.7%**), 2,756 KiB (16.4%) | 41.5 ms (**25.6%**), 184 KiB (1.1%) | interpreted time missed, compiled time missed |
| `echo` with four values (`echo-values.php`) | 2,104 ms, 16,758 KiB | 283 ms (13.5%), 2,808 KiB (16.8%) | 173 ms (8.2%), 252 KiB (1.5%) | met |

### Epic 14: functions (`comparison/parts-epic-14/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| calls with up to three values, a call in a call (`whole-calls.php`) | 161 ms, 16,806 KiB | 63.1 ms (39.1%), 2,868 KiB (17.1%) | 10.0 ms (6.2%), 196 KiB (1.2%) | met |
| `return` of every type (`typed-returns.php`) | 287 ms, 16,848 KiB | 131 ms (45.5%), 2,876 KiB (17.1%) | 68.6 ms (23.9%), 200 KiB (1.2%) | compiled time at the edge |
| names in another case, extra values (`call-names.php`) | 239 ms, 16,740 KiB | 88.3 ms (36.9%), 2,864 KiB (17.1%) | 26.8 ms (11.2%), 200 KiB (1.2%) | met |
| parameters are copies (`copied-parameters.php`) | 70.6 ms, 16,766 KiB | 29.2 ms (41.4%), 2,868 KiB (17.1%) | 4.6 ms (6.5%), 190 KiB (1.1%) | met |
| functions that call themselves and each other (`recursive-calls.php`) | 337 ms, 16,790 KiB | 659 ms (**195.4%**), 2,864 KiB (17.1%) | 171 ms (**50.8%**), 196 KiB (1.2%) | interpreted time missed, compiled time missed |
| `return` inside `if`, `while`, `for` (`inner-returns.php`) | 183 ms, 16,782 KiB | 124 ms (**67.9%**), 2,868 KiB (17.1%) | 26.6 ms (14.5%), 196 KiB (1.2%) | interpreted time missed |
| `echo` with a call (`echo-call.php`) | 1,114 ms, 16,776 KiB | 160 ms (14.4%), 2,928 KiB (17.5%) | 93.9 ms (8.4%), 260 KiB (1.5%) | met |

### Epic 15: names, constants, `eval`, places (`comparison/parts-epic-15/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `function_exists`, `is_callable` (`function-checks.php`) | 219 ms, 16,758 KiB | 171 ms (**78.1%**), 2,816 KiB (16.8%) | 85.8 ms (**39.1%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `define`, `defined`, `constant` (`defined-constants.php`) | 298 ms, 16,844 KiB | 225 ms (**75.5%**), 2,824 KiB (16.8%) | 130 ms (**43.5%**), 388 KiB (2.3%) | interpreted time missed, compiled time missed |
| `$$name`, `${...}` (`variables-by-name.php`) | 170 ms, 16,768 KiB | 132 ms (**78.0%**), 2,812 KiB (16.8%) | 75.8 ms (**44.7%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `$name()`, `call_user_func`, `func_get_arg` (`calls-by-name.php`) | 328 ms, 16,844 KiB | 285 ms (**87.0%**), 2,880 KiB (17.1%) | 138 ms (**42.2%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `eval` of new code, and its `return` (`eval-code.php`) | 2,067 ms, 16,790 KiB | 1,424 ms (**68.9%**), 3,556 KiB (**21.2%**) | 811 ms (**39.2%**), 2,840 KiB (**16.9%**) | interpreted time missed, interpreted memory missed, compiled time missed, compiled memory missed |
| `__FILE__`, `__DIR__`, `__LINE__` (`place-constants.php`) | 20.4 ms, 16,768 KiB | 15.5 ms (**76.0%**), 2,808 KiB (16.7%) | 6.7 ms (**32.8%**), 384 KiB (2.3%) | interpreted time missed, compiled time missed |
| `echo` with four values (`echo-values.php`) | 1,741 ms, 16,780 KiB | 161 ms (9.3%), 2,872 KiB (17.1%) | 79.3 ms (4.6%), 448 KiB (2.7%) | met |

### Epic 16: messages, handlers, settings, limits (`comparison/parts-epic-16/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| PHP's own warning, read with `@` and without (`own-warnings.php`) | 732 ms, 16,850 KiB | 326 ms (44.6%), 2,888 KiB (17.1%) | 107 ms (14.6%), 460 KiB (2.7%) | met |
| `trigger_error`, `user_error`, `display_errors` (`script-messages.php`) | 1,311 ms, 16,710 KiB | 469 ms (35.8%), 2,892 KiB (17.3%) | 251 ms (19.2%), 464 KiB (2.8%) | met |
| `error_reporting`, and a notice it leaves out (`error-reporting.php`) | 732 ms, 16,794 KiB | 302 ms (41.3%), 2,888 KiB (17.2%) | 175 ms (23.9%), 464 KiB (2.8%) | compiled time at the edge |
| a handler set and given back around one call (`handler-swaps.php`) | 540 ms, 16,780 KiB | 251 ms (46.6%), 2,896 KiB (17.3%) | 175 ms (**32.5%**), 468 KiB (2.8%) | compiled time missed |
| `ini_*`, `set_time_limit`, memory in use (`setting-calls.php`) | 1,092 ms, 16,752 KiB | 479 ms (43.9%), 2,844 KiB (17.0%) | 257 ms (23.6%), 396 KiB (2.4%) | compiled time at the edge |
| `echo` with three values (`echo-values.php`) | 1,229 ms, 16,726 KiB | 94.6 ms (7.7%), 2,888 KiB (17.3%) | 42.5 ms (3.5%), 452 KiB (2.7%) | met |

The cost of nphp before a script does anything:

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| an empty script (`<?php` only) | 7.3 ms, 16,700 KiB | 0.7 ms, 2,604 KiB (15.6%) | 0.3 ms, 168 KiB (1.0%) |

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

What improvement 16.2 changed, in the parts of epic 16 (10 rounds each;
nphp's time against PHP's of the same run, interpreter mode, then
compiled). Its first commit made the handlers' functions steps of their
own; its second made the functions for settings take a few steps, kept
the strings of settings and messages, and copied a message once; its
third gave compiled programs a short way for the usual calls of the
handlers' functions, `set_time_limit`, `ini_restore` and
`ini_parse_quantity`, and stopped the interpreter copying out an empty
list of notices:

| Part | Before | After the first commit | After the second | After the third |
|---|---|---|---|---|
| `handler-swaps.php` | 567 ms, 272 ms (106.0%, 50.9%) | 264 ms, 225 ms (49.0%, 41.9%) | 271 ms, 189 ms (50.7%, 35.3%) | 251 ms, 175 ms (46.6%, 32.5%) |
| `script-messages.php` | 690 ms, 328 ms (52.1%, 24.8%) | 569 ms, 332 ms (42.6%, 24.9%) | 497 ms, 255 ms (37.5%, 19.3%) | 469 ms, 251 ms (35.8%, 19.2%) |
| `error-reporting.php` | 500 ms, 237 ms (68.8%, 32.6%) | 383 ms, 237 ms (52.3%, 32.4%) | 326 ms, 174 ms (44.3%, 23.6%) | 302 ms, 175 ms (41.3%, 23.9%) |
| `own-warnings.php` | 413 ms, 127 ms (56.0%, 17.2%) | 373 ms, 124 ms (50.5%, 16.8%) | 346 ms, 106 ms (46.9%, 14.3%) | 327 ms, 107 ms (44.6%, 14.6%) |
| `setting-calls.php` | 796 ms, 420 ms (72.2%, 38.1%) | 755 ms, 416 ms (68.5%, 37.7%) | 500 ms, 267 ms (45.5%, 24.3%) | 479 ms, 257 ms (43.9%, 23.6%) |

The second commit added code before the loop of steps
(`run_instructions`), which is the same 36,542 bytes in both builds but
starts 7,248 bytes further on: each jump inside it lands 16 bytes
further along its 64-byte line. `value-comparisons` took 252 ms before
and 274 ms after in interpreter mode (68.7% and 74.6%), and a loop of
comparisons alone 247 and 262 ms; with the new settings call cut off,
which the loop never reaches, both take what they took. Aligning every
loop to 64 bytes made most parts slower. After the third commit it took
243 to 262 ms from one run of all parts to the next. A loop of steps
whose speed doesn't hang on where it lands is part of epic 33.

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
2. **Error handlers in compiler mode.** `handler-swaps` is at 32.5%
   compiled (46.6% interpreted). Since improvement 16.2 the usual calls
   of the handlers' functions take a short way before the routine for
   calls by number sets anything up, the block for the messages that
   wait and the handler's string are kept, and the message is copied
   once. A turn of the part still costs about 175 ns: each call of one
   of nphp's functions costs about 8 ns even when it does nothing
   (`restore_error_handler()`), since the compiled code only learns
   which function it calls when it runs, and goes through the routine
   for calls found by name; and a message that goes to a handler costs
   about 75 ns, through six calls (`nphp_print_notices`,
   `write_notices`, the handler's routine, `call_level_handler`, the
   program's routine for calls by number, `nphp_pass_arguments`). A
   call of nphp's own function the compiler names when it compiles,
   and a handler called the way of a direct call, would bring it near
   the goal (epic 33).
3. **Functions nphp has, called in interpreter mode.** Since
   improvement 16.2 the functions for settings and for handlers take a
   few steps (`setting-calls` 46%, `error-reporting` 44%);
   `function_exists` and `defined` still go through the general call of
   a function nphp has (its name, its values in a list, its result):
   `function-checks` 79%, `defined-constants` 79%. A few steps for them
   too, as for the settings, would bring them near the goal.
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
