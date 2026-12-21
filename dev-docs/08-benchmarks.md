# Benchmarks: nphp against PHP

Everything nphp is measured on against PHP, with time and memory for
PHP and for both of nphp's modes, to come back to when improving speed
and memory (epic 33, #147). The limits of the whole scripts are in
[00-overview.md](00-overview.md): at most 80% of PHP's time in
interpreter mode, 50% compiled, and 25% of PHP's memory in both; since
Dec 21, 2026, `script-overall.php` at most 50% of PHP's time and 20%
of its memory in interpreter mode, 25% and 10% compiled. Each
part, alone, has stricter goals (the owner, Dec 19, 2026: "we need to be
greedy"); the rules are in
[the benchmarks skill](../.claude/skills/nphp-benchmarks/SKILL.md):

| Each part | Time | Memory |
|---|---|---|
| interpreter mode | below 50% of PHP's | below 20% of PHP's |
| compiler mode | below 25% of PHP's | below 10% of PHP's |

Recorded on Dec 20, 2026, after improvement 14.3 (#210), on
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
| `script-epic-12.php`, only numbers and loops | 1,011 ms, 16,764 KiB | 314 ms (31.0%), 2,863 KiB (17.1%) | 101 ms (10.0%), 167 KiB (1.0%) |
| `script-epic-12.php` | 2,380 ms, 16,779 KiB | 392 ms (16.4%), 2,921 KiB (17.4%) | 122 ms (5.1%), 229 KiB (1.4%) |
| `script-epic-12-include.php` (100 files, each included once) | 10.7 ms, 17,041 KiB | 3.97 ms (37.3%), 3,676 KiB (21.6%) | 2.08 ms (19.5%), 2,305 KiB (13.5%) |
| `script-epic-13.php` | 5,579 ms, 16,961 KiB | 1,253 ms (22.5%), 2,993 KiB (17.6%) | 708 ms (12.7%), 351 KiB (2.1%) |
| `script-epic-14.php` | 3,134 ms, 16,892 KiB | 769 ms (24.5%), 2,985 KiB (17.7%) | 287 ms (9.1%), 325 KiB (1.9%) |
| `script-epic-15.php` | 6,899 ms, 16,904 KiB | 2,882 ms (41.8%), 3,664 KiB (21.7%) | 1,556 ms (22.6%), 2,989 KiB (17.7%) |
| `script-epic-16.php` | 9,188 ms, 16,916 KiB | 1,950 ms (21.2%), 3,019 KiB (17.8%) | 1,056 ms (11.5%), 501 KiB (3.0%) |
| `script-overall.php` | 4,002 ms, 16,997 KiB | 1,165 ms (29.1%), 2,989 KiB (17.6%) | 571 ms (14.3%), 501 KiB (2.9%) |

Every script meets its limits, `script-overall.php` its stricter ones
since Dec 21, 2026 (at most 50% of PHP's time and 20% of its memory in
interpreter mode, 25% and 10% compiled). Measured by
`php_comparison_test` (3 rounds) after improvement 13.4. Before
improvement 16.1, `script-epic-16.php` took 5,341 ms in interpreter
mode against PHP's 6,354 ms (84.0%), over its limit, and 2,918 ms
compiled (45.9%); its lines in `script-overall.php` took it from 2,017
to 2,894 ms in PHP.

`script-web.php` is not timed: `web_server_comparison_test` checks that
every answer nphp gives behind nginx and Apache is PHP's, byte for byte,
but measures neither time nor memory.

## Each part alone

In each table a share in **bold** misses its goal; "at the edge" is a
time within 3 points of its goal, which one run on this machine can
cross. Of 33 parts, 16 meet every goal, 9 more meet them at the edge,
and 8 miss at least one; no part misses a memory goal but `eval`. The
whole scripts were measured after improvement 14.3's second commit, the
parts after improvement 15.2 (function checks, `defined` and `constant`
by a name worked out while running), with nphp run from a copy outside
`target/` (see below). A part no improvement touched used to move by up to 7%
from one build to the next, as the code was laid out anew: on Dec 21,
improvement 13.4 left the interpreter's code as it was, and its build
ran as many instructions as main's in `while-loops` (18.83 against
18.91 million for 20,000 turns) and `recursive-calls` (45.53 against
45.49 million), yet took 82 against 77 ms and 170 against 157 ms: its
loop of steps (`run_instructions`, 42,380 bytes in both) started on a
64-byte line, and main's 16 bytes after one. Since then a release build
puts the 38 functions interpreter mode spends its time in first in its
code, each where `crates/nphp/hot_functions.txt` says (main's places),
so a change elsewhere no longer moves them; `hot_functions_test` checks
it. Improvement 15.2 made the loop of steps 1,688 bytes longer, so
`run_number_steps` now starts 3,344 bytes into its page (16 bytes into a
64-byte line, as before) instead of 1,808: the pads the build has can't
fill the room back to 1,808 in the next page. It added the two
functions of a function check by a worked-out name to the list, where
they were in the build that ran fastest. LLVM's `-x86-branches-within-32B-boundaries`, which keeps jumps
from crossing a 32-byte line, made both builds slower (main's
`while-loops` 87 ms).

### Epic 12: numbers, loops, `echo` (`comparison/parts-epic-12/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `rand()` and `=` (`random-numbers.php`) | 159 ms, 16,760 KiB | 21.2 ms (13.3%), 2,956 KiB (17.6%) | 7.7 ms (4.8%), 112 KiB (0.7%) | met |
| `+` in every case (`plus-sums.php`) | 532 ms, 16,672 KiB | 95.7 ms (18.0%), 2,980 KiB (17.9%) | 30.6 ms (5.8%), 136 KiB (0.8%) | met |
| `++` (`plus-steps.php`) | 50.8 ms, 16,708 KiB | 18.5 ms (36.4%), 2,952 KiB (17.7%) | 4.1 ms (8.1%), 116 KiB (0.7%) | met |
| `for` and `<` (`for-loops.php`) | 456 ms, 16,746 KiB | 216 ms (47.4%), 2,980 KiB (17.8%) | 71.4 ms (15.7%), 128 KiB (0.8%) | interpreted time at the edge |
| `echo`, and text outside the tags (`echo-text.php`) | 883 ms, 16,698 KiB | 87.6 ms (9.9%), 3,020 KiB (18.1%) | 32.5 ms (3.7%), 184 KiB (1.1%) | met |

### Epic 13: floats, strings, comparisons, `if`, `while` (`comparison/parts-epic-13/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `-`, `*`, `/`, `%`, `--` on whole numbers (`whole-operators.php`) | 143 ms, 16,794 KiB | 70.2 ms (49.1%), 2,972 KiB (17.7%) | 29.6 ms (20.7%), 196 KiB (1.2%) | interpreted time at the edge |
| floats (`float-numbers.php`) | 200 ms, 16,846 KiB | 88.5 ms (44.1%), 2,978 KiB (17.7%) | 46.7 ms (23.3%), 192 KiB (1.1%) | compiled time at the edge |
| strings and `.` (`string-joins.php`) | 959 ms, 16,778 KiB | 377 ms (39.3%), 2,984 KiB (17.8%) | 242 ms (**25.3%**), 196 KiB (1.2%) | compiled time missed |
| strings that are numbers (`numeric-strings.php`) | 212 ms, 16,814 KiB | 91.0 ms (42.8%), 2,968 KiB (17.7%) | 44.7 ms (21.0%), 192 KiB (1.1%) | met |
| comparisons, `!`, `&&`, `\|\|` (`value-comparisons.php`) | 372 ms, 16,812 KiB | 170 ms (45.8%), 2,984 KiB (17.7%) | 81.5 ms (21.9%), 200 KiB (1.2%) | met |
| `if`, `elseif`, `else` (`if-branches.php`) | 135 ms, 16,856 KiB | 66.2 ms (49.2%), 2,976 KiB (17.7%) | 29.5 ms (21.9%), 200 KiB (1.2%) | interpreted time at the edge |
| `while` (`while-loops.php`) | 162 ms, 16,840 KiB | 76.8 ms (47.4%), 2,976 KiB (17.7%) | 29.7 ms (18.3%), 188 KiB (1.1%) | interpreted time at the edge |
| `echo` with four values (`echo-values.php`) | 2,115 ms, 16,766 KiB | 216 ms (10.2%), 3,032 KiB (18.1%) | 124 ms (5.8%), 256 KiB (1.5%) | met |

### Epic 14: functions (`comparison/parts-epic-14/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| calls with up to three values, a call in a call (`whole-calls.php`) | 161 ms, 16,774 KiB | 63.9 ms (39.6%), 3,028 KiB (18.1%) | 10.0 ms (6.2%), 204 KiB (1.2%) | met |
| `return` of every type (`typed-returns.php`) | 284 ms, 16,890 KiB | 133 ms (46.8%), 3,036 KiB (18.0%) | 61.5 ms (21.6%), 204 KiB (1.2%) | met |
| names in another case, extra values (`call-names.php`) | 240 ms, 16,760 KiB | 87.5 ms (36.4%), 3,024 KiB (18.0%) | 27.3 ms (11.4%), 204 KiB (1.2%) | met |
| parameters are copies (`copied-parameters.php`) | 72.0 ms, 16,786 KiB | 29.0 ms (40.3%), 3,024 KiB (18.0%) | 4.3 ms (6.0%), 196 KiB (1.2%) | met |
| functions that call themselves and each other (`recursive-calls.php`) | 342 ms, 16,792 KiB | 162 ms (47.2%), 3,020 KiB (18.0%) | 79.5 ms (23.2%), 204 KiB (1.2%) | interpreted time at the edge, compiled time at the edge |
| `return` inside `if`, `while`, `for` (`inner-returns.php`) | 177 ms, 16,790 KiB | 116 ms (**65.5%**), 3,024 KiB (18.0%) | 27.7 ms (15.7%), 200 KiB (1.2%) | interpreted time missed |
| `echo` with a call (`echo-call.php`) | 1,125 ms, 16,772 KiB | 144 ms (12.8%), 3,086 KiB (18.4%) | 79.1 ms (7.0%), 264 KiB (1.6%) | met |

### Epic 15: names, constants, `eval`, places (`comparison/parts-epic-15/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `function_exists`, `is_callable` (`function-checks.php`) | 220 ms, 16,782 KiB | 101 ms (45.9%), 2,972 KiB (17.7%) | 51.9 ms (23.6%), 396 KiB (2.4%) | compiled time at the edge |
| `define`, `defined`, `constant` (`defined-constants.php`) | 303 ms, 16,846 KiB | 160 ms (**53.0%**), 2,980 KiB (17.7%) | 75.6 ms (25.0%), 404 KiB (2.4%) | interpreted time missed, compiled time at the edge |
| `$$name`, `${...}` (`variables-by-name.php`) | 173 ms, 16,766 KiB | 129 ms (**74.6%**), 2,968 KiB (17.7%) | 74.3 ms (**42.9%**), 396 KiB (2.4%) | interpreted time missed, compiled time missed |
| `$name()`, `call_user_func`, `func_get_arg` (`calls-by-name.php`) | 329 ms, 16,844 KiB | 285 ms (**86.5%**), 2,972 KiB (17.6%) | 131 ms (**39.7%**), 400 KiB (2.4%) | interpreted time missed, compiled time missed |
| `eval` of new code, and its `return` (`eval-code.php`) | 2,088 ms, 16,724 KiB | 1,464 ms (**70.2%**), 3,644 KiB (**21.8%**) | 805 ms (**38.6%**), 2,884 KiB (**17.2%**) | interpreted time missed, interpreted memory missed, compiled time missed, compiled memory missed |
| `__FILE__`, `__DIR__`, `__LINE__` (`place-constants.php`) | 20.0 ms, 16,754 KiB | 15.0 ms (**75.0%**), 2,964 KiB (17.7%) | 7.3 ms (**36.5%**), 400 KiB (2.4%) | interpreted time missed, compiled time missed |
| `echo` with four values (`echo-values.php`) | 1,749 ms, 16,816 KiB | 152 ms (8.7%), 3,028 KiB (18.0%) | 86.3 ms (4.9%), 460 KiB (2.7%) | met |

### Epic 16: messages, handlers, settings, limits (`comparison/parts-epic-16/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| PHP's own warning, read with `@` and without (`own-warnings.php`) | 741 ms, 16,840 KiB | 314 ms (42.3%), 3,044 KiB (18.1%) | 105 ms (14.2%), 476 KiB (2.8%) | met |
| `trigger_error`, `user_error`, `display_errors` (`script-messages.php`) | 1,341 ms, 16,816 KiB | 473 ms (35.3%), 3,048 KiB (18.1%) | 253 ms (18.9%), 480 KiB (2.9%) | met |
| `error_reporting`, and a notice it leaves out (`error-reporting.php`) | 730 ms, 16,792 KiB | 304 ms (41.6%), 3,044 KiB (18.1%) | 179 ms (24.5%), 480 KiB (2.9%) | compiled time at the edge |
| a handler set and given back around one call (`handler-swaps.php`) | 539 ms, 16,794 KiB | 255 ms (47.3%), 3,052 KiB (18.2%) | 173 ms (**32.1%**), 480 KiB (2.9%) | interpreted time at the edge, compiled time missed |
| `ini_*`, `set_time_limit`, memory in use (`setting-calls.php`) | 1,107 ms, 16,756 KiB | 469 ms (42.4%), 3,002 KiB (17.9%) | 255 ms (23.1%), 412 KiB (2.5%) | compiled time at the edge |
| `echo` with three values (`echo-values.php`) | 1,244 ms, 16,686 KiB | 91.0 ms (7.3%), 3,044 KiB (18.2%) | 44.7 ms (3.6%), 470 KiB (2.8%) | met |

The cost of nphp before a script does anything:

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| an empty script (`<?php` only) | 7.7 ms, 16,706 KiB | 0.8 ms, 2,580 KiB (15.4%) | 0.3 ms, 168 KiB (1.0%) |

Each part has what it needs from the others set in its own loop, from
`rand()`, so it prints no warning PHP wouldn't, and its totals come in
pairs that must be equal. Before Dec 19, 2026 the `echo` and `eval`
parts of epic 15 didn't, so each turn gave PHP's warnings about
variables with no value, and their numbers until then were mostly the
time to print warnings.

PHP's `echo` time is mostly PHP writing each `echo` out at once, from
the command line; nphp keeps its output in a buffer and writes it in
large pieces.

What improvement 14.3 changed (10 rounds before, 10 after; nphp's time
against PHP's of the same run, interpreter mode, then compiled). Every
other part takes the time it took, within about 3%:

| Part | Before | After |
|---|---|---|
| `recursive-calls.php` | 659 ms, 171 ms (195.4%, 50.8%) | 593 ms, 108 ms (174.9%, 32.0%) |
| `if-branches.php` | 77.8 ms, 39.0 ms (51.6%, 25.9%) | 77.3 ms, 31.4 ms (54.4%, 22.1%) |
| `while-loops.php` | 90.4 ms, 41.5 ms (55.7%, 25.6%) | 87.7 ms, 31.4 ms (54.2%, 19.4%) |
| `typed-returns.php` | 131 ms, 68.6 ms (45.5%, 23.9%) | 136 ms, 59.1 ms (48.5%, 21.0%) |
| `value-comparisons.php` | compiled 44.8% | compiled 37.8% |
| `function-checks.php` | 85.8 ms compiled (39.1%) | 72.3 ms compiled (32.9%) |

Single lines, 1,000,000 turns each (the middle of 7 runs; the functions
are those of `comparison/same_output/call_values.php`):

| Line | PHP | Interpreter mode, before and after | Compiler mode, before and after |
|---|---|---|---|
| `$total = $total + sum_down(rand(0, 12))` | 157 ms | 296 ms, 255 ms | 89 ms, 62 ms |
| `$total = $total + is_even_number(rand(0, 12))` | 174 ms | 285 ms, 248 ms | 73 ms, 54 ms |
| `$total = $total + ($n % 2 == 0) + ($n > 3)` | 83 ms | 33 ms, 35 ms | 37 ms, 10 ms |

Most of it came from one finding: the processor gives a read the value
of a write still on its way to memory only when that one write covers
the whole read. A compiled program wrote a value's type as one byte,
and the next step copied the value's 8-byte type word, which waited
about 15 cycles for the byte; interpreter mode built a value, or a
call's record of 4-byte fields, on the stack in parts and copied it
whole in 16-byte pieces, with the same wait. A sum and its `return`, or
a value worked out and then passed to a call, meet it at every step.

The second commit of improvement 14.3 gave interpreter mode light
functions (see [00-overview.md](00-overview.md), "What makes calls, and
the values they move, cheaper") and compiled programs values held in a
register from one step to the next. Before and after it, with nphp run
from a copy outside `target/` (the middle of 9 runs; a binary run from
`target/release` holds about 150 KiB more, as its file was just
written, whichever build it is):

| Part | Before | After |
|---|---|---|
| `recursive-calls.php` | 593 ms, 108 ms (174.9%, 32.0%) | 155 ms, 80.4 ms (45.9%, 23.7%); memory 2,928 KiB (17.5%), 200 KiB (1.2%) |

Building it, one step at a time, interpreter mode (PHP: 340 to 365 ms):
light functions run in Rust's own calls, each with 8 cells, 365 ms; their
steps laid out one after another, with a sum and the call it is passed
to as one step, 236 ms; a call's value or its sum returned at once,
223 ms; `+` of a whole number and `true` or `false` in the usual loop,
208 ms; a jump that a branch takes, not a conditional move (which made
the next step wait for the comparison), 185 ms; a comparison of a range
with one subtraction, and what hands frames back kept out of the way,
175 ms; a call that does not start kept out of the way, 171 ms; 4 cells
in place of 8, 165 ms; a comparison then the `return` of a constant as
one step, 156 ms. Compiled: 108 to about 80 ms, from 76 to about 44
instructions a call.

What it cost, and the third commit of improvement 14.3, which took it
back (the middle of 9 runs, main against this build, interpreter mode):

- `inner-returns` took about 129 ms where main takes about 123 (PHP 177
  to 204 ms). The last `if` of a loop of whole numbers, run in the loop
  of number steps, did the small step of its `if` or `else` (a copy, an
  addition) in that loop: its code took registers from every other
  step, which then kept their values on the stack (231 reads and writes
  of the stack in that loop's code). The small step now runs in a
  function of its own: 193 reads and writes of the stack are left, and
  the part takes about 119 ms.
- `eval-code` took about 1,505 ms where main takes about 1,430 (PHP
  about 2,100 ms), all in code `eval` had not read before: what looks
  for light functions had been put inside `prepare_bytecode`, which
  every new code runs, and made it three times larger (3 KB to 9.9 KB).
  It is now a function of its own, called only for code with functions,
  and a program with no light function keeps nothing for them. Each new
  code also builds its name and path in one text, with its line written
  once, and two lists of names that share the scope that runs the code
  compare only the names that are their own (`ScopeNames::eq`, which
  compared all of them, one by one). `eval-code` now runs 1.1% fewer
  instructions than main (39.98 million against 40.43 million for 3,000
  turns), and takes about 1,445 ms against main's 1,430.

On this machine (an i5-10400) a part's time moves by up to 8% when code
it does not run is added or taken out elsewhere: each function lands at
another place, and with it where its jumps fall. On Dec 21 the two
`echo-values` parts of epics 15 and 16 took 6 to 8% longer than on main
in this build while running fewer instructions (19.12 million against
19.16 million for 50,000 turns of epic 16's, each function running the
same within 1%); a build where the code of an `eval`'s name was a
function of its own made them 2 to 3% longer and `recursive-calls` 8 to
12 ms longer. No build tried was even with main on every part.

Tried and left out:

- light frames of 8 cells: functions of 5 to 8 slots would be light
  too, but clearing 8 cells at each call made `recursive-calls` 4%
  slower;
- a value of interpreter mode that Rust keeps in two registers (a float
  as its bits, `true` and `false` as kinds of their own, each with no
  payload or an 8-byte one): `recursive-calls` 10% faster, but
  `while-loops`, `typed-returns` and `value-comparisons` 4 to 7% slower;
- the records of calls written in place over those of earlier calls,
  in place of a push: 5% slower on `sum_down`, which a copy into the
  list from the stack still pays;
- no count of how deep calls go in compiled programs (`MAX_CALL_DEPTH`):
  `recursive-calls` 7% faster compiled (108 to 102 ms), but the count
  must stay in memory, since the runtime calls compiled code back (an
  error handler) and a register would not survive it.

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

1. **Calls that can't be put in their caller.** `inner-returns`
   takes 73% of PHP's time interpreted. Since improvement 14.2 every
   function of up to 16 instructions that calls no other is put in its
   caller; what is left is a function that calls itself, or a longer
   one. Since improvement 14.3 a value moves through a call without
   waiting for a write in parts, and a function of whole numbers is
   light: `recursive-calls` meets both goals. A call of any other
   function still costs about 30 ns in interpreter mode against PHP's
   17 ns: each frame is a list of its own, taken from those kept and
   given back, with a record of where to go back copied into a list
   (`start_slot_call`, `leave_function`), and each step of the call
   costs about what a step of PHP does. More kinds of light steps
   (`%`, `*`, loops, floats) would take more functions there; a frame
   that lives on one stack of slots, read from where the frame starts,
   would remove most of the rest, but changes how every step reads a
   variable (epic 33).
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
3. **Names worked out while running, in both modes**: `calls-by-name`
   87% and 40%, `variables-by-name` 75% and 43%, `defined-constants` 53%
   interpreted. Since improvement 15.2
   `function_exists`, `is_callable`, `defined` and `constant` of a
   short name, or of `'<text>' . $value`, take one step in both modes,
   with no string joined and no call (`function-checks` 46% and 24%,
   `defined-constants` 25% compiled). A variable found by its name
   still costs about 160 instructions each time in both modes (the
   name's hash, the frame's table of names, then the frame's store):
   reaching the goal would take a place that keeps what it found last.
4. **Floats, strings and comparisons of values of several types**:
   since improvements 13.2 to 13.4 `float-numbers` (45% and 24%),
   `string-joins` (40% and 24.8%: 238 ms compiled against PHP's 959
   ms), `numeric-strings` (43% and 21%) and `value-comparisons` (47%
   and 22%) meet their goals, `string-joins` and `float-numbers` at the
   compiled edge. A compiled join still makes its string: room for it
   in the string heap, each part copied, and a float printed (about
   150 to 250 instructions for a large one); a joined string only
   compared with `==`, `!=`, `===` or `!==` is compared part by part
   without it, unless `==` may compare it as a number. Each step still
   checks the types of its values; a float is boxed in the value and
   its checks are not folded into the step as whole numbers are (a run
   of float steps in the loop of whole numbers was tried: no faster,
   and `for-loops` 4% slower).
5. **`eval`**: 69% and 38% of PHP's time, and the only part over its
   memory goal (21.3% and 16.8%). A compiled program that uses `eval`
   carries nphp's interpreter and keeps the code `eval` read (up to
   1.5 MiB; see "What nphp keeps" in the overview).
6. **Interpreter mode's memory floor.** An empty script holds 2,580 KiB,
   15.4% of PHP's, before the script does anything: every part is at
   about 18% against a goal of 20%. About 2,240 KiB of it is nphp's own
   code, counted once its pages are read. A smaller program, or fewer
   pages read at start, helps every part.
7. **`__FILE__`, `__DIR__`, `__LINE__`** (73% and 36%): the part is
   short (22 ms in PHP), so nphp's start is a large share of it.
8. **The web page**: `script-web.php` has no numbers yet. A benchmark of
   requests per second and memory behind nginx and Apache, against
   PHP-FPM, would fill the gap.
