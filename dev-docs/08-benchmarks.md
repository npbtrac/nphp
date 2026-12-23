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
Dec 23, 2026, after epic 18 (stories 2 to 6, #128), on an Intel i5-10400 with
other programs running (a browser, an editor), against PHP 8.5.14 run as
`php -n` (no OPcache, no JIT). The output of a part goes to `/dev/null`,
that of a whole script to the test, through a pipe: PHP writes each
`echo` on its own, so `script-overall.php`, which prints a lot, takes it
4.1 s into `/dev/null` and 5.8 s into the pipe.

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
| `script-epic-12.php`, only numbers and loops | 1,075 ms, 16,832 KiB | 299 ms (27.8%), 2,219 KiB (13.2%) | 105 ms (9.8%), 169 KiB (1.0%) |
| `script-epic-12.php` | 2,554 ms, 16,899 KiB | 385 ms (15.1%), 2,339 KiB (13.8%) | 125 ms (4.9%), 232 KiB (1.4%) |
| `script-epic-12-include.php` (100 files, each included once) | 12.0 ms, 17,117 KiB | 3.98 ms (33.1%), 3,007 KiB (17.6%) | 2.13 ms (17.7%), 1,688 KiB (9.9%) |
| `script-epic-13.php` | 5,757 ms, 17,072 KiB | 1,174 ms (20.4%), 2,715 KiB (15.9%) | 674 ms (11.7%), 348 KiB (2.0%) |
| `script-epic-14.php` | 3,324 ms, 16,952 KiB | 688 ms (20.7%), 2,605 KiB (15.4%) | 267 ms (8.0%), 263 KiB (1.5%) |
| `script-epic-15.php` | 7,114 ms, 17,040 KiB | 1,572 ms (22.1%), 2,872 KiB (16.9%) | 1,219 ms (17.1%), 1,339 KiB (7.9%) |
| `script-epic-16.php` | 9,848 ms, 16,945 KiB | 1,997 ms (20.3%), 2,628 KiB (15.5%) | 931 ms (9.5%), 504 KiB (3.0%) |
| `script-epic-17.php` | 4,348 ms, 17,052 KiB | 1,353 ms (31.1%), 2,804 KiB (16.4%) | 588 ms (13.5%), 625 KiB (3.7%) |
| `script-epic-18.php` | 2,843 ms, 16,935 KiB | 3,373 ms (**118.6%**), 2,769 KiB (16.4%) | 1,734 ms (**61.0%**), 523 KiB (3.1%) |
| `script-overall.php` | 6,156 ms, 17,092 KiB | 2,991 ms (48.6%), 2,709 KiB (15.9%) | 1,292 ms (21.0%), 548 KiB (3.2%) |

Every script meets its limits but `script-epic-18.php`: arrays give
PHP's output and hold little memory, but take as long as PHP's in
interpreter mode, or longer, and over half as long compiled. Its limits are the others',
so the comparison test fails on it until improvement 18.1 (#231) makes
arrays faster. The nearest of the others is `include` compiled, at 9.9%
of PHP's memory against 10%; in CI's image PHP holds more (about 24,700
KiB), so there every limit has more room. Measured by
`php_comparison_test` (3 rounds) after story 6 of epic 18; story 4 made
the turns of `script-epic-18.php` those of a `foreach`. Before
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
cross. Of 60 parts, 29 meet every goal, 9 meet them at the edge and 22
miss one: all 18 of epic 18 (arrays) and 4 of epic 17, interpreted:
`number-forms`, `assign-forms`, `value-casts` and `loop-jumps` take 51 to
55% of PHP's time (50%). `eval-code` compiled is the nearest to its goal,
29.9% (30%): code from `eval` may now make variables of the scope that
runs it that only a name finds, which each `eval` looks for. All were
measured on Dec 23, 2026, after story 6 of epic 18, with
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
| `rand()` and `=` (`random-numbers.php`) | 164 ms, 16,814 KiB | 22.4 ms (13.7%), 1,858 KiB (11.1%) | 9.6 ms (5.8%), 116 KiB (0.7%) | met |
| `+` in every case (`plus-sums.php`) | 559 ms, 16,844 KiB | 95.6 ms (17.1%), 1,904 KiB (11.3%) | 32.3 ms (5.8%), 140 KiB (0.8%) | met |
| `++` (`plus-steps.php`) | 52.5 ms, 16,736 KiB | 16.6 ms (31.7%), 1,902 KiB (11.4%) | 4.2 ms (8.1%), 116 KiB (0.7%) | met |
| `for` and `<` (`for-loops.php`) | 494 ms, 16,824 KiB | 197 ms (40.0%), 1,974 KiB (11.7%) | 74.8 ms (15.1%), 128 KiB (0.8%) | met |
| `echo`, and text outside the tags (`echo-text.php`) | 931 ms, 16,786 KiB | 89.8 ms (9.6%), 2,068 KiB (12.3%) | 33.1 ms (3.6%), 184 KiB (1.1%) | met |

### Epic 13: floats, strings, comparisons, `if`, `while` (`comparison/parts-epic-13/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `-`, `*`, `/`, `%`, `--` on whole numbers (`whole-operators.php`) | 147 ms, 16,880 KiB | 51.3 ms (34.9%), 1,924 KiB (11.4%) | 32.3 ms (22.0%), 132 KiB (0.8%) | met |
| floats (`float-numbers.php`) | 225 ms, 16,898 KiB | 81.7 ms (36.4%), 2,034 KiB (12.0%) | 51.0 ms (22.7%), 132 KiB (0.8%) | compiled time at the edge |
| strings and `.` (`string-joins.php`) | 995 ms, 16,884 KiB | 327 ms (32.9%), 2,126 KiB (12.6%) | 213 ms (21.4%), 196 KiB (1.2%) | met |
| strings that are numbers (`numeric-strings.php`) | 216 ms, 16,868 KiB | 91.9 ms (42.7%), 1,960 KiB (11.6%) | 44.4 ms (20.6%), 128 KiB (0.8%) | met |
| comparisons, `!`, `&&`, `\|\|` (`value-comparisons.php`) | 390 ms, 16,958 KiB | 191 ms (48.9%), 2,072 KiB (12.2%) | 75.4 ms (19.4%), 200 KiB (1.2%) | interpreted time at the edge |
| `if`, `elseif`, `else` (`if-branches.php`) | 150 ms, 16,944 KiB | 53.5 ms (35.6%), 2,062 KiB (12.2%) | 26.3 ms (17.5%), 200 KiB (1.2%) | met |
| `while` (`while-loops.php`) | 170 ms, 16,950 KiB | 65.5 ms (38.6%), 1,938 KiB (11.4%) | 31.7 ms (18.7%), 124 KiB (0.7%) | met |
| `echo` with four values (`echo-values.php`) | 2,197 ms, 16,914 KiB | 210 ms (9.5%), 2,082 KiB (12.3%) | 117 ms (5.3%), 192 KiB (1.1%) | met |

### Epic 14: functions (`comparison/parts-epic-14/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| calls with up to three values, a call in a call (`whole-calls.php`) | 180 ms, 16,914 KiB | 43.7 ms (24.2%), 2,146 KiB (12.7%) | 9.8 ms (5.4%), 144 KiB (0.9%) | met |
| `return` of every type (`typed-returns.php`) | 306 ms, 16,942 KiB | 132 ms (42.9%), 2,200 KiB (13.0%) | 57.1 ms (18.6%), 144 KiB (0.8%) | met |
| names in another case, extra values (`call-names.php`) | 257 ms, 16,844 KiB | 49.0 ms (19.0%), 2,196 KiB (13.0%) | 16.2 ms (6.3%), 142 KiB (0.8%) | met |
| parameters are copies (`copied-parameters.php`) | 72.9 ms, 16,884 KiB | 23.6 ms (32.3%), 2,174 KiB (12.9%) | 4.4 ms (6.0%), 136 KiB (0.8%) | met |
| functions that call themselves and each other (`recursive-calls.php`) | 350 ms, 16,900 KiB | 169 ms (48.3%), 2,172 KiB (12.9%) | 83.1 ms (23.7%), 140 KiB (0.8%) | interpreted time at the edge, compiled time at the edge |
| `return` inside `if`, `while`, `for` (`inner-returns.php`) | 187 ms, 16,902 KiB | 73.2 ms (39.2%), 2,176 KiB (12.9%) | 29.2 ms (15.6%), 136 KiB (0.8%) | met |
| `echo` with a call (`echo-call.php`) | 1,168 ms, 16,898 KiB | 127 ms (10.8%), 2,324 KiB (13.8%) | 61.8 ms (5.3%), 200 KiB (1.2%) | met |

### Epic 15: names, constants, `eval`, places (`comparison/parts-epic-15/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `function_exists`, `is_callable` (`function-checks.php`) | 236 ms, 16,828 KiB | 109 ms (46.2%), 2,126 KiB (12.6%) | 51.3 ms (21.7%), 320 KiB (1.9%) | met |
| `define`, `defined`, `constant` (`defined-constants.php`) | 312 ms, 16,946 KiB | 143 ms (45.8%), 2,210 KiB (13.0%) | 71.1 ms (22.8%), 332 KiB (2.0%) | compiled time at the edge |
| `$$name`, `${...}` (`variables-by-name.php`) | 181 ms, 16,878 KiB | 82.0 ms (45.3%), 2,200 KiB (13.0%) | 43.5 ms (24.0%), 324 KiB (1.9%) | compiled time at the edge |
| `$name()`, `call_user_func`, `func_get_arg` (`calls-by-name.php`) | 352 ms, 16,902 KiB | 173 ms (49.3%), 2,266 KiB (13.4%) | 83.3 ms (23.7%), 332 KiB (2.0%) | interpreted time at the edge, compiled time at the edge |
| `eval` of new code, and its `return` (`eval-code.php`) | 2,126 ms, 16,898 KiB | 620 ms (29.2%), 2,428 KiB (14.4%) | 635 ms (29.9%), 1,160 KiB (6.9%) | compiled time at the edge |
| `__FILE__`, `__DIR__`, `__LINE__` (`place-constants.php`) | 22.6 ms, 16,904 KiB | 8.6 ms (38.1%), 2,198 KiB (13.0%) | 4.4 ms (19.6%), 256 KiB (1.5%) | met |
| `echo` with four values (`echo-values.php`) | 1,836 ms, 16,858 KiB | 141 ms (7.7%), 2,274 KiB (13.5%) | 70.8 ms (3.9%), 316 KiB (1.9%) | met |

### Epic 16: messages, handlers, settings, limits (`comparison/parts-epic-16/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| PHP's own warning, read with `@` and without (`own-warnings.php`) | 788 ms, 16,962 KiB | 295 ms (37.5%), 2,374 KiB (14.0%) | 101 ms (12.8%), 400 KiB (2.4%) | met |
| `trigger_error`, `user_error`, `display_errors` (`script-messages.php`) | 1,414 ms, 16,838 KiB | 494 ms (34.9%), 2,368 KiB (14.1%) | 204 ms (14.4%), 468 KiB (2.8%) | met |
| `error_reporting`, and a notice it leaves out (`error-reporting.php`) | 756 ms, 16,850 KiB | 315 ms (41.7%), 2,388 KiB (14.2%) | 124 ms (16.5%), 400 KiB (2.4%) | met |
| a handler set and given back around one call (`handler-swaps.php`) | 569 ms, 16,926 KiB | 261 ms (45.8%), 2,474 KiB (14.6%) | 105 ms (18.5%), 400 KiB (2.4%) | met |
| `ini_*`, `set_time_limit`, memory in use (`setting-calls.php`) | 1,155 ms, 16,888 KiB | 487 ms (42.2%), 2,240 KiB (13.3%) | 248 ms (21.4%), 340 KiB (2.0%) | met |
| `echo` with three values (`echo-values.php`) | 1,289 ms, 16,794 KiB | 93.4 ms (7.2%), 2,352 KiB (14.0%) | 46.8 ms (3.6%), 392 KiB (2.3%) | met |

### Epic 17: the other operators, strings, casts and statements (`comparison/parts-epic-17/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| numbers in every form, `**`, `<<`, `&` (`number-forms.php`) | 224 ms, 16,934 KiB | 115 ms (**51.4%**), 2,234 KiB (13.2%) | 50.8 ms (22.7%), 412 KiB (2.4%) | interpreted time missed, compiled time at the edge |
| `+=`, `.=`, `??=`, `++$name`, `$a = $b` (`assign-forms.php`) | 328 ms, 17,044 KiB | 174 ms (**53.3%**), 2,276 KiB (13.4%) | 72.2 ms (22.0%), 408 KiB (2.4%) | interpreted time missed |
| `? :`, `?:`, `??`, `<=>`, `xor` (`value-choices.php`) | 207 ms, 17,006 KiB | 96.3 ms (46.5%), 2,220 KiB (13.1%) | 42.9 ms (20.7%), 400 KiB (2.4%) | met |
| `"n{$value}"`, heredoc, `$text[0]` (`string-forms.php`) | 470 ms, 17,034 KiB | 228 ms (48.5%), 2,292 KiB (13.5%) | 116 ms (24.6%), 396 KiB (2.3%) | interpreted time at the edge, compiled time at the edge |
| casts, `isset`, `empty`, `unset` (`value-casts.php`) | 368 ms, 16,966 KiB | 191 ms (**51.7%**), 2,292 KiB (13.5%) | 91.0 ms (24.7%), 396 KiB (2.3%) | interpreted time missed, compiled time at the edge |
| `switch` and `match` (`switch-match.php`) | 146 ms, 17,004 KiB | 58.5 ms (40.2%), 2,268 KiB (13.3%) | 26.5 ms (18.2%), 392 KiB (2.3%) | met |
| `do ... while`, `continue 2`, `break 2`, `goto` (`loop-jumps.php`) | 246 ms, 16,994 KiB | 134 ms (**54.6%**), 2,224 KiB (13.1%) | 41.0 ms (16.7%), 396 KiB (2.3%) | interpreted time missed |
| `if`, `for`, `while`, `switch` with a colon (`colon-forms.php`) | 152 ms, 17,028 KiB | 72.7 ms (47.9%), 2,294 KiB (13.5%) | 31.7 ms (20.9%), 388 KiB (2.3%) | interpreted time at the edge |
| `print`, `<?=`, `const`, `__FUNCTION__` (`print-values.php`) | 920 ms, 17,082 KiB | 90.6 ms (9.9%), 2,404 KiB (14.1%) | 26.4 ms (2.9%), 460 KiB (2.7%) | met |

What each part took before the end of epic 17 and after it (5 and 10
rounds; interpreter mode, then compiled):

| Part | Before | After |
|---|---|---|
| `number-forms.php` | 224 ms, 89.9 ms | 111 ms, 48.8 ms |
| `assign-forms.php` | 234 ms, 71.3 ms | 168 ms, 67.4 ms |
| `value-choices.php` | 139 ms, 42.2 ms | 95.2 ms, 41.2 ms |
| `string-forms.php` | 297 ms, 164 ms | 210 ms, 113 ms |
| `value-casts.php` | 346 ms, 166 ms | 188 ms, 85.1 ms |
| `switch-match.php` | 96.6 ms, 27.9 ms | 62.8 ms, 25.5 ms |
| `loop-jumps.php` | 148 ms, 42.6 ms | 136 ms, 41.2 ms |
| `colon-forms.php` | 113 ms, 35.8 ms | 79.0 ms, 32.2 ms |
| `print-values.php` | 80.3 ms, 24.5 ms | 80.3 ms, 24.2 ms |

### Epic 18: arrays (`comparison/parts-epic-18/`)

| Part | PHP | Interpreter mode | Compiler mode | Goals |
|---|---|---|---|---|
| `[...]`, `array(...)`, `(array)`, an array in a constant (`array-literals.php`) | 423 ms, 16,984 KiB | 446 ms (**105.5%**), 2,188 KiB (12.9%) | 215 ms (**50.8%**), 192 KiB (1.1%) | interpreted time missed, compiled time missed |
| a list that grows, read and written by its number (`list-items.php`) | 302 ms, 17,024 KiB | 284 ms (**93.9%**), 1,910 KiB (11.2%) | 172 ms (**56.8%**), 188 KiB (1.1%) | interpreted time missed, compiled time missed |
| a small array of labels, written and read by its key (`table-labels.php`) | 277 ms, 17,000 KiB | 206 ms (**74.5%**), 2,194 KiB (12.9%) | 115 ms (**41.4%**), 196 KiB (1.2%) | interpreted time missed, compiled time missed |
| arrays in arrays, made on the way (`nested-arrays.php`) | 338 ms, 16,980 KiB | 483 ms (**142.9%**), 2,208 KiB (13.0%) | 224 ms (**66.4%**), 204 KiB (1.2%) | interpreted time missed, compiled time missed |
| `isset`, `empty`, `??`, `unset` of a key (`key-checks.php`) | 211 ms, 17,020 KiB | 211 ms (**100.0%**), 2,066 KiB (12.1%) | 122 ms (**57.9%**), 192 KiB (1.1%) | interpreted time missed, compiled time missed |
| elements and characters in a string (`text-offsets.php`) | 378 ms, 16,988 KiB | 250 ms (**66.2%**), 2,118 KiB (12.5%) | 138 ms (**36.5%**), 184 KiB (1.1%) | interpreted time missed, compiled time missed |
| `count`, `sizeof`, an array as a condition (`item-counts.php`) | 145 ms, 17,042 KiB | 138 ms (**94.8%**), 2,246 KiB (13.2%) | 70.2 ms (**48.3%**), 380 KiB (2.2%) | interpreted time missed, compiled time missed |
| an array given to a function that gives back a changed copy (`array-copies.php`) | 252 ms, 17,020 KiB | 238 ms (**94.4%**), 2,210 KiB (13.0%) | 130 ms (**51.6%**), 200 KiB (1.2%) | interpreted time missed, compiled time missed |
| `foreach` over the values, and the keys and values, of a list of 100 (`foreach-lists.php`) | 46.1 ms, 17,002 KiB | 49.3 ms (**107.1%**), 2,078 KiB (12.2%) | 15.7 ms (**34.0%**), 196 KiB (1.2%) | interpreted time missed, compiled time missed |
| `foreach` over the keys and values of a small array with names for keys (`foreach-tables.php`) | 237 ms, 17,030 KiB | 257 ms (**108.5%**), 2,128 KiB (12.5%) | 101 ms (**42.7%**), 188 KiB (1.1%) | interpreted time missed, compiled time missed |
| `current`, `key`, `next`, `prev`, `reset`, `end` and `pos` (`array-pointers.php`) | 298 ms, 16,976 KiB | 280 ms (**94.2%**), 2,130 KiB (12.5%) | 118 ms (**39.5%**), 196 KiB (1.2%) | interpreted time missed, compiled time missed |
| `[$a, $b] = ...` with places and keys, nested, a swap, from a function, in `foreach` (`arrays-apart.php`) | 510 ms, 16,996 KiB | 616 ms (**120.6%**), 2,274 KiB (13.4%) | 204 ms (**40.0%**), 204 KiB (1.2%) | interpreted time missed, compiled time missed |
| `[...$first, ...$second]`, of lists and with string keys (`array-spreads.php`) | 421 ms, 16,934 KiB | 649 ms (**154.3%**), 2,184 KiB (12.9%) | 405 ms (**96.2%**), 196 KiB (1.2%) | interpreted time missed, compiled time missed |
| `...$rest`, `name(...$list)`, `func_get_args`, `call_user_func_array` (`rest-arguments.php`) | 445 ms, 17,052 KiB | 659 ms (**148.2%**), 2,266 KiB (13.3%) | 325 ms (**73.1%**), 344 KiB (2.0%) | interpreted time missed, compiled time missed |
| `$GLOBALS['name']` written and read in a function (`global-keys.php`) | 176 ms, 17,008 KiB | 351 ms (**199.0%**), 2,234 KiB (13.1%) | 124 ms (**70.1%**), 452 KiB (2.7%) | interpreted time missed, compiled time missed |
| `compact` of a function's variables (`compact-names.php`) | 417 ms, 16,988 KiB | 527 ms (**126.5%**), 2,364 KiB (13.9%) | 393 ms (**94.3%**), 452 KiB (2.7%) | interpreted time missed, compiled time missed |
| `extract` in a function (`extract-values.php`) | 470 ms, 17,010 KiB | 1,004 ms (**213.8%**), 2,268 KiB (13.3%) | 724 ms (**154.2%**), 452 KiB (2.7%) | interpreted time missed, compiled time missed |
| `get_included_files` and `get_required_files` (`file-lists.php`) | 118 ms, 17,014 KiB | 177 ms (**150.7%**), 2,094 KiB (12.3%) | 86.7 ms (**73.7%**), 448 KiB (2.6%) | interpreted time missed, compiled time missed |

Between stories 5 and 6 `value-casts.php` took twice its time in
interpreter mode (390 against 185 ms) and `script-epic-17.php` a quarter
more: story 5 put `(int)` among the steps of arrays, which take no number
with a fraction, so each turn left the loop of numbers. Story 6 gave that
loop its own step for it back, with a test. Story 6 also moved what a
compiled program seldom reads (the names of all of PHP's functions,
constants and settings, and tables for numbers with a fraction) out of
the way of what it does read, as Linux maps 64 KiB around each page that is
touched: `script-epic-12-include.php` holds 1,696 KiB with it and 1,760
without.

Story 5 made a warning a handler takes about 25 nanoseconds cheaper in
interpreter mode when it is the one before once more, and `===` between
strings and `(int)` run without the general step: `script-overall.php`
took 2,902 ms with it against 3,122 ms without, run by turns.

Before story 3, a write through a name, from `eval` or after
`call_user_func` copied the whole array: 145 to 590 microseconds for each
write to a list of 100,000 numbers, where it now takes less than one. No
other part moved by more than the 5% a new build moves them by.

A list of 1,000,000 whole numbers, made by `$list[] = $number`: PHP
32,692 KiB, interpreter mode 17,728 KiB (54.2%), compiled 16,858 KiB
(51.6%).

What story 2 of epic 18 changed elsewhere, one build against the other in
turn (15 runs each): a value may now be an array, so every place that
lets go of one, reads one or gives one to a function of nphp's asks for
one more type. Compiled, the parts that send messages or call by name take
4 to 7% longer; interpreted, most parts take 1 to 5% longer and
`echo-call` 8%, while `while-loops`, `loop-jumps`, `colon-forms`,
`switch-match` and `value-casts` take 5 to 12% less. Two causes were found
and removed: each call of nphp's own functions looked at its values one
by one for an array before anything else (`error_reporting` 10% slower),
and reading a character saved registers that only an element needs
(`string-forms` 13% slower compiled, now 5%).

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

1. **Arrays** (improvement 18.1, #231): every part of epic 18 misses its
   time goals. In interpreter mode each read or write of an element is a
   step outside the loop of numbers, which copies or counts the value, and
   `nested-arrays` pays for every level of keys. In compiler mode a small
   array made in every turn is a block taken from the heap and given
   back, and a key that isn't written in the script is hashed.
2. **Calls that can't be put in their caller.** Since improvement 14.4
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
3. **Built-in functions, and error handlers.** Since improvement 16.3
   every part of epic 16 meets its goals: `handler-swaps` takes 20.8%
   compiled (31.0% before) and 44.3% interpreted. A compiled program
   calls a built-in function the script names directly, at the function's
   own entry in the runtime, and takes what it gives from two registers;
   before, each call went through the routine for calls by number, about
   8 ns even for a function that does nothing. `trigger_error` hands its
   string to the handler itself, where it was copied into a block of
   messages that wait and read back from there. What is left of a
   message's way is the handler's call: the program's routine for calls
   by number, then the values copied into the handler's frame.
4. **Names worked out while running**: epic 15's parts meet
   their goals, `calls-by-name` at the edge (49% and 23.7%);
   `variables-by-name` (48% and 24%) is the nearest. Since improvement 15.3 a condition that
   is `true`, `false` or a whole number is tested where it is, with no
   call, in compiler mode: `function-checks` takes 23.5% (25.1% before).
   Each step or place that works out a name keeps what its last names
   found; a function found by name runs in a light frame, and so does one
   that reads its own values; a name joined only for a call is found by
   the number on its right, with no string made, in both modes.
5. **Floats, strings and comparisons of values of several types**:
   `float-numbers` (39% and 24%), `string-joins` (40% and 23%),
   `numeric-strings` (42% and 21%) and `value-comparisons` (48% and 21%)
   meet their goals. Since improvement 15.3 a compiled join of three to
   eight parts, up to 256 bytes, is put together in one pass on the stack
   and copied once into its string, and a string compared with such a
   join is compared with that. How many digits and what sign a number has
   are worked out with no jump, as the processor can't guess them: a wrong
   guess takes as long as printing the number. What was tried and left:
   the digits made in a register, all eight at once (up to 20% slower for
   numbers of one and two digits), and parts compared 16 bytes at a time
   (slower: a number just written in pairs is not ready to be read whole).
   A float is boxed in the value and its checks are not folded into the
   step as whole numbers are (a run of float steps in the loop of whole
   numbers was tried: no faster, and `for-loops` 4% slower).
6. **`eval`** meets its goals (70% and 30% of PHP's time) at 29% and 29.9%:
   the compiled time is the one near its goal. Texts that differ in more
   than whole numbers still take a program each.
7. **Interpreter mode's memory floor.** An empty script holds 1,492 KiB,
   8.8% of PHP's (2,580 KiB before improvement 15.2), most of it nphp's
   own code, counted once its pages are read.
8. **`__FILE__`, `__DIR__`, `__LINE__`** (39% and 19%; 51% interpreted
   before improvement 15.3): a string copied into a variable in every
   turn is now a step of the loop of numbers, which has nothing to do when
   the variable holds that string already.
9. **The web page**: `script-web.php` has no numbers yet. A benchmark of
   requests per second and memory behind nginx and Apache, against
   PHP-FPM, would fill the gap.
