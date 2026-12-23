# Benchmarks: nphp against PHP

Everything nphp is measured on against PHP, with time and memory for
PHP and for both of nphp's modes, to come back to when improving speed
and memory (epic 33, #147). Since Dec 22, 2026 each part, alone, and
each whole script CI measures have the same goals (the owner: "we need to
be greedy"); the rules are in
[the benchmarks skill](../.claude/skills/nphp-benchmarks/SKILL.md):

| | Time | Memory |
|---|---|---|
| interpreter mode | below 50% of PHP's | below 20% of PHP's |
| compiler mode | below 25% of PHP's | below 10% of PHP's |
| `eval` and `include`, interpreter mode | below 70% of PHP's | below 20% of PHP's |
| `eval` and `include`, compiler mode | below 30% of PHP's | below 10% of PHP's |

Until then the whole scripts had 80% and 50% of PHP's time and 25% of its
memory, but for `script-overall.php`. The tables were recorded on
Dec 22, 2026, after improvement 15.2 (#220), on an Intel i5-10400 with
other programs running (a browser, an editor), against PHP 8.5.14 run as
`php -n` (no OPcache, no JIT). Output goes to `/dev/null`.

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
| `script-epic-12.php`, only numbers and loops | 1,005 ms, 16,961 KiB | 279 ms (27.7%), 1,976 KiB (11.7%) | 101 ms (10.1%), 168 KiB (1.0%) |
| `script-epic-12.php` | 2,416 ms, 16,948 KiB | 360 ms (14.9%), 2,100 KiB (12.4%) | 123 ms (5.1%), 235 KiB (1.4%) |
| `script-epic-12-include.php` (100 files, each included once) | 11.0 ms, 17,179 KiB | 3.24 ms (29.4%), 2,811 KiB (16.4%) | 2.05 ms (18.6%), 1,691 KiB (9.8%) |
| `script-epic-13.php` | 5,420 ms, 17,128 KiB | 1,159 ms (21.4%), 2,303 KiB (13.4%) | 685 ms (12.6%), 352 KiB (2.1%) |
| `script-epic-14.php` | 3,106 ms, 16,968 KiB | 622 ms (20.0%), 2,359 KiB (13.9%) | 272 ms (8.7%), 269 KiB (1.6%) |
| `script-epic-15.php` | 6,808 ms, 17,019 KiB | 1,371 ms (20.1%), 2,513 KiB (14.8%) | 1,066 ms (15.7%), 1,253 KiB (7.4%) |
| `script-epic-16.php` | 8,934 ms, 17,083 KiB | 2,010 ms (22.5%), 2,263 KiB (13.2%) | 1,036 ms (11.6%), 428 KiB (2.5%) |
| `script-overall.php` | 3,995 ms, 17,123 KiB | 1,060 ms (26.5%), 2,236 KiB (13.1%) | 514 ms (12.9%), 365 KiB (2.1%) |

Every script meets its limits. The nearest is `include` compiled, at
9.8% of PHP's memory against 10%; in CI's image PHP holds more (about
24,700 KiB), so there every limit has more room. Measured by
`php_comparison_test` (3 rounds) after improvement 15.2. Before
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
cross. Of 33 parts, 20 meet every goal, 11 more meet them at the edge,
and 2 miss one, each a time; no part misses a memory goal. The two are
`handler-swaps` compiled (31.0%) and `place-constants` interpreted
(51.0% here; it is on its goal, over it or under it from one run to the
next). All were measured on Dec 23, 2026, after improvement 14.4, with
nphp run from a copy outside `target/` (see below), 10 rounds each. A part no
improvement touched used to move by up to 7%
from one build to the next, as the code was laid out anew: on Dec 21,
improvement 13.4 left the interpreter's code as it was, and its build
ran as many instructions as main's in `while-loops` (18.83 against
18.91 million for 20,000 turns) and `recursive-calls` (45.53 against
45.49 million), yet took 82 against 77 ms and 170 against 157 ms: its
loop of steps (`run_instructions`, 42,380 bytes in both) started on a
64-byte line, and main's 16 bytes after one. Since then a release build
puts the functions interpreter mode spends its time in first in its
code, each where `crates/nphp/hot_functions.txt` says, so a change
elsewhere no longer moves them; `hot_functions_test` checks it.
Improvement 15.2 changed the size of the loop of steps, so
`run_number_steps` moved (its fifth round starts it on a 64-byte line,
832 bytes into its page), and added its new steps' functions to the
list. Its second round made `eval-code` 3 to 5% slower in both modes,
with fewer instructions; a sampling profiler (`ptrace`, as this machine
gives no counters) found two causes, both gone since its third round:
each `eval` makes and drops an interpreter, which had grown by three
lists (now one box, made only for code with a step that needs it), and
the functions that read and prepare new code had moved, their code
unchanged (now on the list too).
In turn with main, 31 runs each, `eval-code` (200,000 turns) takes 290
ms where main takes 297, and 165 where it takes 164 compiled.

The second and third rounds also left `call-names` 5% slower than main
interpreted, `float-numbers` 4%, `while-loops` 3% and the `echo` parts
of epics 12, 13 and 16 2 to 10%. The fourth round found real causes for
all but one. A number joined to a string another variable shares was
formatted twice. A float was put together on the stack before it was
written (now over the float there). The step `echo` runs through had
grown by the name `unset($$name)` copies, and read its own state from
the stack again and again (now a function of its own).
`add_slot_numbers`, called in every turn of `float-numbers`, was far
from the loop of steps (now beside it): with the loop's code the same to
the byte, where it is moved that part by 2 to 3%.
In turn with main, 15 runs each, `call-names` is now 2% faster, the
`echo` parts from 18% faster to 3% slower (epic 16's), and
`float-numbers` between level and 2% slower. `while-loops` is still 3%
slower (81.5 against 79.4 ms): its steps and their number are the same,
the compiler lays the loop of steps out anew when a step is added to it,
and none of about ten arrangements tried was level with main.

The fifth round took `while-loops` out of that loop. A comparison used as
a number (`($a - $b) * ($a > $b)`) was a step the light loop for whole
numbers (`run_number_steps`) didn't know, so each turn left it and came
back; it now runs it. It also divides numbers of up to 32 bits as such,
which many processors do several times as fast as 64. In turn with main, 15 runs each,
`while-loops` takes 13% less (71 against 82 ms) and `whole-operators`
17% less (60 against 72 ms). `eval` keeps one program for the texts of a
place that differ only in whole numbers (see "What nphp keeps" in
[00-overview.md](00-overview.md)): `eval-code` takes 56% less interpreted
and 28% less compiled, and 1.5 to 1.8 MiB less memory.

Memory fell in every part, by 0.9 to 1.5 MiB interpreted. Linux maps a
program's file 64 KiB at a time around each page that is touched, so
functions spread over the whole code held more than 1 MiB of it. A release
build now puts the functions scripts use beside each other
(`crates/nphp/used_functions.txt`, and `used_runtime_functions.txt` for
the pieces of compiled programs; `crates/nphp/write_used_functions.py`
writes both). nphp also frees the steps of an included file's own code
once it ran, when the file declares functions: only they are run again.

What the fifth round cost, against main, in turn, 15 runs each:
interpreted, `for-loops` takes 3.9% more, `float-numbers` 3.7%, epic 16's
`echo-values` 3.1% and epic 12's `echo-text` 2.0%; compiled, `call-names`
7% (30.8 against 28.8 ms) and `typed-returns` 3.6%. All still meet their
goals. Where the code starts matters as much: a release build's code now
starts on a page of its own, since with a page's end inside the light loop
`for-loops` took 3% more, and so do the used functions of a compiled
program's runtime, each on a 64-byte line (5 KB of padding in the file).
A new step in
the loop of steps can cost loops that have none of it as much:
`FindFunctionJoined` with an arm of its own there made `while-loops` 5%
slower, so it shares the arm of `func_get_arg`'s steps. LLVM's `-x86-branches-within-32B-boundaries`, which keeps jumps
from crossing a 32-byte line, made both builds slower (main's
`while-loops` 87 ms).

Improvement 14.4 took those six back, and more. In turn with the build
before improvement 15.2, 15 to 21 runs each: interpreted, `for-loops`
takes 12% less, `float-numbers` 14%, epic 16's `echo-values` 8%, and epic
12's `echo-text` is level (within 1%); compiled, `call-names` takes 37%
less and `typed-returns` 5%. `inner-returns` takes 38% less interpreted.
What did it:

- the loop of numbers has steps of its own, half the size, with every
  choice made beforehand, floats among them; a step of strings in the
  middle of a turn is run by a function outside it, and the loop goes on
  (`call-names` 41% less, `if-branches` 16%, `typed-returns` 14%);
- a variable passed past a function's parameters is no longer copied when
  nothing can change it;
- `'<text>' . $number` over a string only the target holds is done at
  once in a compiled program for every number: 15.2's way was for one
  digit, and any other number paid for the try and then for the join;
- a number's first digit is found by comparisons, not branches. With a
  branch for each length `echo-text` ran fewer instructions than before
  and still took 4% longer: the processor guessed wrong once a turn.

Against the merged 15.2, `function-checks` and `variables-by-name` take
about 5% more interpreted, with the same instructions (1,125 against 1,123
and 1,036 against 1,027 a turn): the loop of steps was laid out anew. Both
take about 40% less than before 15.2.

### Epic 12: numbers, loops, `echo` (`comparison/parts-epic-12/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `rand()` and `=` (`random-numbers.php`) | 157 ms, 16,940 KiB | 21.1 ms (13.4%), 1,648 KiB (9.7%) | 9.3 ms (5.9%), 116 KiB (0.7%) | met |
| `+` in every case (`plus-sums.php`) | 526 ms, 16,930 KiB | 89.3 ms (17.0%), 1,664 KiB (9.8%) | 29.0 ms (5.5%), 140 KiB (0.8%) | met |
| `++` (`plus-steps.php`) | 46.7 ms, 16,900 KiB | 15.2 ms (32.5%), 1,700 KiB (10.1%) | 3.8 ms (8.0%), 120 KiB (0.7%) | met |
| `for` and `<` (`for-loops.php`) | 455 ms, 16,866 KiB | 196 ms (43.1%), 1,786 KiB (10.6%) | 74.1 ms (16.3%), 132 KiB (0.8%) | met |
| `echo`, and text outside the tags (`echo-text.php`) | 884 ms, 16,954 KiB | 89.6 ms (10.1%), 1,782 KiB (10.5%) | 34.2 ms (3.9%), 190 KiB (1.1%) | met |

### Epic 13: floats, strings, comparisons, `if`, `while` (`comparison/parts-epic-13/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `-`, `*`, `/`, `%`, `--` on whole numbers (`whole-operators.php`) | 141 ms, 16,998 KiB | 51.1 ms (36.1%), 1,672 KiB (9.8%) | 30.9 ms (21.8%), 136 KiB (0.8%) | met |
| floats (`float-numbers.php`) | 202 ms, 17,024 KiB | 78.1 ms (38.8%), 1,788 KiB (10.5%) | 48.8 ms (24.2%), 132 KiB (0.8%) | compiled time at the edge |
| strings and `.` (`string-joins.php`) | 950 ms, 16,982 KiB | 380 ms (40.0%), 1,842 KiB (10.8%) | 231 ms (24.3%), 200 KiB (1.2%) | compiled time at the edge |
| strings that are numbers (`numeric-strings.php`) | 211 ms, 16,968 KiB | 91.2 ms (43.3%), 1,696 KiB (10.0%) | 43.0 ms (20.4%), 132 KiB (0.8%) | met |
| comparisons, `!`, `&&`, `\|\|` (`value-comparisons.php`) | 367 ms, 17,066 KiB | 175 ms (47.7%), 1,796 KiB (10.5%) | 81.3 ms (22.2%), 206 KiB (1.2%) | interpreted time at the edge, compiled time at the edge |
| `if`, `elseif`, `else` (`if-branches.php`) | 138 ms, 17,008 KiB | 57.1 ms (41.6%), 1,860 KiB (10.9%) | 28.3 ms (20.6%), 140 KiB (0.8%) | met |
| `while` (`while-loops.php`) | 163 ms, 17,036 KiB | 65.3 ms (40.1%), 1,750 KiB (10.3%) | 32.3 ms (19.8%), 132 KiB (0.8%) | met |
| `echo` with four values (`echo-values.php`) | 2,106 ms, 16,980 KiB | 200 ms (9.5%), 1,898 KiB (11.2%) | 120 ms (5.7%), 196 KiB (1.2%) | met |

### Epic 14: functions (`comparison/parts-epic-14/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| calls with up to three values, a call in a call (`whole-calls.php`) | 164 ms, 16,980 KiB | 45.3 ms (27.7%), 1,916 KiB (11.3%) | 10.1 ms (6.2%), 144 KiB (0.8%) | met |
| `return` of every type (`typed-returns.php`) | 284 ms, 17,052 KiB | 121 ms (42.5%), 2,012 KiB (11.8%) | 59.9 ms (21.1%), 148 KiB (0.9%) | met |
| names in another case, extra values (`call-names.php`) | 241 ms, 16,982 KiB | 55.3 ms (23.0%), 1,944 KiB (11.4%) | 19.5 ms (8.1%), 144 KiB (0.8%) | met |
| parameters are copies (`copied-parameters.php`) | 72.3 ms, 16,990 KiB | 26.9 ms (37.2%), 1,900 KiB (11.2%) | 4.5 ms (6.3%), 140 KiB (0.8%) | met |
| functions that call themselves and each other (`recursive-calls.php`) | 337 ms, 16,942 KiB | 157 ms (46.5%), 1,906 KiB (11.3%) | 81.1 ms (24.1%), 144 KiB (0.8%) | compiled time at the edge |
| `return` inside `if`, `while`, `for` (`inner-returns.php`) | 178 ms, 17,012 KiB | 74.3 ms (41.7%), 1,910 KiB (11.2%) | 29.9 ms (16.8%), 140 KiB (0.8%) | met |
| `echo` with a call (`echo-call.php`) | 1,108 ms, 16,974 KiB | 126 ms (11.4%), 2,040 KiB (12.0%) | 76.0 ms (6.9%), 204 KiB (1.2%) | met |

### Epic 15: names, constants, `eval`, places (`comparison/parts-epic-15/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `function_exists`, `is_callable` (`function-checks.php`) | 223 ms, 16,994 KiB | 106 ms (47.7%), 1,920 KiB (11.3%) | 54.7 ms (24.6%), 320 KiB (1.9%) | interpreted time at the edge, compiled time at the edge |
| `define`, `defined`, `constant` (`defined-constants.php`) | 298 ms, 17,090 KiB | 134 ms (45.1%), 1,954 KiB (11.4%) | 71.9 ms (24.1%), 328 KiB (1.9%) | compiled time at the edge |
| `$$name`, `${...}` (`variables-by-name.php`) | 172 ms, 16,952 KiB | 81.1 ms (47.1%), 1,914 KiB (11.3%) | 39.7 ms (23.1%), 328 KiB (1.9%) | interpreted time at the edge, compiled time at the edge |
| `$name()`, `call_user_func`, `func_get_arg` (`calls-by-name.php`) | 330 ms, 16,980 KiB | 163 ms (49.5%), 1,938 KiB (11.4%) | 74.4 ms (22.6%), 324 KiB (1.9%) | interpreted time at the edge, compiled time at the edge |
| `eval` of new code, and its `return` (`eval-code.php`) | 2,065 ms, 16,958 KiB | 650 ms (31.5%), 2,174 KiB (12.8%) | 578 ms (28.0%), 1,136 KiB (6.7%) | compiled time at the edge |
| `__FILE__`, `__DIR__`, `__LINE__` (`place-constants.php`) | 22.5 ms, 16,974 KiB | 11.5 ms (**51.0%**), 1,906 KiB (11.2%) | 4.1 ms (18.4%), 324 KiB (1.9%) | interpreted time missed |
| `echo` with four values (`echo-values.php`) | 1,743 ms, 16,954 KiB | 123 ms (7.1%), 2,014 KiB (11.9%) | 66.1 ms (3.8%), 384 KiB (2.3%) | met |

### Epic 16: messages, handlers, settings, limits (`comparison/parts-epic-16/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| PHP's own warning, read with `@` and without (`own-warnings.php`) | 735 ms, 17,076 KiB | 307 ms (41.8%), 2,044 KiB (12.0%) | 105 ms (14.3%), 400 KiB (2.3%) | met |
| `trigger_error`, `user_error`, `display_errors` (`script-messages.php`) | 1,318 ms, 17,006 KiB | 441 ms (33.5%), 2,056 KiB (12.1%) | 245 ms (18.6%), 404 KiB (2.4%) | met |
| `error_reporting`, and a notice it leaves out (`error-reporting.php`) | 722 ms, 17,004 KiB | 290 ms (40.2%), 2,102 KiB (12.4%) | 172 ms (23.8%), 404 KiB (2.4%) | compiled time at the edge |
| a handler set and given back around one call (`handler-swaps.php`) | 532 ms, 16,980 KiB | 238 ms (44.8%), 2,080 KiB (12.2%) | 165 ms (**31.0%**), 408 KiB (2.4%) | compiled time missed |
| `ini_*`, `set_time_limit`, memory in use (`setting-calls.php`) | 1,096 ms, 16,946 KiB | 466 ms (42.6%), 1,944 KiB (11.5%) | 254 ms (23.2%), 340 KiB (2.0%) | compiled time at the edge |
| `echo` with three values (`echo-values.php`) | 1,232 ms, 16,876 KiB | 86.6 ms (7.0%), 2,048 KiB (12.1%) | 46.0 ms (3.7%), 392 KiB (2.3%) | met |

The cost of nphp before a script does anything:

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| an empty script (`<?php` only) | 8.5 ms, 16,892 KiB | 0.8 ms, 1,492 KiB (8.8%) | 0.3 ms, 112 KiB (0.7%) |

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

1. **Calls that can't be put in their caller.** Since improvement 14.4
   every part of epic 14 meets its goals. Since improvement 14.2 every
   function of up to 16 instructions that calls no other is put in its
   caller; what is left is a function that calls itself, or a longer
   one. Since improvement 14.3 a value moves through a call without
   waiting for a write in parts, and a function of whole numbers is
   light. A call of any other function still costs about 30 ns in
   interpreter mode against PHP's 17 ns: each frame is a list of its
   own, taken from those kept and given back, with a record of where to
   go back copied into a list (`start_slot_call`, `leave_function`), and
   each step of the call costs about what a step of PHP does. More kinds
   of light steps (`%`, `*`, loops, floats) would take more functions
   there; a frame that lives on one stack of slots, read from where the
   frame starts, would remove most of the rest, but changes how every
   step reads a variable (epic 33).
2. **Error handlers in compiler mode.** `handler-swaps` is at 31.0%
   compiled (44.8% interpreted). Since improvement 16.2 the usual calls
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
3. **Names worked out while running**: since improvement 15.2,
   `variables-by-name` (45% and 23%), `defined-constants` (45% and 24%),
   `calls-by-name` (49% and 22%) and `place-constants` (48% and 18%)
   meet their goals, and `function-checks` its interpreted one (48%),
   at 25.0% compiled. Each step or place that works out a name keeps
   what its last names found; a function found by name runs in a light
   frame, and so does one that reads its own values; a name joined only
   for a call is found by the number on its right, with no string made,
   in both modes.
4. **Floats, strings and comparisons of values of several types**:
   since improvements 13.2 to 13.4 `float-numbers` (39% and 24%),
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
5. **`eval`** meets its goals (70% and 30% of PHP's time) at 31% and 28%:
   the compiled time is the one near its goal. Texts that differ in more
   than whole numbers still take a program each.
6. **Interpreter mode's memory floor.** An empty script holds 1,492 KiB,
   8.8% of PHP's (2,580 KiB before improvement 15.2), most of it nphp's
   own code, counted once its pages are read.
7. **`__FILE__`, `__DIR__`, `__LINE__`** (48% and 18%): the part is
   short (23 ms in PHP), so nphp's start is a large share of it.
8. **The web page**: `script-web.php` has no numbers yet. A benchmark of
   requests per second and memory behind nginx and Apache, against
   PHP-FPM, would fill the gap.
