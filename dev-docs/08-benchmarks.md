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
that of a whole script to the test, through a pipe. PHP writes each `echo`
on its own, so in those tables a script that prints a lot takes PHP longer
than its work does; since Dec 29, 2026 the test buffers PHP's output
([below](#phps-output-buffered-dec-29-2026)).

## How it is measured

- **Time** is the whole process, from start to end. **Memory** is the
  most the process holds while it runs, its peak resident memory
  (`VmHWM`), read when it is about to exit. Both come from outside the
  process, the same way for PHP and nphp.
- **Whole scripts**: `php_comparison_test`, 3 rounds per script and
  mode, PHP then nphp in each round; the averages. PHP runs as `php -n -d
  output_buffering=65536`, so its time doesn't depend on how often a script
  prints ([why](#phps-output-buffered-dec-29-2026)).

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

The table is from the i5-10400. With epic 20's story 6 and all that is
merged into it, every script met its four limits in CI, against PHP
8.5.13 with its output not buffered (and since Dec 30, 2026
[with it buffered](#phps-output-buffered-dec-29-2026)); its table is in the section of
[epic 20, story 6](#epic-20-story-6-functions-on-numbers-comparisonparts-epic-20).

The table's row of `script-epic-18.php` is as story 2 of epic 18 left
it, on the i5-10400: over both its time limits. Improvements 18.1
(#231) and 18.2 (#240) were measured on another machine (the Xeon, see
their rounds below): after 18.2's tenth round the script takes 543 ms
interpreted (47.5% of PHP's 1,143 ms there) and 266 ms compiled
(23.2%), after its eleventh 533 ms (46.6%) and 252 ms (22.0%), and
after its twelfth 509 ms (44.5%) and 233 ms (20.3%), below both
limits; with story 3's lines and what was done for them it takes 572
ms (43.7% of PHP's 1,311 ms) and 273 ms (20.8%), and with story 4's
653 ms (44.9% of PHP's 1,452 ms) and 323 ms (22.3%), with story
5's 730 ms (44.5% of PHP's 1,640 ms) and 354 ms (21.6%), and with story
6's 727 ms (44.4% of PHP's 1,636 ms) and 350 ms (21.4%); this table's
row, and those of the parts of stories 4, 5 and 6, wait for
a run on the i5-10400.
Improvement 18.3 (#242, see its section below)
was measured there before stories 3 and 4 were merged: the script took
1,008 ms interpreted (42.7% of PHP's 2,357 ms in that run of ten
rounds) and 438 ms compiled (18.6%). With its second round and story 5 merged it takes
1,228 ms (41.6% of PHP's 2,952 ms in a slower run) and 574 ms (19.4%).
The nearest of the others is `include` compiled, at 9.8%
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

### PHP's output buffered (Dec 29, 2026)

Until Dec 29, 2026 `php_comparison_test` ran `php -n` with its output going
to a pipe. PHP's command line writes each `echo` with a system call of its
own, and a pipe wakes its reader for each, so a script that prints a lot
took PHP up to 9 times as long as its work does, and nphp, which buffers
its output, looked that much better. The test now runs PHP as `php -n -d
output_buffering=65536`, still through a pipe and with the same checks of
what it prints, and fails if a run of PHP's wrote more often than its
buffer was full (`syscw` of `/proc/<pid>/io`, read when it is about to
exit).

The two ways to do it, against the way `compare_parts.py` measures (no
buffer, into `/dev/null`): PHP 8.5.13's middle time of 3 runs, on a Xeon at
2.10 GHz.

| Script | `/dev/null`, as `compare_parts.py` | A pipe, as until now | A file | Buffered, `/dev/null` | Buffered, a pipe | Buffered, a file |
|---|---|---|---|---|---|---|
| `script-epic-12.php` | 1,270 ms | 8,102 ms | 2,393 ms | 891 ms | 956 ms | 925 ms |
| `script-epic-13.php` | 3,763 ms | 16,077 ms | 6,691 ms | 2,578 ms | 2,695 ms | |
| `script-epic-14.php` | 1,926 ms | 12,366 ms | 3,446 ms | 1,404 ms | 1,445 ms | |
| `script-epic-15.php` | 4,495 ms | 18,544 ms | 7,423 ms | 3,345 ms | 3,460 ms | |
| `script-epic-16.php` | 4,975 ms | 25,982 ms | 10,646 ms | 2,841 ms | 2,949 ms | |
| `script-epic-17.php` | 2,879 ms | 16,565 ms | 4,387 ms | 2,263 ms | 2,335 ms | |
| `script-overall.php` | 5,389 ms | 25,873 ms | 7,304 ms | 4,456 ms | 4,492 ms | 4,485 ms |

(The pipe's times of epics 13 to 17 are the test's averages of 3 rounds.)

- **A temporary file** still costs a system call and the file system's work
  for each `echo`: 1.4 to 2.1 times the time into `/dev/null`.
- **A buffer** is the closest to `compare_parts.py`, and the only one where
  the time no longer depends on how often PHP writes: where the output goes
  changes it by 1 to 7%.
- It is not the same as `compare_parts.py`: PHP takes 17 to 43% less time
  than there, because `/dev/null` still costs a system call for each
  `echo`. So the whole scripts are now judged more strictly than parts that
  print.

With PHP 8.5.13 of the comparison image, 3 rounds, averages, on the same
Xeon; the second column is PHP's time through the pipe with no buffer, and
the shares of it nphp's two modes took:

| Script | PHP before (interpreter, compiler) | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|---|
| `script-epic-12.php`, only numbers and loops | 786 ms (34.0%, 14.1%) | 785 ms, 24,633 KiB | 267 ms (34.0%), 2,715 KiB (11.0%) | 110 ms (14.0%), 193 KiB (0.8%) |
| `script-epic-12.php` | 8,803 ms (4.2%, 1.6%) | 980 ms, 24,661 KiB | 366 ms (37.3%), 2,849 KiB (11.6%) | 145 ms (14.8%), 259 KiB (1.0%) |
| `script-epic-12-include.php` | 16.4 ms (34.4%, 20.5%) | 14.8 ms, 24,799 KiB | 5.7 ms (38.3%), 4,301 KiB (17.3%) | 3.1 ms (20.6%), 1,796 KiB (7.2%) |
| `script-epic-13.php` | 16,077 ms (5.6%, 3.0%) | 2,695 ms, 24,807 KiB | 897 ms (33.3%), 3,555 KiB (14.3%) | 494 ms (18.3%), 375 KiB (1.5%) |
| `script-epic-14.php` | 12,366 ms (3.7%, 1.5%) | 1,445 ms, 24,739 KiB | 460 ms (31.8%), 3,695 KiB (14.9%) | 181 ms (12.5%), 307 KiB (1.2%) |
| `script-epic-15.php` | 18,544 ms (5.7%, 4.2%) | 3,460 ms, 24,671 KiB | 1,025 ms (29.6%), 4,121 KiB (16.7%) | 780 ms (22.6%), 1,353 KiB (5.5%) |
| `script-epic-16.php` | 25,982 ms (6.1%, 3.0%) | 2,949 ms, 24,817 KiB | 1,585 ms (**53.7%**), 3,661 KiB (14.8%) | 784 ms (**26.6%**), 563 KiB (2.3%) |
| `script-epic-17.php` | 16,565 ms (5.3%, 2.3%) | 2,335 ms, 24,897 KiB | 872 ms (37.4%), 4,027 KiB (16.2%) | 380 ms (16.3%), 581 KiB (2.3%) |
| `script-epic-18.php` | 2,321 ms (36.5%, 20.1%) | 2,335 ms, 24,740 KiB | 855 ms (36.6%), 3,953 KiB (16.0%) | 465 ms (19.9%), 552 KiB (2.2%) |
| `script-epic-19.php` | 1,580 ms (29.9%, 14.3%) | 1,577 ms, 24,765 KiB | 477 ms (30.2%), 4,037 KiB (16.3%) | 226 ms (14.4%), 551 KiB (2.2%) |
| `script-epic-20.php` | 1,400 ms (34.3%, 17.3%) | 1,379 ms, 24,948 KiB | 480 ms (34.8%), 3,476 KiB (13.9%) | 242 ms (17.5%), 479 KiB (1.9%) |
| `script-epic-21.php` | 7,159 ms (26.0%, 17.1%) | 7,201 ms, 24,727 KiB | 1,863 ms (25.9%), 3,792 KiB (15.3%) | 1,229 ms (17.1%), 661 KiB (2.7%) |
| `script-epic-34.php` | 1,522 ms (43.8%, 19.1%) | 1,528 ms, 24,647 KiB | 667 ms (43.7%), 3,332 KiB (13.5%) | 290 ms (19.0%), 396 KiB (1.6%) |
| `script-overall.php` | 26,043 ms (9.8%, 5.2%) | 4,565 ms, 24,825 KiB | 2,578 ms (**56.5%**), 4,295 KiB (17.3%) | 1,355 ms (**29.7%**), 995 KiB (4.0%) |

**Two scripts missed their time limits, in both modes**; the pipe hid it. No
limit and no script was changed; nphp was made faster
([Epic 33](#epic-33-script-overallphp-against-a-php-that-waits-less)).
What they took, on this Xeon:

| Script | Interpreter mode (at most 50%) | Compiler mode (at most 25%) |
|---|---|---|
| `script-epic-16.php` | **53.7%** | **26.6%** |
| `script-overall.php` | **56.5%** | **29.7%** |

Against PHP's time into `/dev/null` with no buffer, as `compare_parts.py`
would measure them, `script-epic-16.php` would take 31.9% and 15.8%, and
`script-overall.php` 47.8% and 25.1%.

With nphp as Epic 33 left it, every script meets its four limits. The two,
from this test (3 rounds, averages) on a Xeon at 2.60 GHz, Dec 30, 2026:

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `script-epic-16.php` | 2,988 ms, 23,469 KiB | 1,442 ms (48.3%), 3,640 KiB (15.5%) | 746 ms (25.0%), 640 KiB (2.7%) |
| `script-overall.php` | 6,382 ms, 23,632 KiB | 2,921 ms (45.8%), 4,212 KiB (17.8%) | 1,427 ms (22.4%), 1,720 KiB (7.3%) |

In CI, on a Xeon Platinum 8573C, `script-overall.php` still missed: 49.3%
interpreted and **26.4%** compiled. The
[second round](#second-round-rare-paths-apart-dec-30-2026) is for that. With
it, two runs of the test on the Xeon at 2.60 GHz:

| Script | Interpreter mode | Compiler mode |
|---|---|---|
| `script-epic-16.php` | **50.02%**, 49.3% | 24.0%, 24.3% |
| `script-overall.php` | 46.2%, 46.2% | 20.2%, 20.9% |

`script-epic-16.php` interpreted is at the edge there: over 8 rounds it
takes 48.7%, as the build before (48.9%), and three rounds can cross the
limit. On CI's Xeon Platinum it took 42.2%. The tables of whole scripts in
the other sections were measured by the test through the pipe with no
buffer, unless they say otherwise: PHP's times there, of scripts that print
a lot, are too long, and nphp's shares too small.

## Each part alone

In each table a share in **bold** misses its goal; "at the edge" is a
time within 3 points of its goal, which one run on this machine can
cross. Of 56 parts, 28 meet every goal, 7 meet them at the edge and 21
miss one: all 14 of epic 18 (arrays), 6 of epic 17, and `calls-by-name` of
epic 15, whose compiled time went from 23.5% to 25.0% (25%) with story 2
of epic 18. Of epic 17, interpreted, `number-forms`, `assign-forms`,
`colon-forms`, `value-casts` and `loop-jumps` take 50 to 54% of PHP's time
(50%); compiled, `string-forms` and `value-casts` take 26% (25%).
Improvement 17.1 made epic 17's parts faster since, and the first round
of improvement 18.1 some of epic 18's, but both were measured on another
machine: their numbers are under each epic's table, which waits for a
run on the i5-10400. All were
measured on Dec 23, 2026, after story 2 of epic 18 (`array-copies.php`
after story 3), with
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
writes both); tables few programs read (`.far_rodata` in
`crates/nphp/build.rs`) come after the code. nphp also frees the steps of an included file's own code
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

What improvement 17.1 (#127) changed, on Dec 23, 2026. It was measured
on **another machine** than every table above: a cloud machine with an
Intel Xeon (model 167, 4 cores), against PHP 8.5.13 as `php -n`, 10
rounds, nphp from fresh copies outside `target/`, main's build and the
improvement's in turn. PHP is faster there against nphp than on the
i5-10400 (`loop-jumps` takes PHP 156 ms there and 233 ms on the i5, and
interpreter mode 132 and 136 ms), so its shares are higher and are not
those of the table above: what counts is each part's time before and
after. **The table above is not measured again**; it waits for a run on
the i5-10400.

| Part | PHP | Interpreter mode, before and after | Compiler mode, before and after |
|---|---|---|---|
| `number-forms.php` | 150 ms | 93.1 ms (62.3%), 83.9 ms (56.0%) | 33.1 ms (22.2%), 23.9 ms (15.9%) |
| `assign-forms.php` | 193 ms | 120 ms (62.4%), 93.3 ms (48.2%) | 38.9 ms (20.2%), 39.0 ms (20.1%) |
| `value-choices.php` | 134 ms | 78.9 ms (59.1%), 74.7 ms (55.5%) | 27.5 ms (20.6%), 27.7 ms (20.6%) |
| `string-forms.php` | 284 ms | 158 ms (55.5%), 151 ms (53.1%) | 68.0 ms (23.9%), 68.1 ms (24.0%) |
| `value-casts.php` | 241 ms | 142 ms (59.1%), 91.5 ms (37.8%) | 51.4 ms (21.3%), 34.0 ms (14.0%) |
| `switch-match.php` | 109 ms | 58.3 ms (53.4%), 54.3 ms (49.7%) | 18.0 ms (16.5%), 18.0 ms (16.5%) |
| `loop-jumps.php` | 156 ms | 132 ms (84.9%), 97.5 ms (62.5%) | 33.5 ms (21.6%), 33.5 ms (21.5%) |
| `colon-forms.php` | 109 ms | 71.9 ms (66.1%), 59.7 ms (54.7%) | 23.4 ms (21.6%), 23.5 ms (21.6%) |
| `print-values.php` | 463 ms | 60.2 ms (13.0%), 61.7 ms (13.3%) | 14.0 ms (3.0%), 14.1 ms (3.0%) |
| `script-epic-17.php` | 1,988 ms | 971 ms (48.9%), 819 ms (41.3%) | 383 ms (19.3%), 345 ms (17.4%) |
| `script-overall.php` | 1,966 ms | 1,056 ms (53.7%), 1,053 ms (53.7%) | 442 ms (22.5%), 421 ms (21.5%) |

On that machine five parts are still above 50% of PHP's time
interpreted (`loop-jumps` 62.5%, `number-forms` 56.0%, `value-choices`
55.5%, `colon-forms` 54.7%, `string-forms` 53.1%) and two at the edge
(`switch-match` 49.7%, `assign-forms` 48.2%); every part meets the
compiled goal there. Each time of the i5-10400 multiplied by what the
part gained on the Xeon gives an **estimate** for the table above, to
check there and not to take as measured: interpreted, `number-forms` 47%
(51.6% before), `assign-forms` 42% (53.8%), `value-choices` 46% (48.7%),
`string-forms` 45% (47.0%), `value-casts` 36% (56.5%), `loop-jumps` 43%
(58.2%), `colon-forms` 46% (55.3%); compiled, `number-forms` 16% (22.6%)
and `value-casts` 17% (25.5%). Compiled `string-forms` is as it was,
25.2% on the i5-10400, and still misses; compiled `colon-forms` (22.5%)
is still at the edge.

`script-overall.php` takes what it took interpreted: its loop runs in
the interpreter's own loop of steps, which the improvement leaves as it
was (see the overview for what was tried there). Compiled it gains 5%,
and `script-epic-17.php` 16% interpreted and 10% compiled.

Memory, interpreter mode: 2,288 KiB where main holds 2,216 KiB on that
machine (9.4% of PHP's 24,300 KiB, 9.1% before), in every part; the
whole scripts hold 72 KiB more too (`script-epic-17.php` 2,556 KiB,
`script-overall.php` 2,424 KiB). The loops' code grew by 27 KiB, and the
code scripts use now reaches into one more block of 64 KiB of the
program's file. A compiled program holds what it held (416 to 420 KiB,
484 KiB for `print-values`). The improvement keeps nothing new between
calls: a script with such casts has 12 bytes more for each.

Every part of epics 12 to 16, main's build and the improvement's in
turn, 5 rounds: none takes over 2.1% longer in interpreter mode (epic
16's `echo-values`, 63.6 against 62.3 ms; epic 15's, 94.6 against 93.0
ms) and none over 1% compiled, but `plus-steps` (2.5 ms both). Faster
interpreted: `while-loops` 51.8 against 64.1 ms, `whole-calls` 30.1
against 35.3 ms, `call-names` 35.5 against 41.3 ms, `typed-returns` 79.4
against 89.9 ms, `for-loops` 179 against 197 ms, `float-numbers` 58.9
against 63.8 ms, `if-branches` 43.8 against 47.1 ms.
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
`array-copies.php`'s row is as story 3 first left it, on the i5-10400;
what was done for it since, measured on the Xeon, is under "Epic 18,
story 3 after improvement 18.2" below: 39.4% interpreted and 19.7%
compiled there.
The rows of `arrays-apart.php`, `array-spreads.php` and
`rest-arguments.php` are as story 5 first left them, on the same
machine; they are below their goals since, under "Epic 18, story 5
after improvement 18.2" below: 36.2%, 37.8% and 35.0% interpreted,
14.0%, 11.5% and 12.8% compiled.

A list of 1,000,000 whole numbers, made by `$list[] = $number`: PHP
32,692 KiB, interpreter mode 17,728 KiB (54.2%), compiled 16,858 KiB
(51.6%).

#### Improvement 18.1 (#231), first round: an array written again, a list emptied

The table above is from before this round, on the i5-10400; it has not
been measured there since. Below, the build before the round and the
build after it, on another machine (an Intel Xeon with 4 cores, a cloud
container, against PHP 8.5.13 run as `php -n`; 10 rounds, in turn), so
the shares of PHP's are not those of the table above: on this machine
PHP is faster against nphp than on the i5 (`array-literals` took 125% of
PHP's time before the round here, 106% there).

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 206 ms, 23,362 KiB | 255 ms (**125.2%**), 2,220 KiB | 133 ms (**64.4%**), 2,328 KiB | 108 ms (**52.9%**), 196 KiB | 66.4 ms (**32.2%**), 208 KiB |
| `list-items.php` | 209 ms, 23,368 KiB | 197 ms (**94.3%**), 2,084 KiB | 148 ms (**70.6%**), 2,192 KiB | 95.7 ms (**45.8%**), 192 KiB | 71.1 ms (**34.0%**), 196 KiB |
| `table-labels.php` | 161 ms, 23,434 KiB | 123 ms (**77.1%**), 2,220 KiB | 111 ms (**69.4%**), 2,326 KiB | 66.9 ms (**41.9%**), 200 KiB | 66.4 ms (**41.3%**), 200 KiB |
| `nested-arrays.php` | 180 ms, 23,412 KiB | 274 ms (**152.9%**), 2,164 KiB | 226 ms (**125.1%**), 2,332 KiB | 113 ms (**62.7%**), 204 KiB | 112 ms (**61.9%**), 206 KiB |
| `key-checks.php` | 141 ms, 23,420 KiB | 119 ms (**85.2%**), 2,160 KiB | 120 ms (**85.0%**), 2,200 KiB | 64.2 ms (**45.9%**), 196 KiB | 64.3 ms (**45.7%**), 196 KiB |
| `text-offsets.php` | 221 ms, 23,446 KiB | 138 ms (**62.7%**), 2,280 KiB | 128 ms (**57.9%**), 2,388 KiB | 73.8 ms (**33.5%**), 188 KiB | 73.4 ms (**33.2%**), 192 KiB |
| `item-counts.php` | 91.9 ms, 23,464 KiB | 88.6 ms (**97.5%**), 2,222 KiB | 87.2 ms (**95.0%**), 2,326 KiB | 43.0 ms (**47.3%**), 420 KiB | 43.2 ms (**47.0%**), 420 KiB |
| `script-epic-18.php` | 1,146 ms, 23,510 KiB | 1,277 ms (**111.2%**), 2,392 KiB | 1,047 ms (**91.3%**), 2,560 KiB | 678 ms (**59.1%**), 508 KiB | 621 ms (**54.1%**), 508 KiB |
| `script-overall.php` | 2,161 ms, 23,546 KiB | 1,461 ms, 2,550 KiB | 1,468 ms, 2,724 KiB | 657 ms, 536 KiB | 658 ms, 536 KiB |

With main merged in after the round (improvement 17.1, which made the
loop of numbers cheaper from one step to the next), the same machine
and rounds give, interpreted: `array-literals` 131 ms, `list-items`
144 ms, `table-labels` 106 ms, `nested-arrays` 226 ms, `key-checks`
118 ms, `text-offsets` 124 ms, `item-counts` 83.5 ms and
`script-epic-18.php` 1,026 ms (89.7% of PHP's 1,143 ms), with 2,256 to
2,392 KiB for the parts; compiled, every part within 1 ms of the table
and `script-epic-18.php` 623 ms (54.5%).

Every part still misses its time goals. What the round did:

- **An array written in the script is written over the one its variable
  holds** (`$pair = [$first, 'kept', $second]` in a loop), in both modes,
  when that array is the one an earlier turn made of the same one (the
  same keys at the same places, of at most 64) and nothing else uses it:
  no array is made and none is freed. The values are worked out before
  the array is taken, as PHP's order of warnings asks. `array-literals`
  ran 4,785 instructions a turn in interpreter mode and runs 2,774; a
  compiled program ran 2,260 and runs 1,510.
- **`$list = []` keeps the room of a list** nothing else uses, up to 64
  values (1,056 bytes), in both modes: the values that come next take
  no new block. `list-items` ran 3,757 instructions a turn interpreted
  and runs 2,667; compiled, 1,865 and 1,305.
- **A key written in the script is the program's own string** in an
  array written in the script too (`['first' => 1]` next to
  `$pair['first']`), so a read finds it by where it is, with no bytes
  compared. The check that was there compared two different addresses
  and never matched.

Memory, interpreter mode: every script holds 40 to 175 KiB more of
nphp's own code (`nested-arrays`: 1,552 KiB of code resident before,
1,696 after; the heap is the same). The code that is used grew by about
10 KiB; Linux maps it 64 KiB at a time, and where those pieces fall
moved with it. Two things tried against it: the new functions listed in
`used_functions.txt` (kept: `array-literals` held 130 KiB less), and a
sort taken out of the code that shares keys (kept: 7.7 KiB of code that
every script with a keyed array held). Compiled programs hold what they held,
within 12 KiB.

Also seen: with the two new functions of the runtime listed beside
their neighbours, `string-forms` took 73.8 ms compiled where it took
68.9 with them at the end of the list, its own code the same; at the
end, `array-literals` and `list-items` held 64 KiB more compiled. The
list keeps the first, for the memory.

What is left, by the profiles (instructions a turn, interpreter mode
then compiled): `nested-arrays` 4,920 and 2,400, of which the walk
along a path of keys is 3,450 (`change_path_at`, `read_path_at`: about
200 instructions that every call runs, whatever its keys) and three
arrays made and freed in each turn; `item-counts` 1,550 and 770, 18 steps of
about 37 instructions each in the loop of numbers; `key-checks` 2,440
and 1,350, where a key that is a whole number is hashed at each lookup
(`find_number_place`, 312 instructions a turn interpreted); `table-labels`
2,110 and 1,340, where a worked-out key is joined, hashed and compared
twice a turn.

#### Improvement 18.1 (#231), second round: first elements, whole-number keys, joins with a number

Measured on Dec 23, 2026 on the same machine as the first round (an
Intel Xeon with 4 cores, a cloud container, PHP 8.5.13 as `php -n`, 10
rounds, in turn). "Before" is the build with main merged in, after the
first round, measured again the same day; the shares in "before" are of
PHP's time in that run (within 2 ms of the one shown, 6 ms for the
whole script).

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 206 ms, 23,398 KiB | 133 ms (**64.4%**), 2,276 KiB | 131 ms (**63.7%**), 2,276 KiB (9.7%) | 66.5 ms (**32.3%**), 210 KiB | 59.5 ms (**28.9%**), 212 KiB (0.9%) |
| `list-items.php` | 210 ms, 23,400 KiB | 144 ms (**69.1%**), 2,170 KiB | 136 ms (**64.7%**), 2,182 KiB (9.3%) | 72.0 ms (**34.5%**), 196 KiB | 61.3 ms (**29.2%**), 202 KiB (0.9%) |
| `table-labels.php` | 163 ms, 23,436 KiB | 107 ms (**66.4%**), 2,272 KiB | 110 ms (**67.6%**), 2,278 KiB (9.7%) | 67.8 ms (**42.1%**), 200 KiB | 59.3 ms (**36.4%**), 208 KiB (0.9%) |
| `nested-arrays.php` | 179 ms, 23,408 KiB | 229 ms (**125.9%**), 2,272 KiB | 201 ms (**112.1%**), 2,272 KiB (9.7%) | 112 ms (**61.5%**), 212 KiB | 92.8 ms (**51.8%**), 208 KiB (0.9%) |
| `key-checks.php` | 140 ms, 23,442 KiB | 118 ms (**84.1%**), 2,272 KiB | 112 ms (**79.8%**), 2,276 KiB (9.7%) | 64.4 ms (**46.0%**), 196 KiB | 59.3 ms (**42.4%**), 200 KiB (0.9%) |
| `text-offsets.php` | 224 ms, 23,454 KiB | 124 ms (**56.0%**), 2,312 KiB | 120 ms (**53.4%**), 2,320 KiB (9.9%) | 73.5 ms (**33.2%**), 192 KiB | 57.8 ms (**25.8%**), 196 KiB (0.8%) |
| `item-counts.php` | 90.5 ms, 23,464 KiB | 83.6 ms (**91.9%**), 2,332 KiB | 79.3 ms (**87.6%**), 2,340 KiB (10.0%) | 42.9 ms (**47.2%**), 420 KiB | 38.6 ms (**42.7%**), 420 KiB (1.8%) |
| `script-epic-18.php` | 1,144 ms, 23,600 KiB | 1,032 ms (**89.9%**), 2,492 KiB | 974 ms (**85.1%**), 2,492 KiB (10.6%) | 623 ms (**54.2%**), 516 KiB | 532 ms (**46.5%**), 514 KiB (2.2%) |

**Every part and the whole script still miss their time goals** (50%
interpreted, 25% compiled); every memory goal is met. So
`php_comparison_test` still fails on `script-epic-18.php`, on its two
times. The whole script ran 17,200 instructions a turn interpreted and
9,880 compiled before the round, and runs 16,140 and 8,210; its goals
need about 8,800 and 4,300 on this machine.

What the round did:

- **The place a whole-number key was last found at in a table is tried
  first** (`$counts[$number] ??= 0; $counts[$number] += 1;`), in both
  modes: 64 places of 4 bytes, by the key and the array's address (256
  bytes; in "What nphp keeps"). A place is used only when the array has
  that very key there; any other lookup hashes the key as before.
- **The first element of an array with no room makes its block at
  once**, a list for the key 0 and a table for any other, in both
  modes; before, an empty list was made first, then made a table.
  `$list[] = ...` on a list with no room yet takes the short way too.
- **`'<text>' . $number` makes its string in one pass** in a compiled
  program when its variable holds no string of its own to write over
  (`nphp_join_number`; the check written in the program's code before
  the call is gone). Before, any such target took the long join.
- **`$value === '<text>' . $number` as a value** (`$total += $name ===
  'n' . $number`), with `!==`, `==` and `!=`, compares part by part in a
  compiled program, with no string made, as the same comparison in a
  condition did since improvement 13.4.
- **An element put in a string** (`"$items[name]"`) that is a string or
  a whole number is copied by the program's own code, with no call.

A compiled program is 4.1 KiB larger (its runtime: the smallest program
is 220.9 KiB, 216.7 KiB before, under the 221.2 KiB that
`compiler_mode_test` allows) and its fixed memory 256 bytes larger. No
part holds more than 12 KiB more than before, in either mode.

What is left, by the profiles of the whole script (instructions a turn,
interpreter mode then compiled; 16,140 and 8,210 in all). No single
piece is more than a tenth of either:

- `$new['a']['b'][] = ...; unset($new)`: 1,780 and 1,160. Three blocks
  are taken and given back in each turn; in a compiled program each
  take and each give counts the memory against the limit and moves the
  stack's limit (about 40 instructions of the 110 a block costs).
- `"[$items[name]] {$items['name']}: $items[3]"`: 1,030 and 570, and its
  comparison with the same parts joined: 575 and 300.
- `$labels[$key] = 'label ' . $number` and its read and comparison:
  1,360 and 870. The key is a string made in the turn, hashed and
  compared at each of the two lookups.
- The three arrays written again in each turn and the line that reads
  them: 1,870 and 1,080.
- `??=`, `+=` and `=` at the end of a path of keys: 1,650 and 770; the
  path read: 600 and 90.
- `isset`, `empty`, `??` and `unset` of a key: 1,810 and 1,030.
- In interpreter mode, about 190 steps a turn cost 24 instructions each
  in the loop of numbers before any array is touched (4,490), and each
  read or write of an element about 110 more.

Short ways for one kind of line gain a few percent each from here, so
the rest is improvement 18.2 (#240): array steps inside the loop of
numbers and paths of keys walked in place in interpreter mode, blocks
taken and given back at the cost of the free list and kinds known when
compiling in compiled programs. Until it lands, the comparison test
stays red on `script-epic-18.php`'s two times (the owner's choice).

#### Improvement 18.2 (#240), first round: compiled programs' lookups and blocks

Measured on Dec 23, 2026 on the same machine (the Xeon, PHP 8.5.13 as
`php -n`, 10 rounds, in turn). "Before" is the table above, measured the
same day; PHP's times in this run are within 3 ms of it.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 206 ms, 24,308 KiB | 131 ms (**63.7%**), 2,276 KiB | 131 ms (**63.4%**), 2,368 KiB (9.7%) | 59.5 ms (**28.9%**), 212 KiB | 55.8 ms (**27.1%**), 210 KiB (0.9%) |
| `list-items.php` | 211 ms, 24,294 KiB | 136 ms (**64.7%**), 2,182 KiB | 136 ms (**64.5%**), 2,272 KiB (9.4%) | 61.3 ms (**29.2%**), 202 KiB | 59.4 ms (**28.2%**), 192 KiB (0.8%) |
| `table-labels.php` | 163 ms, 24,378 KiB | 110 ms (**67.6%**), 2,278 KiB | 108 ms (**66.3%**), 2,366 KiB (9.7%) | 59.3 ms (**36.4%**), 208 KiB | 60.1 ms (**37.0%**), 200 KiB (0.8%) |
| `nested-arrays.php` | 182 ms, 24,240 KiB | 201 ms (**112.1%**), 2,272 KiB | 201 ms (**110.5%**), 2,360 KiB (9.7%) | 92.8 ms (**51.8%**), 208 KiB | 74.9 ms (**41.2%**), 208 KiB (0.9%) |
| `key-checks.php` | 142 ms, 24,338 KiB | 112 ms (**79.8%**), 2,276 KiB | 112 ms (**79.0%**), 2,372 KiB (9.7%) | 59.3 ms (**42.4%**), 200 KiB | 57.1 ms (**40.2%**), 196 KiB (0.8%) |
| `text-offsets.php` | 222 ms, 24,344 KiB | 120 ms (**53.4%**), 2,320 KiB | 120 ms (**53.9%**), 2,412 KiB (9.9%) | 57.8 ms (**25.8%**), 196 KiB | 53.3 ms (**24.0%**), 192 KiB (0.8%) |
| `item-counts.php` | 92.3 ms, 24,342 KiB | 79.3 ms (**87.6%**), 2,340 KiB | 79.4 ms (**86.0%**), 2,432 KiB (10.0%) | 38.6 ms (**42.7%**), 420 KiB | 34.0 ms (**36.8%**), 356 KiB (1.5%) |
| `script-epic-18.php` | 1,146 ms, 24,452 KiB | 974 ms (**85.1%**), 2,492 KiB | 960 ms (**83.7%**), 2,592 KiB (10.6%) | 532 ms (**46.5%**), 514 KiB | 479 ms (**41.8%**), 516 KiB (2.1%) |

**Every part and the whole script still miss their time goals**, but
for `text-offsets.php` compiled, which is at 24.0% against 25%: a gap of
the size of the runs' spread, so it is not called met. Every memory
goal is met. `php_comparison_test` still fails on
`script-epic-18.php`'s two times. The whole script runs 15,900
instructions a turn interpreted and 7,360 compiled (16,140 and 8,210
before); its goals need about 8,800 and 4,300 on this machine.

The round is about compiled programs; interpreter mode moves only by
what the two share (a key's place written when it is put in). The
interpreter's 90 KiB more than "before" is in both builds of today
(PHP's 900 KiB more too): the machine's, not the round's.

What the round did:

- **A compiled program counts its blocks against the memory limit
  64 KiB ahead**, as interpreter mode has since epic 16. A string or an
  array taken or given back compares one number; the limit itself, the
  stack's limit that follows it and the most held are worked out when
  the 64 KiB are used, or when more than 128 KiB were given back.
  Before, each take and each give did all three (about 40 of the 110
  instructions a block cost). The trade, in the overview: a call may be
  stopped by the memory limit up to 128 KiB before the bytes held ask
  for it; a string or an array is still stopped at the limit exactly.
  8 bytes more of fixed memory.
- **The place kept for a whole-number key is tried by the program's own
  code** before any call (`$totals[$number]` where the array is no
  list: 14 instructions when it is the place), for reads, `isset`,
  `??`, writes and paths of keys. A key put in a table writes its place
  there too, in both modes, so the lookup that follows finds it.
- **`$total = $total + $number` keeps the type it has** in a compiled
  program when both are whole numbers: the variable written is one of
  the two just looked at, so it holds no string to let go of, and its
  type is not written again (3 instructions of 9, on each such line).

A compiled program is 3.6 KiB smaller (the smallest: 215.5 KiB, 219.2
KiB before the round as this machine builds it): the count ahead takes
the limit's sums out of every place that takes or gives a block.

What is left in a compiled program, by its profile (instructions a
turn, of 7,360): its own code 3,060, of which 340 looks at a type and
420 jumps on one; comparing joined parts 530; the three arrays written
again in each turn 410; text keys made in the turn, hashed and compared
410; elements put in 390; joins with a number 570; arrays let go of
370; elements opened for writing 280; values let go of 280. So the next
rounds are: kinds known when compiling (the looks and the jumps), text
keys hashed once and joins written into the element (improvement 18.2's
third and sixth points), then interpreter mode's array steps inside the
loop of numbers, which is the larger half of what is left there.

#### Improvement 18.2 (#240), second round: interpreter mode's elements by a key in its loop, and its code together again

Measured on Dec 23, 2026 on the same machine (the Xeon, PHP 8.5.13 as
`php -n`, 10 rounds, in turn). "Before" is the first round's table.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 206 ms, 24,306 KiB | 131 ms (**63.4%**), 2,368 KiB | 118 ms (**57.3%**), 2,052 KiB (8.4%) | 55.8 ms (**27.1%**), 210 KiB | 55.6 ms (**27.1%**), 216 KiB (0.9%) |
| `list-items.php` | 210 ms, 24,288 KiB | 136 ms (**64.5%**), 2,272 KiB | 136 ms (**64.5%**), 1,890 KiB (7.8%) | 59.4 ms (**28.2%**), 192 KiB | 58.7 ms (**28.0%**), 202 KiB (0.8%) |
| `table-labels.php` | 166 ms, 24,358 KiB | 108 ms (**66.3%**), 2,366 KiB | 105 ms (**63.1%**), 2,050 KiB (8.4%) | 60.1 ms (**37.0%**), 200 KiB | 63.2 ms (**38.0%**), 208 KiB (0.9%) |
| `nested-arrays.php` | 180 ms, 24,256 KiB | 201 ms (**110.5%**), 2,360 KiB | 195 ms (**108.6%**), 2,044 KiB (8.4%) | 74.9 ms (**41.2%**), 208 KiB | 67.6 ms (**37.6%**), 214 KiB (0.9%) |
| `key-checks.php` | 140 ms, 24,346 KiB | 112 ms (**79.0%**), 2,372 KiB | 110 ms (**78.3%**), 1,928 KiB (7.9%) | 57.1 ms (**40.2%**), 196 KiB | 56.6 ms (**40.4%**), 198 KiB (0.8%) |
| `text-offsets.php` | 232 ms, 24,340 KiB | 120 ms (**53.9%**), 2,412 KiB | 114 ms (**49.2%**), 2,030 KiB (8.3%) | 53.3 ms (**24.0%**), 192 KiB | 54.0 ms (**23.3%**), 200 KiB (0.8%) |
| `item-counts.php` | 92.1 ms, 24,348 KiB | 79.4 ms (**86.0%**), 2,432 KiB | 75.9 ms (**82.5%**), 2,114 KiB (8.7%) | 34.0 ms (**36.8%**), 356 KiB | 34.5 ms (**37.4%**), 360 KiB (1.5%) |
| `script-epic-18.php` | 1,148 ms, 24,380 KiB | 960 ms (**83.7%**), 2,592 KiB | 925 ms (**80.6%**), 2,210 KiB (9.1%) | 479 ms (**41.8%**), 516 KiB | 472 ms (**41.1%**), 516 KiB (2.1%) |

**Every part and the whole script still miss their time goals**, but
for `text-offsets.php`, which is at 49.2% and 23.3% against 50% and
25%: gaps of the size of the runs' spread (PHP's own time for it moved
from 222 to 232 ms between the two tables), so neither is called met.
Every memory goal is met. `php_comparison_test` still fails on
`script-epic-18.php`'s two times. The whole script runs 14,970
instructions a turn interpreted and 7,290 compiled (15,900 and 7,360
before); its goals need about 8,800 and 4,300 on this machine.

What the round did:

- **`$pair[0]` and `$totals[7]` are read in the interpreter's loop of
  numbers** when the element is a whole number (51 instructions; the
  step left the loop for the general way before, about 180), and
  **`$items[$key] = ...` and `$items[3] = ...` are written from it**
  (265 instructions, 320 before).
- **The place kept for a whole-number key is kept for a key written in
  the script too** in interpreter mode (`$item['name']`), by its hash
  and the array's address, used only where that very key is; and the
  places are 256, not 64 (1 KiB, 768 bytes more, in both modes, in a
  compiled program's fixed memory): the 64 were written over by other
  keys three times in each of this script's turns.
- **nphp's code that scripts use stands together again**
  (`used_functions.txt` and `used_runtime_functions.txt` written again
  by `write_used_functions.py`): the functions added since story 2 of
  epic 18 were not in the lists, so each held its own 64 KiB of the
  program's file. Every part holds 310 to 440 KiB less in interpreter
  mode than before the round, and 240 to 380 KiB less than before
  improvement 18.1's second round. A compiled program holds what it
  held, within 10 KiB.

What is left in interpreter mode, by its profile (instructions a turn,
of 14,970): the loop of numbers itself 4,490 for 130 steps; the four
changes at the end of a path of keys 2,140 (534 each) and the three
reads there 900; nine joins 1,880; the three arrays written again 650
and the steps that finish them 900; six reads by a variable's key 820
and six by a written key 690; the three writes by a key 800; letting
go of the arrays made in the turn 680. A path of keys costs about 100
instructions a key where PHP's costs about 40: the walk keeps its state
in memory, not in registers, as it serves every kind of key and of
change at once. That, and a join that writes straight into the element
it is for, are the next rounds; neither brings interpreter mode to 50%
alone, and no single piece left is more than a seventh of the whole.

#### Improvement 18.2 (#240), third round: interpreter mode's paths of keys in its loop, and strings made for an element

Measured on Dec 23, 2026 on the same machine (the Xeon, PHP 8.5.13 as
`php -n`, 10 rounds, in turn). "Before" is the second round's table.
Nothing of compiler mode changed: its two columns show the spread of
the runs.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 208 ms, 24,312 KiB | 118 ms (**57.3%**), 2,052 KiB | 115 ms (**55.3%**), 2,052 KiB (8.4%) | 55.6 ms (**27.1%**), 216 KiB | 55.9 ms (**26.8%**), 212 KiB (0.9%) |
| `list-items.php` | 210 ms, 24,268 KiB | 136 ms (**64.5%**), 1,890 KiB | 133 ms (**63.6%**), 1,896 KiB (7.8%) | 58.7 ms (**28.0%**), 202 KiB | 58.5 ms (**27.9%**), 198 KiB (0.8%) |
| `table-labels.php` | 163 ms, 24,346 KiB | 105 ms (**63.1%**), 2,050 KiB | 101 ms (**62.3%**), 2,048 KiB (8.4%) | 63.2 ms (**38.0%**), 208 KiB | 61.5 ms (**37.8%**), 206 KiB (0.8%) |
| `nested-arrays.php` | 182 ms, 24,290 KiB | 195 ms (**108.6%**), 2,044 KiB | 171 ms (**93.9%**), 2,060 KiB (8.5%) | 67.6 ms (**37.6%**), 214 KiB | 65.2 ms (**35.9%**), 210 KiB (0.9%) |
| `key-checks.php` | 142 ms, 24,338 KiB | 110 ms (**78.3%**), 1,928 KiB | 103 ms (**72.7%**), 1,932 KiB (7.9%) | 56.6 ms (**40.4%**), 198 KiB | 57.5 ms (**40.4%**), 202 KiB (0.8%) |
| `text-offsets.php` | 225 ms, 24,362 KiB | 114 ms (**49.2%**), 2,030 KiB | 101 ms (44.8%), 2,040 KiB (8.4%) | 54.0 ms (**23.3%**), 200 KiB | 53.5 ms (**23.8%**), 196 KiB (0.8%) |
| `item-counts.php` | 91.8 ms, 24,324 KiB | 75.9 ms (**82.5%**), 2,114 KiB | 75.3 ms (**82.0%**), 2,112 KiB (8.7%) | 34.5 ms (**37.4%**), 360 KiB | 35.2 ms (**38.3%**), 360 KiB (1.5%) |
| `script-epic-18.php` | 1,157 ms, 24,452 KiB | 925 ms (**80.6%**), 2,210 KiB | 865 ms (**74.8%**), 2,278 KiB (9.3%) | 472 ms (**41.1%**), 516 KiB | 470 ms (**40.7%**), 514 KiB (2.1%) |

**`text-offsets.php` meets its time goal in interpreter mode** (44.8%
here and 46.0% in the ten rounds before these, against 50%); compiled
it is at 23.8% against 25%, a gap of the size of the runs' spread, so
that one is not called met. **Every other part and the whole script
still miss their time goals.** Every memory goal is met.
`php_comparison_test` still fails on `script-epic-18.php`'s two times.
The whole script runs 13,900 instructions a turn interpreted (14,970
before) and 7,300 compiled, as before; its goals need about 8,800 and
4,300 on this machine.

Memory: the whole script's peak in interpreter mode is 68 KiB higher
than before the round (2,278 KiB against 2,210), in four runs of five;
each part's is what it was, within 16 KiB. No memory was given for
time by design: at the end of a run each mapping holds what it held
(4 KiB more of nphp's code), and every function the script reaches is
in the lists of used code. The peak is reached in the first 2 ms, while
the script is read and compiled, where Linux maps the program's file
64 KiB at a time: the new code moved what one of those pieces holds.

What the round did, all of it in interpreter mode:

- **A read and a change at the end of a path of keys are steps of the
  loop of numbers** (`$groups[$g]['total'] ??= 0`,
  `$groups[$g]['total'] += $n`, `$deep['a']['b'][] = $n`): each went
  through the general way to its function, 90 instructions before
  the walk started.
- **`unset($items[$n])` with one whole-number key** takes the element
  out where the array is (the walk made for any path took the array
  out of its variable and put it back): 170 instructions less.
- **A string made for an element changes places with the short string
  the element held** (`$item['name'] = 'n' . $number`), where the
  string was copied in and the old one freed: the old one waits in the
  temporary place, and the next string made there is written over it,
  so a turn asks for no memory for it. Only for short strings (kept in
  their block, 22 bytes at most): the old one is held until the next
  string is made there, where it was freed at once.

Two things found on the way, both removed before the numbers above:
a loop that had one of the new steps was no longer seen as a loop of
numbers (the check counted the keys after it as steps it does not
know), which made `key-checks.php` and `nested-arrays.php` slower; and
with the exchange of strings inside the function that writes by a
variable's key, the value written was put together in memory first
again and read whole from there, which the processor waits for
(`table-labels.php` 12% slower with the same number of instructions):
the exchange is a function of its own.

What is left in interpreter mode, by its profile (instructions a turn,
of 13,900): the loop of numbers itself 4,610 for 130 steps; nine joins
1,540; the changes at the end of a path of keys 1,360 and the reads
there 790; the three arrays written again 640; six reads by a written
key 610 and six by a variable's key 550; new elements 410, blocks let
go of 360, keys looked for 350. No piece but the loop is more than a
ninth of the whole, and the loop's 35 instructions a step are its
cost of reading a step, looking at the kinds of its values and going
to the next: interpreter mode at 50% needs steps that do more each,
which is the rework #240 describes, not a round of this size.

#### Improvement 18.2 (#240), fourth round: compiled programs' strings made for an element, and arrays that have nothing

Measured on Dec 23, 2026 on the same machine (the Xeon, PHP 8.5.13 as
`php -n`, 10 rounds, in turn). "Before" is the third round's table.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 205 ms, 24,174 KiB | 115 ms (**55.3%**), 2,052 KiB | 115 ms (**55.9%**), 2,064 KiB (8.5%) | 55.9 ms (**26.8%**), 212 KiB | 56.1 ms (**27.3%**), 212 KiB (0.9%) |
| `list-items.php` | 211 ms, 24,164 KiB | 133 ms (**63.6%**), 1,896 KiB | 135 ms (**63.9%**), 1,900 KiB (7.9%) | 58.5 ms (**27.9%**), 198 KiB | 58.4 ms (**27.7%**), 200 KiB (0.8%) |
| `table-labels.php` | 162 ms, 24,250 KiB | 101 ms (**62.3%**), 2,048 KiB | 101 ms (**62.4%**), 2,058 KiB (8.5%) | 61.5 ms (**37.8%**), 206 KiB | 57.5 ms (**35.4%**), 208 KiB (0.9%) |
| `nested-arrays.php` | 182 ms, 24,152 KiB | 171 ms (**93.9%**), 2,060 KiB | 173 ms (**94.8%**), 2,124 KiB (8.8%) | 65.2 ms (**35.9%**), 210 KiB | 66.0 ms (**36.2%**), 224 KiB (0.9%) |
| `key-checks.php` | 140 ms, 24,254 KiB | 103 ms (**72.7%**), 1,932 KiB | 97.2 ms (**69.2%**), 1,928 KiB (7.9%) | 57.5 ms (**40.4%**), 202 KiB | 51.0 ms (**36.3%**), 200 KiB (0.8%) |
| `text-offsets.php` | 223 ms, 24,232 KiB | 101 ms (44.8%), 2,040 KiB | 99.6 ms (44.7%), 2,044 KiB (8.4%) | 53.5 ms (**23.8%**), 196 KiB | 49.7 ms (22.3%), 196 KiB (0.8%) |
| `item-counts.php` | 91.7 ms, 24,210 KiB | 75.3 ms (**82.0%**), 2,112 KiB | 76.3 ms (**83.2%**), 2,122 KiB (8.8%) | 35.2 ms (**38.3%**), 360 KiB | 35.2 ms (**38.3%**), 366 KiB (1.5%) |
| `script-epic-18.php` | 1,153 ms, 24,320 KiB | 865 ms (**74.8%**), 2,278 KiB | 853 ms (**73.9%**), 2,250 KiB (9.3%) | 470 ms (**40.7%**), 514 KiB | 455 ms (**39.4%**), 514 KiB (2.1%) |

**`text-offsets.php` meets both its time goals**: compiled it runs 7%
fewer instructions than before the round and takes 22.3% of PHP's time
against 25%, where the three tables before had 23.3 to 24.1%.
**Every other part and the whole script still miss their time goals.**
Every memory goal is met; `nested-arrays.php` shows 64 KiB more in
interpreter mode and 14 KiB more compiled than in the table before,
with nothing of what it runs changed: the pieces of the program's file
Linux maps, as in the round before. `php_comparison_test` still fails
on `script-epic-18.php`'s two times (on CI's machine, for the commit of
the third round: 72.2% interpreted, 41.1% compiled). The whole script
runs 13,880 instructions a turn interpreted and 6,980 compiled (13,900
and 7,300 before); its goals need about 8,800 and 4,300 on this
machine.

What the round did:

- **In a compiled program too, a string made for an element changes
  places with the short string the element held** (the program's own
  code does it, where it called the runtime to let go of the old one):
  the old one waits in the temporary place and the next string made
  there is written in its block. Only when the old string's block is
  one of the two smallest (64 bytes at most); a longer one is let go
  of at once, as before.
- **`'<text>' . $number` of as many digits as the string the target
  holds alone** writes its bytes there and nothing else (it asked for
  the block again, which counted its memory once more): 26
  instructions less for each, 5 times a turn.
- **A key is not looked for in an array that has nothing**, in both
  modes: `isset`, `??`, `empty` and the first element written on an
  array just made or emptied hashed the key and looked through the
  empty index (53 instructions for a whole number, 78 for a string).

Each statement of the whole script was counted against PHP's for the
first time in this round (instructions a turn, the script cut after
each statement; PHP runs 16,950). Compiled programs run more than PHP
does for five kinds of statements, which is where the next rounds go:
an element taken out by its key (259 against 115), an element written
by a new whole-number key (173 against 102), a key that is not there
read with `??` (201 against 145), an array of a constant read by a key
(119 against 102), and `$group[$key]['total'] ??= 0` (314 against 187,
though alone in a loop it runs 92). PHP's `rand()` is 304 instructions
a call, 8 times a turn, where nphp's is 15 compiled: without it, the
script's other statements run at about half of PHP's instructions
compiled, not 41%.

#### Improvement 18.2 (#240), fifth round: paths of keys walked once, arrays of one element, and where a key was last found

Measured on Dec 23, 2026 on the same machine (the Xeon, PHP 8.5.13 as
`php -n`, 10 rounds, in turn). "Before" is the fourth round's table.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 204 ms, 24,226 KiB | 115 ms (**55.9%**), 2,064 KiB | 114 ms (**55.6%**), 2,076 KiB (8.6%) | 56.1 ms (**27.3%**), 212 KiB | 56.4 ms (**27.6%**), 216 KiB (0.9%) |
| `list-items.php` | 210 ms, 24,308 KiB | 135 ms (**63.9%**), 1,900 KiB | 134 ms (**63.8%**), 2,044 KiB (8.4%) | 58.4 ms (**27.7%**), 200 KiB | 58.0 ms (**27.7%**), 200 KiB (0.8%) |
| `table-labels.php` | 161 ms, 24,342 KiB | 101 ms (**62.4%**), 2,058 KiB | 104 ms (**64.5%**), 2,080 KiB (8.5%) | 57.5 ms (**35.4%**), 208 KiB | 58.8 ms (**36.4%**), 208 KiB (0.9%) |
| `nested-arrays.php` | 182 ms, 24,286 KiB | 173 ms (**94.8%**), 2,124 KiB | 110 ms (**60.5%**), 2,080 KiB (8.6%) | 66.0 ms (**36.2%**), 224 KiB | 62.4 ms (**34.4%**), 212 KiB (0.9%) |
| `key-checks.php` | 141 ms, 24,344 KiB | 97.2 ms (**69.2%**), 1,928 KiB | 98.8 ms (**69.9%**), 2,074 KiB (8.5%) | 51.0 ms (**36.3%**), 200 KiB | 53.2 ms (**37.6%**), 204 KiB (0.8%) |
| `text-offsets.php` | 222 ms, 24,342 KiB | 99.6 ms (44.7%), 2,044 KiB | 98.1 ms (44.1%), 2,128 KiB (8.7%) | 49.7 ms (22.3%), 196 KiB | 50.4 ms (22.7%), 200 KiB (0.8%) |
| `item-counts.php` | 91.7 ms, 24,380 KiB | 76.3 ms (**83.2%**), 2,122 KiB | 48.6 ms (**53.0%**), 2,208 KiB (9.1%) | 35.2 ms (**38.3%**), 366 KiB | 20.2 ms (22.0%), 424 KiB (1.7%) |
| `script-epic-18.php` | 1,148 ms, 24,412 KiB | 853 ms (**73.9%**), 2,250 KiB | 724 ms (**63.0%**), 2,304 KiB (9.4%) | 455 ms (**39.4%**), 514 KiB | 425 ms (**37.1%**), 492 KiB (2.0%) |

**`item-counts.php` meets its compiled time goal** (22.0% against 25%)
and `text-offsets.php` still meets both. **Every other time goal is
still missed**, and `php_comparison_test` still fails on
`script-epic-18.php`'s two times. Every memory goal is met. Interpreter
mode holds 80 to 150 KiB more in four parts than in the table before:
the kept places below are 3 KiB of it, the rest is the program's file,
which is 30 KiB longer: `list-items.php` runs code in 26 of its pieces
of 64 KiB where it ran in 24. `table-labels.php` and
`key-checks.php` moved by less than the runs do. The whole script runs
12,240 instructions a turn interpreted and 6,720 compiled (13,880 and
6,980 before) against PHP's 16,970; its goals need about 9,400 and
4,500 on this machine.

What the round did:

- **A path of keys is walked once, in the loop of numbers**
  (`$group[$key]['total'] += $number`,
  `$group[$key]['last'][$item] = $turn`, `$new['a']['b'][] = $item`):
  each key is found where it was last found, the last element is
  changed where it is (two whole numbers are added in place), and the
  variable's array is taken out of its slot and put back with no
  count of its uses. It went from the variable down for each key
  before, counting and letting go of each array on the way.
  `nested-arrays.php` runs 2,500 instructions a turn where it ran
  3,440.
- **The arrays a path makes are made from the inside out**
  (`$new['a']['b'][] = $item` on a variable with nothing): each with
  its one element, where an empty array was made and the key then put
  in it.
- **The first block of an array of one element is kept when the array
  is let go of**, one for a list and eight for tables by their key's
  hash, in both modes, and the next array made with one element takes
  it: its key and index are there already. 1.3 KiB at most for a
  thread (interpreter mode) or a program; a table whose string key is
  longer than 32 bytes is not kept. Interpreted, `nested-arrays.php`
  takes 115 ms with it and 121 ms without (11 runs each); compiled
  programs don't use the kept blocks where they make arrays yet, and
  take the same time.
- **Where a key was last found is kept in 2,048 places of 2 bytes**
  (256 of 4 bytes before): `nested-arrays.php` reads 133 pairs of a
  table and a key each turn, which took each other's places. The
  place is worked out with two shifts and no multiplication (one
  multiplication more, on the way to each element, took 9 ms of 129).
  **Memory traded for time: 3 KiB more**, in interpreter mode and in
  a compiled program's fixed memory, of which the pages a script
  doesn't write to are never held.
- **In a compiled program**, `count()` of an array a constant holds
  and an array as a condition are the program's own code, a constant's
  array is given with no count of its uses (it is never let go of),
  and `(array) $number` into a variable that holds a list nothing else
  uses writes the number there: `item-counts.php` runs 20.2 ms where it
  ran 35.2.

Each statement of the whole script against PHP's, in instructions a
turn (interpreter mode, compiled, PHP): the simple reads and writes of
one element run more instructions interpreted than in PHP
(`$total += $items['last']` 147, 50, 115; `$items[3] = $number` 187,
27, 97; `$total += $items['none'] ?? $number` 354, 235, 141), and so
do the paths of two and three keys (224 to 387, against 186 to 313).
PHP runs 305 instructions for each `rand()`, 8 times a turn, where
nphp runs 40 interpreted and 14 compiled: that is all of what nphp
is ahead by. The next rounds take each kind of statement in turn, to
about half of PHP's instructions interpreted and a quarter compiled.

#### Improvement 18.2 (#240), sixth round: a build with a profile, and whole-number keys stored and taken out in one walk

Measured on Dec 23, 2026 on the same machine (the Xeon, PHP 8.5.13 as
`php -n`, 10 rounds, in turn). "Before" is the fifth round's table;
compiler mode's code did not change, and its numbers moved by less than
the runs do.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 205 ms, 24,270 KiB | 114 ms (**55.6%**), 2,076 KiB | 100 ms (49.0%), 1,916 KiB (7.9%) | 56.4 ms (**27.6%**), 216 KiB | 56.3 ms (**27.5%**), 216 KiB (0.9%) |
| `list-items.php` | 208 ms, 24,234 KiB | 134 ms (**63.8%**), 2,044 KiB | 135 ms (**64.6%**), 1,888 KiB (7.8%) | 58.0 ms (**27.7%**), 200 KiB | 58.2 ms (**27.9%**), 200 KiB (0.8%) |
| `table-labels.php` | 160 ms, 24,352 KiB | 104 ms (**64.5%**), 2,080 KiB | 94.3 ms (**59.0%**), 1,920 KiB (7.9%) | 58.8 ms (**36.4%**), 208 KiB | 58.8 ms (**36.7%**), 208 KiB (0.9%) |
| `nested-arrays.php` | 180 ms, 24,284 KiB | 110 ms (**60.5%**), 2,080 KiB | 108 ms (**60.4%**), 1,976 KiB (8.1%) | 62.4 ms (**34.4%**), 212 KiB | 63.4 ms (**35.3%**), 212 KiB (0.9%) |
| `key-checks.php` | 140 ms, 24,292 KiB | 98.8 ms (**69.9%**), 2,074 KiB | 95.0 ms (**67.8%**), 1,920 KiB (7.9%) | 53.2 ms (**37.6%**), 204 KiB | 52.5 ms (**37.5%**), 204 KiB (0.8%) |
| `text-offsets.php` | 221 ms, 24,342 KiB | 98.1 ms (44.1%), 2,128 KiB | 92.9 ms (42.0%), 1,970 KiB (8.1%) | 50.4 ms (22.7%), 200 KiB | 50.1 ms (22.6%), 206 KiB (0.8%) |
| `item-counts.php` | 91.3 ms, 24,342 KiB | 48.6 ms (**53.0%**), 2,208 KiB | 48.5 ms (**53.1%**), 1,984 KiB (8.2%) | 20.2 ms (22.0%), 424 KiB | 20.0 ms (21.9%), 436 KiB (1.8%) |
| `script-epic-18.php` | 1,146 ms, 24,408 KiB | 724 ms (**63.0%**), 2,304 KiB | 653 ms (**57.0%**), 2,144 KiB (8.8%) | 425 ms (**37.1%**), 492 KiB | 422 ms (**36.8%**), 528 KiB (2.2%) |

`array-literals.php` is at 49.0% interpreted, one point below its goal:
less than the runs move by, so **it is not counted as met**.
`text-offsets.php` meets both goals and `item-counts.php` its compiled
one, as before. **Every other time goal is still missed**, and
`php_comparison_test` still fails on `script-epic-18.php`'s two times.
Every memory goal is met; interpreter mode holds 90 to 220 KiB less than
in the table before, as the build below puts the code that runs
together.

What the round did:

- **nphp is built with a profile of itself**
  (`crates/nphp/build_profile.profdata`, 474 KiB in the repository,
  which `.cargo/config.toml` gives every build; written by
  `crates/nphp/write_build_profile.sh`, which builds nphp so that it
  counts its branches and runs all 158 scripts of `comparison/` in
  interpreter mode, 1.5 minutes in all). The loop of numbers is one
  function of 8,000 lines, and the compiler laid it out anew at each
  change to any step, keeping values in memory in the code that goes
  from one step to the next in one build and in registers in the next:
  the same instructions took 2 to 5% more or less time from one round to
  the next. With how often each branch is taken, it keeps the paths
  taken most together. One build against the other in turn, nphp alone
  (5 runs each): `script-epic-18.php` 732 to 676 ms,
  `script-overall.php` 1,455 to 1,243 ms, `script-epic-16.php` 1,365 to
  1,084 ms, `script-epic-13.php` 786 to 717 ms, `script-epic-17.php`
  860 to 844 ms. The program's file is 5.71 MB (5.74 MB before). A
  profile of `script-epic-18.php` alone made that script 13% faster
  (632 ms) and `script-epic-16.php` 10% slower, so the profile is of
  every script. A function changed after the profile was written is
  built with no profile until the script runs again
  ([CONTRIBUTING.md](../CONTRIBUTING.md#before-you-open-a-pull-request)).
  `hot_functions.txt` was written again: the build put two of its
  functions in their callers.
- **An element stored by a whole-number key is found and written in one
  walk of the table's index** (`$items[$number] = $value` on a table
  nothing else uses, with room): the key is hashed once, the place is
  written over or the element added, with no second walk to add it.
  Taking one out (`unset($items[$number])`) is one walk too. 81
  instructions where a store took 173, and 355 for a store and an
  `unset` where they took 517.
- **A whole number read from an element found where it was last found
  is added, or written to its variable, in the step itself**
  (`$total += $items['last']`, `$total += $items[$number]`,
  `$number = $items[$key]`), and a whole number written over a whole
  number is written there too; anything else (another type, a key not
  where it was, an array something else uses) goes the way it went.
  `$total += $items['last']` runs 104 instructions where it ran 150.
- **By themselves the two changes to steps gave no time** on this
  machine (the whole script 736 ms against 731 ms, 5 runs each, with no
  profile): they are in the table above through the build.

Each statement in time, with no profile (a loop of 5,000,000 turns
less an empty one, nphp interpreted against PHP, in ns a turn): reads
and writes of one element take less than PHP's (`$total +=
$items['last']` 4.0 against 7.9, `$items[$number] = $value` 3.4 against
6.4, `count($items)` 5.6 against 7.8), and a turn of the loop alone 4.0
against 23.5. What takes more than PHP's, and what the next rounds
are about: a key that is not there (`$items['none'] ?? $number` 14.1
against 7.9, `isset()` of one 8.0 against 6.1), a store followed by an
`unset` (15.6 against 11.1), and a loop over a list's elements, which
PHP runs in 3.2 to 3.9 ns an element and nphp in 2.9 to 3.4, where the
goal needs half of PHP's.

#### Improvement 18.2 (#240), seventh round: a loop over a list in one step, and a joined key with no string made

Measured on Dec 23, 2026 on the same machine (the Xeon, PHP 8.5.13 as
`php -n`, 10 rounds, in turn). "Before" is the sixth round's table;
compiler mode's code did not change.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 204 ms, 24,276 KiB | 100 ms (49.0%), 1,916 KiB | 98.7 ms (48.5%), 2,058 KiB (8.5%) | 56.3 ms (**27.5%**), 216 KiB | 56.4 ms (**27.7%**), 218 KiB (0.9%) |
| `list-items.php` | 209 ms, 24,310 KiB | 135 ms (**64.6%**), 1,888 KiB | 42.6 ms (20.4%), 1,960 KiB (8.1%) | 58.2 ms (**27.9%**), 200 KiB | 58.3 ms (**27.9%**), 202 KiB (0.8%) |
| `table-labels.php` | 160 ms, 24,372 KiB | 94.3 ms (**59.0%**), 1,920 KiB | 92.2 ms (**57.6%**), 1,926 KiB (7.9%) | 58.8 ms (**36.7%**), 208 KiB | 58.0 ms (**36.2%**), 210 KiB (0.9%) |
| `nested-arrays.php` | 180 ms, 24,294 KiB | 108 ms (**60.4%**), 1,976 KiB | 107 ms (**59.4%**), 2,022 KiB (8.3%) | 63.4 ms (**35.3%**), 212 KiB | 64.3 ms (**35.7%**), 220 KiB (0.9%) |
| `key-checks.php` | 139 ms, 24,326 KiB | 95.0 ms (**67.8%**), 1,920 KiB | 85.9 ms (**61.6%**), 1,990 KiB (8.2%) | 52.5 ms (**37.5%**), 204 KiB | 52.7 ms (**37.8%**), 204 KiB (0.8%) |
| `text-offsets.php` | 221 ms, 24,314 KiB | 92.9 ms (42.0%), 1,970 KiB | 90.3 ms (40.8%), 2,040 KiB (8.4%) | 50.1 ms (22.6%), 206 KiB | 50.3 ms (22.7%), 202 KiB (0.8%) |
| `item-counts.php` | 90.2 ms, 24,314 KiB | 48.5 ms (**53.1%**), 1,984 KiB | 42.6 ms (47.2%), 2,050 KiB (8.4%) | 20.0 ms (21.9%), 436 KiB | 20.0 ms (22.1%), 424 KiB (1.7%) |
| `script-epic-18.php` | 1,143 ms, 24,472 KiB | 653 ms (**57.0%**), 2,144 KiB | 610 ms (**53.4%**), 2,208 KiB (9.0%) | 422 ms (**36.8%**), 528 KiB | 425 ms (**37.2%**), 494 KiB (2.0%) |

**`list-items.php` meets its interpreted goal** (20.4% against 50%).
`item-counts.php` (47.2%) and `array-literals.php` (48.5%) are below
theirs by less than the runs move by, so **they are not counted as
met**; `item-counts.php` has no change of its own in this round and
moved with the build's profile. `text-offsets.php` meets both goals
and `item-counts.php` its compiled one. **Still missed**: interpreted
`table-labels.php`, `nested-arrays.php` and `key-checks.php`, every
compiled part but those two, and both times of `script-epic-18.php`,
on which `php_comparison_test` still fails. Every memory goal is met;
interpreter mode holds 6 to 140 KiB more than in the table before, with
where the build's code lies (the changes keep nothing).

What the round did, in interpreter mode:

- **A `for` loop whose turn is one element of a list added to a
  variable runs in one step** (`for (...; $key < <limit>; $key++) {
  $total += $list[$key]; }`, the limit a number or another variable):
  the step reads the elements one after the other for as long as each
  is a whole number of a list and the total stays one, then goes on
  after the loop; at an element of another type, a place that is taken
  out, the list's end or a total that leaves the whole numbers, that
  turn runs as it did (with PHP's warning for a key that is not there).
  18 instructions an element where a turn took 110; a turn of
  `list-items.php`, with both of its loops, runs 950 instructions where
  it ran 2,490.
- **A loop whose turn puts one sum at a list's end runs in one step
  too** (`$list[] = $other + $key`): as many numbers as the list has
  room for are written at once; when it has none, or something else
  holds the list, the turn runs as it did, which makes the room.
- **An element read by a key joined where it is used is looked for by
  the key's bytes** (`isset($items['none' . $number])`, `$items['k' .
  $number] ?? ...`): no string is made, when the key has 16 bytes at
  most and its parts are strings and whole numbers below 10,000, and
  when nothing else reads the joined key (the reads of each temporary
  value are counted when the script is prepared). 356 instructions for
  `$total += isset($items['none' . $number]) ? 1 : 0` where it took
  435; PHP takes 598.

Where the rest of `key-checks.php` goes, in instructions a turn (1,774
interpreted, 2,366 for PHP, with no profile): 1,096 are in the loop of
numbers itself and 680 in the functions it calls. Each read of an
element is a step of about 70 instructions before any call (the types
of its three slots, the place the key was last found at, its key and
hash), and the jump and the sum after it are two steps more of 13 and
36. PHP runs about as many for the same lines: nphp is ahead by its
turn (70 against 400 with `rand()`), not by its arrays. The next
rounds join a read with the jump that tests it, and look once for a
key that is not there.

`crates/nphp/write_hot_functions.py` now remembers the functions that
are no good as pads (`# avoid` lines at the end of `hot_functions.txt`):
with two of them the list went back and forth between two layouts and
never settled.

#### Improvement 18.2 (#240), eighth round: compiled programs' arrays in arrays, loops over a list, joined keys and compares, and shorter code

Measured on Dec 23, 2026 on the same machine (the Xeon, PHP 8.5.13 as
`php -n`, 10 rounds, in turn). "Before" is the seventh round's table.
The round is about compiled programs; what interpreter mode gains comes
from the arrays' code both modes share.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 203 ms, 24,284 KiB | 98.7 ms (48.5%), 2,058 KiB | 97.6 ms (48.0%), 2,022 KiB (8.3%) | 56.4 ms (**27.7%**), 218 KiB | 38.8 ms (19.1%), 230 KiB (0.9%) |
| `list-items.php` | 207 ms, 24,322 KiB | 42.6 ms (20.4%), 1,960 KiB | 42.9 ms (20.7%), 1,852 KiB (7.6%) | 58.3 ms (**27.9%**), 202 KiB | 22.7 ms (10.9%), 214 KiB (0.9%) |
| `table-labels.php` | 159 ms, 24,360 KiB | 92.2 ms (**57.6%**), 1,926 KiB | 86.3 ms (**54.3%**), 2,020 KiB (8.3%) | 58.0 ms (**36.2%**), 210 KiB | 47.4 ms (**29.8%**), 216 KiB (0.9%) |
| `nested-arrays.php` | 180 ms, 24,246 KiB | 107 ms (**59.4%**), 2,022 KiB | 103 ms (**57.3%**), 2,016 KiB (8.3%) | 64.3 ms (**35.7%**), 220 KiB | 45.9 ms (**25.5%**), 220 KiB (0.9%) |
| `key-checks.php` | 139 ms, 24,370 KiB | 85.9 ms (**61.6%**), 1,990 KiB | 79.4 ms (**57.2%**), 2,022 KiB (8.3%) | 52.7 ms (**37.8%**), 204 KiB | 31.9 ms (23.0%), 212 KiB (0.9%) |
| `text-offsets.php` | 222 ms, 24,334 KiB | 90.3 ms (40.8%), 2,040 KiB | 90.4 ms (40.8%), 1,998 KiB (8.2%) | 50.3 ms (22.7%), 202 KiB | 45.5 ms (20.5%), 206 KiB (0.8%) |
| `item-counts.php` | 90.0 ms, 24,358 KiB | 42.6 ms (47.2%), 2,050 KiB | 42.0 ms (46.7%), 2,018 KiB (8.3%) | 20.0 ms (22.1%), 424 KiB | 19.5 ms (21.7%), 424 KiB (1.7%) |
| `script-epic-18.php` | 1,144 ms, 24,460 KiB | 610 ms (**53.4%**), 2,208 KiB | 588 ms (**51.4%**), 2,172 KiB (8.9%) | 425 ms (**37.2%**), 494 KiB | 315 ms (**27.6%**), 558 KiB (2.3%) |

Compiled, **`array-literals.php` and `list-items.php` meet their time
goal** (19.1% and 10.9% against 25%), with `text-offsets.php` and
`item-counts.php` as before. `key-checks.php` is below its goal by 2
points (23.0%), which is what two runs of ten move by here, so **it is
not counted as met**. **Still missed**, compiled: `table-labels.php`
(29.8%), `nested-arrays.php` (25.5%) and `script-epic-18.php` (27.6%);
interpreted: `table-labels.php`, `nested-arrays.php`, `key-checks.php`
and `script-epic-18.php` (51.4%), and `array-literals.php` and
`item-counts.php` stay within the runs' spread of 50%.
`php_comparison_test` still fails on `script-epic-18.php`. Every memory
goal is met. A compiled `script-epic-18.php` holds 504 to 558 KiB from
one run of ten to the next (494 before): the round keeps nothing new,
and its program's file is 6.3 KB longer.

What the round did, in a compiled program:

- **The arrays made on the way to an element take the block kept for an
  array of one element** (`$new['a']['b'][] = $item`), and `unset` of
  such an array lets go of the arrays in it in one walk, with no call
  for each. `['name' => $value]` written in the script takes a kept
  block too, in both modes.
- **A loop whose turn puts one sum at a list's end, or adds one element
  of a list to a total, is one call** (`$list[] = $other + $key`,
  `$total += $list[$key]`), as interpreter mode has had since the
  seventh round, with the same way back to the ordinary turn. A turn of
  `list-items.php` runs 523 instructions.
- **A whole-number key is put in a table, and taken out of it, where it
  is** (`$items[$number] = ...`, `unset($items[$number])`), when the
  table is the variable's own: no value is copied out and in.
- **An element read by a key joined where it is used is looked for by
  the key's bytes** (`isset($items['none' . $number])`), as in
  interpreter mode; and **a string compared with a text joined to a
  whole number is compared with no string made** (`$name === 'n' .
  $number`): the routine writes the number's digits beside the text and
  compares once.
- **A table that has only whole-number keys says so in its header**, so
  a string looked for in it is not hashed; and **a string key worked
  out when the script runs is first looked for where a key of its
  length and its last bytes was last found** in that array (the places
  kept for whole-number keys, shared; see the overview's "What nphp
  keeps").
- **A string that something else holds too is let go of where the code
  is**, by counting one holder less, with no call.
- **The script's own values are reached with one byte of offset**: four
  registers the program did not use (r12 to r15) each point to 16 of the
  script's first 64 values, where every value was reached with four
  bytes of offset from the start of the program's memory. A function's
  values were already reached from its frame. The code the runtime
  calls back (a function for warnings, for the end, code from `eval`)
  keeps the four registers as it finds them. A call of the runtime is
  one instruction and 3 bytes shorter (`leave`).

Why the code's length matters: **on the machines CI runs on,
`script-epic-18.php` compiled took 48.0% of PHP's time at the seventh
round, against 37.2% here**, while interpreter mode took 53.7% there
and 53.4% here. A turn of that script runs about 460 lines of 64 bytes
of code (its own loop, the pieces of it set aside as seldom run but run
in every turn, and the runtime's routines), and a processor's first
cache of instructions holds 512: simulated (valgrind's cachegrind,
32 KiB, 8 ways), the compiled script missed that cache 151 times a turn
and PHP 143 times, interpreter mode 55 times, and no part alone misses
at all. With the shorter offsets a turn runs about 420 lines and
misses about 95 times; which lines share a place in the cache moves
that number by 10 from one build to the next. Counting
a miss as 36 instructions (what makes the simulation match CI's
seventh-round times), the compiled script is at about 37% of PHP there,
not at the 27.6% measured here: **the limit is still missed on CI**.
What is left is both fewer instructions (5,000 a turn against PHP's
17,700; the goal needs 4,400) and less code run in a turn.

Instructions a turn, PHP's, interpreter mode's and a compiled
program's (valgrind, the loop cut to 50,000 turns, an empty loop's
taken out), after the round:

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `array-literals.php` | 4,264 | 2,147 (50.4%) | 846 (19.8%) |
| `item-counts.php` | 2,079 | 839 (40.4%) | 328 (15.8%) |
| `key-checks.php` | 2,742 | 1,626 (59.3%) | 709 (25.9%) |
| `list-items.php` | 4,056 | 954 (23.5%) | 523 (12.9%) |
| `nested-arrays.php` | 3,582 | 2,317 (64.7%) | 890 (24.9%) |
| `table-labels.php` | 3,256 | 1,612 (49.5%) | 971 (29.8%) |
| `text-offsets.php` | 4,526 | 1,977 (43.7%) | 1,016 (22.5%) |
| `script-epic-18.php` | 17,717 | 10,617 (59.9%) | 4,995 (28.2%) |

The next rounds, compiled: a comparison or an `isset` added to a total
in the loop's own code (about 23 instructions each set aside now, six
times a turn of the whole script), the routines that open an element to
write it (`nphp_open_item`, 105 to 163 instructions a call), a
temporary value kept in a register from the step that makes it to the
step that reads it, and the set-aside code that runs in every turn
brought back into the loop. Interpreted: a read joined with the jump
that tests it, a key that is not there looked for once, and the paths
of `nested-arrays.php`.

#### Improvement 18.2 (#240), ninth round: an element read where it was just written, values kept in a register, and keys found with no call

Measured on Dec 24, 2026 on the same machine (the Xeon, PHP 8.5.13 as
`php -n`, 10 rounds, in turn). "Before" is the eighth round's table.
The round is about compiled programs again; interpreter mode gains only
from the arrays' code both modes share.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 206 ms, 24,324 KiB | 97.6 ms (48.0%), 2,022 KiB | 98.2 ms (47.6%), 2,042 KiB (8.4%) | 38.8 ms (19.1%), 230 KiB | 37.4 ms (18.1%), 224 KiB (0.9%) |
| `list-items.php` | 211 ms, 24,274 KiB | 42.9 ms (20.7%), 1,852 KiB | 44.3 ms (21.0%), 1,876 KiB (7.7%) | 22.7 ms (10.9%), 214 KiB | 22.8 ms (10.8%), 208 KiB (0.9%) |
| `table-labels.php` | 161 ms, 24,348 KiB | 86.3 ms (**54.3%**), 2,020 KiB | 85.8 ms (**53.4%**), 2,028 KiB (8.3%) | 47.4 ms (**29.8%**), 216 KiB | 38.6 ms (24.0%), 220 KiB (0.9%) |
| `nested-arrays.php` | 181 ms, 24,198 KiB | 103 ms (**57.3%**), 2,016 KiB | 103 ms (**56.8%**), 1,966 KiB (8.1%) | 45.9 ms (**25.5%**), 220 KiB | 40.4 ms (22.3%), 220 KiB (0.9%) |
| `key-checks.php` | 142 ms, 24,334 KiB | 79.4 ms (**57.2%**), 2,022 KiB | 76.9 ms (**54.2%**), 2,044 KiB (8.4%) | 31.9 ms (23.0%), 212 KiB | 24.5 ms (17.3%), 212 KiB (0.9%) |
| `text-offsets.php` | 224 ms, 24,356 KiB | 90.4 ms (40.8%), 1,998 KiB | 90.7 ms (40.5%), 2,020 KiB (8.3%) | 45.5 ms (20.5%), 206 KiB | 41.7 ms (18.6%), 208 KiB (0.9%) |
| `item-counts.php` | 92.9 ms, 24,330 KiB | 42.0 ms (46.7%), 2,018 KiB | 43.0 ms (46.3%), 2,032 KiB (8.4%) | 19.5 ms (21.7%), 424 KiB | 16.5 ms (17.8%), 426 KiB (1.8%) |
| `script-epic-18.php` | 1,148 ms, 24,444 KiB | 588 ms (**51.4%**), 2,172 KiB | 582 ms (**50.7%**), 2,196 KiB (9.0%) | 315 ms (**27.6%**), 558 KiB | 266 ms (23.2%), 534 KiB (2.2%) |

Compiled, **every part and the whole script are below 25% here**, and
`key-checks.php` meets its goal now (17.3%, 23.0% before).
`table-labels.php` (24.0%), `script-epic-18.php` (23.2%) and
`nested-arrays.php` (22.3%) are below it by 1 to 3 points, which is
what two runs of ten move by on this machine, so **they are not counted
as met** until CI's own run says so. **Still missed, interpreted**:
`table-labels.php` (53.4%), `nested-arrays.php` (56.8%),
`key-checks.php` (54.2%) and `script-epic-18.php` (50.7%, within the
runs' spread of 50%); `array-literals.php` and `item-counts.php` stay
within that spread too. `php_comparison_test` still fails on
`script-epic-18.php` in interpreter mode. Every memory goal is met. The
round keeps nothing new; a compiled program's file is 2.9 KB longer
(223.4 KB for the smallest one, whose test's limits went from 222 to
225 KB of file and from 370 to 373 KB of address space: code that
program never runs, so the memory it holds is the same).

What CI measured for the eighth round: **51.5% interpreted and 28.5%
compiled**, against 51.4% and 27.6% here. The estimate written above,
that the compiled script would take about 37% on CI's machines, was
wrong: with the shorter code of that round the two machines agree, and
the time follows the count of instructions (28.2% of PHP's then, 23.9%
now).

What the round did, in a compiled program:

- **An element read right after it was written, by the same keys, is
  taken where the write left it** (`$labels[$key] = $text;` then
  `$labels[$key]`; `$groups[$a]['last'][$b] = $turn;` then
  `$groups[$a]['last'][$b]`): the write leaves the element's address
  in a register, and the read looks for nothing. A write that went the
  general way (a string's character, a variable with no value, a key
  that warns) is followed by the read as it was, which asks the
  runtime. `table-labels.php` reads two elements this way in each
  turn, `nested-arrays.php` and `key-checks.php` one each.
- **A value stays in a register from the step that makes it to the
  step that reads it**: an element just read, a sum, a difference, a
  product or `count()` goes straight into the `+` or `-` after it, or
  into the string it is a part of. A temporary value nothing else reads
  is not written to its slot at all, outside the loops that have a copy
  with no type checks (which read the types from the slots). The
  functions' code has had the first half of this since improvement
  14.3.
- **A comparison is added to a total in the loop's own code** (`$total
  + ($value > 0)`, `$total += isset(...)`): `true` and `false` count as
  1 and 0 with no call.
- **A temporary value that only numbers are written to is not looked
  at for a string to let go of**, in the script's own code as in a
  function's since epic 14.
- **A string key worked out when the script runs is found, to read or
  to write, with no call inside the runtime's routine** when it is
  where a key like it was last found; one that isn't there is looked
  for once, then added (it was looked for twice).
- **A text joined to a number over the string it replaces calls
  nothing** when the new string is as long as the old one.

And in both modes:

- **A table of up to four whole-number keys is looked through with no
  hash**, and the one key of a table that is emptied each time
  (`$items[$number] = ...; unset($items[$number]);`) is put in and
  taken out by writing a few fields.

Instructions a turn, as above, after the round:

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `array-literals.php` | 4,264 | 2,147 (50.4%) | 829 (19.4%) |
| `item-counts.php` | 2,079 | 839 (40.4%) | 266 (12.8%) |
| `key-checks.php` | 2,742 | 1,550 (56.5%) | 529 (19.3%) |
| `list-items.php` | 4,056 | 954 (23.5%) | 521 (12.8%) |
| `nested-arrays.php` | 3,582 | 2,351 (65.6%) | 789 (22.0%) |
| `table-labels.php` | 3,256 | 1,613 (49.5%) | 726 (22.3%) |
| `text-offsets.php` | 4,526 | 1,976 (43.7%) | 933 (20.6%) |
| `script-epic-18.php` | 17,717 | 10,558 (59.6%) | 4,232 (23.9%) |

The next rounds are interpreter mode's: an element read where the step
before wrote it, as compiled programs have now (one read less in each
turn of `table-labels.php`, `key-checks.php` and `nested-arrays.php`);
`??=` then `+=` on one path walked once; the three arrays
`nested-arrays.php` makes and lets go of in each turn; and a key that
is not there looked for once.

#### Improvement 18.2 (#240), tenth round: interpreter mode reads what it just wrote, adds where `??=` looked, and does not look where a key can't be

Measured on Dec 24, 2026 on the same machine (the Xeon, PHP 8.5.13 as
`php -n`, 10 rounds, in turn). "Before" is the ninth round's table. The
round is interpreter mode's; compiled programs are as they were.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 203 ms, 24,312 KiB | 98.2 ms (47.6%), 2,042 KiB | 99.5 ms (49.1%), 2,042 KiB (8.4%) | 37.4 ms (18.1%), 224 KiB | 37.0 ms (18.3%), 224 KiB (0.9%) |
| `list-items.php` | 208 ms, 24,262 KiB | 44.3 ms (21.0%), 1,876 KiB | 43.2 ms (20.8%), 1,944 KiB (8.0%) | 22.8 ms (10.8%), 208 KiB | 22.5 ms (10.8%), 208 KiB (0.9%) |
| `table-labels.php` | 158 ms, 24,336 KiB | 85.8 ms (**53.4%**), 2,028 KiB | 73.9 ms (46.7%), 2,104 KiB (8.6%) | 38.6 ms (24.0%), 220 KiB | 38.5 ms (24.3%), 214 KiB (0.9%) |
| `nested-arrays.php` | 179 ms, 24,272 KiB | 103 ms (**56.8%**), 1,966 KiB | 83.4 ms (46.6%), 1,968 KiB (8.1%) | 40.4 ms (22.3%), 220 KiB | 40.2 ms (22.5%), 222 KiB (0.9%) |
| `key-checks.php` | 139 ms, 24,330 KiB | 76.9 ms (**54.2%**), 2,044 KiB | 62.0 ms (44.5%), 1,974 KiB (8.1%) | 24.5 ms (17.3%), 212 KiB | 24.2 ms (17.3%), 210 KiB (0.9%) |
| `text-offsets.php` | 219 ms, 24,354 KiB | 90.7 ms (40.5%), 2,020 KiB | 91.1 ms (41.5%), 2,016 KiB (8.3%) | 41.7 ms (18.6%), 208 KiB | 41.1 ms (18.8%), 208 KiB (0.9%) |
| `item-counts.php` | 90.4 ms, 24,340 KiB | 43.0 ms (46.3%), 2,032 KiB | 43.0 ms (47.6%), 1,968 KiB (8.1%) | 16.5 ms (17.8%), 426 KiB | 16.3 ms (18.0%), 424 KiB (1.7%) |
| `script-epic-18.php` | 1,143 ms, 24,382 KiB | 582 ms (**50.7%**), 2,196 KiB | 543 ms (47.5%), 2,202 KiB (9.0%) | 266 ms (23.2%), 534 KiB | 266 ms (23.2%), 492 KiB (2.0%) |

**Every part and the whole script are below their goals here, in both
modes**, for the first time. Three runs of ten on this build moved a
part by 1 to 2 points, so these are **not counted as met** yet:
interpreted `array-literals.php` (48.1%, 48.5% and 49.1% in the three
runs; this round did not touch it) and `item-counts.php` (47.6% to
48.2%), compiled `table-labels.php` (24.3%), and `script-epic-18.php`
in both modes (47.5% and 23.2%), which CI's own run decides. Met with
room: interpreted `key-checks.php` (44.5%), `nested-arrays.php`
(46.6%), `table-labels.php` (46.7%), `text-offsets.php` and
`list-items.php`; compiled, every part but `table-labels.php`. Every
memory goal is met. The round keeps nothing new.

What CI measured for the ninth round: **51.3% interpreted** (the one
check that failed) **and 23.6% compiled** (met), against 50.7% and
23.2% here.

What the round did, in interpreter mode's loop of numbers:

- **An element read right after it was written, by the same key or
  path of keys, is given what was written** (`$labels[$key] = $text;`
  then `$labels[$key]`; `$groups[$a]['last'][$b] = $turn;` then
  `$groups[$a]['last'][$b]`): the array is not looked at again. As in
  compiled programs since the ninth round. A write that goes the
  general way (a string's character, a key that warns, an array
  something else uses) is followed by the read as it was; a string or
  an array made for the write and moved into the array is read by its
  own step.
- **`??=` then `+=` on one path walk it once** (`$groups[$a]['total']
  ??= 0;` then `$groups[$a]['total'] += $number;`): when the element is
  there and holds a whole number, the read that `??=` starts with adds
  the number too, and goes on after the `+=`. Anything else (no
  element yet, `null`, a float, a string, a sum too large) runs the
  steps as they were.
- **A string is not looked for where no string is a key**: in a list,
  in a table known to have whole numbers as its keys only, and in an
  array with nothing. `isset($items['none' . $number])` there does not
  put the key together either, when it starts with a letter.
- **`isset`, `empty` and `??` by a whole number on an array with
  nothing look for nothing.**
- **`$label === 'label ' . $number` makes no string**: where the
  joined side is short and nothing else reads it, its parts' bytes are
  compared with the other side (`===` and `!==`, the other side a
  string).

Instructions a turn, as above, after the round (compiled as in the
ninth round's table):

| Part | PHP | Interpreter mode, before | Interpreter mode, after |
|---|---|---|---|
| `array-literals.php` | 4,264 | 2,147 (50.4%) | 2,076 (48.7%) |
| `item-counts.php` | 2,079 | 839 (40.4%) | 843 (40.6%) |
| `key-checks.php` | 2,742 | 1,550 (56.5%) | 1,270 (46.3%) |
| `list-items.php` | 4,056 | 954 (23.5%) | 950 (23.4%) |
| `nested-arrays.php` | 3,582 | 2,351 (65.6%) | 1,849 (51.6%) |
| `table-labels.php` | 3,256 | 1,613 (49.5%) | 1,348 (41.4%) |
| `text-offsets.php` | 4,526 | 1,976 (43.7%) | 1,990 (44.0%) |
| `script-epic-18.php` | 17,717 | 10,558 (59.6%) | 9,630 (54.4%) |

`item-counts.php` and `table-labels.php` take a larger share of PHP's
time than of its instructions: what their turns do depends on a random
number (`rand(0, 2)` chooses one of three arrays; a key is one of 50),
and nphp's loop has one place where it chooses the next step. A build
that gives each step its own (`-tail-dup-pred-size`) was tried, and
moved no part by more than the runs' spread: it is not in.

What CI measured for the tenth round: **43.3% interpreted and 23.6%
compiled, all four checks passing** for the first time. PHP took 1,446
ms there in that run (965 to 1,533 ms in the four runs before), and one
of the three compiled rounds was at 24.8%: the eleventh round is for
that room.

#### Improvement 18.2 (#240), eleventh round: a string takes the place of the one an element held, with no memory asked for

Measured on Dec 24, 2026 on the same machine (the Xeon, PHP 8.5.13 as
`php -n`, 10 rounds, in turn). "Before" is the tenth round's table.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 203 ms, 24,306 KiB | 99.5 ms (49.1%), 2,042 KiB | 92.9 ms (45.8%), 2,046 KiB (8.4%) | 37.0 ms (18.3%), 224 KiB | 31.7 ms (15.7%), 224 KiB (0.9%) |
| `list-items.php` | 208 ms, 24,308 KiB | 43.2 ms (20.8%), 1,944 KiB | 43.0 ms (20.7%), 1,948 KiB (8.0%) | 22.5 ms (10.8%), 208 KiB | 22.8 ms (11.0%), 218 KiB (0.9%) |
| `table-labels.php` | 159 ms, 24,390 KiB | 73.9 ms (46.7%), 2,104 KiB | 74.4 ms (46.7%), 2,110 KiB (8.7%) | 38.5 ms (24.3%), 214 KiB | 36.7 ms (23.0%), 218 KiB (0.9%) |
| `nested-arrays.php` | 179 ms, 24,308 KiB | 83.4 ms (46.6%), 1,968 KiB | 82.6 ms (46.1%), 1,982 KiB (8.2%) | 40.2 ms (22.5%), 222 KiB | 40.0 ms (22.3%), 230 KiB (0.9%) |
| `key-checks.php` | 139 ms, 24,374 KiB | 62.0 ms (44.5%), 1,974 KiB | 62.1 ms (44.6%), 1,984 KiB (8.1%) | 24.2 ms (17.3%), 210 KiB | 23.0 ms (16.5%), 212 KiB (0.9%) |
| `text-offsets.php` | 222 ms, 24,338 KiB | 91.1 ms (41.5%), 2,016 KiB | 91.4 ms (41.2%), 2,092 KiB (8.6%) | 41.1 ms (18.8%), 208 KiB | 40.8 ms (18.4%), 210 KiB (0.9%) |
| `item-counts.php` | 90.6 ms, 24,368 KiB | 43.0 ms (47.6%), 1,968 KiB | 43.1 ms (47.6%), 1,980 KiB (8.1%) | 16.3 ms (18.0%), 424 KiB | 16.3 ms (18.0%), 424 KiB (1.7%) |
| `script-epic-18.php` | 1,144 ms, 24,480 KiB | 543 ms (47.5%), 2,202 KiB | 533 ms (46.6%), 2,204 KiB (9.0%) | 266 ms (23.2%), 492 KiB | 252 ms (22.0%), 500 KiB (2.0%) |

**Every part and the whole script are below their goals, in both
modes.** Runs of ten move a part by 1 to 2 points, so three are **not
counted as met** yet: interpreted `item-counts.php` (47.4% to 47.8% in
five runs; this round did not change it), compiled `table-labels.php`
(22.8% to 23.3% in six runs, 24.1% to 24.4% before), and compiled
`nested-arrays.php` (22.3% to 22.7%). The others have 3 points or more:
interpreted, the whole script (46.6%), `array-literals.php` (45.8%),
`nested-arrays.php`, `table-labels.php`, `key-checks.php`,
`text-offsets.php` and `list-items.php`; compiled, the whole script
(22.0%), and every part but the two named. Every memory goal is met.
The memory of each part moved by 14 KiB at most, less than two runs of
one build differ by, but for interpreted `text-offsets.php`, which
reads 76 KiB more (2,092 KiB, 8.6% of PHP's): where nphp's own code
lies in its file changes with each build, and Linux maps 64 KiB of the
file around each page that is used (`list-items.php` read 68 KiB more
and `key-checks.php` 70 KiB less after the tenth round, the same way).

What the round did:

- **An array written again changes its string for the new one**
  (`$form = array($number, 'name' => 'n' . $number)`, both modes): the
  short string the place held from the turn before waits in the
  temporary slot the new one was made in, and the next string made
  there is written over it. It was freed, and a block taken for the
  next one, on every turn. The same as an element written by its key
  does since the third round (`swap_moved_text`, `emit_item_store`).
  A longer string (above 22 bytes interpreted, a block above 64 bytes
  compiled) is freed at once, as before.
- **A short string kept in a variable and stored in an element is
  written into the element's own block** (`$text = 'label ' .
  $number; $labels[$key] = $text;`, compiled programs,
  `nphp_replace_text`): when the variable alone holds the string, and
  the element holds a string of its own in a block of the same size
  (64 bytes at most). The variable's string stays its own, so the next
  one made for it is written where it is. Sharing the string, as
  before and as PHP does, freed the element's block and took another
  for the variable on each turn. **The price is memory in one case:**
  the element keeps its block, where sharing gave it back; a program
  that stores one string in many elements that each held a short
  string of their own holds those blocks after, as it did before the
  statement, and never more. A string written in the script, a string
  something else holds, and a longer one are shared as before.
- **A string made again with another length in the block it has is
  counted as a block is** (compiled programs, `reuse_text`): one
  comparison against the bytes counted ahead, where it looked at the
  whole limit and worked the stack's limit out again each time.
- **A string written in the script is not looked for in an array with
  no string for a key** (`$numbers['none'] ?? ...`, compiled programs),
  as interpreter mode does since the tenth round.

`nphp_replace_text` stands next to `nphp_release_cell` in a compiled
program's file (`link_section`). Few scripts reach it, so the list of
used functions put it far from the rest, and Linux maps 64 KiB of a
file around each page that is used: `table-labels.php` read 280 KiB
with it there, 218 KiB where it is now.

Instructions a turn, as above, after the round:

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 4,264 | 2,076 (48.7%) | 1,984 (46.5%) | 829 (19.4%) | 694 (16.3%) |
| `item-counts.php` | 2,079 | 843 (40.6%) | 843 (40.6%) | 266 (12.8%) | 266 (12.8%) |
| `key-checks.php` | 2,742 | 1,270 (46.3%) | 1,270 (46.3%) | 529 (19.3%) | 506 (18.4%) |
| `list-items.php` | 4,056 | 950 (23.4%) | 950 (23.4%) | 521 (12.8%) | 521 (12.8%) |
| `nested-arrays.php` | 3,582 | 1,849 (51.6%) | 1,848 (51.6%) | 789 (22.0%) | 789 (22.0%) |
| `table-labels.php` | 3,256 | 1,348 (41.4%) | 1,386 (42.6%) | 726 (22.3%) | 670 (20.6%) |
| `text-offsets.php` | 4,526 | 1,990 (44.0%) | 1,992 (44.0%) | 934 (20.6%) | 918 (20.3%) |
| `script-epic-18.php` | 17,717 | 9,630 (54.4%) | 9,504 (53.6%) | 4,233 (23.9%) | 4,064 (22.9%) |

Interpreted `table-labels.php` runs 38 instructions more a turn with
no change to its code: the profile nphp is built with was written
again, with this round's test script in it, and the build made other
choices. Its time did not move (73.9 and 74.4 ms).

Tried and left out: `if ($list) { $total++; }` as one step with no
jump, and the place a key was last found at for tables written in the
script, both in interpreter mode. Neither took time off
`item-counts.php` or `array-literals.php` (the first added 1.7 ms to
`item-counts.php`).

Next: compiled `table-labels.php` and `nested-arrays.php`, and
interpreted `item-counts.php`, are the three within the runs' spread
of their goals. Compiled `table-labels.php` spends a third of its turn
making its two strings (`nphp_join_number` and what it calls, 237
instructions of 670: a number with another count of digits than the
one before goes the long way, 0.6 times a turn); compiled
`nested-arrays.php` a fifth freeing the three arrays it makes on each
turn (`release_block`, 154 of 789). Interpreted `item-counts.php`
takes 47.6% of PHP's time for 40.6% of its instructions: its turn
chooses one of three arrays by a random number, and the choice is hard
for the processor to guess.

What CI measured for the eleventh round: 49.2% interpreted and 23.4%
compiled, every check passing. PHP took 1,103 ms there, and one of the
three interpreted rounds was at 54.6% (the others at 46.4% and 46.8%):
CI's runner moves the average by more than the Xeon's runs move a
number, so the whole script needs more room in interpreter mode than
it had. The twelfth round is for that, and for the three parts
nearest to their goals.

#### Improvement 18.2 (#240), twelfth round: nothing for the processor to guess where the input is a random number

Measured on Dec 24, 2026 on the same machine (the Xeon, PHP 8.5.13 as
`php -n`, 10 rounds, in turn). "Before" is the eleventh round's table.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 203 ms, 24,308 KiB | 92.9 ms (45.8%), 2,046 KiB | 91.0 ms (44.8%), 2,040 KiB (8.4%) | 31.7 ms (15.7%), 224 KiB | 30.3 ms (14.9%), 230 KiB (0.9%) |
| `list-items.php` | 208 ms, 24,288 KiB | 43.0 ms (20.7%), 1,948 KiB | 43.1 ms (20.7%), 1,948 KiB (8.0%) | 22.8 ms (11.0%), 218 KiB | 23.0 ms (11.1%), 212 KiB (0.9%) |
| `table-labels.php` | 159 ms, 24,346 KiB | 74.4 ms (46.7%), 2,110 KiB | 74.4 ms (46.7%), 2,100 KiB (8.6%) | 36.7 ms (23.0%), 218 KiB | 28.9 ms (18.1%), 216 KiB (0.9%) |
| `nested-arrays.php` | 179 ms, 24,322 KiB | 82.6 ms (46.1%), 1,982 KiB | 83.3 ms (46.5%), 1,980 KiB (8.1%) | 40.0 ms (22.3%), 230 KiB | 40.2 ms (22.5%), 286 KiB (1.2%) |
| `key-checks.php` | 139 ms, 24,358 KiB | 62.1 ms (44.6%), 1,984 KiB | 62.4 ms (44.8%), 1,980 KiB (8.1%) | 23.0 ms (16.5%), 212 KiB | 23.1 ms (16.6%), 212 KiB (0.9%) |
| `text-offsets.php` | 220 ms, 24,340 KiB | 91.4 ms (41.2%), 2,092 KiB | 90.6 ms (41.2%), 2,090 KiB (8.6%) | 40.8 ms (18.4%), 210 KiB | 39.8 ms (18.1%), 208 KiB (0.9%) |
| `item-counts.php` | 90.1 ms, 24,336 KiB | 43.1 ms (47.6%), 1,980 KiB | 37.6 ms (41.7%), 1,978 KiB (8.1%) | 16.3 ms (18.0%), 424 KiB | 16.3 ms (18.1%), 424 KiB (1.7%) |
| `script-epic-18.php` | 1,144 ms, 24,440 KiB | 533 ms (46.6%), 2,204 KiB | 509 ms (44.5%), 2,202 KiB (9.0%) | 252 ms (22.0%), 500 KiB | 233 ms (20.3%), 556 KiB (2.3%) |

**Every part and the whole script are below their goals, in both
modes**, each by 2.5 points or more; a number moves by 0.4 to 0.8
points from one run of ten to the next on this machine (five runs of
each). The nearest: compiled `nested-arrays.php` (22.5%, 22.3% to
22.7% in the runs), then interpreted `table-labels.php` (46.7%) and
`nested-arrays.php` (46.5%). Every memory goal is met. The compiled
programs' peaks differ by 60 KiB from one run to the next with no
change to the program (`nested-arrays.php`: 224, 288 and 224 KiB in
three runs of this build, 292, 228 and 284 KiB with the build
before): Linux maps 64 KiB of a file around a page that is used, and
which pages come with it changes.

What a processor can't guess: which way a jump goes when that depends
on a random number. A wrong guess costs it about as much as 60
instructions, and the count of instructions doesn't show it. The parts
were timed as written and with every `rand()` giving one value: only
compiled `table-labels.php` and `item-counts.php` (both modes) lost
time to their input (15 to 20%).

- **A name made from a number is now 8 bytes, now 9**
  (`'label ' . $label_number`): two sizes of blocks in a compiled
  program. The string was made in a new block each time it crossed,
  and written into the element's block only when that was the same
  size. A block of 64 bytes now holds a string of any length it has
  room for (`LARGEST_KEPT_SIZE`), and the length is counted in the
  same steps whether it changes or not (`resize_kept_text`). **The
  price is memory:** 32 bytes for each string made again shorter
  where it was, until the string is let go of. Compiled
  `table-labels.php`: 36.7 to 28.9 ms.
- **The same in interpreter mode** for a short string written over
  where it is (`change_short_bytes`): the bytes of the old string go
  back to the thread's spare bytes and those of the new one are taken
  from them in one step. Its strings of up to 22 bytes have one size,
  so less was lost there: 1% of `table-labels.php` and
  `text-offsets.php`.
- **`if ($given_list) { $label_total++; }` is one step** in a loop of
  interpreter mode (`StepIfTrue`): the count goes up by 1 or by 0,
  with no jump. For a condition that is a boolean, a whole number or
  an array, and a count that is a whole number; anything else takes
  the jump as before. Interpreted `item-counts.php`: 42.5 to 37.8 ms
  with this step alone.
- **The count of an array's uses is written with no jump** on whether
  the array is one that is counted (`find_count_place`): the empty
  array is not, and a script that takes now the empty array, now
  another (`GIVEN_LISTS[$given_number]`) had the processor guess.
  Interpreted `item-counts.php`: 43.6 to 42.5 ms; the whole script,
  513 to 506 ms.

The third was tried in the eleventh round and left out: it was timed
then with the profile of the build before, which makes changed code
slower than it is. Every build timed here has its own profile and its
own order of functions.

Instructions a turn, as above, after the round:

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 4,264 | 1,984 (46.5%) | 1,965 (46.1%) | 694 (16.3%) | 686 (16.1%) |
| `item-counts.php` | 2,079 | 843 (40.6%) | 843 (40.6%) | 266 (12.8%) | 266 (12.8%) |
| `key-checks.php` | 2,742 | 1,270 (46.3%) | 1,274 (46.5%) | 506 (18.4%) | 506 (18.4%) |
| `list-items.php` | 4,056 | 950 (23.4%) | 952 (23.5%) | 521 (12.8%) | 521 (12.8%) |
| `nested-arrays.php` | 3,582 | 1,848 (51.6%) | 1,850 (51.6%) | 789 (22.0%) | 783 (21.9%) |
| `table-labels.php` | 3,256 | 1,386 (42.6%) | 1,390 (42.7%) | 670 (20.6%) | 618 (19.0%) |
| `text-offsets.php` | 4,526 | 1,992 (44.0%) | 2,008 (44.4%) | 918 (20.3%) | 907 (20.0%) |
| `script-epic-18.php` | 17,717 | 9,504 (53.6%) | 9,541 (53.9%) | 4,064 (22.9%) | 3,999 (22.6%) |

The whole script takes 5% less time in interpreter mode with as many
instructions, and 8% less compiled with 2% fewer: the rest is guesses
that are no longer made.

Next: interpreter mode's whole script, at 44.5% here and up to 49.2%
in a run of CI. Its joins of three parts and more take 185
instructions each (`join_known_parts`, two a turn), its joins of two
110 (four a turn), and its loop 4,400 of the 9,500 a turn. Compiled
`nested-arrays.php` (22.5%) takes none of its time from its input:
its 783 instructions a turn are what is left to shorten.

#### Improvement 18.3 (#242): large arrays, measured apart

The parts above write and read arrays of at most 100 elements, which
the processor keeps in its nearest memory. `comparison/parts-epic-18-large/`
has the same kinds of statements on tables of 10,000 and of 100,000
keys, and one list of 1,000,000 numbers, with a key from `rand()` in
every turn. They are measured by hand and not in CI
(`compare_parts.py` leaves them out unless they are named):

```bash
cargo build --release
PHP_BINARY=php8.5 python3 comparison/compare_parts.py comparison/parts-epic-18-large/*.php
```

Their goals are the time goals of every part, and for memory: **the
array's own memory, not more than PHP's.** A part's own memory is its
peak less the peak of `empty-script.php`, measured the same way (PHP
16,820 KiB, interpreter mode 1,988 KiB before this improvement and
1,688 KiB after it, a compiled program 120 KiB): next to an array of
megabytes, what PHP holds before a script does anything would hide the
array.

Measured on Dec 24, 2026 on the i5-10400 (PHP 8.5.14 as `php8.5 -n`,
10 rounds in turn, the middle run; other work ran on the machine, and
a part's percentage moves by up to 3 points from one run of ten to the
next, more at 100,000 keys). "Before" is the build of `main` after
improvement 18.2. Each cell has the time with its share of PHP's, then
the array's own memory with its share of PHP's.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `text-keys-10000.php` | 366 ms, 1,452 KiB | 177 ms (48.3%), 1,764 KiB (121%) | 166 ms (45.3%), 1,462 KiB (101%) | 111 ms (30.2%), 2,128 KiB (147%) | 89.2 ms (24.3%), 1,386 KiB (95%) |
| `text-keys-100000.php` | 546 ms, 11,292 KiB | 490 ms (89.8%), 14,052 KiB (124%) | 415 ms (**76.0%**), 10,910 KiB (97%) | 315 ms (57.7%), 14,888 KiB (132%) | 290 ms (**53.1%**), 11,460 KiB (101%) |
| `number-keys-10000.php` | 181 ms, 1,238 KiB | 122 ms (67.2%), 996 KiB (80%) | 120 ms (**66.2%**), 932 KiB (75%) | 67.7 ms (37.4%), 1,192 KiB (96%) | 66.3 ms (**36.6%**), 700 KiB (57%) |
| `number-keys-100000.php` | 324 ms, 7,066 KiB | 305 ms (94.3%), 4,708 KiB (67%) | 289 ms (**89.3%**), 4,734 KiB (67%) | 195 ms (60.3%), 5,516 KiB (78%) | 192 ms (**59.2%**), 4,436 KiB (63%) |
| `key-checks-10000.php` | 424 ms, 1,462 KiB | 644 ms (151.9%), 3,390 KiB (232%) | 417 ms (**98.3%**), 1,316 KiB (90%) | 422 ms (99.4%), 3,288 KiB (225%) | 249 ms (**58.7%**), 1,148 KiB (79%) |
| `key-checks-100000.php` | 850 ms, 9,056 KiB | 1,257 ms (147.9%), 23,722 KiB (262%) | 766 ms (**90.2%**), 8,290 KiB (92%) | 1,005 ms (118.3%), 21,228 KiB (234%) | 599 ms (**70.5%**), 8,700 KiB (96%) |
| `nested-arrays-10000.php` | 596 ms, 14,446 KiB | 419 ms (70.3%), 10,922 KiB (76%) | 442 ms (**74.2%**), 10,980 KiB (76%) | 309 ms (51.9%), 10,780 KiB (75%) | 301 ms (**50.5%**), 11,156 KiB (77%) |
| `nested-arrays-100000.php` | 717 ms, 88,506 KiB | 533 ms (74.4%), 58,222 KiB (66%) | 534 ms (**74.4%**), 58,212 KiB (66%) | 514 ms (71.7%), 94,654 KiB (107%) | 445 ms (**62.0%**), 61,700 KiB (70%) |
| `list-items.php` (1,000,000 numbers) | 165 ms, 17,260 KiB | 106 ms (64.6%), 16,032 KiB (93%) | 106 ms (**64.4%**), 16,034 KiB (93%) | 46.0 ms (28.0%), 16,764 KiB (97%) | 46.2 ms (**28.1%**), 15,800 KiB (92%) |

**The memory goal is met by every part in both modes**: no array
holds more than PHP's, within what the measure can tell (the two cells
at 101% are 10 and 168 KiB over, and PHP's own figure moves by more
from run to run). Before, tables of strings held 121% to 262% of
PHP's. **The time goals are met by one part of nine**
(`text-keys-10000.php`: 45.3% and 24.3%, the second between 24.3% and
25.8% in the runs). Every other time is over its goal, in bold above.
The parts of `isset` and `unset` take 35% to 41% less time than
before and those of string keys 6% to 20% less; the others are where
they were, within what a run differs from the next (interpreted
`nested-arrays-10000.php` is 5% over its time before here, and 4%
under it in a second run of nine rounds).

One part of each kind at six sizes, the least of 7 runs, after the
improvement (PHP, then each mode with its share):

| Keys | `number-keys` | `text-keys` | `key-checks` | `nested-arrays` |
|---|---|---|---|---|
| 100 | 142 ms, 59.1 ms (41.7%), 24.7 ms (17.5%) | 246 ms, 102 ms (41.6%), 41.8 ms (17.0%) | 287 ms, 341 ms (**118.7%**), 215 ms (**74.8%**) | 194 ms, 74.4 ms (38.4%), 37.2 ms (19.2%) |
| 1,000 | 143 ms, 61.3 ms (43.0%), 25.5 ms (17.9%) | 263 ms, 111 ms (42.2%), 51.8 ms (19.7%) | 298 ms, 305 ms (**102.3%**), 180 ms (**60.2%**) | 222 ms, 130 ms (**58.6%**), 69.7 ms (**31.4%**) |
| 3,000 | 143 ms, 81.1 ms (**56.6%**), 45.0 ms (**31.4%**) | 275 ms, 125 ms (45.4%), 65.5 ms (23.8%) | 315 ms, 347 ms (**110.1%**), 211 ms (**66.8%**) | 291 ms, 175 ms (**59.9%**), 89.5 ms (**30.7%**) |
| 10,000 | 158 ms, 105 ms (**66.5%**), 58.5 ms (**37.1%**) | 309 ms, 141 ms (45.6%), 77.2 ms (25.0%) | 348 ms, 351 ms (**100.7%**), 227 ms (**65.1%**) | 513 ms, 316 ms (**61.5%**), 206 ms (**40.1%**) |
| 30,000 | 182 ms, 135 ms (**74.1%**), 90.4 ms (**49.7%**) | 384 ms, 239 ms (**62.1%**), 126 ms (**32.9%**) | 422 ms, 525 ms (**124.3%**), 352 ms (**83.3%**) | 602 ms, 452 ms (**75.0%**), 336 ms (**55.8%**) |
| 100,000 | 243 ms, 204 ms (**84.1%**), 126 ms (**51.7%**) | 460 ms, 349 ms (**75.9%**), 228 ms (**49.5%**) | 569 ms, 585 ms (**102.8%**), 420 ms (**73.8%**) | 650 ms, 470 ms (**72.4%**), 385 ms (**59.3%**) |

What the sizes say:

- **Whole-number keys meet their goals up to 1,000 keys, string keys
  up to 10,000** (the compiled one at 25.0% there). From 3,000
  whole-number keys on, the time that is added is not instructions:
  interpreter mode runs 909 instructions a turn at 100 keys and 1,015
  at 3,000 (12% more) and takes 37% longer. The table no longer fits
  the processor's nearest memory (32 KiB), and each key from `rand()`
  is a wait for the next nearest. `nested-arrays` is over from 1,000
  groups on: each group is an array of its own, 1.4 KiB anywhere in
  memory.
- **nphp waits more than PHP from 3,000 to 30,000 keys.**
  `number-keys` takes PHP 2 ms more at 3,000 keys than at 100 and 16 ms
  more at 10,000; a compiled program 20 ms and 34 ms more. PHP reads
  two pieces of memory for a key: its place in the index, then the
  element, with its key, its hash and its value together. nphp reads
  the index, the key and the value from three rows, and an index twice
  as large (4 bytes a place, two places for each element's room).
- **At 100,000 keys both wait as long**: 100 ms more than at 100
  keys, for PHP and for a compiled program alike. PHP's turn is then
  243 ms and nphp's 126 ms, of which 100 ms are the same waits. A
  table that read one piece of memory for a key where PHP reads two
  would take about 75 ms, 31% of PHP's time: the compiled goal of 25%
  can't be reached at this size on this machine, whatever the code.
- **`key-checks` misses its goals at every size, 100 keys too**, so
  its size is not what it measures: its keys are strings held in a
  variable (`isset($check_items[$check_key])`), where the small part
  `key-checks.php` has whole numbers. Interpreter mode runs 3,655
  instructions a turn at 100 keys: 539 in the read by a key that is no
  whole number (`read_slot_slowly`), 511 in its general loop of steps
  (`run_instructions`), where a loop of whole numbers is not, and 479
  in the search of a string key (`search_hashed_text`), which hashes
  the key again for each of `isset`, `empty`, `??`, `unset` and the
  write: PHP keeps a string's hash in the string. Before this
  improvement the part took 150% of PHP's time interpreted and 91%
  compiled at 100 keys.

What changed (`array_blocks.rs`, `text_heap.rs`, `script_value.rs`;
the layout is in `06-memory-design.md`):

- **An index place keeps the top bits of the key's hash** beside the
  number of the element's place (indexes of 4 bytes a place, tables of
  more than 128 places): a search compares them before it reads
  anything of the table, so it reads the key of the element it looks
  for and almost never another.
- **A table knows when all its keys are strings** (`TEXT_KEYS_MARK`,
  as it knew for whole numbers): a search does not read the row of
  hashes to learn what a key is, and a whole number is not looked for
  at all (`isset($labels[$number])` in a table of names).
- **The places where keys were last found are for small tables.** The
  2,048 places of all tables are read and written by a table of up to
  16,384 places for a whole number or a string written in the script,
  and of up to 1,024 places for a string worked out when the script
  runs; a larger table found another key's place there more often than
  its own, and looking at it was a wait for nothing. Larger tables
  have 32 places of their own, 256 bytes however many keys there are,
  each with a number that says whose it is: the statement after
  `$labels[$key] = $text` still finds `$labels[$key]` with no search.
  Both limits were timed on 10,000 keys: with 16,384 for all keys
  compiled `key-checks-10000.php` took 17% longer, with 1,024 for all
  compiled `number-keys-10000.php` 16% longer.
- **A string key is hashed once** where an element is taken out
  (`remove_text_item`) or written where there was none
  (`search_own_text`, `add_missed_text`): the search that finds
  nothing gives the index place to write.
- **An element taken out leaves the index at once**, and the places
  after it in the index move up (`clear_index_position`): no search
  walks over what is gone. The last places of a table are given back
  when their elements are taken out, and a full table is closed up or
  doubled by PHP's rule, so a script that takes out and writes by
  turns keeps a table of the size PHP keeps. Before, such a table grew
  to more than twice PHP's (`key-checks`: 232% and 262% of PHP's
  memory).
- **A compiled program's blocks come in more sizes**: every multiple
  of 8 bytes up to 128, then four sizes for each doubling, where they
  were powers of two (`text_heap.rs`, 68 lists of freed blocks for
  16). A string of 20 bytes, 44 with its header, took a block of 64
  bytes and takes one of 48. A string that grows takes half as much
  again, not twice, and a
  block of 64 KiB or more that a string or an array grew out of gives
  its pages back to Linux.
- **A string of interpreter mode has a header of 8 bytes less**
  (`SharedBlock`: one count of uses where the standard library keeps
  two): 32 bytes for a short string, 48 before.

What it cost elsewhere. The small parts, before and after, 10 rounds
in turn on the i5-10400 (the first run there since improvement 18.2:
every part is below its goals on this machine too):

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-literals.php` | 429 ms, 17,004 KiB | 151 ms (35.3%), 2,418 KiB | 160 ms (37.2%), 2,072 KiB (12.2%) | 51.2 ms (11.9%), 216 KiB | 53.1 ms (12.4%), 224 KiB (1.3%) |
| `list-items.php` | 333 ms, 17,042 KiB | 67.9 ms (20.4%), 2,352 KiB | 65.8 ms (19.8%), 2,010 KiB (11.8%) | 38.9 ms (11.7%), 204 KiB | 35.8 ms (10.7%), 208 KiB (1.2%) |
| `table-labels.php` | 294 ms, 16,992 KiB | 117 ms (39.6%), 2,478 KiB | 112 ms (37.9%), 2,152 KiB (12.7%) | 49.6 ms (16.9%), 208 KiB | 47.1 ms (16.0%), 212 KiB (1.2%) |
| `nested-arrays.php` | 358 ms, 17,040 KiB | 157 ms (44.0%), 2,422 KiB | 143 ms (39.9%), 2,028 KiB (11.9%) | 66.7 ms (18.7%), 278 KiB | 67.1 ms (18.8%), 220 KiB (1.3%) |
| `key-checks.php` | 218 ms, 17,004 KiB | 96.6 ms (44.3%), 2,426 KiB | 98.4 ms (45.1%), 2,068 KiB (12.2%) | 37.3 ms (17.1%), 204 KiB | 37.8 ms (17.3%), 212 KiB (1.2%) |
| `text-offsets.php` | 416 ms, 17,024 KiB | 155 ms (37.3%), 2,394 KiB | 162 ms (39.0%), 2,088 KiB (12.3%) | 70.2 ms (16.9%), 200 KiB | 71.3 ms (17.1%), 204 KiB (1.2%) |
| `item-counts.php` | 151 ms, 17,012 KiB | 60.5 ms (40.1%), 2,414 KiB | 61.0 ms (40.4%), 2,030 KiB (11.9%) | 22.0 ms (14.6%), 396 KiB | 22.3 ms (14.8%), 400 KiB (2.4%) |
| `script-epic-18.php` | 2,357 ms, 17,072 KiB | 1,055 ms (44.8%), 2,588 KiB | 1,008 ms (42.7%), 2,226 KiB (13.0%) | 434 ms (18.4%), 544 KiB | 438 ms (18.6%), 484 KiB (2.8%) |

- **Interpreter mode holds 300 to 400 KiB less** in every part (its
  strings, and its code laid out again). Its times are between 9%
  less (`nested-arrays.php`) and 5.5% more (`array-literals.php`)
  here, and between 9% less and 3.0% more for the same two parts in a
  second run of eleven rounds, the least run of each; the whole script
  takes 4.5% less here and 0.8% more there. `array-literals.php` runs
  2.8% more instructions a turn (2,011 against 1,956) and
  `key-checks.php` 3.5% more (1,309 against 1,265): each read of a
  place where a key was last found now asks first how large the table
  is.
- **Six of the seven compiled parts hold 4 to 8 KiB more**
  (`key-checks.php`: 212 against 204 KiB). In `array-literals.php` it
  is one more page of the program's code and one more of its fixed
  memory, where the heap's 68 lists take 544 bytes and its 16 took
  128. `nested-arrays.php` and the whole script hold 60 KiB less.
- The profile of the build (`build_profile.profdata`) was written
  again, as after every change to what interpreter mode spends its
  time in. With the old one the interpreter's loop was built with no
  profile and the small parts took 7% to 25% longer in interpreter
  mode: a build is to be timed only with its own profile.

**After the merge with `main`** (stories 3 and 4 of epic 18 and epic
19, which came while this improvement was measured): the numbers above
are of the improvement on the commit it started from. `main` as it was
then (`4b8c4150`) against the merged build, with the build's profile
written again, 10 rounds in turn, the middle run; a quieter hour, so
PHP's times are lower than above. Time (% of PHP's), then the array's
own memory (% of PHP's own); bold misses a goal.

| Part | PHP | Interpreter, `main` | Interpreter, merged | Compiled, `main` | Compiled, merged |
|---|---|---|---|---|---|
| `text-keys-10000.php` | 313 ms, 1,490 KiB | 165 ms (52.6%), 1,884 KiB (126%) | 148 ms (47.5%), 1,564 KiB (**105%**) | 101 ms (32.4%), 2,128 KiB (143%) | 84.4 ms (**27.0%**), 1,388 KiB (93%) |
| `text-keys-100000.php` | 479 ms, 11,340 KiB | 406 ms (84.8%), 14,044 KiB (124%) | 358 ms (**74.8%**), 10,908 KiB (96%) | 242 ms (50.6%), 14,888 KiB (131%) | 222 ms (**46.2%**), 11,460 KiB (101%) |
| `number-keys-10000.php` | 164 ms, 1,212 KiB | 119 ms (72.6%), 988 KiB (82%) | 115 ms (**70.2%**), 1,052 KiB (87%) | 65.3 ms (39.9%), 1,192 KiB (98%) | 64.2 ms (**39.2%**), 696 KiB (57%) |
| `number-keys-100000.php` | 253 ms, 7,042 KiB | 236 ms (93.3%), 4,700 KiB (67%) | 214 ms (**84.6%**), 4,892 KiB (69%) | 138 ms (54.8%), 5,514 KiB (78%) | 148 ms (**58.6%**), 4,432 KiB (63%) |
| `key-checks-10000.php` | 364 ms, 1,532 KiB | 574 ms (157.6%), 3,344 KiB (218%) | 378 ms (**103.9%**), 1,308 KiB (85%) | 399 ms (109.6%), 3,348 KiB (219%) | 234 ms (**64.2%**), 1,152 KiB (75%) |
| `key-checks-100000.php` | 650 ms, 9,088 KiB | 1,044 ms (160.5%), 23,696 KiB (261%) | 645 ms (**99.2%**), 8,220 KiB (90%) | 825 ms (126.9%), 21,288 KiB (234%) | 475 ms (**73.1%**), 8,704 KiB (96%) |
| `nested-arrays-10000.php` | 476 ms, 14,426 KiB | 320 ms (67.3%), 10,972 KiB (76%) | 311 ms (**65.4%**), 11,036 KiB (77%) | 218 ms (45.8%), 10,810 KiB (75%) | 204 ms (**43.0%**), 11,128 KiB (77%) |
| `nested-arrays-100000.php` | 639 ms, 88,512 KiB | 489 ms (76.5%), 58,204 KiB (66%) | 467 ms (**73.1%**), 58,268 KiB (66%) | 445 ms (69.6%), 93,942 KiB (106%) | 436 ms (**68.2%**), 61,862 KiB (70%) |
| `list-items.php` | 155 ms, 17,288 KiB | 99.2 ms (64.2%), 15,964 KiB (92%) | 98.1 ms (**63.5%**), 16,028 KiB (93%) | 42.0 ms (27.2%), 16,828 KiB (97%) | 42.0 ms (**27.2%**), 15,864 KiB (92%) |

- The gains are those measured before the merge. The compiled
  `text-keys-10000.php` is at 27.0% here (24.3% to 25.8% before the
  merge): over its goal in this run, so no large part is below both
  time goals after the merge. Compiled `number-keys-100000.php` is 7%
  over `main` in the middle run and 8% under it in the least run
  (119 ms against 129 ms): what a run differs from the next.
- **The 105% of interpreted `text-keys-10000.php` is not the array.**
  Its whole peak is 3,212 KiB, 604 KiB below `main`'s. An empty script
  holds 284 KiB less than on `main` (1,648 against 1,932 KiB) and a
  loop with no array 220 KiB less (1,912 against 2,132 KiB): the
  merged build's code for any loop is 64 KiB further above its empty
  script than `main`'s is, and the measure counts that as the array's.
  The same statements on 100 keys and on 10,000 show the array alone:
  the peak grows by 1,344 KiB in PHP, by 1,464 KiB on `main` and by
  1,080 KiB in the merged build (80% of PHP's).

The small parts, the same way (the peak, not the array's own):

| Part | PHP | Interpreter, `main` | Interpreter, merged | Compiled, `main` | Compiled, merged |
|---|---|---|---|---|---|
| `array-copies.php` | 251 ms, 17,008 KiB | 90.0 ms (35.8%), 2,356 KiB | 90.3 ms (35.9%), 2,136 KiB (12.6%) | 49.7 ms (19.8%), 288 KiB | 51.7 ms (20.6%), 292 KiB (1.7%) |
| `array-literals.php` | 406 ms, 17,048 KiB | 156 ms (38.5%), 2,284 KiB | 153 ms (37.6%), 2,064 KiB (12.1%) | 52.2 ms (12.9%), 228 KiB | 51.6 ms (12.7%), 232 KiB (1.4%) |
| `array-pointers.php` | 293 ms, 17,020 KiB | 93.1 ms (31.7%), 2,472 KiB | 89.0 ms (30.3%), 2,252 KiB (13.2%) | 37.5 ms (12.8%), 284 KiB | 39.0 ms (13.3%), 292 KiB (1.7%) |
| `foreach-lists.php` | 46 ms, 16,944 KiB | 20.3 ms (44.2%), 2,408 KiB | 21.6 ms (47.1%), 2,188 KiB (12.9%) | 10.5 ms (22.9%), 220 KiB | 11.2 ms (24.3%), 224 KiB (1.3%) |
| `foreach-tables.php` | 230 ms, 16,992 KiB | 78.1 ms (34.0%), 2,404 KiB | 76.2 ms (33.2%), 2,184 KiB (12.9%) | 48.0 ms (20.9%), 212 KiB | 47.8 ms (20.8%), 216 KiB (1.3%) |
| `item-counts.php` | 141 ms, 16,978 KiB | 60.2 ms (42.8%), 2,344 KiB | 59.8 ms (42.5%), 2,126 KiB (12.5%) | 24.7 ms (17.5%), 404 KiB | 25.0 ms (17.8%), 408 KiB (2.4%) |
| `key-checks.php` | 211 ms, 17,014 KiB | 109 ms (51.7%), 2,340 KiB | 96.7 ms (45.7%), 2,120 KiB (12.5%) | 37.2 ms (17.6%), 212 KiB | 38.1 ms (18.0%), 216 KiB (1.3%) |
| `list-items.php` | 297 ms, 16,968 KiB | 67.1 ms (22.6%), 2,272 KiB | 66.6 ms (22.4%), 2,052 KiB (12.1%) | 37.0 ms (12.4%), 272 KiB | 36.4 ms (12.2%), 280 KiB (1.7%) |
| `nested-arrays.php` | 327 ms, 16,962 KiB | 135 ms (41.3%), 2,352 KiB | 135 ms (41.3%), 2,132 KiB (12.6%) | 64.8 ms (19.8%), 220 KiB | 65.7 ms (20.1%), 228 KiB (1.3%) |
| `table-labels.php` | 273 ms, 17,026 KiB | 115 ms (41.9%), 2,404 KiB | 114 ms (41.7%), 2,120 KiB (12.5%) | 48.2 ms (17.7%), 216 KiB | 49.6 ms (18.2%), 216 KiB (1.3%) |
| `text-offsets.php` | 374 ms, 16,994 KiB | 150 ms (40.1%), 2,404 KiB | 160 ms (42.8%), 2,184 KiB (12.9%) | 68.0 ms (18.2%), 208 KiB | 70.3 ms (18.8%), 212 KiB (1.2%) |
| `script-epic-18.php` | 2,472 ms, 17,074 KiB | 1,100 ms (44.5%), 2,660 KiB | 1,080 ms (43.7%), 2,376 KiB (13.9%) | 538 ms (21.8%), 584 KiB | 532 ms (21.5%), 584 KiB (3.4%) |

- Every part is below its goals in both modes. Interpreter mode holds
  220 to 284 KiB less; its times are between 12% less
  (`key-checks.php`) and 6.7% more (`text-offsets.php`,
  `foreach-lists.php` 6.4% more on a part of 20 ms). A compiled part
  holds 0 to 8 KiB more and takes between 2% less and 7% more
  (`foreach-lists.php`, 0.7 ms) in this run; the four that moved most
  (`foreach-lists.php`, `array-copies.php`, `text-offsets.php`,
  `item-counts.php`), timed again in 25 rounds, take 0% to 2.5% more
  by their least run (9.1 against 8.9 ms, 45.8 against 44.7 ms, 65.8
  against 64.5 ms, 20.7 against 20.7 ms). The whole script takes 1.8%
  less interpreted and 1.1% less compiled.
- **A compiled program's file is 0.5 KiB larger** (230.7 KiB for a
  loop of numbers) and asks for 1.2 KiB more address space (378.6
  KiB): the heap's code and its 68 lists, the removal of a string key
  and the 32 recent places. **One that carries `eval` or `include` is
  39 KiB larger** (2,015 KiB): the searches of a large table, the
  removal of a string key, and a string's block counted with no second
  count, which the build copies into more of the front end's code. It
  was 57 KiB: the writing of a string key was copied whole into each
  step that writes an element (`run_item_quickly` had 42 KiB where
  `main` has 24). In a compiled program's pieces it is now two
  functions of its own (`write_own_text`, `add_own_text`; 28 KiB),
  as the search of a string key already was; interpreter mode's own
  code is the same, byte for byte, so its profile and its times stand,
  and the compiled times above did not move (7 rounds in turn, one
  build against the other). `compiler_mode_test` holds the sizes.
- **A compiled program with `eval` held more, and no longer does.**
  The first run of CI for this improvement failed on one limit of
  memory: the compiled `script-epic-15.php` held 2,520 KiB there, 10.2%
  of PHP's 24,716 KiB against a limit of 10%, where `main` holds 2,450
  KiB (9.9%). GitHub's machines count all the code a compiled program
  maps, whole, with what it holds of the rest (found for story 2 of
  epic 19), so there every KiB of code counts: the piece for `eval`
  was 40 KiB larger. The other 32 KiB were the heap's, on every
  machine (1,308 KiB here against 1,272 KiB on `main`). The
  interpreter in that piece takes its memory from the program's heap:
  small pieces cut from blocks of 16 KiB, and a block of its own for
  each list over 512 bytes. A list that grows leaves the block it was
  in, and with one size of block for each doubling the next block of
  16 KiB for small pieces was often one of those; with four sizes for
  each doubling no freed block has that size, so they stayed in their
  lists, held and unused (113 KiB of them at the end of that script,
  96 KiB on `main`), while new memory was cut for small pieces. Now a
  block for small pieces is first a freed block of the heap, the
  smallest of 1 KiB to 64 KiB (`take_piece_block` in `text_heap.rs`,
  `take_new_block` in `eval_runtime.rs`): 2 KiB are left in the lists
  at the end of that script. A larger freed block is left for what
  asks for its size.

  | `script-epic-15.php` compiled | `main` | before this | now |
  |---|---|---|---|
  | held here (PHP 8.5.14: 17,012 KiB) | 1,272 KiB (7.5%) | 1,308 KiB (7.7%) | 1,216 KiB (7.1%) |
  | as CI counts (PHP 8.5.13: 24,716 KiB, limit 2,471 KiB) | 2,444 KiB (measured there: 2,450) | 2,512 KiB (measured there: 2,520) | 2,420 KiB |

  "As CI counts" is counted here as CI does: the size of each mapping
  the program can run, and what it holds of the others. A loop of
  4,000 texts given to `eval` once each holds 1,204 KiB (`main`:
  1,248 KiB); one of 60,000 texts, more than `eval` keeps code for,
  1,220 to 1,476 KiB by what the texts are (`main`: 1,252 to 1,396
  KiB): there the lists of the kept code grow past 64 KiB, and the
  blocks they leave stay in the heap's lists, as on `main`.
- **The compiled `script-epic-12-include.php` holds 40 KiB less**:
  1,872 KiB against 1,912 KiB on `main` (PHP 8.5.14: 17,120 KiB); in
  CI, before the change above, 1,972 KiB against 2,000 KiB (PHP
  8.5.13: 24,828 KiB, 7.9%).
  An earlier text of this record said 64 KiB more (1,788 against
  1,720 KiB): those were runs in which the program did not find the
  files it includes (it was started without `--root`), so they
  measured the message of a failed `include`, not the script. With
  PHP 8.5.14 that script is over its limit of 10% here on `main` too
  (11.2%; 10.9% with this improvement), and below it in CI, where PHP
  holds 7,700 KiB more.
- The header's byte `key_marks` now has a table's two marks in its
  low bits and, for a list, the room PHP has for it (story 3's) in
  the six bits above them, where story 3 had it from the second bit.

**After the second merge with `main`** (story 5 of epic 18, which
came while the first run of CI was looked into): `main` as it is now
(`d2e9ae11`) against the merged build with the change to the heap
above, the build's profile written again, 10 rounds in turn, the
middle run. Time (% of PHP's), then the array's own memory (% of PHP's
own); bold misses a goal.

| Part | PHP | Interpreter, `main` | Interpreter, merged | Compiled, `main` | Compiled, merged |
|---|---|---|---|---|---|
| `key-checks-10000.php` | 353 ms, 1,474 KiB | 576 ms (163.2%), 3,472 KiB (236%) | 361 ms (**102.1%**), 1,308 KiB (89%) | 393 ms (111.1%), 3,348 KiB (227%) | 236 ms (**66.7%**), 1,148 KiB (78%) |
| `key-checks-100000.php` | 644 ms, 9,048 KiB | 1,061 ms (164.7%), 23,824 KiB (263%) | 623 ms (**96.6%**), 8,220 KiB (91%) | 827 ms (128.4%), 21,288 KiB (235%) | 486 ms (**75.4%**), 8,700 KiB (96%) |
| `list-items.php` | 155 ms, 17,236 KiB | 97.9 ms (63.3%), 16,092 KiB (93%) | 95.6 ms (**61.8%**), 16,028 KiB (93%) | 43.0 ms (27.8%), 16,828 KiB (98%) | 42.0 ms (**27.2%**), 15,860 KiB (92%) |
| `nested-arrays-10000.php` | 481 ms, 14,334 KiB | 310 ms (64.3%), 10,972 KiB (77%) | 309 ms (**64.1%**), 11,036 KiB (77%) | 216 ms (44.8%), 10,820 KiB (75%) | 217 ms (**45.0%**), 11,106 KiB (77%) |
| `nested-arrays-100000.php` | 653 ms, 88,504 KiB | 491 ms (75.2%), 58,204 KiB (66%) | 466 ms (**71.3%**), 58,396 KiB (66%) | 448 ms (68.6%), 94,006 KiB (106%) | 432 ms (**66.2%**), 61,866 KiB (70%) |
| `number-keys-10000.php` | 163 ms, 1,206 KiB | 117 ms (71.7%), 1,116 KiB (93%) | 114 ms (**70.1%**), 1,052 KiB (87%) | 65.8 ms (40.3%), 1,192 KiB (99%) | 63.1 ms (**38.7%**), 692 KiB (57%) |
| `number-keys-100000.php` | 252 ms, 7,004 KiB | 232 ms (91.8%), 4,828 KiB (69%) | 214 ms (**85.0%**), 4,764 KiB (68%) | 144 ms (57.0%), 5,516 KiB (79%) | 132 ms (**52.5%**), 4,428 KiB (63%) |
| `text-keys-10000.php` | 324 ms, 1,512 KiB | 166 ms (51.4%), 2,140 KiB (142%) | 152 ms (46.9%), 1,692 KiB (**112%**) | 106 ms (32.6%), 2,128 KiB (141%) | 83.6 ms (**25.8%**), 1,384 KiB (92%) |
| `text-keys-100000.php` | 461 ms, 11,288 KiB | 407 ms (88.2%), 14,300 KiB (127%) | 356 ms (**77.2%**), 11,036 KiB (98%) | 241 ms (52.2%), 14,888 KiB (132%) | 224 ms (**48.6%**), 11,456 KiB (**101%**) |

- As after the first merge: every table of strings holds less than
  on `main` (78% to 112% of PHP's own where `main` has 127% to 263%),
  the parts of `isset`, `empty`, `??` and `unset` take 37% to 41%
  less time, those of string keys 7% to 21% less, and only the
  interpreted `text-keys-10000.php` is below its time goal (the
  compiled one is at 25.8% against 25%).
- Two cells are over PHP's own memory. The compiled
  `text-keys-100000.php` holds 168 KiB more than PHP (101%). The
  interpreted `text-keys-10000.php` shows 112% (1,692 against 1,512
  KiB), where its whole peak is 3,368 KiB against 4,164 KiB on `main`:
  an empty script holds 348 KiB less than on `main` here (1,676
  against 2,024 KiB), and what a loop's code holds above the empty
  script is counted as the array's, as said above. The array alone,
  by 100 keys against 10,000, was not measured again for this build.

The small parts, with story 5's three (the peak, not the array's own):

| Part | PHP | Interpreter, `main` | Interpreter, merged | Compiled, `main` | Compiled, merged |
|---|---|---|---|---|---|
| `array-copies.php` | 250 ms, 17,048 KiB | 88.5 ms (35.4%), 2,576 KiB | 87.3 ms (34.9%), 2,228 KiB | 49.2 ms (19.7%), 292 KiB | 48.7 ms (19.5%), 296 KiB |
| `array-literals.php` | 402 ms, 16,996 KiB | 157 ms (39.0%), 2,628 KiB | 150 ms (37.3%), 2,216 KiB | 53.3 ms (13.3%), 232 KiB | 50.9 ms (12.7%), 236 KiB |
| `array-pointers.php` | 293 ms, 17,020 KiB | 105 ms (35.9%), 2,628 KiB | 102 ms (34.8%), 2,344 KiB | 37.6 ms (12.8%), 292 KiB | 37.9 ms (12.9%), 232 KiB |
| `arrays-apart.php` | 501 ms, 17,062 KiB | 164 ms (32.8%), 2,712 KiB | 160 ms (32.0%), 2,300 KiB | 67.1 ms (13.4%), 236 KiB | 61.6 ms (12.3%), 240 KiB |
| `array-spreads.php` | 418 ms, 16,938 KiB | 134 ms (32.1%), 2,444 KiB | 133 ms (31.9%), 2,096 KiB | 47.1 ms (11.3%), 228 KiB | 45.9 ms (11.0%), 232 KiB |
| `foreach-lists.php` | 47 ms, 16,946 KiB | 21.9 ms (46.7%), 2,566 KiB | 21.4 ms (45.5%), 2,216 KiB | 10.3 ms (22.0%), 224 KiB | 11.6 ms (24.7%), 228 KiB |
| `foreach-tables.php` | 229 ms, 16,988 KiB | 100 ms (43.7%), 2,560 KiB | 95.1 ms (41.6%), 2,276 KiB | 47.7 ms (20.9%), 216 KiB | 47.7 ms (20.8%), 220 KiB |
| `item-counts.php` | 145 ms, 17,008 KiB | 59.8 ms (41.3%), 2,436 KiB | 60.1 ms (41.6%), 2,152 KiB | 25.0 ms (17.3%), 408 KiB | 25.1 ms (17.3%), 412 KiB |
| `key-checks.php` | 203 ms, 16,982 KiB | 101 ms (49.5%), 2,560 KiB | 95.9 ms (47.1%), 2,148 KiB | 40.1 ms (19.7%), 216 KiB | 39.4 ms (19.4%), 220 KiB |
| `list-items.php` | 293 ms, 17,014 KiB | 70.8 ms (24.1%), 2,428 KiB | 64.3 ms (21.9%), 2,080 KiB | 38.1 ms (13.0%), 280 KiB | 35.4 ms (12.1%), 284 KiB |
| `nested-arrays.php` | 326 ms, 17,004 KiB | 136 ms (41.6%), 2,508 KiB | 137 ms (42.0%), 2,224 KiB | 63.2 ms (19.4%), 228 KiB | 65.3 ms (20.0%), 232 KiB |
| `rest-arguments.php` | 418 ms, 17,080 KiB | 137 ms (32.8%), 2,652 KiB | 133 ms (31.7%), 2,364 KiB | 50.6 ms (12.1%), 428 KiB | 49.4 ms (11.8%), 432 KiB |
| `table-labels.php` | 273 ms, 16,984 KiB | 118 ms (43.1%), 2,624 KiB | 111 ms (40.7%), 2,276 KiB | 48.5 ms (17.7%), 220 KiB | 47.3 ms (17.3%), 220 KiB |
| `text-offsets.php` | 372 ms, 17,028 KiB | 152 ms (40.8%), 2,624 KiB | 166 ms (44.7%), 2,276 KiB | 68.0 ms (18.3%), 212 KiB | 69.0 ms (18.5%), 216 KiB |
| `script-epic-18.php` | 2,763 ms, 17,060 KiB | 1,204 ms (43.6%), 2,916 KiB | 1,177 ms (42.6%), 2,500 KiB | 574 ms (20.8%), 608 KiB | 566 ms (20.5%), 608 KiB |

- Every part is below its goals in both modes. Interpreter mode holds
  284 to 416 KiB less. Its times are between 9% less
  (`list-items.php`) and 10% more (`text-offsets.php`); that part,
  timed again in 25 rounds, takes 7.3% more by its least run (154.5
  against 144.0 ms): slower than on `main`, and below its goal (43.3%).
  A compiled part holds 0 to 4 KiB more (`array-pointers.php` 60 KiB
  less)
  and takes between 8% less and 12% more; the 12% is
  `foreach-lists.php`, a part of 10 ms, which in 25 rounds takes 9.0
  against 8.5 ms by its least run (21.5% of PHP's time against
  20.3%). The whole script takes 2.3% less interpreted and 1.4% less
  compiled.
- **Sizes and memory after this merge.** A compiled loop of numbers is
  235.7 KiB (0.5 KiB over `main`) and asks for 383.6 KiB; a program
  with `eval` is 2,002 KiB, 43 KiB over `main`'s 1,959 KiB (its piece
  for `eval` is 47 KiB larger, its piece for names 5 KiB smaller).
  The compiled `script-epic-15.php` holds 1,224 KiB (`main`: 1,280
  KiB) and, as CI counts, 2,408 KiB (`main`: 2,424 KiB); the compiled
  `script-epic-12-include.php` 1,880 KiB (`main`: 1,916 KiB).
- **CI.** The second run, of this merged build, met every limit
  (Intel Xeon 6975P-C): the compiled `script-epic-15.php` held 2,417
  KiB there (9.8% of PHP's 24,673 KiB), and `script-epic-18.php` took
  706 ms interpreted (43.7% of PHP's 1,615 ms) and 352 ms compiled
  (21.8%). The first run had also missed that script's two limits of
  time, with 653 ms (51.5% of PHP's 1,269 ms) and 324 ms (25.5%), on
  an AMD EPYC 9V45. No other of the last forty runs in CI was on
  that processor with finished code, so whether it was the processor
  or the code as it then was is not known. On the five other
  processors CI gave in those runs, the script took 41% to 46% and
  19% to 25% for the branches then open.

Next, for the time goals this improvement leaves missed:

1. **The key, the hash and the value of an element in one piece**, as
   PHP has them, and an index of 2 bytes a place up to 32,768 places:
   one piece of memory read for a key where there are three, for
   tables of 3,000 to 30,000 keys, where nphp waits more than PHP. By
   PHP's own added time at those sizes it would bring whole-number
   keys to about 19% of PHP's time compiled at 3,000 keys and 26% at
   10,000, and 43% and 48% interpreted. It changes the layout of every
   table (`06-memory-design.md` first) and the code a compiled program
   has for its elements.
2. **`isset`, `empty`, `??` and `unset` by a string held in a
   variable**: a step of interpreter mode's loop for each, as there is
   for a whole number, and a small part of its own in
   `comparison/parts-epic-18/` (the goals are missed at 100 keys, so
   CI should see them).
3. At 100,000 keys and more the compiled goal stays out of reach on
   this machine for a key from `rand()` in every turn, as shown above.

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

**The second round** (Dec 25, 2026, with story 2 of epic 19 merged):
`main` as it is now (`77f85496`) against this improvement, 10 rounds in
turn, the middle run, nothing else running. **Every large part takes less
time than PHP in both modes, and every table of strings holds less.**
Time (% of PHP's), then the array's own memory (% of PHP's own); bold
misses a goal (50% and 25% of PHP's time, 100% of its memory).

| Part | PHP | Interpreter, `main` | Interpreter, now | Compiled, `main` | Compiled, now |
|---|---|---|---|---|---|
| `key-checks-10000.php` | 410 ms, 1,456 KiB | 665 ms (162.2%), 3,600 KiB (247%) | 304 ms (**74.1%**), 1,240 KiB (85%) | 445 ms (108.5%), 3,344 KiB (230%) | 256 ms (**62.5%**), 1,036 KiB (71%) |
| `key-checks-100000.php` | 743 ms, 9,074 KiB | 1,204 ms (162.1%), 23,952 KiB (264%) | 587 ms (**79.0%**), 6,616 KiB (73%) | 959 ms (129.1%), 21,282 KiB (235%) | 576 ms (**77.6%**), 7,884 KiB (87%) |
| `list-items.php` | 162 ms, 17,162 KiB | 103 ms (63.4%), 16,152 KiB (94%) | 104 ms (**64.4%**), 16,088 KiB (94%) | 44.5 ms (27.5%), 16,824 KiB (98%) | 45.5 ms (**28.1%**), 15,832 KiB (92%) |
| `nested-arrays-10000.php` | 570 ms, 14,370 KiB | 411 ms (72.2%), 11,160 KiB (78%) | 395 ms (**69.3%**), 11,224 KiB (78%) | 306 ms (53.7%), 10,744 KiB (75%) | 285 ms (**50.0%**), 11,128 KiB (77%) |
| `nested-arrays-100000.php` | 716 ms, 88,394 KiB | 538 ms (75.2%), 58,392 KiB (66%) | 511 ms (**71.4%**), 58,456 KiB (66%) | 502 ms (70.1%), 93,908 KiB (106%) | 486 ms (**67.9%**), 61,866 KiB (70%) |
| `number-keys-10000.php` | 174 ms, 1,032 KiB | 128 ms (73.5%), 1,176 KiB (114%) | 113 ms (**64.8%**), 1,240 KiB (**120%**) | 68.0 ms (39.0%), 1,188 KiB (115%) | 69.2 ms (**39.7%**), 680 KiB (66%) |
| `number-keys-100000.php` | 339 ms, 7,034 KiB | 290 ms (85.6%), 4,888 KiB (69%) | 268 ms (**79.1%**), 5,080 KiB (72%) | 186 ms (55.0%), 5,512 KiB (78%) | 185 ms (**54.4%**), 4,428 KiB (63%) |
| `text-keys-10000.php` | 363 ms, 1,426 KiB | 187 ms (51.7%), 2,072 KiB (145%) | 157 ms (43.4%), 1,240 KiB (87%) | 114 ms (31.3%), 2,188 KiB (153%) | 85.5 ms (23.6%), 992 KiB (70%) |
| `text-keys-100000.php` | 508 ms, 11,236 KiB | 472 ms (92.9%), 14,360 KiB (128%) | 318 ms (**62.6%**), 6,488 KiB (58%) | 282 ms (55.5%), 14,948 KiB (133%) | 246 ms (**48.4%**), 7,552 KiB (67%) |

- **What changed since the table before it:**
  - a string key of up to 7 bytes is kept in the table itself, with no
    string of its own (`06-memory-design.md`, "Short keys are in the
    table itself"), so a search compares one number;
  - the last string key a table was found not to have is kept, so
    `isset`, `empty` and `??` of the same key search once;
  - a compiled program changes, writes and takes out one element with one
    call, and compares an element with a text joined for the comparison
    where it is;
  - both modes take fewer jumps: the compiler of nphp copies the short
    ends of code into the code before them (`-tail-dup-*` in
    `.cargo/config.toml`), and orders blocks by the jumps they save
    (`-enable-ext-tsp-block-placement`, for the runtime too).
- **The time goals are still missed** by 8 of 9 parts in each mode; only
  `text-keys-10000.php` is below them (43.4% and 23.6%). The likely
  reason is that with this many keys nphp and PHP both wait for the
  machine's memory, which neither can shorten by running less code; the
  waits themselves were not measured.
- **`number-keys-10000.php` interpreted is as good as equal to PHP in
  memory.** This run shows 120%, two runs before it on nearly the same
  build 92% and 98%: PHP's peak moves by 100 to 300 KiB from run to run.
  In 25 runs of each the middle is 1,240 KiB against PHP's 1,244. Of
  nphp's, 668 KiB are what such a loop needs above an empty script with
  any number of keys, its code mostly: a table of 10,000 keys against one of 100 takes 572 KiB,
  PHP's 1,100. The whole program holds 2,988 KiB, PHP 18,072.

**With story 6 of epic 18 merged** (`b1597ffe`, Dec 25, 2026), 5 rounds
in turn, the middle run. The times moved with the machine's load, PHP's
too; every part still takes less time than PHP in both modes:

| Part | PHP | Interpreter, now | Compiled, now |
|---|---|---|---|
| `key-checks-10000.php` | 374 ms, 1,504 KiB | 301 ms (**80.3%**), 1,360 KiB (90%) | 265 ms (**70.7%**), 1,040 KiB (69%) |
| `key-checks-100000.php` | 717 ms, 9,136 KiB | 667 ms (**93.0%**), 6,864 KiB (75%) | 488 ms (**68.1%**), 7,888 KiB (86%) |
| `list-items.php` | 156 ms, 17,328 KiB | 105 ms (**67.4%**), 16,208 KiB (94%) | 43.3 ms (**27.7%**), 15,832 KiB (91%) |
| `nested-arrays-10000.php` | 543 ms, 14,552 KiB | 424 ms (**78.1%**), 11,088 KiB (76%) | 242 ms (**44.6%**), 11,144 KiB (77%) |
| `nested-arrays-100000.php` | 728 ms, 88,512 KiB | 514 ms (**70.6%**), 57,040 KiB (64%) | 483 ms (**66.3%**), 61,860 KiB (70%) |
| `number-keys-10000.php` | 169 ms, 1,240 KiB | 104 ms (**61.5%**), 1,232 KiB (99%) | 62.1 ms (**36.8%**), 680 KiB (55%) |
| `number-keys-100000.php` | 369 ms, 7,140 KiB | 272 ms (**73.5%**), 5,072 KiB (71%) | 196 ms (**53.0%**), 4,428 KiB (62%) |
| `text-keys-10000.php` | 362 ms, 1,532 KiB | 133 ms (36.6%), 1,232 KiB (80%) | 80.5 ms (22.2%), 996 KiB (65%) |
| `text-keys-100000.php` | 499 ms, 11,396 KiB | 301 ms (**60.4%**), 6,352 KiB (56%) | 274 ms (**55.0%**), 7,556 KiB (66%) |

The small parts, the same way with 7 rounds (the peak, not the array's
own):

| Part | PHP | Interpreter, `main` | Interpreter, now | Compiled, `main` | Compiled, now |
|---|---|---|---|---|---|
| `array-copies.php` | 253 ms, 17,004 KiB | 94.8 ms (37.5%), 2,560 KiB | 94.5 ms (37.4%), 2,364 KiB | 49.6 ms (19.6%), 288 KiB | 49.2 ms (19.4%), 288 KiB |
| `array-literals.php` | 425 ms, 16,972 KiB | 158 ms (37.2%), 2,548 KiB | 143 ms (33.7%), 2,288 KiB | 53.9 ms (12.7%), 228 KiB | 49.3 ms (11.6%), 224 KiB |
| `array-pointers.php` | 307 ms, 17,008 KiB | 119 ms (38.7%), 2,548 KiB | 104 ms (33.9%), 2,416 KiB | 38.6 ms (12.6%), 224 KiB | 41.0 ms (13.4%), 224 KiB |
| `array-spreads.php` | 430 ms, 16,940 KiB | 144 ms (33.5%), 2,428 KiB | 138 ms (32.1%), 2,168 KiB | 47.4 ms (11.0%), 204 KiB | 47.7 ms (11.1%), 200 KiB |
| `arrays-apart.php` | 513 ms, 17,032 KiB | 173 ms (33.7%), 2,700 KiB | 162 ms (31.6%), 2,500 KiB | 68.6 ms (13.4%), 200 KiB | 60.3 ms (11.7%), 200 KiB |
| `foreach-lists.php` | 46 ms, 16,936 KiB | 19.9 ms (43.0%), 2,420 KiB | 19.2 ms (41.5%), 2,224 KiB | 11.9 ms (25.6%), 288 KiB | 11.6 ms (**25.1%**), 260 KiB |
| `foreach-tables.php` | 239 ms, 16,980 KiB | 100 ms (41.9%), 2,608 KiB | 90.0 ms (37.6%), 2,348 KiB | 48.6 ms (20.3%), 188 KiB | 53.4 ms (22.3%), 216 KiB |
| `item-counts.php` | 148 ms, 17,012 KiB | 62.5 ms (42.3%), 2,484 KiB | 58.5 ms (39.6%), 2,160 KiB | 22.3 ms (15.1%), 336 KiB | 22.5 ms (15.2%), 364 KiB |
| `key-checks.php` | 215 ms, 17,028 KiB | 106 ms (49.3%), 2,544 KiB | 99.5 ms (46.3%), 2,284 KiB | 41.1 ms (19.1%), 216 KiB | 36.6 ms (17.0%), 216 KiB |
| `list-items.php` | 326 ms, 17,012 KiB | 72.2 ms (22.2%), 2,412 KiB | 68.1 ms (20.9%), 2,088 KiB | 36.3 ms (11.1%), 276 KiB | 35.7 ms (11.0%), 252 KiB |
| `nested-arrays.php` | 349 ms, 16,992 KiB | 150 ms (42.8%), 2,492 KiB | 143 ms (40.9%), 2,424 KiB | 65.8 ms (18.9%), 224 KiB | 72.3 ms (20.7%), 228 KiB |
| `rest-arguments.php` | 440 ms, 16,992 KiB | 137 ms (31.2%), 2,760 KiB | 128 ms (29.1%), 2,564 KiB | 55.5 ms (12.6%), 424 KiB | 53.4 ms (12.1%), 420 KiB |
| `table-labels.php` | 284 ms, 16,992 KiB | 121 ms (42.5%), 2,672 KiB | 105 ms (37.0%), 2,344 KiB | 49.0 ms (17.3%), 284 KiB | 44.7 ms (15.7%), 216 KiB |
| `text-offsets.php` | 376 ms, 17,008 KiB | 161 ms (42.8%), 2,608 KiB | 152 ms (40.3%), 2,348 KiB | 71.4 ms (19.0%), 212 KiB | 70.3 ms (18.7%), 212 KiB |
| `script-epic-18.php` | 2,952 ms, 17,012 KiB | 1,287 ms (43.6%), 2,964 KiB | 1,228 ms (41.6%), 2,696 KiB | 607 ms (20.6%), 560 KiB | 574 ms (19.4%), 532 KiB |

- Compiled, `foreach-tables.php` and `nested-arrays.php` take about 10%
  longer than on `main` (22.3% and 20.7% of PHP's time, below the goal
  of 25%), and `array-pointers.php` 6% (13.4%): a `foreach` has to give
  a short key a string, and a write on the way to an element packs it. `foreach-lists.php`, 12 ms a run, is at
  the edge of its goal as on `main`.
- **Two losses of this improvement that the parts did not show at first**
  came from places picked by too little of a key. The strings kept for
  `foreach` had 16 places by a hash, and `id`, `age` and `role` shared
  one, so each was made again on every row: `foreach-tables.php` took 75
  ms compiled where `main` takes 43. They are now kept by the key's place
  in its array. The freed arrays of one element were kept by a short
  key's length and one bit of its first letter: `nested-arrays.php` with
  the key `c` for `b` took 97 ms where `main` takes 59, and takes 64 with
  the place worked out of the whole key. Each has a test
  (`gives_each_row_the_same_strings`,
  `spreads_short_keys_over_kept_places`).
- `script-epic-18.php` missed its limits in CI once more before this, on
  an AMD EPYC 9V45 (51.1% interpreted, 25.9% compiled). Here it takes 4%
  to 7% less time than that build in both modes. In CI on an EPYC 9V74 it
  is at 39.2% and 20.0%; no run was on a 9V45 since.
- **What it costs:** a compiled program with `eval` is 38 KiB larger than
  on `main` (1,809 against 1,771 KiB); one without is as large as before
  (233.8 KiB).

### Epic 19: functions (`comparison/parts-epic-19/`)

Measured on Dec 24, 2026, after stories 1, 2 and 6 of epic 19 (#129),
story 4 of epic 18 and story 2 of epic 34, in a cloud container of 4
processors against PHP 8.5.13 of the pinned image (`php -n`), 10 rounds each: PHP holds more memory there than on the
machine of the other tables, so compare the shares, not the times. Every
part meets every goal; the nearest is `strict-types.php` interpreted,
which took 47.9% to 49.0% from one run to the next. nphp's memory
depends on how Linux keeps the file of the program: another copy of the
same bytes held 700 to 1,000 KiB more in interpreter mode, in every
part (12% to 14% of PHP's). The table is of the copy that held less.

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| default values written in the script (`default-values.php`) | 91.5 ms, 23,398 KiB | 22.0 ms (24.0%), 2,052 KiB (8.8%) | 4.6 ms (5.0%), 136 KiB (0.6%) |
| values given by name (`named-arguments.php`) | 187.2 ms, 23,452 KiB | 56.2 ms (30.0%), 2,196 KiB (9.4%) | 28.7 ms (15.3%), 144 KiB (0.6%) |
| values given by name in calls by name (`found-names.php`) | 267.5 ms, 23,350 KiB | 97.4 ms (36.4%), 2,188 KiB (9.4%) | 46.6 ms (17.4%), 348 KiB (1.5%) |
| default values that are worked out (`worked-defaults.php`) | 141.7 ms, 23,404 KiB | 61.7 ms (43.5%), 2,320 KiB (9.9%) | 23.6 ms (16.6%), 348 KiB (1.5%) |
| functions declared in some runs (`conditional-functions.php`) | 90.8 ms, 23,426 KiB | 25.4 ms (28.0%), 2,004 KiB (8.6%) | 5.2 ms (5.7%), 280 KiB (1.2%) |
| functions with a body in each branch (`chosen-functions.php`) | 124.2 ms, 23,362 KiB | 44.2 ms (35.6%), 2,072 KiB (8.9%) | 22.4 ms (18.0%), 276 KiB (1.2%) |
| parameters with types (`typed-parameters.php`) | 242.8 ms, 23,374 KiB | 95.6 ms (39.4%), 2,124 KiB (9.1%) | 38.3 ms (15.8%), 148 KiB (0.6%) |
| values that are converted (`converted-values.php`) | 200.1 ms, 23,320 KiB | 82.6 ms (41.3%), 2,388 KiB (10.2%) | 40.5 ms (20.2%), 288 KiB (1.2%) |
| returned values with types (`typed-returns.php`) | 138.3 ms, 23,422 KiB | 65.4 ms (47.3%), 2,066 KiB (8.8%) | 26.4 ms (19.1%), 142 KiB (0.6%) |
| `strict_types` (`strict-types.php`) | 125.4 ms, 23,332 KiB | 60.9 ms (48.5%), 2,256 KiB (9.7%) | 29.0 ms (23.2%), 340 KiB (1.5%) |
| the epic's script (`script-epic-19.php`) | 936.2 ms, 23,482 KiB | 349.5 ms (37.3%), 2,408 KiB (10.3%) | 149.2 ms (15.9%), 452 KiB (1.9%) |
| epic 18's script (`script-epic-18.php`) | 1,698.5 ms, 23,454 KiB | 743.3 ms (43.8%), 2,516 KiB (10.7%) | 392.7 ms (23.1%), 560 KiB (2.4%) |

Before its own speed work, story 2 took: `converted-values.php` 60.9%
interpreted and 33.4% compiled, `typed-returns.php` 71.6% and 28.2%,
`strict-types.php` 52.1% and 23.0%, `typed-parameters.php` 45.7% and
22.5%. What did it, on top of what stories 1 and 6 did for every call:

- a value that surely is of its type is not checked, and one that is
  checked and kept in the same place is checked there, in the loop of
  numbers, with no copy;
- an operation with a number, the check that what it gives is a whole
  number, and the addition of that are one step;
- a whole float given for an `int`, a number given for a `string` and
  the like are converted where they are checked, with no call;
- the body `call_user_func` runs is copied where the call is when its
  values surely are of the types it takes.

Against main with epic 18's story 4, after the merge (9 rounds of each
part of epics 12 to 18, 41 of those that differed): `whole-calls` takes 6
to 8% longer interpreted (27% of PHP's time), epic 14's `typed-returns`
21% less interpreted and 30% less compiled, and the others are level,
within what runs vary by. Five parts of epic 15 miss a time goal on this
machine, with the times they have on main: `calls-by-name` (28.1%
compiled), `defined-constants` (53.5% and 29.3%), `function-checks`
(51.0% and 27.6%), `variables-by-name` (32.1% compiled) and `eval-code`
(25.9% compiled).

A parameter with a type had one cost no part shows: where a call's body
is copied, the slot of its checked value held the array until the call
ran again, so `size($list); $list[] = 1;` copied the list at each turn
(60,000 turns: 2,725 ms interpreted and 5,331 ms compiled, PHP 20 ms).
It took 4 ms each once those slots were let go of; three forms with no
types had it too, on main as well. Letting go of them in every scope made
`call-names` take 60% longer and `whole-calls` 38%, so it is done only in
scopes that change an array or a string in place, and takes nothing
there that these parts show.

Before the merge:

What it cost and brought elsewhere, against the build of stories 1 and 6
in turn, 9 rounds of each part of epics 12 to 18, then 21 of those that
took longer. Interpreted, `function-checks` takes 5% longer (4% more
instructions) and `float-numbers` 8% (4% more than main, with 0.3% more
instructions); no other part takes over 5% longer. Against PHP on this
machine, 41 rounds, both are just over the 50% goal interpreted:
`function-checks` takes 53.5% (52.2% on main, so it was over before) and
`float-numbers` 50.6% (49.7% on main). `typed-returns` of
epic 14 takes 12% less interpreted and 32% less compiled, and
`value-comparisons` 22% less compiled. How many steps the joined
operation above was had first been a field of the steps that check
nothing: `call-names`, `whole-calls` and `assign-forms` took 6 to 8%
longer until it got a step of its own. And the loop of whole numbers
must start on a 64-byte line: 32 bytes after one, `random-numbers` took
14% longer with the same instructions.

Before their own speed work, `found-names.php` took 95.6% interpreted
and 64.7% compiled, `worked-defaults.php` 138.9% and 56.8%, and
`chosen-functions.php` 52.3% and 23.7%. What did it:

- the body of a function that a call finds by its name, or that
  `call_user_func` names, is copied where the call is;
- a default value worked out once is kept while it can't change;
- a small list is filled, added to and emptied where it is, with no call;
- a compiled program joins and compares a number of up to four digits one
  way whatever its sign: half of `chosen-functions`' numbers are below 0
  and took the long way, after a branch no processor can guess (compiled,
  from 23.3% to 17.5%).

What stories 1 and 6 cost, against the build before epic 19, in turn, 21
to 41 rounds each: interpreted, `numeric-strings`, epic 16's
`echo-values` and `script-messages` take 3 to 12% longer from one run to
the next, with 1 to 3% more instructions: the compiler keeps the place
of the next step of the interpreter's own loop on the stack, where it
was in a register. All still meet their goals. Three things were tried
and dropped, as they didn't take less time: the build profile from
before story 6, moving the code that shows messages to other cache lines
(28 times fewer misses in `script-messages`, the same time), and a loop
that keeps only the place of the step that runs (`numeric-strings` 14%
slower). The other parts are level, within what runs vary by. The code
between two steps of that loop, and of the loop of numbers, had also
moved across the end of a 64-byte line, which cost `whole-calls` 5%:
`hot_functions.txt` starts both where it doesn't.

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

#### Epic 18, story 3 after improvement 18.2: a changed copy written over the array a variable holds

Story 3 gave `script-epic-18.php` and `script-overall.php` more to do
in every turn (an array given to a function that gives back a changed
copy, then compared with the first), and added `array-copies.php`.
Measured on Dec 24, 2026 on the same machine (the Xeon, PHP 8.5.13 as
`php -n`, 10 rounds, in turn). "Before" is story 3 brought up to date
with improvement 18.2's twelfth round and nothing else; for the seven
parts story 3 left as they were it is that round's table.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-copies.php` | 158 ms, 24,336 KiB | 125 ms (**79.6%**), 1,958 KiB | 62.2 ms (39.4%), 2,056 KiB (8.4%) | 83.5 ms (**53.2%**), 224 KiB | 31.0 ms (19.7%), 288 KiB (1.2%) |
| `array-literals.php` | 203 ms, 24,234 KiB | 91.0 ms (44.8%), 2,040 KiB | 91.0 ms (44.8%), 2,062 KiB (8.5%) | 30.3 ms (14.9%), 230 KiB | 30.4 ms (15.0%), 230 KiB (0.9%) |
| `list-items.php` | 207 ms, 24,320 KiB | 43.1 ms (20.7%), 1,948 KiB | 42.8 ms (20.7%), 1,968 KiB (8.1%) | 23.0 ms (11.1%), 212 KiB | 22.7 ms (11.0%), 276 KiB (1.1%) |
| `table-labels.php` | 159 ms, 24,326 KiB | 74.4 ms (46.7%), 2,100 KiB | 74.6 ms (46.9%), 2,126 KiB (8.7%) | 28.9 ms (18.1%), 216 KiB | 28.6 ms (18.0%), 220 KiB (0.9%) |
| `nested-arrays.php` | 178 ms, 24,270 KiB | 83.3 ms (46.5%), 1,980 KiB | 82.5 ms (46.3%), 2,120 KiB (8.7%) | 40.2 ms (22.5%), 286 KiB | 40.3 ms (22.6%), 262 KiB (1.1%) |
| `key-checks.php` | 139 ms, 24,322 KiB | 62.4 ms (44.8%), 1,980 KiB | 62.1 ms (44.6%), 2,070 KiB (8.5%) | 23.1 ms (16.6%), 212 KiB | 23.1 ms (16.6%), 216 KiB (0.9%) |
| `text-offsets.php` | 219 ms, 24,356 KiB | 90.6 ms (41.2%), 2,090 KiB | 90.6 ms (41.3%), 2,048 KiB (8.4%) | 39.8 ms (18.1%), 208 KiB | 40.0 ms (18.2%), 214 KiB (0.9%) |
| `item-counts.php` | 90.3 ms, 24,384 KiB | 37.6 ms (41.7%), 1,978 KiB | 39.2 ms (43.4%), 2,062 KiB (8.5%) | 16.3 ms (18.1%), 424 KiB | 16.3 ms (18.0%), 424 KiB (1.7%) |
| `script-epic-18.php` | 1,311 ms, 24,400 KiB | 674 ms (**51.6%**), 2,202 KiB | 572 ms (43.7%), 2,286 KiB (9.4%) | 341 ms (**26.1%**), 540 KiB | 273 ms (20.8%), 578 KiB (2.4%) |
| `script-overall.php` | 2,241 ms, 24,512 KiB | 1,312 ms (58.7%), 2,272 KiB | 1,284 ms (57.3%), 2,300 KiB (9.4%) | 655 ms (29.3%), 604 KiB | 604 ms (27.0%), 668 KiB (2.7%) |

Every part of epic 18 and `script-epic-18.php` are below their goals in
both modes; the nearest are `table-labels.php` interpreted (46.9%) and
`nested-arrays.php` compiled (22.6%), as before. `script-overall.php`
is over 50% and 25% on this machine, as it was before story 3 (53.4%
and 26.6% with improvement 18.2's twelfth round, which CI measured at
20.6% and 11.6%: its PHP takes about 9,100 ms for that script, four
times this machine's); its limits are checked in CI.

Memory: the code added makes nphp's file 29 KiB larger and a compiled
program's 2.8 KiB; a script holds 20 to 30 KiB more in interpreter mode
(the parts of epics 14, 15 and 17 went from 1,910–2,296 KiB to
1,934–2,264 KiB, each within 50 KiB of what it held), which is also
what moves from one build to the next as its code is laid out. A
compiled part holds what it held, or 64 KiB more or less from one run
of all parts to the next (`list-items.php` 212 and 276 KiB,
`nested-arrays.php` 286 and 262 KiB, `array-copies.php` 224 and 288
KiB). Nothing is kept that was not: the copy written over is the array
the variable held.

What changed, by instructions a turn of `array-copies.php` (PHP: 3,198):

| | Interpreter mode | Compiler mode |
|---|---|---|
| Story 3 with improvement 18.2 | 2,565 | 1,430 |
| `change_copy`'s body copied where it is called, its array moved to the variable; two lists compared place by place | 1,776 | 926 |
| The changed copy written over the array the variable holds | 1,168 | 601 |
| Whole numbers compared eight places at a time, with no jump on what they hold | 1,245 | 686 |

The last step runs more instructions and takes less time: where two
lists first differ depends on a random number, and the processor guessed
it wrong in most turns (6.6 ms of the compiled part's 36.1 ms; with one
value in every turn it took 29.5 ms). Compiled, the part went from 36.1
to 31.0 ms; interpreted it stayed at 62.2 ms.

The parts of epics 14, 15 and 17 were run with the build before and the
build after, 6 rounds each: none moved by more than 1.4 points of PHP's
time in either mode, but `print-values.php` interpreted (13.2% to
11.3%). A write through a name that may warn (`$$name[...] = value`
with an array or `NAN` as the name) now runs one more step, which
`variables-by-name.php` does not show (47.8% and 47.3% interpreted,
31.1% and 31.4% compiled, both as before on this machine).

#### Epic 18, story 3: an array is a list exactly where PHP's is, for the key `$list[] = ...` takes

A fix, not a round of speed work: after a script took out the last
elements of a list and wrote one back by its key, `$list[] = ...` took
another key than in PHP
([how arrays are kept](06-memory-design.md#an-array)). It changes when
an array is a list and when a table, so every part was measured again,
on Dec 24, 2026 on the same machine (the Xeon, PHP 8.5.13 as `php -n`,
10 rounds, in turn). "Before" is the table above.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `array-copies.php` | 157 ms, 24,378 KiB | 62.2 ms (39.4%), 2,056 KiB | 62.8 ms (40.0%), 2,188 KiB (9.0%) | 31.0 ms (19.7%), 288 KiB | 30.4 ms (19.4%), 292 KiB (1.2%) |
| `array-literals.php` | 203 ms, 24,314 KiB | 91.0 ms (44.8%), 2,062 KiB | 91.6 ms (45.3%), 2,070 KiB (8.5%) | 30.4 ms (15.0%), 230 KiB | 29.9 ms (14.8%), 232 KiB (1.0%) |
| `list-items.php` | 208 ms, 24,266 KiB | 42.8 ms (20.7%), 1,968 KiB | 42.7 ms (20.6%), 2,038 KiB (8.4%) | 22.7 ms (11.0%), 276 KiB | 22.5 ms (10.8%), 280 KiB (1.2%) |
| `table-labels.php` | 164 ms, 24,366 KiB | 74.6 ms (46.9%), 2,126 KiB | 74.0 ms (45.1%), 2,132 KiB (8.7%) | 28.6 ms (18.0%), 220 KiB | 28.6 ms (17.4%), 224 KiB (0.9%) |
| `nested-arrays.php` | 179 ms, 24,298 KiB | 82.5 ms (46.3%), 2,120 KiB | 83.7 ms (46.8%), 2,070 KiB (8.5%) | 40.3 ms (22.6%), 262 KiB | 40.2 ms (22.5%), 236 KiB (1.0%) |
| `key-checks.php` | 139 ms, 24,378 KiB | 62.1 ms (44.6%), 2,070 KiB | 62.6 ms (45.0%), 2,072 KiB (8.5%) | 23.1 ms (16.6%), 216 KiB | 23.5 ms (16.9%), 220 KiB (0.9%) |
| `text-offsets.php` | 226 ms, 24,310 KiB | 90.6 ms (41.3%), 2,048 KiB | 91.8 ms (40.7%), 2,050 KiB (8.4%) | 40.0 ms (18.2%), 214 KiB | 40.4 ms (17.9%), 214 KiB (0.9%) |
| `item-counts.php` | 90.2 ms, 24,362 KiB | 39.2 ms (43.4%), 2,062 KiB | 37.6 ms (41.7%), 2,066 KiB (8.5%) | 16.3 ms (18.0%), 424 KiB | 16.3 ms (18.0%), 424 KiB (1.7%) |
| `script-epic-18.php` | 1,310 ms, 24,408 KiB | 572 ms (43.7%), 2,286 KiB | 572 ms (43.7%), 2,300 KiB (9.4%) | 273 ms (20.8%), 578 KiB | 273 ms (20.9%), 576 KiB (2.4%) |
| `script-overall.php` | 2,248 ms, 24,490 KiB | 1,284 ms (57.3%), 2,300 KiB | 1,276 ms (56.8%), 2,302 KiB (9.4%) | 604 ms (27.0%), 668 KiB | 595 ms (26.5%), 668 KiB (2.7%) |

No part moved by more than the spread of the runs (1.3 ms at most), and
every part of epic 18 and `script-epic-18.php` are below their goals in
both modes, as before; `script-overall.php`'s limits are checked in CI,
as said above.

Memory: nothing more is held. The room PHP has for a list is kept in
one byte of the array's header that was spare, and only when a list
that had more than 8 places is made shorter. `array-copies.php` holds
130 KiB more in interpreter mode in this run and `nested-arrays.php`
50 KiB less; a part moves by that much from one build to the next as
its code is laid out (the table above says the same of the build
before). The code added makes a compiled program's file 1.4 KiB larger
(`keep_small_program` records it).

#### Epic 18, story 3 with epic 19, story 1

Story 3 brought up to date with main once epic 19's first story was in
it. Measured on Dec 24, 2026 on the same machine (the Xeon, PHP 8.5.13
as `php -n`, 10 rounds, in turn).

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `array-copies.php` | 158 ms, 24,246 KiB | 57.3 ms (36.3%), 2,084 KiB (8.6%) | 30.7 ms (19.4%), 224 KiB (0.9%) |
| `array-literals.php` | 203 ms, 24,228 KiB | 94.8 ms (46.6%), 2,076 KiB (8.6%) | 30.6 ms (15.0%), 228 KiB (0.9%) |
| `item-counts.php` | 90.9 ms, 24,342 KiB | 37.5 ms (41.2%), 2,008 KiB (8.2%) | 16.2 ms (17.8%), 426 KiB (1.8%) |
| `key-checks.php` | 140 ms, 24,320 KiB | 62.7 ms (45.0%), 2,078 KiB (8.5%) | 23.2 ms (16.7%), 216 KiB (0.9%) |
| `list-items.php` | 208 ms, 24,224 KiB | 43.7 ms (21.0%), 1,874 KiB (7.7%) | 22.2 ms (10.7%), 212 KiB (0.9%) |
| `nested-arrays.php` | 180 ms, 24,224 KiB | 83.5 ms (46.5%), 2,016 KiB (8.3%) | 40.7 ms (22.7%), 224 KiB (0.9%) |
| `table-labels.php` | 159 ms, 24,238 KiB | 77.5 ms (48.6%), 2,072 KiB (8.5%) | 28.8 ms (18.1%), 218 KiB (0.9%) |
| `text-offsets.php` | 221 ms, 24,346 KiB | 91.3 ms (41.4%), 2,070 KiB (8.5%) | 40.0 ms (18.1%), 212 KiB (0.9%) |
| `script-epic-18.php` | 1,312 ms, 24,344 KiB | 592 ms (45.1%), 2,328 KiB (9.6%) | 274 ms (20.9%), 564 KiB (2.3%) |
| `script-epic-19.php` | 600 ms, 24,344 KiB | 250 ms (41.7%), 2,248 KiB (9.2%) | 86.9 ms (14.5%), 404 KiB (1.7%) |
| `script-overall.php` | 2,505 ms, 24,414 KiB | 1,420 ms (56.7%), 2,364 KiB (9.7%) | 646 ms (25.8%), 628 KiB (2.6%) |
| `default-values.php` | 76.1 ms, 24,216 KiB | 16.8 ms (22.1%), 1,940 KiB (8.0%) | 3.7 ms (4.8%), 144 KiB (0.6%) |
| `found-names.php` | 223 ms, 24,212 KiB | 90.9 ms (40.8%), 2,140 KiB (8.8%) | 37.3 ms (16.7%), 360 KiB (1.5%) |
| `named-arguments.php` | 173 ms, 24,326 KiB | 46.6 ms (26.9%), 2,082 KiB (8.6%) | 22.7 ms (13.1%), 148 KiB (0.6%) |
| `worked-defaults.php` | 111 ms, 24,246 KiB | 51.1 ms (46.1%), 2,076 KiB (8.6%) | 18.1 ms (16.3%), 362 KiB (1.5%) |

Every part of epics 18 and 19 and both epics' scripts are below their
goals. The nearest is `table-labels.php` interpreted, 48.6% where it was
45.1% before epic 19 (whose own table says that part runs 4% more
instructions with it): 1.4 points from the goal, which is less than runs
on this machine move by, so it is to be watched. `script-overall.php` is
over 50% and 25% on this machine as before (56.8% and 26.5% before the
merge); its limits are checked in CI.

#### Epic 18, story 4 after improvement 18.2: `foreach` and the array's own pointer

Story 4 made the turns of `script-epic-18.php` those of a `foreach`
over a list of 100 values from `rand()`, made anew for each pass, gave
each turn a `foreach` over a small array and `next`, `end` and `key`,
and added three parts: `foreach-lists.php`, `foreach-tables.php` and
`array-pointers.php`. Measured on Dec 24, 2026 on the same machine (the
Xeon, PHP 8.5.13 as `php -n`, 10 rounds, in turn). "Before" is story 4
brought up to date with main (improvement 18.2, story 3 and epic 19's
first story) and nothing else.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `foreach-lists.php` | 33.4 ms, 24,324 KiB | 31.3 ms (**93.4%**), 1,960 KiB | 13.2 ms (39.3%), 2,082 KiB (8.6%) | 9.2 ms (**27.6%**), 224 KiB | 6.2 ms (18.7%), 228 KiB (0.9%) |
| `foreach-tables.php` | 144 ms, 24,272 KiB | 144 ms (**99.6%**), 2,018 KiB | 48.1 ms (33.3%), 2,072 KiB (8.5%) | 43.0 ms (**29.8%**), 220 KiB | 30.6 ms (21.2%), 220 KiB (0.9%) |
| `array-pointers.php` | 181 ms, 24,232 KiB | 150 ms (**82.7%**), 1,956 KiB | 59.4 ms (32.8%), 2,140 KiB (8.8%) | 45.3 ms (24.9%), 228 KiB | 21.4 ms (11.8%), 292 KiB (1.2%) |
| `array-copies.php` | 158 ms, 24,300 KiB | 56.7 ms (35.7%), 2,092 KiB | 58.3 ms (36.8%), 2,088 KiB (8.6%) | 31.2 ms (19.6%), 294 KiB | 31.4 ms (19.8%), 296 KiB (1.2%) |
| `array-literals.php` | 204 ms, 24,210 KiB | 95.2 ms (46.8%), 1,952 KiB | 93.5 ms (45.8%), 2,016 KiB (8.3%) | 30.6 ms (15.1%), 232 KiB | 30.7 ms (15.0%), 300 KiB (1.2%) |
| `list-items.php` | 208 ms, 24,282 KiB | 44.0 ms (21.1%), 1,884 KiB | 44.3 ms (21.3%), 1,940 KiB (8.0%) | 22.3 ms (10.7%), 280 KiB | 22.2 ms (10.7%), 280 KiB (1.2%) |
| `table-labels.php` | 160 ms, 24,264 KiB | 78.3 ms (48.9%), 2,140 KiB | 77.4 ms (48.5%), 2,076 KiB (8.6%) | 28.8 ms (18.0%), 226 KiB | 28.6 ms (17.9%), 226 KiB (0.9%) |
| `nested-arrays.php` | 179 ms, 24,240 KiB | 89.3 ms (49.7%), 2,052 KiB | 90.8 ms (**50.8%**), 2,086 KiB (8.6%) | 40.9 ms (22.8%), 230 KiB | 40.8 ms (22.8%), 294 KiB (1.2%) |
| `key-checks.php` | 140 ms, 24,290 KiB | 63.0 ms (45.1%), 2,044 KiB | 64.9 ms (46.5%), 2,140 KiB (8.8%) | 23.4 ms (16.7%), 220 KiB | 23.3 ms (16.7%), 224 KiB (0.9%) |
| `text-offsets.php` | 220 ms, 24,356 KiB | 91.8 ms (41.6%), 2,080 KiB | 91.2 ms (41.4%), 2,136 KiB (8.8%) | 40.0 ms (18.1%), 216 KiB | 39.9 ms (18.1%), 216 KiB (0.9%) |
| `item-counts.php` | 90.0 ms, 24,268 KiB | 37.9 ms (41.3%), 2,016 KiB | 38.7 ms (43.0%), 1,944 KiB (8.0%) | 16.6 ms (18.1%), 424 KiB | 16.3 ms (18.2%), 424 KiB (1.7%) |
| `script-epic-18.php` | 1,452 ms, 24,340 KiB | 951 ms (**65.4%**), 2,420 KiB | 653 ms (44.9%), 2,392 KiB (9.8%) | 378 ms (**26.0%**), 644 KiB | 323 ms (22.3%), 644 KiB (2.6%) |
| `script-overall.php` | 2,656 ms, 24,382 KiB | 1,543 ms (58.5%), 2,420 KiB | 1,542 ms (58.0%), 2,520 KiB (10.3%) | 715 ms (27.1%), 696 KiB | 694 ms (26.1%), 694 KiB (2.8%) |

Story 4's three parts and `script-epic-18.php` are below their goals in
both modes. One part is not, and it is listed as missed until it has
room: **`nested-arrays.php` interpreted, 50.8%** in this run. Its code
is not story 4's, and what it measures has not changed: in 15 more
rounds of that part with four builds in turn it took 49.3% with main's
build, 50.1% with story 4 as it was brought up to date, and 50.1% and
50.7% with two builds of this work, which run 5% fewer instructions for
it than main's (1,717 against 1,796 a turn). The part sits at its limit
on main too, and moves by a point from one build to the next as the
loop of numbers, which grew by story 4's steps, is laid out. The
nearest after it is `table-labels.php` interpreted (48.5%, 48.9%
before). `script-overall.php` is over 50% and 25% on this machine, as
before story 4 and as on main; its limits are checked in CI, where PHP
takes 4.8 s for it and main's nphp 28.8% and 13.5% of that.

With main merged in again (epic 19, story 6), the same day, 10 rounds:
`script-epic-18.php` 663 ms of PHP's 1,454 (45.6%) with 2,540 KiB
(10.4%) interpreted and 327 ms (22.5%) with 646 KiB (2.6%) compiled;
`nested-arrays.php` 90.2 ms of 179 (**50.3%**) and 40.7 ms (22.7%);
`table-labels.php` 78.5 ms of 160 (49.2%) and 29.2 ms (18.3%);
`key-checks.php` 66.3 ms of 140 (47.3%); story 4's three parts 38.3%
and 18.7%, 33.5% and 21.2%, 33.0% and 11.9%; `script-epic-19.php`
310 ms of 755 (41.0%) and 121 ms (16.0%), and its six parts between
24.1% and 46.4% interpreted and 4.7% and 17.5% compiled;
`script-overall.php` 1,574 ms of 2,690 (58.5%) and 695 ms (25.8%). No
part holds more than 9.2% of PHP's memory interpreted or 1.8% compiled.

Memory: nothing is kept that was not, and there is no cache. The steps
added make nphp's file 49 KiB larger than story 4's was (6,338 KiB),
and a compiled program's 4.8 KiB larger than main's (230.2 KiB for the
smallest; `keep_small_program` records it). A part holds what it held,
or 60 to 100 KiB more or less from one run of all parts to the next, as
in the tables above (`array-pointers.php` 1,956 and 2,140 KiB
interpreted, `item-counts.php` 2,016 and 1,944 KiB).

CI's comparison check found what this machine does not show:
`script-epic-15.php` compiled held 2,487 KiB there, 10.1% of PHP's
(main: 2,445 KiB, 9.9%). In CI everything a compiled program maps to run
counts as held (why is below, with story 2 of epic 19): its three pieces
and the 408 KiB of its own memory are 2,444 KiB for main's program and
2,488 KiB for story 4's, and CI measured 2,445 and 2,487. This machine
counts only the pages near those the program ran (1,284 to 1,732 KiB for
the same programs, by where the code it runs lies). So in CI a program with
`eval` holds the whole piece with the interpreter, and each KiB a story
adds to that piece is a KiB of memory; story 4 added 37.7 KiB. The
piece carried 30.9 KiB of sorting that nothing needed: three maps were
filled with `collect`, which sorts its pairs first, with a sort of its
own for each kind of pair. They are filled with `extend` now, one
`insert` each. The piece is 1,492 KiB (1,534 before, 1,497 on main),
`script-epic-15.php`'s program 2,036 KiB (2,078 before, 2,033 on main)
and what it maps and holds 2,448 KiB, where the limit is about 2,469:
21 KiB of room, which the next story that adds to the interpreter will
need again. `keep_eval_program` holds the size of a small program with
`eval` (1,976 KiB). With that build `script-epic-15.php` takes 705 ms
of PHP's 3,182 compiled (22.2%) and 722 ms interpreted (22.7%),
`eval-code.php` 349 ms of 1,350 (25.9%) and 273 ms (20.2%), as before. Tried and left: the whole piece built at `opt-level=2` (80 KiB
less, but code from `eval` 9% slower: `script-epic-15.php` compiled
24.5% of PHP's time for 22.3%, `eval-code.php` 29.1% for 26.6%), at
`opt-level=s` (430 KiB less; 28.5% and 39.2%), and with no loops
vectorized or fewer unrolled (5 to 20 KiB less).

Story 2 of epic 19 did need it: its piece was 1,580 KiB, and
`script-epic-15.php` compiled held 2,530 KiB in CI, 10.2%.

**Why CI counts more.** It isn't Linux: with the kernel of CI's machines
(7.0.0-1020-azure) in a virtual machine, that program holds 1,200 KiB, as
here. On GitHub's machines another program reads the memory of each
program that was just built, within 20 ms of its start: all that it maps
to run, and only that. The maps fill from the first to the last, also
those of pieces the program runs nothing of, while its own page faults
stay at 24; `sleep` isn't read, nphp is. What was read counts as held by
the program (`VmHWM`). A program in the virtual machine that reads the
same way gives 2,524 KiB, where CI measured 2,536. So CI's memory for a
compiled program is its code, whole, with what it holds of the rest.

What the story did about it:

- The constant data of the pieces for names, for types and for `eval` is
  mapped apart from their code, only to be read, not to be run
  (`create_linker_script` in `build.rs`): 262 KiB of a program with
  `eval`. `keep_eval_program` checks it, and holds the code to less than
  1,900 KiB. `script-epic-15.php` uses nearly all of that data, so it
  gains little; a program that uses less of it holds less.
- A text `eval` keeps takes 24 bytes and one block for its characters and
  numbers, where it took 40 bytes and two blocks: 130 KiB less for the
  2,002 texts of `script-epic-15.php`, on every machine.
- The lists of PHP's names (39 KiB) are once in a program, not in the
  piece for names and in the one for `eval` (`src/name_lists.rs`).

`script-epic-15.php` compiled holds 1,240 KiB here (1,312 before these),
and 2,400 KiB when it is read as in CI (2,556 before): 69 KiB of room
below the limit there.

After epic 18's story 5 was merged, `script-epic-12-include.php` compiled
held 2,752 KiB in CI, 11.1%. It ends after 1 to 3 ms, so it depends on the
machine how much the other program reads of it: it held 2,028 KiB there
one build before. Read whole, it held 2,592 KiB here, and main's 2,544.
Two more changes:

- `used_runtime_functions.txt` names every function of the pieces now, and
  `build.rs` has the compiler make those no measured script runs small and
  not fast (`minsize`, by `-forceattrs-csv-path`): a third of the code of
  the piece for `eval` was theirs. They start on 16 bytes, not on 64.
- The constant data of the runtime every program carries, and the
  program's own, are mapped apart from the code too.

| Compiled, KiB | alone before | after | read whole before | after |
|---|---:|---:|---:|---:|
| `script-epic-12-include.php` | 2,060 | 1,700 | 2,592 | 2,352 |
| `script-epic-15.php` | | | 2,372 | 2,136 |
| `script-epic-18.php` | 572 | 556 | 680 | 652 |
| `script-web.php` | 196 | 128 | 256 | 224 |

Which functions are made small changes which functions there are, so the
list fits the build it was measured in and not quite the next one. After a
large change it is measured twice, with a build between
(`write_used_functions.py`): `script-epic-12-include.php` held 1,864 KiB
alone after once and 1,724 after twice (epic 34, story 1).

How much of a program's file Linux maps, and so how much it holds "alone",
also depends on how the file is in its cache: the same program held 1,360
to 2,350 KiB here. The last is all of it, as in CI. The functions made small
are now one right after the other, not each on 16 bytes: 8 KiB less.

No measured script takes longer. `keep_eval_program` holds the code of a
small program with `eval` to less than 1,650 KiB now. Tried and left: the whole piece with
shorter functions only put into others (`-inline-threshold=75`): 210 KiB
less, but `eval-code.php` compiled took 21% longer, and 10% at 160.

What changed, by instructions a turn (PHP: 2,157 for
`foreach-tables.php`, 2,944 for `array-pointers.php`, 20,654 for
`script-epic-18.php`):

| | `foreach-tables.php` | `array-pointers.php` | `script-epic-18.php` |
|---|---|---|---|
| Interpreter mode, story 4 up to date with main | 3,072 | 3,231 | 16,388 |
| Interpreter mode, after | 1,096 | 1,349 | 11,942 |
| Compiler mode, story 4 up to date with main | 772 | 1,045 | 6,083 |
| Compiler mode, after | 565 | 496 | 5,316 |

In interpreter mode:

- the step to a `foreach`'s next element and the start of the walk are
  steps of the loop of numbers, and the six functions of the pointer
  too, which read a whole number where it is;
- a turn that only adds its values or keys to a total, with or without
  a count and a `break` on a limit, runs all its turns over a list of
  whole numbers in one step (`foreach-lists.php`: 93.4% to 39.3%);
- the walk is joined with the `+=` before it and with the comparison of
  the key after it (`if ($key === 7)`, `=== 'name'`), and a loop that is
  those two steps and nothing else runs from its start in one call,
  with no array held for the walk (`foreach-tables.php`: 99.6% to
  33.3%);
- an array written again in each turn keeps its block whatever its
  pointer was moved to, where it was copied before
  (`array-pointers.php`: 82.7% to 32.8%);
- `$list[] = rand(...)` is one step, which runs the turns of a counting
  loop that is nothing else for as long as the list has room (the list
  each pass of `script-epic-18.php` makes: 154 instructions for each
  value to 96).

In compiled programs:

- the same loop over a list of whole numbers runs in one call of the
  runtime (`foreach-lists.php`: 27.6% to 18.7%);
- a table's key is read in the program's own code, and `=== 'name'` and
  `=== 7` answer there for a value of another type or a string of
  another length, with no call (`foreach-tables.php`: 29.8% to 21.2%);
- the pointer's functions read and move in the program's own code where
  the array has an element in each place and the value is no string and
  no array (`array-pointers.php`: 24.9% to 11.8%).

`script-epic-18.php` went from 65.4% to 44.9% interpreted and from
26.0% to 22.3% compiled. With main's build its script before story 4
takes 44.1% and 21.2% on this machine the same day, so the turns of
story 4 cost what the others do. In CI the runners differ: main's
script was measured at 44.5%, 49.2% and 50.8% interpreted on three of
their processors, so a run of the comparison check can fail there on a
slow one with nothing changed.

#### Epic 18, story 5 after improvement 18.2: arrays taken apart, `...`, and the list of a call's values

Story 5 added three parts: `arrays-apart.php`, `array-spreads.php` and
`rest-arguments.php`, and their lines in `script-epic-18.php`. Measured
on Dec 24, 2026 on the same machine (the Xeon, PHP 8.5.13 as `php -n`,
10 rounds, in turn). "Before" is story 5 brought up to date with main
(improvement 18.2, stories 3 and 4, and epic 19) and nothing else, built
with its own profile and its own order of functions.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `arrays-apart.php` | 263 ms, 24,264 KiB | 295 ms (**112.5%**), 2,200 KiB | 95.2 ms (36.2%), 2,420 KiB (10.0%) | 93.5 ms (**35.7%**), 312 KiB | 36.9 ms (14.0%), 308 KiB (1.3%) |
| `array-spreads.php` | 241 ms, 24,298 KiB | 209 ms (**88.1%**), 2,200 KiB | 90.9 ms (37.8%), 2,220 KiB (9.1%) | 138 ms (**58.2%**), 296 KiB | 27.7 ms (11.5%), 300 KiB (1.2%) |
| `rest-arguments.php` | 229 ms, 24,346 KiB | 322 ms (**140.8%**), 2,400 KiB | 80.2 ms (35.0%), 2,366 KiB (9.7%) | 154 ms (**67.3%**), 504 KiB | 29.3 ms (12.8%), 436 KiB (1.8%) |
| `array-copies.php` | 159 ms, 24,296 KiB | 58.4 ms (36.6%), 2,260 KiB | 58.2 ms (36.5%), 2,344 KiB (9.6%) | 32.1 ms (20.1%), 300 KiB | 31.6 ms (19.8%), 300 KiB (1.2%) |
| `array-literals.php` | 205 ms, 24,260 KiB | 95.9 ms (46.8%), 2,268 KiB | 93.4 ms (45.5%), 2,408 KiB (9.9%) | 31.1 ms (15.2%), 308 KiB | 30.3 ms (14.8%), 304 KiB (1.3%) |
| `array-pointers.php` | 184 ms, 24,280 KiB | 67.4 ms (36.9%), 2,386 KiB | 67.8 ms (36.9%), 2,418 KiB (10.0%) | 21.8 ms (11.9%), 300 KiB | 21.8 ms (11.9%), 300 KiB (1.2%) |
| `foreach-lists.php` | 35.4 ms, 24,316 KiB | 13.0 ms (38.6%), 2,252 KiB | 13.1 ms (37.1%), 2,338 KiB (9.6%) | 6.4 ms (19.0%), 232 KiB | 6.4 ms (18.1%), 232 KiB (1.0%) |
| `foreach-tables.php` | 145 ms, 24,390 KiB | 56.3 ms (39.0%), 2,304 KiB | 55.8 ms (38.5%), 2,336 KiB (9.6%) | 30.9 ms (21.4%), 224 KiB | 30.6 ms (21.1%), 224 KiB (0.9%) |
| `item-counts.php` | 91.9 ms, 24,370 KiB | 38.8 ms (42.5%), 2,240 KiB | 38.3 ms (41.7%), 2,202 KiB (9.0%) | 16.6 ms (18.2%), 424 KiB | 16.6 ms (18.1%), 428 KiB (1.8%) |
| `key-checks.php` | 141 ms, 24,316 KiB | 67.0 ms (47.3%), 2,188 KiB | 65.8 ms (46.7%), 2,340 KiB (9.6%) | 23.4 ms (16.5%), 232 KiB | 23.4 ms (16.6%), 232 KiB (1.0%) |
| `list-items.php` | 210 ms, 24,312 KiB | 45.0 ms (21.4%), 2,184 KiB | 44.3 ms (21.1%), 2,204 KiB (9.1%) | 22.4 ms (10.7%), 288 KiB | 22.5 ms (10.7%), 292 KiB (1.2%) |
| `nested-arrays.php` | 181 ms, 24,266 KiB | 92.5 ms (**51.2%**), 2,196 KiB | 90.9 ms (**50.3%**), 2,286 KiB (9.4%) | 40.9 ms (22.6%), 230 KiB | 40.9 ms (22.6%), 236 KiB (1.0%) |
| `table-labels.php` | 161 ms, 24,290 KiB | 79.6 ms (49.0%), 2,324 KiB | 78.5 ms (48.7%), 2,420 KiB (10.0%) | 29.8 ms (18.3%), 230 KiB | 29.7 ms (18.4%), 230 KiB (0.9%) |
| `text-offsets.php` | 225 ms, 24,354 KiB | 92.6 ms (41.5%), 2,262 KiB | 95.7 ms (42.5%), 2,418 KiB (9.9%) | 40.9 ms (18.3%), 220 KiB | 41.1 ms (18.2%), 220 KiB (0.9%) |
| `script-epic-18.php` | 1,640 ms, 24,444 KiB | 1,007 ms (**61.3%**), 2,530 KiB | 730 ms (44.5%), 2,690 KiB (11.0%) | 488 ms (**29.7%**), 648 KiB | 354 ms (21.6%), 648 KiB (2.7%) |
| `script-overall.php` | 2,794 ms, 24,524 KiB | 1,574 ms (56.2%), 2,668 KiB | 1,564 ms (56.0%), 2,750 KiB (11.2%) | 708 ms (25.3%), 766 KiB | 701 ms (25.1%), 772 KiB (3.1%) |

Story 5's three parts and `script-epic-18.php` are below their goals in
both modes. One part is not, as on main, and stays listed as missed:
**`nested-arrays.php` interpreted, 50.3%** in this run (51.2% before,
50.8% and 51.0% in story 4's runs). Its code is not story 5's.
`script-overall.php` is over 50% and 25% on this machine, as before and
as on main; its limits are checked in CI, whose PHP takes far longer
for it.

**The build that is pushed**, measured again the same day (10 rounds):
it has main merged in once more (epic 34, stories 1 and 2), `(int)` back
among the steps of the loop of numbers (story 5 had made it a step of
arrays, which leaves that loop for a number with a fraction:
`value-casts.php` took 76% of PHP's time interpreted, and takes 35.4%
again, 85.2 ms of 241; `whole_casts_in_loops.php` holds what PHP
prints), and the maps described below.

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `arrays-apart.php` | 264 ms, 24,292 KiB | 97.9 ms (37.1%), 2,172 KiB (8.9%) | 36.9 ms (14.0%), 308 KiB (1.3%) |
| `array-spreads.php` | 238 ms, 24,328 KiB | 91.9 ms (38.7%), 2,106 KiB (8.7%) | 27.6 ms (11.6%), 300 KiB (1.2%) |
| `rest-arguments.php` | 227 ms, 24,392 KiB | 79.8 ms (35.2%), 2,312 KiB (9.5%) | 29.1 ms (12.8%), 436 KiB (1.8%) |
| `array-copies.php` | 158 ms, 24,350 KiB | 57.8 ms (36.6%), 2,100 KiB (8.6%) | 31.6 ms (20.0%), 300 KiB (1.2%) |
| `array-literals.php` | 204 ms, 24,308 KiB | 93.1 ms (45.7%), 2,176 KiB (9.0%) | 30.1 ms (14.8%), 304 KiB (1.3%) |
| `array-pointers.php` | 181 ms, 24,256 KiB | 66.3 ms (36.6%), 2,236 KiB (9.2%) | 21.5 ms (11.9%), 308 KiB (1.3%) |
| `foreach-lists.php` | 34.4 ms, 24,364 KiB | 12.9 ms (37.6%), 2,090 KiB (8.6%) | 6.3 ms (18.2%), 232 KiB (1.0%) |
| `foreach-tables.php` | 145 ms, 24,348 KiB | 55.6 ms (38.4%), 2,148 KiB (8.8%) | 30.6 ms (21.1%), 228 KiB (0.9%) |
| `item-counts.php` | 90.8 ms, 24,348 KiB | 39.0 ms (43.0%), 2,032 KiB (8.3%) | 16.5 ms (18.2%), 424 KiB (1.7%) |
| `key-checks.php` | 140 ms, 24,354 KiB | 66.7 ms (47.8%), 2,222 KiB (9.1%) | 23.3 ms (16.7%), 224 KiB (0.9%) |
| `list-items.php` | 209 ms, 24,218 KiB | 44.6 ms (21.3%), 1,962 KiB (8.1%) | 22.4 ms (10.7%), 290 KiB (1.2%) |
| `nested-arrays.php` | 180 ms, 24,282 KiB | 91.2 ms (**50.8%**), 2,164 KiB (8.9%) | 40.7 ms (22.7%), 232 KiB (1.0%) |
| `table-labels.php` | 160 ms, 24,314 KiB | 77.9 ms (48.7%), 2,176 KiB (8.9%) | 29.5 ms (18.4%), 232 KiB (1.0%) |
| `text-offsets.php` | 221 ms, 24,370 KiB | 91.8 ms (41.6%), 2,300 KiB (9.4%) | 40.4 ms (18.3%), 220 KiB (0.9%) |
| `script-epic-18.php` | 1,634 ms, 24,458 KiB | 740 ms (45.3%), 2,512 KiB (10.3%) | 356 ms (21.8%), 652 KiB (2.7%) |
| `script-epic-17.php` | 1,987 ms, 24,496 KiB | 787 ms (39.6%), 2,548 KiB (10.4%) | 301 ms (15.1%), 692 KiB (2.8%) |
| `script-epic-19.php` | 760 ms, 24,430 KiB | 300 ms (39.5%), 2,376 KiB (9.7%) | 122 ms (16.1%), 458 KiB (1.9%) |
| `script-overall.php` | 2,809 ms, 24,512 KiB | 1,606 ms (57.2%), 2,634 KiB (10.7%) | 707 ms (25.2%), 770 KiB (3.1%) |

`nested-arrays.php` interpreted is the one goal missed, 50.8% here.
`table-labels.php` (48.7%) and `key-checks.php` (47.8%) interpreted are
below theirs by less than runs on this machine move, as on main.

**Interpreter mode holds about 160 KiB more than main's build** for
any script: an empty one 1,668 KiB with the build that is pushed
against 1,504 KiB with main's, and the parts 1,960 to 2,310 KiB. That
came with story 5 brought up to date (1,768 KiB before this work).
An empty script runs as many pages of nphp's code with either build
(480 KiB of it with main's, 496 KiB here, counted page by page), but
Linux maps a file 64 KiB at a time, and those pages lie in 31 such
pieces here against 28: where the linker puts a few functions and
tables of the C library decides it. It is 8.1 to 9.5% of PHP's memory
against a goal of 20%, and is not chased further here.

What was slow. Each of the three parts made arrays only to read them at
once, and ran in interpreter mode's general loop, one step at a time,
because of them:

- `[$tens, $ones] = split_number($number)` called the function (its
  body made an array, so it was not copied into the call), made the
  array, read each element out with a step of its own and let go of the
  array: 6,689 instructions a turn of `arrays-apart.php`, 3,183 of them
  in the general loop;
- `[...$first_list, $turn_index, ...$second_list]` walked both lists to
  add their elements one by one, and `[...$usual_map, ...$given_map]`
  looked each key up;
- `add_rest($first, $second, 3)` made a list of two values for
  `...$rest_items` in each call, and `subtract_pair(...$number_pair)`
  took the pair apart to pass its values.

What changed (the instructions both modes share, in
`script_bytecode.rs`; no step and no routine of the runtime was added):

- **An array is known right after the script writes it**
  (`KnownArray`). After `$first_list = [$first_number, 2, 3];` the next
  statements read `$first_list[0]` from `$first_number`, know
  `count($first_list)`, write `[...$first_list, $turn_index,
  ...$second_list]` as the array of six values it is, and call
  `subtract_pair(...$number_pair)` as `subtract_pair($first_number,
  $second_number)`, whose body is then copied. The array itself is made
  as written. It is forgotten at the first instruction that changes it
  or a variable an element came from, at any jump, call, `include`,
  `eval` or write by a name, at every `if`, loop, `switch` and label,
  and after 96 instructions. `array-spreads.php` makes three arrays a
  turn in place of six walks: 88.1% to 37.8% interpreted, 58.2% to
  11.5% compiled.
- **A body that makes an array and gives it back is copied into its
  call**, and where a list takes that array apart at once, each value
  goes into its variable as it is worked out, with no array made
  (`pass_built_elements`). `[$tens, $ones] = split_number($number)` is
  four steps of numbers. A list inside a list written with an array in
  its place is taken apart the same way. `arrays-apart.php`: 112.5% to
  36.2% interpreted, 35.7% to 14.0% compiled.
- **A body with `...$rest` or `func_get_args()` that only reads the
  list by numbers and counts it is copied**, each read taking the value
  from where the call has it (`ListedArguments`).
  `rest-arguments.php`: 140.8% to 35.0% interpreted, 67.3% to 12.8%
  compiled. Its `call_user_func_array('subtract_pair', $number_pair)`
  is still a call found by its name.

Each has its limits in the overview ("What makes calls cheaper"), and
`known_arrays.php`, `built_arrays.php` and `listed_values.php` in
`comparison/same_output` hold what PHP prints for each way the
knowledge must be dropped: an element's variable changed, `unset`,
`++`, a write to the array, a jump, a loop, `eval`, a write by a name,
the same statement changing a variable after reading an element, a
target that is also a source, a key the array lacks.

**A program with `eval` is smaller than on main, and `eval` a little
slower.** On CI's machines everything a compiled program maps of its
file counts as held, so each KiB of the runtime's piece for `eval` is a
KiB of memory there, and `script-epic-15.php` compiled had 21 KiB of
room under its limit on main. Story 5 brought up to date added 57 KiB
to the piece (1,537 KiB against 1,492). Two things took 76 KiB away:

- the runtime's maps by name were tree maps, with some 4 KiB of code
  for each kind of key and value: 59 KiB. A map is a list of its
  entries now, a new one at the end, with their places kept in the
  order of the keys in short lists of at most 48 (`sorted_map` in
  `script_program.rs`). The code that keeps that order knows no key and
  no value, so a program has it once. nphp itself keeps its hash maps;
- three messages for cases that can't happen and one for a failure with
  no message printed the instruction, the expression or the failure
  with `{:?}`, which brought the code that prints each of them: 17 KiB.

The piece is 1,463 KiB with this work's own code in it,
`script-epic-15.php`'s program 2,019 KiB (2,036 on main) and a small
program with `eval` 1,959 KiB (1,976 on main; `keep_eval_program`). A
program with no `eval` carries story 5's own routines: 235.2 KiB for
the smallest, 5 KiB more than on main (`keep_small_program`).

**This trades time for memory**, and memory matters most: each key
that is compared is a call now, and a map takes three blocks of memory
where a tree took one. `eval-code.php` compiled takes 361 ms of PHP's
1,339 (26.9%) against 344 ms of
1,342 (25.6%) with main's build, 7 rounds each, and runs 2.0% more
instructions (131.8 million for 20,000 turns against 129.2 million);
`script-epic-15.php` compiled takes 710 ms of 3,191 (22.3%) against
704 ms of 3,205 (22.0%). Both stay below their goals (30% and 25%).
With the build that is pushed, 10 rounds: `eval-code.php` compiled 364
ms of 1,344 (27.0%) with 1,596 KiB (6.6%), interpreted 275 ms (20.4%);
`script-epic-15.php` compiled 713 ms of 3,178 (22.5%) with 1,778 KiB
(7.3%), interpreted 726 ms (22.9%).
A program that makes 300,000 functions with `eval`, one in each turn,
takes 1.4 s against 1.0 s (PHP takes 0.24 s, and nphp interpreted
1.2 s: what a function from `eval` costs is from before this story).
One list in the order of its keys, tried first, was as fast as the
tree and 10 KiB smaller still, but moved every entry after a new one:
the 300,000 functions ran past the time limit of
`hostile_input_test`. `many_names_from_eval.php` in
`comparison/same_output` has 400 names of each kind, made in no order
and taken out again.

#### Epic 18, story 6 after improvement 18.2: names and arrays

Story 6 added four parts: `global-keys.php`, `compact-names.php`,
`extract-values.php` and `file-lists.php`, and their lines in
`script-epic-18.php`. Measured on Dec 24 and 25, 2026 on the same
machine (the Xeon, PHP 8.5.13 as `php -n`, 10 rounds, in turn). "Before"
is story 6 brought up to date with main (story 5 and what came with it)
and nothing else, built with its own profile and its own order of
functions; "after" has main with story 2 of epic 19 (types) merged into
it, measured on Dec 25.

| Part | PHP | Interpreter mode, before | Interpreter mode, after | Compiler mode, before | Compiler mode, after |
|---|---|---|---|---|---|
| `global-keys.php` | 92.1 ms, 24,396 KiB | 189 ms (**204.2%**), 2,394 KiB (10.2%) | 29.8 ms (32.4%), 2,624 KiB (10.8%) | 64.0 ms (**69.1%**), 424 KiB (1.8%) | 10.9 ms (11.8%), 448 KiB (1.8%) |
| `compact-names.php` | 231 ms, 24,370 KiB | 284 ms (**122.0%**), 2,336 KiB (10.0%) | 82.4 ms (35.6%), 2,552 KiB (10.5%) | 178 ms (**76.4%**), 544 KiB (2.3%) | 33.9 ms (14.7%), 228 KiB (0.9%) |
| `extract-values.php` | 258 ms, 24,336 KiB | 472 ms (**182.2%**), 2,214 KiB (9.4%) | 114 ms (44.1%), 2,432 KiB (10.0%) | 422 ms (**162.8%**), 546 KiB (2.3%) | 59.6 ms (23.1%), 448 KiB (1.8%) |
| `file-lists.php` | 75.6 ms, 24,392 KiB | 76.6 ms (**100.7%**), 2,004 KiB (8.6%) | 30.9 ms (40.9%), 2,278 KiB (9.3%) | 41.6 ms (**54.7%**), 540 KiB (2.3%) | 18.5 ms (24.4%), 440 KiB (1.8%) |
| `script-epic-18.php` | 1,636 ms, 24,456 KiB | 738 ms (45.0%), 2,576 KiB (10.9%) | 727 ms (44.4%), 2,792 KiB (11.4%) | 350 ms (21.4%), 714 KiB (3.0%) | 350 ms (21.4%), 592 KiB (2.4%) |

All four were over their time goals in both modes, and are below them
now. The other parts, and the whole scripts, with the same build:

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `array-copies.php` | 157 ms, 24,340 KiB | 58.1 ms (36.9%), 2,428 KiB (10.0%) | 31.9 ms (20.2%), 292 KiB (1.2%) |
| `array-literals.php` | 204 ms, 24,288 KiB | 93.6 ms (45.9%), 2,432 KiB (10.0%) | 30.1 ms (14.8%), 232 KiB (1.0%) |
| `array-pointers.php` | 181 ms, 24,328 KiB | 66.7 ms (36.9%), 2,540 KiB (10.4%) | 22.0 ms (12.2%), 264 KiB (1.1%) |
| `array-spreads.php` | 236 ms, 24,396 KiB | 91.8 ms (38.8%), 2,302 KiB (9.4%) | 28.0 ms (11.9%), 204 KiB (0.8%) |
| `arrays-apart.php` | 263 ms, 24,280 KiB | 98.0 ms (37.3%), 2,558 KiB (10.5%) | 37.4 ms (14.2%), 212 KiB (0.9%) |
| `foreach-lists.php` | 33.4 ms, 24,366 KiB | 13.1 ms (39.2%), 2,224 KiB (9.1%) | 7.4 ms (22.1%), 224 KiB (0.9%) |
| `foreach-tables.php` | 144 ms, 24,380 KiB | 55.6 ms (38.7%), 2,478 KiB (10.2%) | 28.4 ms (19.7%), 188 KiB (0.8%) |
| `item-counts.php` | 90.3 ms, 24,402 KiB | 38.4 ms (42.5%), 2,282 KiB (9.4%) | 16.2 ms (17.9%), 340 KiB (1.4%) |
| `key-checks.php` | 139 ms, 24,392 KiB | 65.6 ms (47.3%), 2,418 KiB (9.9%) | 23.6 ms (17.0%), 220 KiB (0.9%) |
| `list-items.php` | 207 ms, 24,282 KiB | 44.1 ms (21.3%), 2,162 KiB (8.9%) | 23.3 ms (11.2%), 260 KiB (1.1%) |
| `nested-arrays.php` | 178 ms, 24,298 KiB | 83.8 ms (47.0%), 2,494 KiB (10.3%) | 40.3 ms (22.6%), 292 KiB (1.2%) |
| `rest-arguments.php` | 227 ms, 24,400 KiB | 79.0 ms (34.8%), 2,506 KiB (10.3%) | 30.6 ms (13.5%), 384 KiB (1.6%) |
| `table-labels.php` | 159 ms, 24,360 KiB | 71.6 ms (45.1%), 2,496 KiB (10.2%) | 30.2 ms (19.0%), 280 KiB (1.1%) |
| `text-offsets.php` | 220 ms, 24,356 KiB | 91.3 ms (41.6%), 2,544 KiB (10.4%) | 40.2 ms (18.3%), 216 KiB (0.9%) |
| `chosen-functions.php` | 103 ms, 24,232 KiB | 36.5 ms (35.5%), 2,306 KiB (9.5%) | 18.5 ms (18.0%), 348 KiB (1.4%) |
| `conditional-functions.php` | 75.0 ms, 24,276 KiB | 20.8 ms (27.7%), 2,108 KiB (8.7%) | 3.9 ms (5.2%), 338 KiB (1.4%) |
| `converted-values.php` | 165 ms, 24,222 KiB | 68.3 ms (41.4%), 2,490 KiB (10.3%) | 35.0 ms (21.2%), 328 KiB (1.4%) |
| `default-values.php` | 75.7 ms, 24,300 KiB | 17.9 ms (23.6%), 2,284 KiB (9.4%) | 3.8 ms (5.0%), 180 KiB (0.7%) |
| `found-names.php` | 221 ms, 24,316 KiB | 81.5 ms (36.8%), 2,426 KiB (10.0%) | 37.3 ms (16.9%), 332 KiB (1.4%) |
| `named-arguments.php` | 173 ms, 24,330 KiB | 43.5 ms (25.2%), 2,300 KiB (9.5%) | 22.6 ms (13.1%), 188 KiB (0.8%) |
| `strict-types.php` | 104 ms, 24,208 KiB | 51.6 ms (49.5%), 2,366 KiB (9.8%) | 24.1 ms (23.1%), 388 KiB (1.6%) |
| `typed-parameters.php` | 201 ms, 24,322 KiB | 83.7 ms (41.5%), 2,292 KiB (9.4%) | 31.3 ms (15.6%), 196 KiB (0.8%) |
| `typed-returns.php` | 113 ms, 24,288 KiB | 54.0 ms (47.6%), 2,300 KiB (9.5%) | 21.8 ms (19.2%), 200 KiB (0.8%) |
| `worked-defaults.php` | 110 ms, 24,384 KiB | 51.3 ms (46.6%), 2,430 KiB (10.0%) | 18.1 ms (16.4%), 364 KiB (1.5%) |
| `calls-by-name.php` | 208 ms, 24,224 KiB | 93.3 ms (44.8%), 2,300 KiB (9.5%) | 56.6 ms (**27.1%**), 406 KiB (1.7%) |
| `defined-constants.php` | 182 ms, 24,222 KiB | 98.3 ms (**53.9%**), 2,240 KiB (9.2%) | 53.1 ms (**29.1%**), 404 KiB (1.7%) |
| `echo-values.php` | 903 ms, 24,198 KiB | 80.3 ms (8.9%), 2,236 KiB (9.2%) | 49.7 ms (5.5%), 412 KiB (1.7%) |
| `eval-code.php` | 1,341 ms, 24,280 KiB | 306 ms (22.8%), 2,546 KiB (10.5%) | 367 ms (27.4%), 1,096 KiB (4.5%) |
| `function-checks.php` | 133 ms, 24,312 KiB | 71.1 ms (**53.5%**), 2,104 KiB (8.7%) | 38.7 ms (**29.1%**), 356 KiB (1.5%) |
| `place-constants.php` | 22.4 ms, 24,266 KiB | 8.6 ms (38.2%), 2,048 KiB (8.4%) | 2.6 ms (11.5%), 344 KiB (1.4%) |
| `variables-by-name.php` | 111 ms, 24,310 KiB | 52.5 ms (47.2%), 2,230 KiB (9.2%) | 34.4 ms (**30.9%**), 388 KiB (1.6%) |
| `script-epic-12-include.php` | 10.9 ms, 24,402 KiB | 2.9 ms (26.3%), 3,020 KiB (12.4%) | 0.4 ms (4.0%), 1,632 KiB (6.7%) |
| `script-epic-13.php` | 2,598 ms, 24,536 KiB | 681 ms (26.2%), 2,526 KiB (10.3%) | 387 ms (14.9%), 416 KiB (1.7%) |
| `script-epic-14.php` | 1,373 ms, 24,466 KiB | 388 ms (28.3%), 2,670 KiB (10.9%) | 136 ms (9.9%), 328 KiB (1.3%) |
| `script-epic-15.php` | 3,191 ms, 24,346 KiB | 748 ms (23.4%), 2,770 KiB (11.4%) | 724 ms (22.7%), 1,258 KiB (5.2%) |
| `script-epic-16.php` | 3,314 ms, 24,412 KiB | 1,030 ms (31.1%), 2,642 KiB (10.8%) | 639 ms (19.3%), 520 KiB (2.1%) |
| `script-epic-17.php` | 1,982 ms, 24,470 KiB | 781 ms (39.4%), 2,804 KiB (11.5%) | 293 ms (14.8%), 640 KiB (2.6%) |
| `script-epic-19.php` | 776 ms, 24,440 KiB | 295 ms (38.0%), 2,646 KiB (10.8%) | 123 ms (15.8%), 442 KiB (1.8%) |
| `script-overall.php` | 2,799 ms, 24,480 KiB | 1,612 ms (**57.6%**), 2,830 KiB (11.6%) | 735 ms (**26.2%**), 680 KiB (2.8%) |

Every part of epics 18 and 19 is below its goals in both modes on this
machine, and all memory is. Nearest to 50% interpreted is
`strict-types.php`, at 49.5 to 50% from one build to the next (48.5% on
main): **it is at its limit**, not safely below it. Next are
`typed-returns.php`, `key-checks.php`, `nested-arrays.php` and
`worked-defaults.php`, 2.4 points or more below; `file-lists.php` is
nearest to 25% compiled.

**Over their limits on this machine, as on main**: `script-overall.php`
in both modes, whose limits are checked in CI, where PHP takes far
longer for it; and of epic 15 `defined-constants.php` and
`function-checks.php` in both modes, and `calls-by-name.php` and
`variables-by-name.php` compiled.

Against main (epic 19, story 2), both builds run in turn, on what main
can run: the parts of epics 15, 18 and 19 and the whole scripts take the
same time within 4%, but for these:

| Interpreter mode | main | this story |
|---|---|---|
| `named-arguments.php` | 46.8 ms | 43.7 ms |
| `calls-by-name.php` | 98.2 ms | 93.4 ms |
| `table-labels.php` | 76.7 ms | 72.3 ms |
| `eval-code.php` | 268 ms | 304 ms |
| `script-epic-15.php` | 709 ms | 748 ms |

| Compiler mode | main | this story |
|---|---|---|
| `script-epic-16.php` | 596 ms | 641 ms |
| `script-overall.php` as main has it | 709 ms | 738 ms |

An `eval` in interpreter mode now looks for variables only a name finds
too, which `eval-code.php` and `script-epic-15.php` show. Of the 45 ms of
compiled `script-epic-16.php`, 26 are the price of the smaller piece for
names, below; the rest, and those of `script-overall.php`, which has some
of its lines, are not explained yet. All but `script-overall.php` stay
well below their goals.

What was done:

- **`extract` in one step**, in both modes, for an array in a variable
  with flags and a prefix written in the script. Each place that calls
  it keeps where the first 8 elements of its array go, by the key's own
  string in memory, so the next array made with the same keys is
  neither hashed nor compared. Any array it can't take whole runs as
  written, with PHP's messages.
- **`count(get_defined_vars())`** counts the variables with a value,
  with no array made.
- **`$GLOBALS['text' . $number] += ...`** reads, adds and writes in one
  step with no string made, and a short function with `$GLOBALS` steps
  is copied into its calls.
- **`compact` and `get_defined_vars`** copy an array of the names,
  made once, and fill in the values; `get_included_files` gives the
  same array until one more file is included.
- **A small array** (room for 8 elements) is copied as its bytes are.
- **The interpreter's loop keeps its step in a register.** With the steps
  of this story and of epic 19's types in it, the compiler had no
  register left for the address of the next step and kept it on the
  stack, so each step waited for it to come back from there:
  `found-names.php` took 104 ms against 82 on main, and
  `extract-values.php` 130 against 117 before the merge, with fewer
  instructions than before. The loop has one address now, the running
  step's, and works out the next where a step ends; and the loop itself
  is left out of the build's profile (`write_build_profile.sh`), with
  which the compiler put that one on the stack too: 81.5 and 114 ms.
- **Where the hot functions start** (`hot_functions.txt`): on 32 bytes,
  but for the loop of numbers for arrays, at 48 of its 64 bytes, as
  `item-counts`, `worked-defaults` and `default-values` took 3 to 6%
  longer with the same code elsewhere.

What each of these keeps, and how much, is in the overview's "What nphp
keeps".

**Program size, and memory in CI**: a program with `eval` carries all of
these steps for `eval`'s own interpreter, and was 2,245 KiB with them
(1,959 with story 5). On this machine `script-epic-15.php`'s program held
1,406 KiB, in CI 2,744 KiB, 11.1% of PHP's 24,717: over the 10%. The
cause: GitHub's machines read into memory everything a new program maps
to run, whether it runs or not, and that counts as the program's memory.
So there a program's memory grows with its code, not with what it uses.
The code is smaller now:

- the parts of the piece for `eval` that read and compile code are built
  for size (`optsize`, for the `READING_MODULES` of `build.rs`): they run
  once for each new code, where the steps they make may run a million
  times;
- the pieces for `eval` and for names copy no function to where the code
  seldom runs, and start loops where they fall (`SMALL_PIECE_FLAGS`), and
  the piece for names copies only small functions: PHP's messages and
  settings take about 4% longer compiled for it (`script-epic-16.php`),
  and a program with `eval` is 60 KiB smaller;
- in every compiled program, what makes the room for a long message
  larger is one function, not a copy in each place that writes one
  (`grow_block`): 12 KiB less.

`script-epic-15.php`'s program is 1,897 KiB with it, and main's, without
this story's steps, 1,831. A small program (`list-items.php`) is 239 KiB, where main's is
243.

**Memory given for time**: interpreter mode holds more in the story's
four parts than before, 2,278 to 2,624 KiB against 2,004 to 2,394, and
2,792 against 2,576 in `script-epic-18.php`: most of it is code of
nphp's own that is read now (Linux maps 64 KiB around each page), and
the lists each place keeps are about 130 bytes. All stay far below the
20% goal. Compiled programs hold less than before, but for
`global-keys.php` (448 KiB against 424).

#### `script-epic-18.php` on AMD's Zen 5: room under its limits

CI's machines have different processors. On one of them, the AMD EPYC
9V45 (Zen 5), `script-epic-18.php` was at its limits: interpreted it took
48.0 to 51.9% of PHP's time (limit 50%), compiled 23.4 to 25.1% (25%), so
a pull request could fail there with no change to arrays. PHP is faster on
that processor (1,430 ms, 1,642 on the Xeon), and nphp is not.

CI's own test (`php_comparison_test`, in the comparison image) on three of
those machines, 4 runs of each on each machine, in turn; the average of
the 12 and the lowest and highest share:

| Script | PHP | `main`, interpreted | now | `main`, compiled | now |
|---|---|---|---|---|---|
| `script-epic-18.php` | 1,446 ms | 710 ms, 49.1% (48.1 to **50.3%**) | 640 ms, 44.3% (43.0 to 45.2%) | 347 ms, 24.0% (23.4 to 25.0%) | 332 ms, 23.0% (22.3 to 23.9%) |
| `script-epic-17.php` | 4,700 ms | 551 ms, 11.7% | 529 ms, 11.3% | 227 ms, 4.8% | 214 ms, 4.6% |
| `script-epic-20.php` | 830 ms | 329 ms, 39.4% | 306 ms, 37.0% | 160 ms, 19.2% | 154 ms, 18.7% |

An hour before, on three machines too, the build before the last step below
gave the same: `script-epic-18.php` interpreted from 49.7% (up to 51.9%) to
44.2% (up to 44.9%), compiled from 24.1% (up to 25.1%) to 23.0% (up to
23.4%).

**What is slow there.** The loop of this script is long: a turn runs 2,300
instructions of a compiled program's own and as many of the runtime's, and
the processor keeps fewer decoded than that. The compiled program was
moved in memory by steps, and timed at each place:

- moved by whole pages of 4 KiB, it took as long as before (315 to 323 ms);
- moved by lines of 64 bytes within a page, from 300 to 355 ms, and the
  same place took as long on each machine of that kind.

So the time depends on bits 6 to 11 of the code's addresses, by which that
processor's cache of decoded instructions picks a place. A model of that
cache explains only a third to a half of the differences, so it is not the
whole cause. The machines give no counters to look further. One place says
little: the changes below were judged by the average of 12 to 32 places.
The interpreter too depends on the build: `main` built in CI's image took
5% longer than the same code built on the runner; this one takes as long
in both.

**What was done:**

- **Interpreter mode's loop of numbers** has no index of steps: a step
  holds its slots as the processor addresses them and its jumps as the
  bytes from itself, and the list ends with a step that leaves the loop,
  so nothing is checked between two steps.
- **The runtime of compiled programs is built with a profile of itself**,
  as nphp is, with the parts of a function no measured run took put apart,
  and what one script's loop runs stands together
  (`hot_runtime_functions.txt`).
- **A call of the runtime is one instruction**, not three: each block of
  the script starts with an aligned stack. Small constants take one byte.
- **What the profile had made slower was put right**: the comparison of a
  constant's name is again in the routine that looks for it (compiled
  `defined-constants` had gone from 52 to 58 ms, and is at 52), and what
  only a part's loop runs of the piece for types is on the list too
  (`converted-values` had gone from 35 to 39 ms, and is at 35).

**What was tried and left out:**

- one routine for what the script's code has many times (a key looked for,
  `rand()`), called where it was written out: 2% less time on the EPYC, 3%
  more on Intel's processors;
- the interpreter's functions with their seldom used parts put apart too:
  no faster on the EPYC (`script-epic-12.php` 9% slower), and 650 KiB more
  memory for every script.

The numbers above are from before `main` was merged in with its closures,
references and `eval` (`de5a17a`).

**On the Xeon** (the cloud machine of the sections above), after that merge
and with every profile written again: `main` and this branch in turn, 3
rounds, then PHP and this branch, 5 rounds; the middle runs. Memory is that
of a fresh copy of the program:

| Script | PHP | `main`, interpreted | now | `main`, compiled | now |
|---|---|---|---|---|---|
| `script-epic-12.php` | 922 ms | 304 ms, 2,680 KiB | 241 ms (26.1%), 2,328 KiB | 91 ms, 248 KiB | 90 ms (9.8%), 232 KiB |
| `script-epic-13.php` | 2,588 ms | 624 ms, 3,388 KiB | 606 ms (23.4%), 3,028 KiB | 376 ms, 368 KiB | 341 ms (13.2%), 384 KiB |
| `script-epic-14.php` | 1,377 ms | 356 ms, 3,468 KiB | 330 ms (23.9%), 3,236 KiB | 141 ms, 360 KiB | 129 ms (9.4%), 316 KiB |
| `script-epic-15.php` | 3,153 ms | 834 ms, 3,892 KiB | 833 ms (26.3%), 3,660 KiB | 870 ms, 1,436 KiB | 835 ms (26.4%), 1,360 KiB |
| `script-epic-16.php` | 3,286 ms | 1,103 ms, 3,508 KiB | 1,098 ms (33.3%), 3,212 KiB | 681 ms, 576 KiB | 532 ms (16.2%), 612 KiB |
| `script-epic-17.php` | 1,990 ms | 685 ms, 3,856 KiB | 597 ms (29.9%), 3,564 KiB | 285 ms, 596 KiB | 260 ms (13.0%), 592 KiB |
| `script-epic-18.php` | 1,644 ms | 642 ms, 3,988 KiB | 596 ms (36.3%), 3,564 KiB | 340 ms, 572 KiB | 328 ms (20.0%), 560 KiB |
| `script-epic-19.php` | 1,111 ms | 368 ms, 4,004 KiB | 334 ms (30.1%), 3,708 KiB | 191 ms, 592 KiB | 165 ms (15.0%), 560 KiB |
| `script-epic-20.php` | 1,005 ms | 382 ms, 3,116 KiB | 345 ms (34.4%), 2,892 KiB | 187 ms, 472 KiB | 175 ms (17.5%), 492 KiB |
| `script-epic-21.php` | 5,268 ms | 1,371 ms, 3,756 KiB | 1,333 ms (25.2%), 3,528 KiB | 932 ms, 812 KiB | 864 ms (16.4%), 676 KiB |
| `script-epic-34.php` | 1,117 ms | 488 ms, 2,980 KiB | 488 ms (44.0%), 2,752 KiB | 218 ms, 448 KiB | 212 ms (19.1%), 372 KiB |
| `script-overall.php` | 3,790 ms | 1,818 ms, 4,328 KiB | 1,743 ms (45.9%), 4,036 KiB | 894 ms, 992 KiB | 795 ms (21.0%), 1,048 KiB |

Interpreter mode holds 176 to 424 KiB less here, as the lists of functions
used together fit the code again. In CI, where all of the program's file
counts, that is 40 KiB less to 32 KiB more. Compiled programs hold 136 KiB
less to 96 KiB more here, and 40 KiB less to 12 KiB more in CI.

The parts that gained the most:

| Part | PHP | `main` | now |
|---|---|---|---|
| `echo-values.php`, compiled | 638 ms | 31 ms | 21 ms (3.3%) |
| `script-messages.php`, compiled | 723 ms | 136 ms | 98 ms (13.6%) |
| `whole-operators.php`, interpreted | 79 ms | 36 ms | 26 ms (33.1%) |
| `plus-sums.php`, interpreted | 300 ms | 69 ms | 50 ms (16.6%) |
| `echo-values.php`, compiled | 904 ms | 61 ms | 46 ms (5.1%) |
| `echo-call.php`, compiled | 630 ms | 41 ms | 32 ms (5.0%) |
| `value-choices.php`, interpreted | 134 ms | 60 ms | 47 ms (35.1%) |
| `copied-parameters.php`, interpreted | 51 ms | 19 ms | 15 ms (30.0%) |
| `key-arrays.php`, interpreted | 535 ms | 176 ms | 139 ms (25.9%) |
| `call-names.php`, interpreted | 156 ms | 29 ms | 23 ms (14.8%) |
| `setting-calls.php`, compiled | 749 ms | 174 ms | 138 ms (18.5%) |
| `chosen-functions.php`, interpreted | 103 ms | 45 ms | 36 ms (34.9%) |
| `whole-calls.php`, interpreted | 116 ms | 25 ms | 20 ms (17.5%) |
| `static-variables.php`, interpreted | 108 ms | 21 ms | 17 ms (15.7%) |
| `echo-values.php`, compiled | 1,165 ms | 79 ms | 64 ms (5.5%) |
| `handler-swaps.php`, compiled | 307 ms | 64 ms | 52 ms (17.1%) |
| `error-reporting.php`, compiled | 413 ms | 86 ms | 70 ms (17.0%) |
| `global-variables.php`, interpreted | 158 ms | 27 ms | 22 ms (14.2%) |
| `number-forms.php`, interpreted | 151 ms | 54 ms | 44 ms (29.2%) |
| `found-references.php`, compiled | 176 ms | 44 ms | 36 ms (20.5%) |
| `own-warnings.php`, compiled | 417 ms | 66 ms | 54 ms (12.9%) |
| `for-loops.php`, interpreted | 294 ms | 162 ms | 134 ms (45.5%) |
| `colon-forms.php`, interpreted | 109 ms | 54 ms | 45 ms (40.7%) |
| `foreach-tables.php`, compiled | 144 ms | 36 ms | 30 ms (21.1%) |
| `inner-returns.php`, interpreted | 134 ms | 69 ms | 58 ms (43.0%) |
| `switch-match.php`, interpreted | 109 ms | 51 ms | 43 ms (39.3%) |
| `value-comparisons.php`, compiled | 234 ms | 53 ms | 45 ms (19.1%) |
| `arrow-functions.php`, interpreted | 160 ms | 48 ms | 41 ms (25.7%) |
| `typed-returns.php`, interpreted | 114 ms | 49 ms | 42 ms (37.1%) |
| `column-values.php`, compiled | 472 ms | 113 ms | 97 ms (20.7%) |
| `typed-returns.php`, interpreted | 177 ms | 44 ms | 38 ms (21.4%) |
| `key-checks.php`, interpreted | 139 ms | 59 ms | 51 ms (36.4%) |
| `assign-forms.php`, interpreted | 194 ms | 75 ms | 65 ms (33.7%) |
| `least-greatest.php`, interpreted | 142 ms | 62 ms | 54 ms (38.5%) |
| `loop-jumps.php`, interpreted | 157 ms | 93 ms | 81 ms (51.5%) |
| `whole-division.php`, interpreted | 83 ms | 31 ms | 27 ms (31.9%) |
| `float-numbers.php`, interpreted | 127 ms | 47 ms | 41 ms (32.2%) |
| `while-loops.php`, interpreted | 111 ms | 48 ms | 42 ms (37.3%) |
| `value-counts.php`, compiled | 1,027 ms | 185 ms | 163 ms (15.9%) |
| `function-values.php`, interpreted | 187 ms | 71 ms | 63 ms (33.8%) |
| `item-counts.php`, interpreted | 90 ms | 36 ms | 32 ms (35.6%) |
| `value-casts.php`, interpreted | 242 ms | 74 ms | 66 ms (27.3%) |
| `end-arrays.php`, interpreted | 202 ms | 84 ms | 75 ms (37.2%) |
| `key-lookups.php`, interpreted | 134 ms | 56 ms | 50 ms (38.0%) |
| `worked-defaults.php`, interpreted | 110 ms | 47 ms | 42 ms (38.6%) |
| `converted-values.php`, interpreted | 165 ms | 67 ms | 60 ms (36.0%) |
| `named-arguments.php`, interpreted | 173 ms | 39 ms | 35 ms (19.8%) |

Of the parts that missed a goal `for-loops`, `inner-returns` and
`colon-forms` now meet theirs, and so does `variables-by-name` with what
`main` brought. These still miss, as they do on `main`: interpreted
`defined-constants` (56.8%), `function-checks` (55.4%) and `loop-jumps`
(51.5%); compiled `defined-constants` (28.6%), `function-checks` (28.8%) and
`calls-by-name` (26.7%). `shared-calls`, `eval-code` and `links-in-eval` did
until the short functions called across `eval` ran with no interpreter
([below](#epic-19-stories-3-and-5-functions-with--shared-across-eval)).
Near their limit: compiled `nested-arrays` (24.3%), interpreted
`made-closures` (48.8%).

Slower than on `main`: interpreted `shared-values` (35 to 40 ms) and
`array-literals` (76 to 80), by the order and the profile of the same code;
compiled `function-checks` (36 to 38), `for-loops` (61 to 63), and by about
1 ms `whole-division`, `float-numbers`, `switch-match`, `numeric-strings`,
`list-items`, `number-forms` and `end-values`.

#### Epic 19, stories 1 and 6, with story 3 of epic 18

Story 6 with main merged into it once story 3 of epic 18 (#233) was
there. Measured on Dec 24, 2026 on the Xeon, PHP 8.5.13 as `php -n`, 10
rounds, in turn.

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `conditional-functions.php` | 75.9 ms, 24,232 KiB | 19.8 ms (26.0%), 2,032 KiB (8.4%) | 4.0 ms (5.3%), 292 KiB (1.2%) |
| `chosen-functions.php` | 104 ms, 24,198 KiB | 34.7 ms (33.3%), 1,980 KiB (8.2%) | 18.6 ms (17.9%), 284 KiB (1.2%) |
| `default-values.php` | 77.8 ms, 24,238 KiB | 16.9 ms (21.8%), 1,896 KiB (7.8%) | 3.7 ms (4.7%), 144 KiB (0.6%) |
| `named-arguments.php` | 174 ms, 24,312 KiB | 46.5 ms (26.7%), 2,104 KiB (8.7%) | 23.4 ms (13.5%), 148 KiB (0.6%) |
| `found-names.php` | 223 ms, 24,278 KiB | 90.9 ms (40.8%), 2,096 KiB (8.6%) | 37.0 ms (16.6%), 360 KiB (1.5%) |
| `worked-defaults.php` | 114 ms, 24,322 KiB | 50.8 ms (44.8%), 2,156 KiB (8.9%) | 18.2 ms (16.1%), 360 KiB (1.5%) |
| `script-epic-19.php` | 759 ms, 24,392 KiB | 296 ms (39.0%), 2,236 KiB (9.2%) | 118 ms (15.6%), 444 KiB (1.8%) |
| `script-epic-18.php` | 1,316 ms, 24,314 KiB | 583 ms (44.3%), 2,284 KiB (9.4%) | 273 ms (20.8%), 568 KiB (2.3%) |
| `script-overall.php` | 2,562 ms, 24,392 KiB | 1,414 ms (55.2%), 2,448 KiB (10.0%) | 650 ms (25.4%), 628 KiB (2.6%) |

Every part of epic 19 is below its goals, and so is each of epic 18's
eight with this build: the nearest are `table-labels.php` (48.1%) and
`nested-arrays.php` (46.9%) interpreted, and `nested-arrays.php` (22.6%)
compiled, where story 3 alone had 48.6%, 46.5% and 22.7%.
`script-overall.php` is over 50% and 25% on this machine, as it is on
main (56.7% and 25.8%); its limits are checked in CI, whose PHP takes
four times as long for that script.

#### Epic 19, story 3: references

Measured on Dec 26, 2026, on a cloud machine of 4 processors against PHP
8.5.13 of the pinned image (`php -n`), 5 rounds each. The parts are new;
nphp refused each of them before.

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `foreach` by reference over lists and tables (`reference-loops.php`) | 44.3 ms, 23,396 KiB | 20.5 ms (46.1%), 2,852 KiB (12.2%) | 10.7 ms (24.1%), 296 KiB (1.3%) |
| references to elements, and arrays that hold them (`reference-lists.php`) | 79.5 ms, 23,436 KiB | 24.6 ms (31.0%), 2,784 KiB (11.9%) | 9.3 ms (11.7%), 224 KiB (1.0%) |
| `&` parameters and functions that give a reference (`reference-parameters.php`) | 61.6 ms, 23,360 KiB | 13.0 ms (21.1%), 2,508 KiB (10.7%) | 3.0 ms (4.8%), 184 KiB (0.8%) |
| two names for one value (`shared-values.php`) | 122.6 ms, 23,344 KiB | 54.3 ms (44.3%), 3,104 KiB (13.3%) | 23.1 ms (18.8%), 288 KiB (1.2%) |
| the epic's script (`script-epic-19.php`) | 1,204.9 ms, 23,516 KiB | 407.3 ms (33.8%), 3,436 KiB (14.6%) | 171.9 ms (14.3%), 548 KiB (2.3%) |

`reference-loops.php` compiled is the nearest to its limit: 23.5% to
25.0% from one run to the next.

A script with no `&` takes what it took. The build of `main` before the
story and this one, in turns, on `main`'s own scripts:

| Script | Before | After |
|---|---|---|
| `script-overall.php` interpreted | 2,339.5 ms (48.9%) | 2,335.0 ms (48.9%) |
| `script-overall.php` compiled | 1,465.6 ms (30.7%) | 1,495.1 ms (31.3%) |
| `script-epic-12.php` interpreted | 396.6 ms | 389.7 ms |
| `script-epic-13.php` interpreted | 929.3 ms | 926.5 ms |
| `script-epic-14.php` interpreted | 498.7 ms | 488.0 ms |
| `script-epic-15.php` interpreted | 1,122.4 ms | 1,089.0 ms |
| `script-epic-16.php` interpreted | 1,495.7 ms | 1,497.4 ms |
| `script-epic-17.php` interpreted | 1,011.5 ms | 1,002.8 ms |
| `script-epic-18.php` interpreted | 981.7 ms | 1,012.0 ms |

On this machine's processor both builds miss, by the same, the limits of
`script-overall.php` compiled, `function-checks.php` (55%, 27%),
`defined-constants.php` (51% to 54%, 27%), `loop-jumps.php` (62%
interpreted), and compiled `calls-by-name.php` (28%),
`variables-by-name.php` (29% to 30%) and `extract-values.php` (27%); the
machines of the other tables don't.

What it took for the others to pay nothing. The first builds with
references were up to 18% slower for code that has none:

- **A value read whole just after its parts were written** makes the
  processor wait about as long as a step of the interpreter takes. A
  reference counts its uses out of line, and that call took the value's
  address and could unwind, so the compiler kept every value on the stack
  in case. Counting now gets the block's address in a register and never
  unwinds, the type is the first byte of a value (`#[repr(u8)]`), and the
  `put_` ways of `ScriptValue` write its two halves from registers and
  let go of the old value last. `extract-values.php`, the worst, waited
  at 6 places in each turn.
- **Compiled code looks for references only in a program that makes
  some**: what gives one is known when compiling.
- **A list's next key is written once** when an element is added, and a
  whole number over another in place.
- **The parts that read a script are built small** in the runtime of
  compiled `eval` programs, which keeps such a program below its limit
  of memory (`keep_eval_program`): 1,674,213 bytes mapped to run.

What it still costs: 20 KB of code in every compiled program, of which a
loop of random numbers holds 16 to 24 KiB (184 KiB in all, 0.8% of
PHP's), and 200 to 300 KiB in interpreter mode in most parts (from 9% to
10% of PHP's memory to 10% to 11%).

#### Epic 19, story 4: `global` and `static`

Measured on Dec 26, 2026, on the machine of story 3's table, 5 rounds
each. The parts are new; nphp refused each of them before.

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `global` variables in small functions (`global-variables.php`) | 216.4 ms, 23,344 KiB | 49.8 ms (23.0%), 2,640 KiB (11.3%) | 14.7 ms (6.8%), 200 KiB (0.9%) |
| `static` variables, with a value written or worked out (`static-variables.php`) | 141.1 ms, 23,264 KiB | 27.0 ms (19.1%), 2,836 KiB (12.2%) | 8.0 ms (5.7%), 200 KiB (0.9%) |
| both in branches, and passed by reference (`linked-variables.php`) | 140.1 ms, 23,344 KiB | 43.0 ms (30.7%), 2,836 KiB (12.1%) | 11.3 ms (8.1%), 196 KiB (0.8%) |
| the epic's script, with this story's lines (`script-epic-19.php`) | 1,190.1 ms, 23,304 KiB | 390.1 ms (32.8%), 3,224 KiB (13.8%) | 165.2 ms (13.9%), 556 KiB (2.4%) |

What uses neither takes what it took with story 3's build (time against
PHP's, interpreted and compiled; each build measured on its own):

| Script | Story 3 | This story |
|---|---|---|
| `reference-loops.php` | 46.1%, 24.1% | 43.1%, 22.4% |
| `reference-lists.php` | 31.0%, 11.7% | 27.6%, 12.0% |
| `reference-parameters.php` | 21.1%, 4.8% | 16.2%, 4.0% |
| `shared-values.php` | 44.3%, 18.8% | 44.2%, 18.4% |
| `strict-types.php` | 46.3%, 23.5% | 46.4%, 22.8% |
| `typed-returns.php` | 44.0%, 20.1% | 45.8%, 20.2% |
| `found-names.php` | 34.9%, 16.2% | 35.0%, 16.6% |
| `script-epic-18.php` | 43.5%, 20.6% | 44.6%, 20.6% |
| `script-overall.php` | 49.8%, 30.7% | 49.7%, 30.9% |

The limits this machine's processor misses are those named above, by as
much.

What it took. The first build had `static-variables.php` at 69.4%
interpreted, `linked-variables.php` at 133.2% and 33.7%, and
`script-epic-19.php` at 25.3% compiled:

- **One `global` made the type of every variable of the script unknown**,
  as if any call could change each. Now only the variables that some
  function links, and the `static` ones, may change outside the code that
  runs (`may_change_outside`): the script's own loops know their counters
  again. 25.3% became 13.4%.
- **A copied body read the variable into a value, worked on that and
  wrote it back**: three steps where the script itself has one. In the
  script's own scope they are now that one (`joined_globals.rs`).
- **A `static` with a worked-out first value kept the function a call**
  for good; only its first call is one now.
- **`global $total; add_into($total, $size);`** made two references and
  two calls each time. A number changed by a small function is now lent to
  it, and the two bodies are copied one in the other
  (see [`global` and `static` variables](03-functions.md#global-and-static-variables)).

#### Epic 19, story 5: closures, arrow functions and functions as values

Measured on Dec 26, 2026, on the machine of story 3's table, 5 rounds
each. The parts are new; nphp refused each of them before.

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| closures with `use`, called in a loop (`closure-calls.php`) | 135.9 ms, 23,916 KiB | 49.8 ms (36.6%), 3,288 KiB (13.7%) | 21.8 ms (16.0%), 424 KiB (1.8%) |
| arrow functions, also given to a function (`arrow-functions.php`) | 221.8 ms, 23,968 KiB | 71.5 ms (32.2%), 2,904 KiB (12.1%) | 28.8 ms (13.0%), 488 KiB (2.0%) |
| `name(...)`, calls of elements, the pipe (`function-values.php`) | 250.3 ms, 24,008 KiB | 105.8 ms (42.3%), 3,240 KiB (13.5%) | 44.6 ms (17.8%), 480 KiB (2.0%) |
| closures made in every turn (`made-closures.php`) | 318.8 ms, 23,996 KiB | 157.5 ms (49.4%), 3,184 KiB (13.3%) | 69.6 ms (21.8%), 496 KiB (2.1%) |
| the epic's script, with this story's lines (`script-epic-19.php`) | 1,338.8 ms, 24,120 KiB | 440.8 ms (32.9%), 3,800 KiB (15.8%) | 193.5 ms (14.5%), 576 KiB (2.4%) |

`made-closures.php` is the closest to its limit: 48.8 to 49.4% in five
measurements. What uses no closure was run beside story 4's build, the two
in turn, 65 scripts and parts of epics 13 to 19: 0.1% less time on
average.

**`script-overall.php` takes 51.5% of PHP's time interpreted (49.7% with
story 4) and 31.7% compiled (30.9%): over its limits**, the second as
before this story. Its new lines call two closures in a loop of 494 steps;
the rest of the script takes 1% more than with story 4's build. It is left
to [epic 33](https://github.com/npbtrac/nphp/issues/147), with the other
limits this machine's processor misses.

What it took. The first build had that script at 58.9% interpreted:

- **A call of a value made its arguments references** wherever the script
  also has a function with a `&` parameter, as any value could be that
  function. `known_functions.rs` now works out which functions a value may
  be, also where a variable is written by a worked-out name
  (`$$name = ...`, `$GLOBALS[$name] = ...`). 58.9% became 53.1%.
- **The steps on closures in the wide loop of numbers cost every script up
  to a tenth**, as the compiler gave the processor's registers out in
  another way. They have a loop of their own now, and a long loop with few
  of them stays in the wide one (`choose_loop`).
- **A closure's copy ran step by step** once a call before it had left the
  loop of numbers. The look at the closure goes back there. With the two
  above, 53.1% became 51.5%.

**`script-epic-12-include.php` compiled** missed its memory limit in this
story's first two runs in CI (2,608 and 2,573 KiB, 10.5% and 10.4%; story
4 had 2,455 KiB, 9.9%, and in single rounds 2,560). In CI all the code of a
program counts ("Why CI counts more", above) when the script runs long
enough to be read whole, so any program with `eval` was over the limit on
a slow machine. What it holds besides its code is smaller now:

| `script-epic-12-include.php`, compiled, on one machine | KiB |
|---|---:|
| story 4 | 2,000 |
| this story, first run in CI | 2,080 |
| the used functions put in order again (`--keep-parts`, twice) | 1,895 |
| room for one file and one function in the lists of an included file, not for four, and no spare room in what is kept of it | 1,832 |
| PHP's 16 KiB of function names once, not three times | 1,816 |
| the tables this script reads together at the end of the constant data of each piece (the line `# far` in `used_runtime_functions.txt`), and the piece for names 16 KiB further on | 1,692 |

To measure it by hand, the program needs `--root`: without it, it finds
none of its files.

#### Epic 19, story 4: references of variables found by their names

Measured on Dec 27, 2026, on a Xeon at 2.10 GHz, `php -n`, 5 rounds each.
nphp refused the new part before (`global $$name`, `&$$name`,
`&$GLOBALS[$key]`, `$$name` given by reference).

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| names worked out while running (`found-references.php`) | 180.5 ms, 23,428 KiB | 79.9 ms (44.3%), 3,408 KiB (14.5%) | 35.8 ms (19.8%), 448 KiB (1.9%) |
| the epic's script, with this story's lines (`script-epic-19.php`) | 1,190.1 ms, 23,528 KiB | 465.1 ms (39.1%), 3,672 KiB (15.6%) | 216.7 ms (18.2%), 604 KiB (2.6%) |
| `script-overall.php` before the lines | 3,447.6 ms, 23,628 KiB | 1,949.8 ms (56.6%), 3,968 KiB (16.8%) | 1,013.2 ms (29.4%), 924 KiB (3.9%) |
| `script-overall.php` with them | 3,968.8 ms, 23,632 KiB | 2,015.4 ms (50.8%), 3,996 KiB (16.9%) | 1,010.5 ms (25.5%), 940 KiB (4.0%) |

`script-overall.php` misses its limits on this machine with and without
the lines (in CI it takes 23.4% and 13.5%).

What it took. The first build ran the epic's script at 128% of PHP's time
interpreted and 76% compiled:

- **One function with `global $$name` made every variable of the script
  one that may be a reference**, though the names it gets are written in
  the script. They are followed now (`known_functions.rs`), and only the
  variables of those names look for one. Such a function that is only
  declared cost the script 251 ms in place of 111 interpreted and 140 in
  place of 42 compiled; it costs nothing now.
- **An error handler anywhere turned the two forms of a loop off**, as a
  warning may link a variable. A loop now looks, while it runs, whether a
  handler is set.
- **A variable stayed a reference** once a function had linked it, though
  that function had returned. Where a loop looks at its variables, one
  that nothing else shares gets its plain value back.

What uses none of this was run in turn with story 5's build, least of 5 to
40 rounds: 69 scripts and parts take the same on average (between 1.3%
less and 0.6% more).

**Where a function of the runtime stands can cost a fifth of a script's
time**: `nested-arrays.php` compiled took 20% more, with 1% fewer
instructions, only because `nphp_open_item` was 384 bytes further on, past
a function that was now made fast and not small. The functions in
`used_runtime_functions.txt` that story 5 had are in its order again, and
that function in its part. The program with `eval` was 5 KB over its limit
too: the steps that link a variable by its name, which code from `eval`
can't have yet, are no longer in it.

#### Epic 19, stories 3 and 4: references beside `eval`

Measured on Dec 27, 2026, on a Xeon at 2.10 GHz, `php -n`, 9 rounds each.
nphp refused the new part before (`&`, `global` and `static` in the code of
`eval` and beside it). The limits of parts with `eval` are 70% and 30%.

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `&`, `global` and `static` in `eval` (`links-in-eval.php`) | 312.1 ms, 23,236 KiB | 70.0 ms (22.4%), 3,236 KiB (13.9%) | 72.9 ms (23.4%), 1,224 KiB (5.3%) |
| `eval` with none of them (`parts-epic-15/eval-code.php`) | 1,544.1 ms, 23,220 KiB | 325.5 ms (21.1%), 3,516 KiB (15.1%) | 472.0 ms (30.6%), 1,192 KiB (5.1%) |
| `script-epic-15.php` | 3,631.3 ms, 23,152 KiB | 955.2 ms (26.3%), 3,804 KiB (16.4%) | 900.2 ms (24.8%), 1,464 KiB (6.3%) |
| `script-epic-12-include.php` | 15.6 ms, 23,276 KiB | 5.3 ms (33.9%), 3,892 KiB (16.7%) | 0.8 ms (5.2%), 2,016 KiB (8.7%) |
| `script-epic-18.php` | 1,937.5 ms, 23,404 KiB | 813.3 ms (42.0%), 3,608 KiB (15.4%) | 387.1 ms (20.0%), 576 KiB (2.5%) |
| `script-epic-19.php` | 1,229.3 ms, 23,408 KiB | 436.0 ms (35.5%), 3,888 KiB (16.6%) | 210.1 ms (17.1%), 608 KiB (2.6%) |
| `script-overall.php` | 3,842.4 ms, 23,472 KiB | 2,132.7 ms (55.5%), 4,216 KiB (18.0%) | 1,021.3 ms (26.6%), 940 KiB (4.0%) |

The machine's times swung by up to 40% that day. Three scripts are at or
over a limit there, and so are they with the build before, measured in turn
(7 rounds, twice): `script-overall.php` took 50.5 to 51.2% of PHP's time
interpreted and 25.8 to 25.9% compiled with that one, `eval-code.php` 27.3
to 30.7% compiled, and `made-closures.php` 47.7 to 51.7% interpreted (52.1%
at most with this one, which runs exactly the same instructions). They are
left to [epic 33](https://github.com/npbtrac/nphp/issues/147).

What it took. The first build ran the new part at 54.7% of PHP's time
compiled, and `eval` with none of it 13% slower interpreted:

- **A loop looked for references before each `eval`.** The text of an
  `eval` is worked out before its code can link anything, so it uses the
  variables as they are now (`plain_loops.rs`): 17 steps a turn became 10.
- **The names of the variables an `eval` makes were copied**, and a table
  of names was cleared whole. They are handed on, and only what was used is
  cleared.
- **Reading and writing a shared whole number has a short way** in the
  compiled program's `eval` too.
- **`$shared += $value` takes the array out of the variable** while it adds
  another to it, as PHP adds in place. The short ways for numbers and the
  copies of function bodies didn't know such a read at first, and
  `found-references.php` took twice the time. They do now.
- **Code that runs once is short.** `script-epic-12-include.php` has 50
  files, and how much memory its compiled program is said to use depends on
  how many pages of it Linux maps: from 1,770 to 2,800 KiB in 30 runs on
  GitHub's machines, on every branch, so it passed its limit (10% of PHP's,
  about 2,470 KiB) only by chance. With every page mapped it took about
  2,600 KiB before references, and more with a look for a reference in each
  read and write. Outside loops and functions, reads, writes, arithmetic on
  values of unknown kinds, `rand`, includes, releases of old values and the
  looks for warnings and errors now call routines the whole program shares,
  and each text and path is kept once: 416 KB of machine code (520 before
  references, 852 with them at first), and about 2,440 KiB in all.
- **The step that adds an instruction is there once** in the part of a
  compiled program that reads `eval` code: 37 KB less of it, in the same
  time.

**What it costs.** An `include` in a script takes 0.6 to 0.9 ms more, once,
in interpreter mode, as such a file is no longer read by the quickest
reader: the file it includes may link any of its variables. The interpreter
itself takes 300 to 650 KiB more memory. `eval-code.php` compiled takes
about 2% longer (24 placements in memory). Interpreted, builds of this code
took from 17% less to 11% more than the build before (the last one 11%
more), for 1.3% more instructions: the compiler lays the loop out anew in
each.

Of what uses none of this, the instructions run were counted with the build
before and this one, for the scripts and parts of epics 12 to 20
(interpreted): between 1.6% fewer and 0.8% more, but for
`reference-loops.php` (3.0% more) and `eval-code.php` (1.3% more). Compiled,
eleven parts with references, arrays and closures run the same number.

**With epic 21's functions merged in**, the two size tests failed again with
all of story 4 in: `script-epic-12-include.php` mapped 1,929,476 bytes to run
(limit 1,835,008), and the smallest program with `eval` 1,704,196 (limit
1,689,600). They take 1,808,809 and 1,653,161 since:

- letting go of a variable's old value was 78 bytes at each of 715 places:
  now 13, and one routine for each two registers a place keeps;
- a read of a variable that may have none, in code that runs once, passes
  one record (the warning, the place) to one routine: 22 bytes, not 66;
- the shorter ways for what loops do (joined strings, compared characters)
  are written only where code may run many times;
- the piece for `eval` copies fewer functions into their callers
  (`-inline-threshold=100`), and more of it is built small.

`script-epic-12-include.php` compiled holds 1,504 KiB here, 6.2% of PHP's.
What it costs, by 9 rounds with each build, in turn, twice (compiled):
`eval-code.php` 471 to 486 ms before and 491 to 502 ms after (32.0 to 32.7%
of PHP's time, then 33.4 to 34.1%), `links-in-eval.php` 85 to 89 and 94 to
95 ms (29.2 to 30.6%, then 32.3 to 34.5%): both are over 30%, and left to
epic 33. Both run fewer or about as many instructions as before; it is the
calls between them that take longer. Interpreted, `eval-code.php` went from
376 to 381 ms to 263 to 313 ms.

#### Epic 19, stories 3 and 5: functions with `&` shared across `eval`

Measured on Dec 28, 2026, on a Xeon at 2.10 GHz, `php -n`, 5 rounds of PHP,
interpreter mode and the compiled program in turn. The limits of parts with
`eval` are 70% and 30% of PHP's time, 20% and 10% of its memory: **all meet
them** since short functions called across `eval` run with no interpreter
([03-functions.md](03-functions.md#short-functions-called-across-eval)).

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| Functions with `&` called across `eval` (`shared-calls.php`) | 100.3 ms, 23,444 KiB | 45.0 ms (44.9%), 3,688 KiB (15.7%) | 27.7 ms (27.6%), 1,852 KiB (7.9%) |
| `&`, `global` and `static` in `eval` (`links-in-eval.php`) | 259.6 ms, 23,532 KiB | 59.6 ms (23.0%), 3,280 KiB (13.9%) | 71.5 ms (27.6%), 1,044 KiB (4.4%) |
| `parts-epic-15/eval-code.php` | 1,348.0 ms, 23,352 KiB | 169.7 ms (12.6%), 3,420 KiB (14.6%) | 178.9 ms (13.3%), 1,200 KiB (5.1%) |
| `script-epic-15.php` | 3,173.6 ms, 23,396 KiB | 700.8 ms (22.1%), 3,816 KiB (16.3%) | 529.5 ms (16.7%), 1,368 KiB (5.8%) |
| `script-epic-19.php` | 1,119.6 ms, 23,528 KiB | 339.0 ms (30.3%), 3,792 KiB (16.1%) | 166.3 ms (14.9%), 560 KiB (2.4%) |
| `script-overall.php` | 3,858.1 ms, 23,520 KiB | 1,789.8 ms (46.4%), 4,112 KiB (17.5%) | 799.1 ms (20.7%), 1,048 KiB (4.5%) |

A call from the script to a function of `eval`'s code started a run of its
own, where PHP calls it as any other, and so did the code of each `eval`.
Before and after, both builds in turn on that machine:

| | Before | Now |
|---|---|---|
| `shared-calls.php`, interpreted | 94 ms, 3,536 KiB | 46 ms, 3,688 KiB |
| `shared-calls.php`, compiled | 146 ms, 1,724 KiB | 28 ms, 1,852 KiB |
| `eval-code.php`, interpreted | 311 ms, 3,264 KiB | 174 ms, 3,420 KiB |
| `eval-code.php`, compiled | 458 ms, 1,196 KiB | 180 ms, 1,200 KiB |
| `links-in-eval.php`, interpreted | 62 ms, 3,120 KiB | 60 ms, 3,280 KiB |
| `links-in-eval.php`, compiled | 89 ms, 1,048 KiB | 72 ms, 1,044 KiB |
| `script-epic-15.php`, interpreted | 844 ms, 3,656 KiB | 702 ms, 3,816 KiB |
| `script-epic-15.php`, compiled | 835 ms, 1,364 KiB | 529 ms, 1,368 KiB |

About 150 KiB of the interpreter's memory here is code of nphp's own file
that Linux maps in pieces of 64 KiB: what the scripts keep is 0 to 8 KiB
more, and with the whole file in memory, as in CI, it is 24 KiB more.
The middle runs of all 128 scripts add up to 16.99 s before and 16.72 s now
interpreted, 9.42 and 8.70 s compiled. The whole scripts stay within 1%
but for `script-epic-15.php`, and compiled `script-epic-17.php` (260 to
264 ms) and `script-epic-21.php` (867 to 877 ms). Slower by more than the
runs differ: interpreted `column-arrays.php` (148 to 154 ms),
`string-joins.php` (160 to 166), `text-searches.php` (142 to 147) and
`setting-calls.php` (252 to 259), compiled `key-lists.php` (53 to 56) and
`key-lookups.php` (29 to 31), by where the same code lies in the file; all
are far below their limits.

These lines are not in `script-epic-19.php`: a script with both `eval` and
new references in each turn keeps all its variables in the general form,
which made the whole script three times slower.

#### Epic 19, story 3: lists read and changed through `&` in turns

`$list[$j + 1] = $list[$j]` of a `&` parameter, or of any variable used with
`&`, copied the whole list each time: the read kept the array in a temporary
value, so the next change found it shared. The time grew with the square of
the list's length. Small functions copied into their caller were not
affected, nor were lists only added to, which is why no part showed it. The
read lets go of the array now. Milliseconds of processor time, best of
5 runs, Dec 27, 2026, Xeon at 2.10 GHz, `php -n`:

| | PHP | Interpreter mode before | now | Compiler mode before | now |
|---|---|---|---|---|---|
| 20,000 elements moved by one, twice | 10.9 | 635.1 | 4.0 (37%) | 645.2 | 1.7 (16%) |
| Insertion sort of 1,000 numbers | 17.4 | 191.4 | 22.9 (132%) | 195.8 | 7.6 (44%) |
| Insertion sort of 2,000 numbers | 32.9 | 1,552.4 | 85.9 (261%) | 1,372.1 | 29.6 (90%) |

So such a loop grows as PHP's does, but these sorts are still far from the
limits (50% and 25%): each read of an element counts the array up and down in
the general code for values. A shorter way for it is still to be built. In the
nine parts of epic 19 with references and in `eval-code.php`, the interpreter
runs exactly the same number of instructions as before, and so do the compiled
programs, but for the two with `eval` (0.5 and 0.6% more).

### Epic 20, story 1: functions on types (`comparison/parts-epic-20/`)

Measured on Dec 28, 2026 on the Xeon at 2.10 GHz, PHP 8.5.13 as `php -n`,
9 rounds, in turn. "Before" is the branch below this one, which refuses
these functions.

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `is_int`, `is_numeric`, `is_scalar` (`type-checks.php`) | 109.8 ms, 24,044 KiB | 64.1 ms (**58.4%**), 2,672 KiB (11.1%) | 27.2 ms (24.8%), 264 KiB (1.1%) |
| `gettype`, `get_debug_type`, `settype` (`type-names.php`) | 172.3 ms, 24,004 KiB | 99.5 ms (**57.8%**), 2,860 KiB (11.9%) | 42.8 ms (24.8%), 272 KiB (1.1%) |
| `intval`, `floatval`, `strval`, `boolval` (`value-conversions.php`) | 302.8 ms, 24,068 KiB | 133.7 ms (44.2%), 2,596 KiB (10.8%) | 88.4 ms (**29.2%**), 368 KiB (1.5%) |
| `script-epic-20.php` with them | 1,227.9 ms, 24,264 KiB | 477.5 ms (38.9%), 3,048 KiB (12.6%) | 252.9 ms (20.6%), 476 KiB (2.0%) |
| `script-overall.php` with them | 4,121.2 ms, 24,164 KiB | 1,879.8 ms (45.6%), 4,180 KiB (17.3%) | 1,073.8 ms (**26.1%**), 992 KiB (4.1%) |

Four are over their goal (50% interpreted, 25% compiled). In
`type-checks.php` a turn runs 683 instructions interpreted; most of the
time goes to tests whose answer changes from turn to turn.

Scripts that don't use them, before and with them:

| Script | PHP (now) | Interpreter mode before | now | Compiler mode before | now |
|---|---|---|---|---|---|
| `script-epic-12.php` | 1,079.2 ms | 350.6 ms | 339.6 ms | 97.5 ms | 105.3 ms |
| `script-epic-17.php` | 2,149.0 ms | 775.5 ms | 693.2 ms | 322.1 ms | 321.0 ms |
| `script-epic-19.php` | 1,178.4 ms | 412.6 ms | 381.3 ms | 215.1 ms | 219.8 ms |
| `script-epic-20.php` as it was | 1,092.0 ms | 435.6 ms | 436.0 ms | 219.4 ms | 196.0 ms |
| `script-epic-21.php` | 5,632.7 ms | 1,548.5 ms | 1,535.0 ms | 1,077.8 ms | 1,041.3 ms |

Compiled, `script-epic-12.php` runs the same number of instructions as before
(952.5 million), from a file of the same size: the 8 ms come from where the
code stands, or from the machine.

### Epic 20, story 4: changing a string (`comparison/parts-epic-20/`)

Measured on Dec 29, 2026 on the Xeon at 2.10 GHz, PHP 8.5.13 as `php -n`,
15 rounds, in turn. "Before" is the branch below this one, which refuses
these functions.

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| Ends and letters: `trim`, `strtoupper`, `ucwords` and the like (`trimmed-texts.php`) | 329.4 ms, 24,096 KiB | 143.8 ms (43.6%), 3,228 KiB (13.4%) | 87.8 ms (**26.7%**), 636 KiB (2.6%) |
| Replacing: `str_replace`, `str_ireplace`, `strtr` (`replaced-texts.php`) | 413.2 ms, 24,016 KiB | 255.1 ms (**61.7%**), 3,544 KiB (14.8%) | 164.8 ms (**39.9%**), 800 KiB (3.3%) |
| Lists: `implode`, `explode`, `str_split`, `str_getcsv` (`joined-lists.php`) | 575.6 ms, 24,104 KiB | 234.0 ms (40.7%), 3,220 KiB (13.4%) | 112.0 ms (19.5%), 932 KiB (3.9%) |
| `str_pad`, `str_repeat`, `wordwrap`, `nl2br`, `str_shuffle` and the like (`padded-texts.php`) | 336.2 ms, 24,128 KiB | 163.5 ms (48.6%), 3,432 KiB (14.2%) | 115.6 ms (**34.4%**), 768 KiB (3.2%) |
| `similar_text`, `levenshtein`, `soundex`, `metaphone`, `strip_tags`, `hebrev` (`alike-texts.php`) | 186.6 ms, 24,052 KiB | 83.6 ms (44.8%), 3,284 KiB (13.7%) | 54.9 ms (**29.4%**), 632 KiB (2.6%) |
| `script-epic-20.php` with them | 1,881.5 ms, 24,336 KiB | 856.1 ms (45.5%), 3,644 KiB (15.0%) | 457.9 ms (24.3%), 896 KiB (3.7%) |
| `script-overall.php` with them | 4,901.6 ms, 24,240 KiB | 2,160.3 ms (44.1%), 3,932 KiB (16.2%) | 1,020.9 ms (20.8%), 1,484 KiB (6.1%) |

Five times are over their goal (50% interpreted, 25% compiled), all in the
new parts; every part keeps to its memory goals. `script-epic-20.php`
compiled is at its goal, not safely under it: the comparison test, which
takes the average of three rounds, gave 25.9% on GitHub's machine before the
last changes below (422.8 ms of 1,632.2 ms).

Short calls of `str_replace`, `explode`, `trim` and `str_pad` take a way of
their own, and an element read only to be made a number is let go of at once.
Numbers of five to eight digits are written into a joined string at once, and
`(int)` reads a string with a minus as quickly as one without: together the
compiled `script-epic-20.php` runs 8.0% fewer instructions (6,180 to 5,685
million). The last of these changes made it 2% to 3% faster (40 rounds in
turn: 374 to 367 ms the fastest, 458 to 444 ms the middle one). Putting short
results of `str_replace` and `str_pad` together in 128-bit numbers was tried
and left out: it took longer.

Scripts that don't use them, before and with them, 7 rounds, the middle value:

| Script | PHP | Interpreter mode before | now | Compiler mode before | now |
|---|---|---|---|---|---|
| `script-epic-12.php` | 1,096 ms | 275 ms | 280 ms | 103 ms | 86 ms |
| `script-epic-17.php` | 2,224 ms | 697 ms | 707 ms | 312 ms | 302 ms |
| `script-epic-19.php` | 1,300 ms | 370 ms | 365 ms | 199 ms | 190 ms |
| `script-epic-20.php` as it was | 1,505 ms | 629 ms | 524 ms | 347 ms | 341 ms |
| `script-epic-21.php` | 5,906 ms | 1,480 ms | 1,453 ms | 979 ms | 970 ms |

### Epic 20, story 3: measuring, comparing, searching and cutting a string (`comparison/parts-epic-20/`)

Measured on Dec 28, 2026 on the Xeon at 2.10 GHz, PHP 8.5.13 as `php -n`,
15 rounds, in turn. "Before" is the branch below this one, which refuses
these functions.

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| Searching: `strpos`, `str_contains`, `substr_count` and the like (`searched-texts.php`) | 289.9 ms, 24,092 KiB | 165.8 ms (**57.2%**), 2,980 KiB (12.4%) | 135.8 ms (**46.8%**), 496 KiB (2.1%) |
| Cutting: `substr`, `strstr`, `substr_replace` and the like (`cut-texts.php`) | 444.2 ms, 24,092 KiB | 223.2 ms (**50.2%**), 3,312 KiB (13.7%) | 155.1 ms (**34.9%**), 560 KiB (2.3%) |
| Comparing: `strcmp`, `strnatcmp`, `substr_compare` and the like (`compared-texts.php`) | 364.8 ms, 24,112 KiB | 164.4 ms (45.1%), 3,048 KiB (12.6%) | 153.1 ms (**42.0%**), 556 KiB (2.3%) |
| `strtok`, `str_word_count`, `count_chars`, `ord`, `chr` (`split-texts.php`) | 314.7 ms, 24,220 KiB | 139.2 ms (44.2%), 3,436 KiB (14.2%) | 130.4 ms (**41.4%**), 496 KiB (2.0%) |
| `version_compare` (`compared-versions.php`) | 395.4 ms, 24,060 KiB | 128.3 ms (32.4%), 3,096 KiB (12.9%) | 117.5 ms (**29.7%**), 428 KiB (1.8%) |
| `script-epic-20.php` with them | 1,515.7 ms, 24,272 KiB | 676.5 ms (44.6%), 3,604 KiB (14.8%) | 369.4 ms (24.4%), 664 KiB (2.7%) |
| `script-overall.php` with them | 4,616.0 ms, 23,416 KiB | 2,233.5 ms (48.4%), 4,404 KiB (18.8%) | 1,109.6 ms (24.0%), 1,244 KiB (5.3%) |

Seven times are over their goal (50% interpreted, 25% compiled), all in the
new parts; every part keeps to its memory goals. `script-overall.php` is at
its goals, not safely under them: three rounds of measuring that day gave
47.2%, 50.4% and 48.4% interpreted, and 22.8%, 26.5% and 24.0% compiled.

A string of at most 16 bytes is searched with one read. That took
`script-epic-20.php` from 25.1% to 24.4% compiled (4.6% fewer instructions).

Scripts that don't use them, before and with them, 5 rounds, the middle value:

| Script | PHP | Interpreter mode before | now | Compiler mode before | now |
|---|---|---|---|---|---|
| `script-epic-12.php` | 1,040 ms | 351 ms | 339 ms | 108 ms | 105 ms |
| `script-epic-17.php` | 2,371 ms | 817 ms | 813 ms | 313 ms | 338 ms |
| `script-epic-19.php` | 1,255 ms | 433 ms | 439 ms | 225 ms | 223 ms |
| `script-epic-20.php` as it was | 1,330 ms | 567 ms | 577 ms | 324 ms | 326 ms |
| `script-epic-21.php` | 6,195 ms | 1,599 ms | 1,575 ms | 1,063 ms | 1,089 ms |

### Epic 20, story 2: printing a value (`comparison/parts-epic-20/`)

Measured on Dec 28, 2026 on the Xeon at 2.10 GHz, PHP 8.5.13 as `php -n`,
15 rounds, in turn. "Before" is the branch below this one, which refuses
these functions.

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `printf`, `sprintf`, `vprintf`, `vsprintf` (`formatted-texts.php`) | 547.2 ms, 24,076 KiB | 212.0 ms (38.7%), 2,900 KiB (12.0%) | 163.0 ms (**29.8%**), 420 KiB (1.7%) |
| `number_format` (`grouped-numbers.php`) | 559.1 ms, 24,116 KiB | 239.0 ms (42.7%), 2,776 KiB (11.5%) | 147.5 ms (**26.4%**), 528 KiB (2.2%) |
| `var_dump`, `print_r`, `var_export` (`printed-values.php`) | 651.6 ms, 24,056 KiB | 263.8 ms (40.5%), 3,356 KiB (14.0%) | 230.4 ms (**35.4%**), 520 KiB (2.2%) |
| `sscanf` (`scanned-texts.php`) | 202.6 ms, 23,928 KiB | 117.3 ms (**57.9%**), 2,904 KiB (12.1%) | 80.5 ms (**39.7%**), 452 KiB (1.9%) |
| `script-epic-20.php` with them | 1,291.4 ms, 24,316 KiB | 539.9 ms (41.8%), 3,368 KiB (13.9%) | 302.1 ms (23.4%), 636 KiB (2.6%) |
| `script-overall.php` with them | 4,201.9 ms, 24,204 KiB | 2,126.8 ms (**50.6%**), 4,364 KiB (18.0%) | 1,026.4 ms (24.4%), 1,000 KiB (4.1%) |

Six are over their goal (50% interpreted, 25% compiled). The machine was
slower for nphp than earlier that day: `script-overall.php` took 43.5% and
24.6% then. The build measured then, in turn with this one (11 rounds), now
takes 49.2% and 24.3%, this one 52.2% and 26.0%, and the one before the last
changes 52.4% and 25.0%. So this script is at its goals, not safely under
them.

Before the shorter way for the usual calls (`quick_texts.rs`), `sscanf` took
98.6% and 87.6%, and `formatted-texts.php` 60.5% and 53.8%. In a compiled
`sscanf` most of the time left is reading the string and making the array it
gives.

Scripts that don't use them, before and with them, 7 rounds:

| Script | PHP (now) | Interpreter mode before | now | Compiler mode before | now |
|---|---|---|---|---|---|
| `script-epic-12.php` | 1,083.0 ms | 340.5 ms | 324.7 ms | 102.6 ms | 105.6 ms |
| `script-epic-17.php` | 2,103.9 ms | 761.7 ms | 818.8 ms | 324.1 ms | 315.9 ms |
| `script-epic-19.php` | 1,210.8 ms | 430.8 ms | 377.2 ms | 214.7 ms | 189.8 ms |
| `script-epic-20.php` as it was | 1,225.6 ms | 402.5 ms | 488.4 ms | 257.3 ms | 265.3 ms |
| `script-epic-21.php` | 5,765.9 ms | 1,293.3 ms | 1,527.5 ms | 995.3 ms | 1,040.9 ms |

The machine was noisy. In turn with 15 rounds, the interpreter takes the same
497 ms (middle value) for `script-epic-20.php` as it was, with the same number
of instructions (7,021 million). `script-epic-21.php` takes 1,602 ms after
1,530 ms (7 rounds), with 0.4% more instructions: mostly where the code stands.

### Epic 20, story 6: functions on numbers (`comparison/parts-epic-20/`)

Measured on Dec 25, 2026 on the Xeon, PHP 8.5.13 as `php -n`, 10 rounds,
in turn, with improvement 18.3, epic 18's stories 3 to 6 and epic 19's
stories 1, 2 and 6 merged. Every part meets the four goals. `main`
refuses these functions, so there is nothing to compare them with.

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `intdiv`, `abs` (`whole-division.php`) | 83.1 ms, 23,352 KiB | 32.2 ms (38.8%), 2,162 KiB (9.3%) | 10.0 ms (12.0%), 184 KiB (0.8%) |
| `round`, `floor`, `ceil`, `sqrt` (`number-rounding.php`) | 212 ms, 23,476 KiB | 78.4 ms (37.0%), 2,308 KiB (9.8%) | 27.8 ms (13.1%), 280 KiB (1.2%) |
| `min`, `max` (`least-greatest.php`) | 140 ms, 23,428 KiB | 65.4 ms (46.6%), 2,228 KiB (9.5%) | 31.5 ms (22.4%), 268 KiB (1.1%) |
| `exp`, `log`, `pow`, `fmod`, `hypot` (`float-functions.php`) | 208 ms, 23,622 KiB | 97.8 ms (47.0%), 2,436 KiB (10.3%) | 45.5 ms (21.8%), 268 KiB (1.1%) |
| `dechex`, `hexdec`, `base_convert` (`number-bases.php`) | 228 ms, 23,366 KiB | 82.7 ms (36.2%), 2,428 KiB (10.4%) | 50.8 ms (22.3%), 228 KiB (1.0%) |
| `mt_srand`, `mt_rand`, `rand` (`seeded-numbers.php`) | 82.2 ms, 23,356 KiB | 25.7 ms (31.3%), 2,300 KiB (9.8%) | 7.0 ms (8.5%), 360 KiB (1.5%) |

Every part of epics 18 and 19 is below its goals with this build too
(5 rounds): the nearest are `strict-types.php` (48.4%) and
`nested-arrays.php` (45.6%) interpreted, and `nested-arrays.php`
(23.9%) and `foreach-lists.php` (23.1%) compiled.

The whole scripts on the same machine, 5 rounds (the one that includes
files is measured in CI):

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `script-epic-12.php` | 923 ms, 23,364 KiB | 292 ms (31.7%), 2,096 KiB (9.0%) | 91.6 ms (9.9%), 236 KiB (1.0%) |
| `script-epic-13.php` | 2,612 ms, 23,568 KiB | 654 ms (25.1%), 2,656 KiB (11.3%) | 348 ms (13.3%), 368 KiB (1.6%) |
| `script-epic-14.php` | 1,373 ms, 23,532 KiB | 360 ms (26.2%), 2,620 KiB (11.1%) | 141 ms (10.3%), 288 KiB (1.2%) |
| `script-epic-15.php` | 3,195 ms, 23,488 KiB | 806 ms (25.2%), 2,844 KiB (12.1%) | 722 ms (22.6%), 1,308 KiB (5.6%) |
| `script-epic-16.php` | 3,315 ms, 23,532 KiB | 1,009 ms (30.5%), 2,712 KiB (11.5%) | 633 ms (19.1%), 504 KiB (2.1%) |
| `script-epic-17.php` | 2,001 ms, 23,648 KiB | 730 ms (36.5%), 2,816 KiB (11.9%) | 280 ms (14.0%), 560 KiB (2.4%) |
| `script-epic-18.php` | 1,638 ms, 23,592 KiB | 705 ms (43.1%), 2,868 KiB (12.2%) | 334 ms (20.4%), 576 KiB (2.4%) |
| `script-epic-19.php` | 778 ms, 23,592 KiB | 257 ms (33.0%), 2,648 KiB (11.2%) | 121 ms (15.6%), 456 KiB (1.9%) |
| `script-epic-20.php` | 1,008 ms, 23,732 KiB | 393 ms (38.9%), 2,520 KiB (10.6%) | 179 ms (17.8%), 392 KiB (1.7%) |
| `script-overall.php` | 3,084 ms, 23,544 KiB | 1,520 ms (49.3%), 2,976 KiB (12.6%) | 789 ms (**25.6%**), 792 KiB (3.4%) |

In CI (`php_comparison_test`, 3 rounds, GitHub's machine), where the
limits are checked and all are met:

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `script-epic-12.php`, only numbers and loops | 760 ms, 24,601 KiB | 278 ms (36.6%), 2,415 KiB (9.8%) | 86.5 ms (11.4%), 293 KiB (1.2%) |
| `script-epic-12.php` | 4,357 ms, 24,645 KiB | 349 ms (8.0%), 2,600 KiB (10.5%) | 114 ms (2.6%), 356 KiB (1.4%) |
| `script-epic-12-include.php` | 17.5 ms, 24,781 KiB | 4.4 ms (25.3%), 3,403 KiB (13.7%) | 2.4 ms (13.6%), 2,297 KiB (9.3%) |
| `script-epic-13.php` | 10,066 ms, 24,860 KiB | 722 ms (7.2%), 3,169 KiB (12.7%) | 379 ms (3.8%), 383 KiB (1.5%) |
| `script-epic-14.php` | 5,632 ms, 24,784 KiB | 407 ms (7.2%), 3,121 KiB (12.6%) | 153 ms (2.7%), 376 KiB (1.5%) |
| `script-epic-15.php` | 11,039 ms, 24,716 KiB | 937 ms (8.5%), 3,408 KiB (13.8%) | 907 ms (8.2%), 2,280 KiB (9.2%) |
| `script-epic-16.php` | 21,264 ms, 24,805 KiB | 1,359 ms (6.4%), 3,212 KiB (12.9%) | 699 ms (3.3%), 784 KiB (3.2%) |
| `script-epic-17.php` | 6,722 ms, 24,812 KiB | 793 ms (11.8%), 3,389 KiB (13.7%) | 334 ms (5.0%), 688 KiB (2.8%) |
| `script-epic-18.php` | 2,044 ms, 24,769 KiB | 860 ms (42.1%), 3,379 KiB (13.6%) | 418 ms (20.5%), 660 KiB (2.7%) |
| `script-epic-19.php` | 945 ms, 24,751 KiB | 297 ms (31.5%), 3,163 KiB (12.8%) | 146 ms (15.5%), 832 KiB (3.4%) |
| `script-epic-20.php` | 1,228 ms, 25,052 KiB | 447 ms (36.4%), 2,901 KiB (11.6%) | 207 ms (16.8%), 483 KiB (1.9%) |
| `script-overall.php` | 9,596 ms, 24,839 KiB | 1,952 ms (20.3%), 3,552 KiB (14.3%) | 1,142 ms (11.9%), 1,013 KiB (4.1%) |

`script-overall.php` is over its compiled limit on the Xeon, as it is on
main; CI's PHP takes three times as long for it. So are these parts of
older epics, on main too:

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `for-loops.php` | 294 ms, 23,312 KiB | 170 ms (**57.7%**), 1,988 KiB (8.5%) | 61.7 ms (21.0%), 156 KiB (0.7%) |
| `inner-returns.php` | 135 ms, 23,352 KiB | 70.5 ms (**52.2%**), 2,328 KiB (10.0%) | 22.0 ms (16.3%), 200 KiB (0.9%) |
| `calls-by-name.php` | 209 ms, 23,328 KiB | 92.1 ms (44.0%), 2,248 KiB (9.6%) | 56.8 ms (**27.2%**), 388 KiB (1.7%) |
| `defined-constants.php` | 184 ms, 23,408 KiB | 97.5 ms (**52.9%**), 2,112 KiB (9.0%) | 52.7 ms (**28.6%**), 388 KiB (1.7%) |
| `function-checks.php` | 133 ms, 23,356 KiB | 72.6 ms (**54.4%**), 1,984 KiB (8.5%) | 37.1 ms (**27.8%**), 348 KiB (1.5%) |
| `variables-by-name.php` | 112 ms, 23,344 KiB | 52.2 ms (46.6%), 2,300 KiB (9.9%) | 34.3 ms (**30.6%**), 400 KiB (1.7%) |
| `colon-forms.php` | 110 ms, 23,472 KiB | 56.9 ms (**51.8%**), 2,524 KiB (10.8%) | 19.7 ms (17.9%), 384 KiB (1.6%) |
| `loop-jumps.php` | 156 ms, 23,544 KiB | 95.3 ms (**60.9%**), 2,520 KiB (10.7%) | 32.4 ms (20.7%), 384 KiB (1.6%) |

What brought them there, with no cache:

- **Compiled**: `slot_types.rs` works out before the program is written
  what kinds and sizes of values each variable can hold; checks that can
  only pass are left out, divisions that fit 32 bits use them, and a
  float goes from one step to the next in a register.
- **Both modes**: digits of bases 2 and 16 are read eight at a time, and
  `$x ** 2` and `$x ** 3` are products.
- **Interpreted**: a float function's usual numbers are worked out in
  its own routine with no nested call (`compute_usual_call`), and a turn
  that left the loop of numbers for an `echo` comes back to it at a text
  or a random number with 24 number steps or more after it
  (`mark_number_loops`).

**Memory of a compiled program that includes files**
(`script-epic-12-include.php`): 1,613 KiB on the i5-10400, 9.4% of PHP's
(2,297 KiB, 9.3%, in CI). Linux maps a
program's file 64 KiB at a time around each page it touches, so what
counts is how many such pieces hold something the program needs:

- tables few programs read stand behind the code (`.far_rodata`, and
  core's table for floats of many digits), and so do the tables the
  compiler makes for functions whose code is there;
- a function an included file declares is looked for among PHP's names
  only when the compiler found that PHP has one of that name;
- a function the compiler numbers (`....2903`) is found in
  `used_runtime_functions.txt` whatever its number;
- the functions of the piece for `eval` start on 32 bytes, not 64;
- outside loops and functions a sum of floats or of `true` goes to the
  general routine, with no code of its own: 144 KiB less for 100 files.

Measure it as the comparison test does (`VmHWM`, `compare_parts.py`'s
`measure_memory`): `time -f %M` gives about 130 KiB less, as the kernel
counts pages there in batches.

**A `foreach` that skips a key** (`if ($key === 'name') { continue; }
$total += $value;`) left out the elements after that key in interpreter
mode, from its second time in an outer loop on: the call that runs the
whole loop took the key for a `break`. It did so since epic 18's story 4,
and the interpreted times of `foreach-tables.php` in the sections above,
from that story on (55 to 56 ms on the Xeon), are of runs that left out
one element in each turn. With the fault fixed and nothing else it took
74.2 ms. Now one call runs the loop up to that key and another the rest of
it, and it takes 59.9 ms (41.6%).

**Against main's build** (`fb9ea0a`), in turn, 7 rounds (5 for the
scripts of one epic):

| | Interpreter mode, main | with story 6 | Compiler mode, main | with story 6 |
|---|---|---|---|---|
| `script-overall.php` | 1,604 ms | 1,375 ms | 725 ms | 732 ms |
| `script-epic-13.php` | 685 ms | 655 ms | 370 ms | 347 ms |
| `script-epic-15.php` | 778 ms | 800 ms | 735 ms | 727 ms |
| `script-epic-17.php` | 756 ms | 729 ms | 294 ms | 280 ms |
| `script-epic-19.php` | 286 ms | 257 ms | 120 ms | 121 ms |
| `for-loops.php` | 192 ms | 169 ms | 61.5 ms | 62.0 ms |
| `float-numbers.php` | 61.4 ms | 54.6 ms | 22.1 ms | 13.7 ms |
| `number-forms.php` | 79.0 ms | 60.0 ms | 24.4 ms | 24.0 ms |
| `typed-returns.php` (epic 14) | 58.5 ms | 49.7 ms | 20.8 ms | 17.1 ms |
| `echo-text.php` (epic 12) | 63.3 ms | 66.8 ms | 22.2 ms | 22.2 ms |
| `list-items.php` | 43.1 ms | 45.9 ms | 21.7 ms | 21.7 ms |
| `chosen-functions.php` | 37.6 ms | 39.5 ms | 18.4 ms | 18.3 ms |
| `loop-jumps.php` | 95.6 ms | 95.4 ms | 30.1 ms | 32.5 ms |
| `extract-values.php` | 114 ms | 115 ms | 56.0 ms | 58.1 ms |
| `whole-calls.php` | 28.1 ms | 27.8 ms | 5.4 ms | 5.8 ms |

`loop-jumps.php` and `extract-values.php` run no more instructions,
compiled, than with main: their code stands elsewhere.

**Memory given for functions**: the piece for `eval` carries the functions
on numbers, as code in an `eval` may call them. A program with `eval` holds
about 110 KiB more where its whole file is read into memory, as in CI
(`script-epic-15.php`: 2,316 KiB for main's 2,208, 9.8% of the Xeon's PHP;
2,280 KiB, 9.2%, in CI).

### Epic 21, story 1: functions that look into an array (`comparison/parts-epic-21/`)

Measured on Dec 27, 2026 on the Xeon, PHP 8.5.13 as `php -n`, 10 rounds,
in turn. `main` refuses these functions, so there is nothing to compare
them with. **Every part of this story and every whole script meets its
goals for time and memory in both modes.**

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `array_sum`, `array_product`, `min` and `max` of an array (`number-totals.php`) | 919 ms, 24,282 KiB | 150 ms (16.3%), 2,812 KiB (11.6%) | 109 ms (11.8%), 512 KiB (2.1%) |
| `in_array`, `array_search` of whole numbers (`value-searches.php`) | 284 ms, 24,258 KiB | 99.8 ms (35.2%), 2,736 KiB (11.3%) | 66.5 ms (23.4%), 366 KiB (1.5%) |
| `in_array`, `array_search` of strings (`text-searches.php`) | 428 ms, 24,254 KiB | 139 ms (32.5%), 2,740 KiB (11.3%) | 97.3 ms (22.7%), 300 KiB (1.2%) |
| `array_rand` (`random-keys.php`) | 320 ms, 24,310 KiB | 101 ms (31.6%), 2,746 KiB (11.3%) | 51.0 ms (15.9%), 520 KiB (2.1%) |
| `array_column` (`column-values.php`) | 471 ms, 24,280 KiB | 164 ms (34.8%), 2,880 KiB (11.9%) | 101 ms (21.4%), 328 KiB (1.4%) |
| `array_keys`, `array_values` (`key-lists.php`) | 486 ms, 24,226 KiB | 97.1 ms (20.0%), 2,960 KiB (12.2%) | 54.6 ms (11.2%), 460 KiB (1.9%) |
| `array_count_values` (`value-counts.php`) | 1,028 ms, 24,306 KiB | 245 ms (23.8%), 2,884 KiB (11.9%) | 179 ms (17.4%), 364 KiB (1.5%) |
| `range` (`number-ranges.php`) | 261 ms, 24,298 KiB | 94.2 ms (36.1%), 2,892 KiB (11.9%) | 42.1 ms (16.1%), 312 KiB (1.3%) |
| `array_first`, `array_last`, `array_key_first`, `array_key_last`, `array_is_list` (`end-values.php`) | 178 ms, 24,276 KiB | 20.8 ms (11.7%), 2,676 KiB (11.0%) | 4.6 ms (2.6%), 196 KiB (0.8%) |
| `array_key_exists`, `key_exists` (`key-lookups.php`) | 133 ms, 24,274 KiB | 56.4 ms (42.3%), 2,948 KiB (12.1%) | 29.6 ms (22.2%), 340 KiB (1.4%) |

**Five of these results are only looked into, and nphp doesn't make
those.** `$keys = array_keys($items); $keys[$place] + count($keys)` needs
no array, so none is made: `end-values.php`, `column-values.php`,
`key-lists.php`, `value-counts.php` and `number-ranges.php` gain by it.
Five more parts do the same work and give every array to a function of
the script in each turn, so that each is really made. "Before" is this
story's first version (`65ac4c0`), where eight of the ten results missed
their goal of time:

| Part | PHP | Interpreted before | Interpreter mode | Compiled before | Compiler mode |
|---|---|---|---|---|---|
| `array_column` (`column-arrays.php`) | 502 ms, 24,248 KiB | 259 ms (**51.4%**) | 154 ms (30.7%), 3,144 KiB (13.0%) | 239 ms (**47.5%**) | 114 ms (22.6%), 496 KiB (2.0%) |
| `array_keys`, `array_values` (`key-arrays.php`) | 535 ms, 24,242 KiB | 230 ms (43.0%) | 146 ms (27.3%), 3,412 KiB (14.1%) | 181 ms (**33.9%**) | 107 ms (20.1%), 464 KiB (1.9%) |
| `array_count_values` (`count-arrays.php`) | 1,061 ms, 24,284 KiB | 431 ms (40.7%) | 293 ms (27.7%), 3,272 KiB (13.5%) | 356 ms (**33.6%**) | 241 ms (22.7%), 524 KiB (2.2%) |
| `range` (`range-arrays.php`) | 302 ms, 24,284 KiB | 181 ms (**59.8%**) | 121 ms (40.0%), 3,204 KiB (13.2%) | 91 ms (**30.1%**) | 66.5 ms (22.0%), 432 KiB (1.8%) |
| arrays written in the script, given to `array_first` and the others (`end-arrays.php`) | 200 ms, 24,326 KiB | 120 ms (**59.8%**) | 82.0 ms (41.0%), 3,332 KiB (13.7%) | 53 ms (**26.3%**) | 42.8 ms (21.4%), 268 KiB (1.1%) |

An array that is only kept in a variable is made too. The first five
parts with their arrays kept like that (a line that never runs gives
them to a function), 5 rounds:

| Part | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `array_column`, kept (`column-values.php`) | 478 ms, 24,252 KiB | 152 ms (31.8%), 3,204 KiB (13.2%) | 113 ms (23.6%), 500 KiB (2.1%) |
| `array_keys`, `array_values`, kept (`key-lists.php`) | 495 ms, 24,344 KiB | 140 ms (28.2%), 3,404 KiB (14.0%) | 106 ms (21.5%), 460 KiB (1.9%) |
| `array_count_values`, kept (`value-counts.php`) | 1,037 ms, 24,376 KiB | 291 ms (28.1%), 3,268 KiB (13.4%) | 239 ms (23.0%), 528 KiB (2.2%) |
| `range`, kept (`number-ranges.php`) | 265 ms, 24,340 KiB | 119 ms (44.7%), 3,264 KiB (13.4%) | 63.5 ms (23.9%), 428 KiB (1.8%) |
| arrays written in the script, kept (`end-values.php`) | 182 ms, 24,268 KiB | 79.6 ms (43.9%), 3,396 KiB (14.0%) | 43.0 ms (23.7%), 276 KiB (1.1%) |

`range` there is the nearest to its goal: 40 runs of it compiled took
23.8% to 24.3% of PHP's time.

What brought these there:

- **An array is written over the one it takes the place of, looked at
  once.** One look says that the old list has as many places and nothing
  to let go of; then its header and its values are written 4 at a time.
  Interpreted, letters are exchanged place by place, in one loop.
- **A table that `array_count_values` or `array_column` makes has no
  index and no hashes** while nothing asks for them, when it has 2 to 64
  keys, all whole numbers or all strings of up to 7 bytes. A search in it
  compares the key with all of its keys, 4 at a time; an element added or
  taken out, a larger room or a spread makes both first
  (`make_index` in `array_blocks.rs`). `array_column` finds two rows of
  one key by comparing the keys as well, so its time no longer depends on
  the numbers each run hashes with: compiled, with its tables kept, it
  took 24.3% to 27.8% of PHP's time from run to run, and takes 23.5% to
  23.9% now.
- **Values that are counted are looked at first**, 4 at a time: their
  types, and which bits they have. The loop that counts them then asks
  neither, and does two in a step.
- **`range` keeps no registers for what it seldom does**: its ways for a
  few items, for an end that a rounding passes by and for a value of
  another type are functions of their own.
- **A small table the script writes again** (`$row = [$id => 1, 'last' =>
  $size]`) is rewritten where it is, in one step of the interpreter's loop.
- **Rows of one form are read four at a time**: one check says that all
  four have the same keys at the same places.
- **The ends of an array are read with no call that keeps registers**: 24
  to 35 instructions interpreted, where `array_key_last($items)` and the
  others took 66 to 75. A float in a list has its own short way too.

The whole scripts on the same machine, 5 rounds (the one that includes
files is measured in CI):

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `script-epic-12.php` | 921 ms, 24,160 KiB | 304 ms (32.9%), 2,364 KiB (9.8%) | 91.3 ms (9.9%), 232 KiB (1.0%) |
| `script-epic-13.php` | 2,594 ms, 24,400 KiB | 628 ms (24.2%), 2,944 KiB (12.1%) | 349 ms (13.4%), 360 KiB (1.5%) |
| `script-epic-14.php` | 1,374 ms, 24,336 KiB | 359 ms (26.1%), 3,148 KiB (12.9%) | 139 ms (10.1%), 292 KiB (1.2%) |
| `script-epic-15.php` | 3,154 ms, 24,228 KiB | 784 ms (24.9%), 3,296 KiB (13.6%) | 747 ms (23.7%), 1,188 KiB (4.9%) |
| `script-epic-16.php` | 3,285 ms, 24,368 KiB | 1,108 ms (33.7%), 3,060 KiB (12.6%) | 630 ms (19.2%), 528 KiB (2.2%) |
| `script-epic-17.php` | 1,985 ms, 24,396 KiB | 688 ms (34.7%), 3,416 KiB (14.0%) | 279 ms (14.1%), 616 KiB (2.5%) |
| `script-epic-18.php` | 1,638 ms, 24,408 KiB | 646 ms (39.4%), 3,472 KiB (14.2%) | 336 ms (20.5%), 592 KiB (2.4%) |
| `script-epic-19.php` | 889 ms, 24,356 KiB | 280 ms (31.5%), 3,676 KiB (15.1%) | 120 ms (13.5%), 552 KiB (2.3%) |
| `script-epic-20.php` | 1,003 ms, 24,572 KiB | 380 ms (37.9%), 2,988 KiB (12.2%) | 186 ms (18.5%), 396 KiB (1.6%) |
| `script-epic-21.php` | 5,305 ms, 24,328 KiB | 1,347 ms (25.4%), 3,244 KiB (13.3%) | 921 ms (17.4%), 768 KiB (3.2%) |
| `script-epic-34.php` | 1,121 ms, 24,316 KiB | 487 ms (43.5%), 2,912 KiB (12.0%) | 224 ms (20.0%), 380 KiB (1.6%) |
| `script-overall.php` | 3,527 ms, 24,520 KiB | 1,658 ms (47.0%), 3,948 KiB (16.1%) | 803 ms (22.8%), 976 KiB (4.0%) |

**Against `main`** (`e14f0d9`), in turn, the middle run; the scripts
and parts not in this table take what they took, within 1.5 ms or 2.5%:

| | `main` | this story |
|---|---|---|
| `global-variables.php`, interpreted | 38 ms | 27 ms |
| `foreach-lists.php`, compiled | 7 ms | 5 ms |
| `reference-lists.php`, compiled | 7 ms | 5 ms |
| `reference-loops.php`, compiled | 8 ms | 6 ms |
| `text-offsets.php`, interpreted | 93 ms | 74 ms |
| `reference-loops.php`, interpreted | 15 ms | 12 ms |
| `foreach-lists.php`, interpreted | 12 ms | 10 ms |
| `shared-values.php`, interpreted | 42 ms | 35 ms |
| `script-overall.php` as on `main`, compiled | 911 ms | 781 ms |
| `array-literals.php`, interpreted | 86 ms | 74 ms |
| `float-numbers.php`, interpreted | 54 ms | 47 ms |
| `script-epic-18.php`, interpreted | 735 ms | 641 ms |
| `reference-lists.php`, interpreted | 16 ms | 14 ms |
| `call-names.php`, interpreted | 33 ms | 29 ms |
| `value-casts.php`, interpreted | 81 ms | 72 ms |
| `whole-calls.php`, interpreted | 28 ms | 25 ms |
| `string-forms.php`, interpreted | 142 ms | 127 ms |
| `typed-returns.php`, interpreted | 49 ms | 44 ms |
| `number-forms.php`, interpreted | 60 ms | 54 ms |
| `key-checks.php`, interpreted | 65 ms | 59 ms |
| `table-labels.php`, interpreted | 65 ms | 59 ms |
| `array-pointers.php`, interpreted | 66 ms | 60 ms |
| `linked-variables.php`, interpreted | 34 ms | 31 ms |
| `if-branches.php`, interpreted | 39 ms | 36 ms |
| `typed-returns.php`, interpreted | 53 ms | 49 ms |
| `script-overall.php` as on `main`, interpreted | 1,693 ms | 1,576 ms |
| `array-copies.php`, interpreted | 59 ms | 55 ms |
| `least-greatest.php`, interpreted | 65 ms | 61 ms |
| `worked-defaults.php`, interpreted | 49 ms | 46 ms |
| `value-comparisons.php`, interpreted | 116 ms | 109 ms |
| `script-epic-17.php`, interpreted | 729 ms | 688 ms |
| `extract-values.php`, compiled | 59 ms | 56 ms |
| `script-epic-19.php`, compiled | 126 ms | 120 ms |
| `script-epic-13.php`, interpreted | 658 ms | 628 ms |
| `loop-jumps.php`, interpreted | 96 ms | 92 ms |
| `while-loops.php`, interpreted | 49 ms | 47 ms |
| `number-rounding.php`, interpreted | 79 ms | 76 ms |
| `echo-values.php`, interpreted | 82 ms | 79 ms |
| `own-warnings.php`, compiled | 59 ms | 57 ms |
| `value-choices.php`, interpreted | 62 ms | 60 ms |
| `float-functions.php`, interpreted | 99 ms | 96 ms |
| `inner-returns.php`, interpreted | 72 ms | 70 ms |
| `script-epic-19.php`, interpreted | 288 ms | 280 ms |
| `rest-arguments.php`, interpreted | 76 ms | 74 ms |
| `assign-forms.php`, interpreted | 77 ms | 75 ms |
| **Slower:** `echo-values.php`, interpreted | 115 ms | 118 ms |
| `typed-parameters.php`, interpreted | 77 ms | 80 ms |
| `value-comparisons.php`, compiled | 49 ms | 51 ms |
| `error-reporting.php`, interpreted | 169 ms | 176 ms |
| `echo-call.php`, interpreted | 67 ms | 70 ms |
| `echo-text.php`, interpreted | 67 ms | 70 ms |
| `script-epic-12.php`, interpreted | 290 ms | 303 ms |
| `string-forms.php`, compiled | 55 ms | 58 ms |
| `print-values.php`, interpreted | 52 ms | 55 ms |
| `variables-by-name.php`, compiled | 34 ms | 36 ms |
| `plus-sums.php`, interpreted | 65 ms | 69 ms |
| `text-offsets.php`, compiled | 40 ms | 43 ms |
| `table-labels.php`, compiled | 25 ms | 27 ms |
| `converted-values.php`, compiled | 32 ms | 35 ms |
| `chosen-functions.php`, compiled | 18 ms | 20 ms |
| `chosen-functions.php`, interpreted | 40 ms | 45 ms |
| `typed-parameters.php`, compiled | 30 ms | 35 ms |

The ones that take longer run as many instructions as on `main`, or
fewer, where that was counted: interpreted `chosen-functions` (686 a
turn, 741 on `main`), `plus-sums` (1,175 and 1,305), `script-epic-12`
(3,995 and 4,247), `echo-text` (1,050 and 1,087), `error-reporting`
(2,940 and 2,947), `script-messages` (4,141 and 4,135) and, 1% more,
`print-values` (1,156 and 1,144); compiled `eval-code` (14,411 and
14,478), `string-forms` (1,259 and 1,266), `text-offsets` (914 and 922),
`table-labels` (571 and 582) and `typed-parameters` (604 and 608). What
changed is where the compiler put them. All stay below their goals but
`variables-by-name` compiled, which missed on `main` too. Eight parts of older
epics miss a goal, as they did on `main`: `for-loops`, `inner-returns`,
`defined-constants`, `function-checks`, `colon-forms` and `loop-jumps`
interpreted, `calls-by-name`, `defined-constants`, `function-checks` and
`variables-by-name` compiled. They are story 13 of epic 33 (#147).

What brought the parts there, with no new cache but the strings `range`
gives for letters (see the overview's "What nphp keeps"):

- **Results that are only looked into are not made**
  (`looked_results.rs`, `array_looks.rs`), as above: `key-lists.php`
  compiled went from 196 to 75 ms.
- **One look at a call.** The quick way (`quick_arrays.rs`) does a call
  with ordinary values and nothing to convert; interpreter mode's loop of
  numbers calls it with no function to find, and does what comes after
  the call (a jump, a count, a sum) in the same step.
- **Many places at once.** With AVX2 up to 16 places of an array are
  searched, compared or added in one step, with one test for both a value
  found and a value of another type.
- **A key is looked for with nothing to guess**: four places of a table's
  index at a time, and no jump that depends on what they hold. A wrong
  guess costs as much as ten to fifteen instructions.
- **Results written over what they replace.** `$keys = array_keys(...)`
  takes the block of the array `$keys` held; so does an array written
  with keys. No block is given back and asked for again.
- **An array written again over one that was added to.** In a loop with
  `$row = [$id, 'name' => $name]; $row[] = $size;` the array was copied
  from the script's, then made again with more room, then freed, in each
  turn. What was added is now taken out and the block used again:
  `script-overall.php` compiled went from 855 to 781 ms by this alone.
- **A whole number compared with a float or with a string of digits**
  (`5 == '5'`, `$whole <= $half`), interpreted, no longer chooses among
  the operators by a jump, and `==` of the two needs one call and not
  three: `value-comparisons.php` (epic 13) takes 116 ms, as on
  `main`, and took 120 ms in this story's build before.
- **A list given `[]` in each pass keeps its room up to 128 values**, not
  64, and also after a `foreach` by reference. It costs at most 1 KiB
  more for each such list, and saves growing it in five steps: compiled,
  `reference-loops.php` (epic 19) went from 8.1 to 5.8 ms and
  `foreach-lists.php` (epic 18) from 7.4 to 5.3 ms.
- **`$total += $first + $second` of two references is one step**,
  interpreted, and taking an element by reference ends its key's value
  itself: `shared-values.php` (epic 19) went from 45 to 34 ms.
- **A short key is one word**, hashed in one multiplication, in these
  functions and in every other lookup by a string.

**Where the runtime's pieces stand in a compiled program.** The piece of
an extension stood a multiple of 4 MiB after the runtime's own code. The
processor keeps what it learned of a jump by the low bits of its address,
so where a function of each had the same ones it took one's jumps for the
other's: `space-strings.php` took 15 ms in one build and 32 ms in the
next, with the same instructions, and `script-epic-34.php` 223 ms or 269
ms. Each piece now has its own place in those 4 MiB
(`native_layout.rs`), and these two no longer change from build to build.

**A compiled program that includes files holds less.** CI measured
`script-epic-12-include.php` compiled at 2,508 and then 2,565 KiB, 10.1%
and 10.4% of PHP's memory, over its goal; `main` was at 9.9% in one of its
runs. In CI all of a program's code counts as its memory (why is with
story 2 of epic 19), and this one has the code of 50 files. Counted
whole, as when CI's machine has read all of it, the program held 2,692
KiB on `main` and 2,700 with this story; it holds 2,472 now, where 10% of
PHP's is about 2,478:

- What the code does out of the way, for an error or a warning, is once
  in a program and not at each place: 72 KiB less.
- Code out of any loop and function runs once each time its file does. A
  sum, `$n++`, `rand()` and a value let go of there call the runtime, which
  gives the same, with no quick way before it; and what a place does with
  a warning or an error of the runtime is once for each routine. What an
  `include` sets up is one routine as well. 108 KiB less.
- A file read while the script runs that declares functions is kept for
  them, and each list in it had room for four items where most have one:
  2 KiB less for each such file, in both modes. 200 of them hold 2,020 KiB
  in all where they held 2,412.
- The list of used functions was written again until it no longer
  changed: what the program really touches, on a machine that doesn't
  read it all, is 1,856 KiB, where `main` holds 2,020.

`keep_include_program` (`compiler_mode_test.rs`) holds the size of its
code, so a change that adds to it fails before CI measures it.

**`script-epic-18.php` interpreted, on an AMD EPYC 9V45.** CI missed one
limit of time there with this story: 806 ms, 54.7% of PHP's 1,474 ms.
Other branches had missed it on that processor before (50.5% to 52.5%),
and none on another: PHP takes less time there than on CI's Xeons, where
it takes 1,540 to 1,625 ms, and nphp's interpreter, for this one of the
whole scripts, takes more. Two things were cut down. The interpreter runs 11,700
instructions a turn where it ran 13,400, and reads a value back in
another width than it was just written, for which a processor waits, 3
times a turn and not 24. On the Xeon the script went from 714 to 639 ms:

- **The loop of numbers doesn't ask whether a step's variable is one of
  the function's** (`LoopSlots` in `number_steps.rs`): one instruction in
  fifteen was that question. The bytecode compiler gives a function room
  for each slot it hands out, and compiled programs rely on it already;
  every build with debug assertions checks it, so `cargo test` does. This
  makes nearly every script faster: `script-epic-17.php` 740 to 683 ms,
  `script-epic-13.php` 669 to 635 ms.
- **A string that is only compared is not made, however many parts it
  has**: `$text === '[' . $a . '] ' . $b . ': ' . $a` compares each part
  where it is. Up to 16 bytes it was so before.
- **`'n' . $number` is one step of its own**, with the text in the step,
  for texts of up to 7 bytes and numbers of up to four digits, and so is
  comparing it with another string.
- **A value found in an array goes to its variable in two registers**,
  not through a copy on the stack, and an element that is a part of a
  string is looked at where it is, in both modes, not copied to see that
  it is no array.
- **`$count += $a === $b`** adds the comparison at the first look at it.

Of the whole scripts one takes longer than before these changes:
`script-epic-12.php`, 303 ms where it took 289 (PHP:
921 ms), by where the compiler put its steps.

**A program that never ended, on `main` too.** A compiled program that
looked for a key it didn't find, then added or took out another element
the quick way, could look for a place of the array's index for ever: the
place remembered for the missing key was not forgotten in those two ways
(`array_blocks.rs`; `array_missed_keys.php` checks it).

**Two mistakes found on the way**, neither of which was ever on `main`. A
block of exactly 1 MiB went 8 bytes past its piece of the heap, and later
blocks then lay over it (`keeps_blocks_in_their_piece` checks it). And
interpreter mode's search of many places at once took a reference for a
whole number, so `in_array` missed one in a list of more than 16
(`array_lookup_references.php` checks each place).

### Epic 21, story 2: functions that build or change an array (`comparison/parts-epic-21/`)

Measured on Dec 29, 2026 on the Xeon, PHP 8.5.13 as `php -n`, 10 rounds,
in turn. nphp refused these functions before. "First version" is this
story's first one that did every call right, with no quick way through;
"before this round" has the quick ways of the first list below.
**Memory meets its goals everywhere. Of the 24 times, 22 meet theirs (14
before this round) and 2 miss (in bold), both compiled.**

| Part | PHP | Interpreted: first version, before this round | Interpreter mode | Compiled: first version, before this round | Compiler mode |
|---|---|---|---|---|---|
| `array_merge` (`merged-arrays.php`) | 421 ms, 24,286 KiB | 685 ms, 230 ms | 186 ms (44.3%), 3,364 KiB (13.9%) | 433 ms, 168 ms | 89.3 ms (21.2%), 696 KiB (2.9%) |
| `array_merge_recursive`, `array_replace_recursive` (`deep-merges.php`) | 484 ms, 24,296 KiB | 754 ms, 286 ms | 211 ms (43.6%), 3,236 KiB (13.3%) | 480 ms, 199 ms | 139 ms (**28.8%**), 804 KiB (3.3%) |
| `array_replace` (`replaced-values.php`) | 269 ms, 24,314 KiB | 485 ms, 175 ms | 114 ms (42.3%), 3,228 KiB (13.3%) | 380 ms, 146 ms | 65.5 ms (24.3%), 676 KiB (2.8%) |
| `array_combine`, `array_flip`, `array_fill_keys` (`combined-arrays.php`) | 865 ms, 24,292 KiB | 2,791 ms, 330 ms | 270 ms (31.3%), 3,488 KiB (14.4%) | 2,531 ms, 264 ms | 208 ms (24.0%), 684 KiB (2.8%) |
| `array_fill`, `array_pad` (`filled-arrays.php`) | 354 ms, 24,286 KiB | 559 ms, 159 ms | 159 ms (45.0%), 3,300 KiB (13.6%) | 303 ms, 104 ms | 97.8 ms (**27.6%**), 616 KiB (2.5%) |
| `array_slice`, `array_chunk` (`array-slices.php`) | 555 ms, 24,322 KiB | 952 ms, 216 ms | 209 ms (37.6%), 3,372 KiB (13.9%) | 660 ms, 155 ms | 130 ms (23.4%), 688 KiB (2.8%) |
| `array_reverse` (`reversed-arrays.php`) | 454 ms, 24,340 KiB | 963 ms, 114 ms | 114 ms (25.2%), 3,166 KiB (13.0%) | 821 ms, 81.7 ms | 79.5 ms (17.5%), 684 KiB (2.8%) |
| `array_unique` (`unique-values.php`) | 1,336 ms, 24,364 KiB | 2,081 ms, 290 ms | 273 ms (20.4%), 3,220 KiB (13.2%) | 2,195 ms, 293 ms | 298 ms (22.3%), 680 KiB (2.8%) |
| `array_change_key_case` (`key-cases.php`) | 899 ms, 24,336 KiB | 1,391 ms, 155 ms | 120 ms (13.4%), 3,220 KiB (13.2%) | 1,163 ms, 127 ms | 83.7 ms (9.3%), 676 KiB (2.8%) |
| `array_push`, `array_pop` (`pushed-values.php`) | 200 ms, 24,324 KiB | 267 ms, 118 ms | 72.1 ms (36.1%), 3,084 KiB (12.7%) | 105 ms, 41.7 ms | 40.7 ms (20.4%), 640 KiB (2.6%) |
| `array_shift`, `array_unshift` (`shifted-values.php`) | 287 ms, 24,322 KiB | 324 ms, 133 ms | 136 ms (47.4%), 3,100 KiB (12.7%) | 356 ms, 60.5 ms | 60.3 ms (21.0%), 808 KiB (3.3%) |
| `array_splice` (`spliced-arrays.php`) | 440 ms, 24,318 KiB | 287 ms, 184 ms | 188 ms (42.7%), 2,776 KiB (11.4%) | 270 ms, 102 ms | 100 ms (22.7%), 572 KiB (2.4%) |

What brought the first version there:

- **A quick way for lists and for tables of short keys**
  (`quick_builds.rs`, `quick_changes.rs`). It looks at the arrays once,
  takes the block of the array the result replaces, and copies values two
  at a time and keys as they are. Strings and arrays in them are counted
  once more after the copy, only when a type seen in it needs that.
- **A table whose keys are known to differ has no index** until something
  looks for a key: `array_combine` and the others compare their keys with
  each other, and so need no hash.
- **`array_push`, `array_pop`, `array_shift`, `array_unshift` and
  `array_splice` run in the interpreter's loop of numbers**, where they
  left it for the general loop before.
- **An array goes from function to function in a register.** As a value of
  any type it was written to memory in parts and read back whole, which
  the processor waits for: up to 13% of a part's time.
- **`[<key> => <value>]` makes one block, not two** (one for a list, then
  one for a table): 42 ns to 24 ns compiled and 57 ns to 38 ns interpreted,
  where PHP takes 32 ns. Every script gains by it.

What this round added ([how each works](00-overview.md#functions-that-build-or-change-an-array)):

- **Arrays written in the call are not made**: the keys and values of
  `array_merge($a, ['k' => $v])` go to the function as they are.
- **A key made of a text and a variable makes no string**
  (`['k' . $n => $v]`, `$a['k' . $n] = $v`).
- **An array written inside another one in a loop** is written over the
  one that was there a turn before.
- **The old values are let go of in the pass that writes the new ones**,
  and a short list may take the block of a longer one.
- **A list joined into its own variable** stays in its block when it has
  room, in a compiled program.
- **`array_push` and `array_pop` of a list are steps of the interpreter's
  loop of numbers**, with no general call.
- **Keys that rise are not compared with each other.**
- **A compiled program keeps the place of every key written in the code
  twice**, once for each copy of a loop: 4 bytes more for each.

It costs some memory in compiled programs, as the runtime has more code:
`merged-arrays.php` took 560 KiB before this round and takes 696 now,
`replaced-values.php` 548 and 676, `deep-merges.php` 676 and 804 (2.8 to
3.3% of PHP's; part of it is epic 20's functions on strings, which came
with the merge of `main`).

The two that miss would have to take 13% and 9% less time, and no one
place holds them back. In `deep-merges.php` it is making the arrays
inside the arrays, whose blocks go from one turn to the next; in
`filled-arrays.php` half of the time is writing the values, 16 bytes for
each as in PHP. See "What to look at next".

**What the whole scripts needed.** With epic 20's story 4 merged, GitHub's
Xeon Platinum 8370C, which does fewer instructions in a cycle than this
one, measured `script-epic-20.php` compiled at 25.9% of PHP's time and,
once that was mended, `script-epic-34.php` interpreted at 50.05%. Both
have room now:

| Script | `main` | Now |
|---|---|---|
| `script-epic-20.php`, compiled | 398 ms | 365 ms |
| `script-epic-20.php`, interpreted | 743 ms | 731 ms |
| `script-epic-34.php`, interpreted | 491 ms | 362 ms |

- **Compiled number functions read their variables**, with no copy for the
  call; `max` and `min` are comparisons with no jump, `dechex` and its like
  take their number in a register, and the choice between the two
  quotients of `$n / 2` is made with no jump (a wrong guess on a number
  that isn't known takes 17 cycles).
- **Short strings in a register**: `strtoupper`, `strtolower`,
  `str_replace`, a search for one byte, `explode` and reading a number.
- **Two elements joined or added are read where they are** in interpreter
  mode (`$first[$a] . $second[$b]`, `$first[$a] + $second[$b]`), in one
  step, where each was copied to a temporary value: all of epic 34's parts
  take 19 to 24% less time.

The whole scripts, 10 rounds. **All meet their goals.** Story 2 added
lines to `script-epic-21.php` and `script-overall.php`, so those two take
longer than before under PHP too:

| Script | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `script-epic-12.php` | 1,283 ms, 24,204 KiB | 256 ms (19.9%), 2,392 KiB (9.9%) | 106 ms (8.3%), 240 KiB (1.0%) |
| `script-epic-13.php` | 3,564 ms, 24,448 KiB | 621 ms (17.4%), 3,284 KiB (13.4%) | 345 ms (9.7%), 388 KiB (1.6%) |
| `script-epic-14.php` | 1,839 ms, 24,384 KiB | 330 ms (18.0%), 3,248 KiB (13.3%) | 133 ms (7.2%), 392 KiB (1.6%) |
| `script-epic-15.php` | 4,137 ms, 24,302 KiB | 713 ms (17.2%), 3,648 KiB (15.0%) | 530 ms (12.8%), 1,582 KiB (6.5%) |
| `script-epic-16.php` | 5,094 ms, 24,398 KiB | 1,119 ms (22.0%), 3,336 KiB (13.7%) | 538 ms (10.6%), 708 KiB (2.9%) |
| `script-epic-17.php` | 2,455 ms, 24,428 KiB | 612 ms (24.9%), 3,700 KiB (15.1%) | 266 ms (10.8%), 662 KiB (2.7%) |
| `script-epic-18.php` | 1,641 ms, 24,368 KiB | 602 ms (36.7%), 3,828 KiB (15.7%) | 325 ms (19.8%), 628 KiB (2.6%) |
| `script-epic-19.php` | 1,114 ms, 24,378 KiB | 336 ms (30.1%), 3,844 KiB (15.8%) | 164 ms (14.8%), 632 KiB (2.6%) |
| `script-epic-20.php` | 1,693 ms, 24,568 KiB | 731 ms (43.2%), 3,780 KiB (15.4%) | 365 ms (21.5%), 908 KiB (3.7%) |
| `script-epic-21.php` | 6,810 ms, 24,374 KiB | 1,684 ms (24.7%), 3,696 KiB (15.2%) | 1,236 ms (18.2%), 848 KiB (3.5%) |
| `script-epic-34.php` | 1,118 ms, 24,300 KiB | 362 ms (32.4%), 2,744 KiB (11.3%) | 216 ms (19.3%), 436 KiB (1.8%) |
| `script-overall.php` | 5,103 ms, 24,570 KiB | 2,011 ms (39.4%), 3,904 KiB (15.9%) | 986 ms (19.3%), 1,816 KiB (7.4%) |
| `script-web.php` | 10.7 ms, 24,278 KiB | 1.4 ms (12.8%), 2,548 KiB (10.5%) | 0.3 ms (2.5%), 160 KiB (0.7%) |

**Against `main`** (`5ca72aa`), in turn, 3 rounds: the 145 scripts and
parts there add up to 19.88 s before and 19.37 s now interpreted, and to
10.60 s and 10.52 s compiled. Quicker by more than 5% and 3 ms:
interpreted `script-epic-34.php` and its 11 parts, `arrays-apart.php`
(89 ms to 73 ms), `value-counts.php` (250 ms to 212 ms),
`column-values.php` (156 ms to 137 ms), `numeric-strings.php` (47 ms to
43 ms) and what `script-epic-21.php` did before this story (1,362 ms to
1,282 ms); compiled `arrays-apart.php` (31 ms to 23 ms),
`least-greatest.php` (32 ms to 27 ms), `column-arrays.php` (109 ms to
98 ms), `script-epic-20.php` (398 ms to 365 ms) and `count-arrays.php`
(238 ms to 224 ms). Slower by as much: interpreted
`defined-constants.php` (101 ms to 107 ms), which missed its goal before,
and compiled `value-counts.php` (162 ms to 176 ms, 17.0% of PHP's). The
parts of earlier epics that miss are the same as on `main`:
`calls-by-name`, `defined-constants`, `function-checks` and `loop-jumps`
of epics 15 to 17, `links-in-eval` and `shared-calls` of epic 19, and
parts of epic 20 on types, strings and printed values.

### Epic 34: `ctype` (`comparison/parts-epic-34/`)

Each part asks one function about a string made in that turn from two
random pieces, either of which may be empty, and counts the same in a
second way. A cloud machine of 4 cores, 2026-12-25; the average of 7
rounds.

| Part | PHP | nphp interpreter | nphp compiled |
|---|---|---|---|
| `ctype_alnum` (`alnum-strings`) | 135.7 ms, 23,384 KiB | 62.8 ms (46.3%), 2,200 KiB (9.4%) | 29.0 ms (21.3%), 280 KiB (1.2%) |
| `ctype_alpha` (`alpha-strings`) | 121.4 ms, 23,336 KiB | 55.4 ms (45.7%), 2,200 KiB (9.4%) | 20.6 ms (16.9%), 276 KiB (1.2%) |
| `ctype_cntrl` (`cntrl-strings`) | 125.0 ms, 23,312 KiB | 54.5 ms (43.6%), 2,204 KiB (9.5%) | 19.1 ms (15.3%), 248 KiB (1.1%) |
| `ctype_digit` (`digit-strings`) | 119.1 ms, 23,276 KiB | 54.3 ms (45.5%), 2,204 KiB (9.5%) | 18.8 ms (15.8%), 244 KiB (1.0%) |
| `ctype_graph` (`graph-strings`) | 136.5 ms, 23,260 KiB | 60.2 ms (44.1%), 2,204 KiB (9.5%) | 23.9 ms (17.5%), 280 KiB (1.2%) |
| `ctype_lower` (`lower-strings`) | 129.0 ms, 23,400 KiB | 56.1 ms (43.5%), 2,204 KiB (9.4%) | 20.4 ms (15.8%), 248 KiB (1.1%) |
| `ctype_print` (`print-strings`) | 135.2 ms, 23,344 KiB | 58.5 ms (43.3%), 2,204 KiB (9.4%) | 24.1 ms (17.8%), 280 KiB (1.2%) |
| `ctype_punct` (`punct-strings`) | 124.6 ms, 23,280 KiB | 55.4 ms (44.5%), 2,200 KiB (9.5%) | 20.3 ms (16.3%), 248 KiB (1.1%) |
| `ctype_space` (`space-strings`) | 116.6 ms, 23,348 KiB | 53.0 ms (45.5%), 2,204 KiB (9.4%) | 17.6 ms (15.1%), 248 KiB (1.1%) |
| `ctype_upper` (`upper-strings`) | 122.8 ms, 23,388 KiB | 54.9 ms (44.7%), 2,204 KiB (9.4%) | 18.4 ms (15.0%), 248 KiB (1.1%) |
| `ctype_xdigit` (`xdigit-strings`) | 124.7 ms, 23,400 KiB | 59.1 ms (47.3%), 2,204 KiB (9.4%) | 22.9 ms (18.4%), 248 KiB (1.1%) |
| the epic's script (`script-epic-34.php`) | 1293.4 ms, 23,460 KiB | 510.1 ms (39.4%), 2,428 KiB (10.3%) | 249.0 ms (19.3%), 368 KiB (1.6%) |

Most of a turn is not `ctype`: two `rand()`, four elements read and a
join. Before what follows the parts took 44 to 57% of PHP's time
interpreted and 25 to 32% compiled. What brought them down:

- **a compiled join of two short strings** (up to 16 bytes each) is put
  together over the string the variable held with no jump on how long the
  parts are, which nothing can foresee: from about 26 to 12 ns with the
  two `rand()` before it;
- **a compiled join of two elements** (`$list[$i] . $list[$j]`) reads two
  strings from their places in the lists, where each was copied to a
  temporary value, counted and let go of again: the epic's script went
  from 24.4% to 19.4% of PHP's time;
- **an element read from a list at a whole number**, in interpreter mode,
  takes no call and keeps no register aside when it is a number or a
  string: from about 67 instructions to 48, the call around it 7 fewer;
- **an extension's call on a value made for it** (`ctype_digit($a . $b)`)
  and the `if` around it are one step in interpreter mode; the string
  stays in its place and the next one is written over it;
- **`ctype_alnum`, `ctype_alpha`, `ctype_graph` and `ctype_print`**, the
  kinds most text is of, look at a string of up to 8 bytes in 8 steps,
  with no jump that depends on where it ends or fails. For the other
  kinds, which mostly fail at the first byte, that was slower.

The compiled program with `include` came over its memory limit (10.03%):
the compiler had put other functions of the piece for `eval` into their
callers. `write_used_functions.py` now counts a function that of the
measured scripts only `script-epic-12-include.php` takes among the rare
ones, which are built small: that script has no loop, and takes 12% of
PHP's time where 30% is allowed. Read whole it holds 2,274 KiB, 2,366
before `ctype` and 2,384 with it before this.

### Epic 33: `script-overall.php` against a PHP that waits less

Read through a pipe, PHP writes each `echo` by itself unless its output
is buffered, as a web server's always is. With `output_buffering=65536`
PHP is faster on the scripts that print much, and `script-overall.php`
compiled no longer kept its limit of 25%. Its loop prints, raises
messages for a handler, and has a `$$name` in the same frame as its
sums.

An Intel Xeon at 2.60 GHz, 2026-12-30; the middle of 15 rounds in turn,
read through a pipe; peak memory from `compare_parts.py`.

| Script | PHP | interpreter before | interpreter now | compiled before | compiled now |
|---|---|---|---|---|---|
| `script-overall.php` | 6,586 ms | 3,182 ms (48.3%), 4,244 KiB | 3,030 ms (46.0%), 4,028 KiB | 1,657 ms (25.2%), 1,808 KiB | 1,478 ms (22.4%), 1,784 KiB |
| `script-epic-16.php` | 3,012 ms | 1,765 ms (58.6%), 3,732 KiB | 1,457 ms (48.4%), 3,448 KiB | 847 ms (28.1%), 700 KiB | 756 ms (**25.1%**), 700 KiB |
| `script-epic-20.php` | 2,500 ms | 1,139 ms (45.6%), 4,120 KiB | 1,112 ms (44.5%), 3,844 KiB | 575 ms (23.0%), 896 KiB | 573 ms (22.9%), 908 KiB |

`script-epic-16.php` compiled is still just over its limit on this
processor. CI's took it in 18.1% of PHP's time before this, with PHP
buffered. The times of the other epics' scripts are the same as before
within the spread. Interpreted, every script holds 5 to 9% less memory;
compiled, 12 KiB less to 44 KiB more (`script-epic-12-include.php`, 1,616
to 1,660 KiB, 6.9% of PHP's).

What brought them down:

- **types beside a variable found by its name**, compiled: one `$$name`
  in a function or file made the compiler forget the type of every
  variable and temporary value there. Now it forgets the variables' types
  only, and only after an instruction that may write one behind its name
  (12,690 to 11,650 instructions a turn of the overall script, and its
  compiled program is 33 KB smaller);
- **a message for a handler**, in interpreter mode: the handler's values
  go straight into its frame, and `trigger_error` with a string goes to it
  with no list of messages between; a copy of a variable that has no
  value warns and goes on without the general way;
- **short outputs**, in interpreter mode: what `echo` prints waits in
  4,096 bytes, which go out when the next don't fit and at the end;
- **`error_reporting`, `memory_get_usage` and `memory_get_peak_usage`**,
  compiled, have quick ways as `ini_get` has, and a string given to a
  function of the script takes its place in the frame at once.

#### Second round: rare paths apart (Dec 30, 2026)

Compiled programs only: `script-overall.php` runs 11,640 → 10,706
instructions a turn (counted before the build's profiles were written
again), and its middle time goes from 1,533 to 1,398 ms (9% less; the least
of 20 runs in turn, 1,437 to 1,301 ms), on a Xeon at 2.60 GHz. The other
scripts take 0 to 4% less, compiled. Compiled memory is at most 8 KiB more, or up
to 60 KiB less. What brought it down:

- **the rare part of what programs call most is a function of its own**:
  copying and letting go of a value, printing a number, reading a value as
  text, sums, the array's own pointer and calls by name. The usual part
  then saves no registers;
- **a short string's key in a table of at most 4 places** is looked for by
  going through the places, with no hash;
- **strings compared with one of 1 to 8 bytes written in the script** are
  compared in the program's own code, with no call;
- **`$row[] =` and arrays emptied and filled again** go their short way
  first, and values that hold no block are written over with nothing to let
  go of.

What it costs: 2 KB of code, so one more page (4 KiB) in every program, and
in the memory of the smallest (148 to 152 KiB).

In interpreter mode nothing is won: `script-overall.php` takes the same
time within the spread. `script-epic-19.php` takes 4 to 5% longer and
`script-epic-12.php` 2 to 3%, with 0.3% more instructions in the first: the
code is the same, placed elsewhere by the profile recorded again.

Tried and left out: one `rand()` shared by both modes (1 to 4% slower),
search windows placed by how often they are used, and going back into a
loop's quick way after fewer steps (3 to 24 tried, no difference).

#### Third round: the loop of numbers goes on (Dec 30, 2026)

Interpreter mode only. CI's EPYC 9V74 measured `script-overall.php` at
52.7% interpreted (the limit is 50%). It now takes 8% less time (the middle
of 60 short runs in turn, 162.8 to 150.0 ms, on a Xeon at 2.60 GHz) and
runs about 8% fewer instructions. What brought it down:

- **a step that needs the interpreter no longer ends the loop of numbers**
  (`RunHost`, `run_host_step`): `echo` of a text or a variable, variables
  and functions by a worked-out name, `@`, short calls and an extension's
  tests. The loop left at each of these, and the steps after it ran in the
  interpreter's general loop until the next turn;
- **jumps forward to a loop's end, and globals a script's own frame reads**,
  are steps of that loop too (`JumpThenTurn`, `ReadOwnGlobal`);
- **a call by name with more values than the function has parameters** takes
  the short way, if the function doesn't ask for them.

Such a step takes longer from there than in the general loop, so a turn
goes there only with enough steps of numbers to make up for it
(`count_lost_steps`). Without that rule `script-epic-34.php`, whose loops
are mostly calls to `ctype`, took 29% longer.

The other scripts, interpreted, before and after (middle of 8 runs in turn):

| Script | Before | After |
|---|---:|---:|
| `script-epic-12.php` | 339.5 ms | 335.7 ms |
| `script-epic-13.php` | 972.9 ms | 969.7 ms |
| `script-epic-14.php` | 536.6 ms | 478.0 ms |
| `script-epic-15.php` | 1,180.8 ms | 1,141.5 ms |
| `script-epic-16.php` | 1,516.6 ms | 1,496.5 ms |
| `script-epic-17.php` | 936.8 ms | 899.3 ms |
| `script-epic-18.php` | 999.0 ms | 996.5 ms |
| `script-epic-19.php` | 575.1 ms | 523.6 ms |
| `script-epic-20.php` | 1,202.6 ms | 1,184.4 ms |
| `script-epic-21.php` | 2,721.4 ms | 2,815.4 ms |
| `script-epic-34.php` | 563.9 ms | 555.2 ms |

`script-epic-21.php` took 3% longer in these runs, and 1% less in a single
run of `compare_parts.py`. In one run of each, interpreted memory went from 44 KiB less
to 88 KiB more. The comparison as CI runs it met every limit there:
`script-overall.php` took 43.5% interpreted and 21.1% compiled,
`script-epic-16.php`, the nearest, 47.9% and 24.3%.

Tried and left out: running these steps outside the loop and coming back
(no gain: about 115 instructions each time), and two elements joined or
added as one step of the loop (`script-epic-34.php` still 29% slower).

## What to look at next

Ordered by how far each part is from its goal, or by how much it would
bring to every script.

0. **`script-epic-16.php`, in both modes, against a buffered PHP.** It takes
   24% of PHP's time compiled (the limit is 25%) and 49 to 50% interpreted
   (50%) on a Xeon at 2.60 GHz; `script-overall.php` took 49.3% interpreted
   on CI's Xeon Platinum 8573C:
   [the numbers](#phps-output-buffered-dec-29-2026).
0. **`script-epic-18.php` compiled on AMD's Zen 5.** It takes 23.0% of PHP's
   time there (up to 23.9%, the limit is 25%), in CI on the EPYC 9V45. What
   is left is the length of the loop's code. Half of a program's variables
   are reached with 4-byte offsets, as each temporary value has a slot of
   its own; giving a slot again would save about 3% of the bytes.
0. **Epic 21's functions that build an array.** Two of story 2's 24 times
   miss, both compiled: `deep-merges` (28.8%) and `filled-arrays` (27.6%).
   What would help the first: tables of the same keys that share them, so
   that only values are copied. The second: a list of whole numbers with
   8 bytes for each. `replaced-values` (24.3%), `combined-arrays` (24.0%)
   and `array-slices` (23.4%), compiled, are close to their goal.
0. **Arrays that epic 21's functions give and a script keeps.** All goals
   are met. The nearest are compiled and only keep their arrays in a
   variable: `range` (24.0%), arrays written in the script (23.7%) and
   `array_column` (23.6%). What is left there is the array itself: its
   block and a value of 16 bytes for each element, as in PHP. It takes
   another way to keep one to gain much more (a list of whole numbers
   with 8 bytes for each, rows that share their keys).
0. **Epic 20's functions on numbers.** All goals are met. The nearest
   are compiled `float-functions` (21.4%; the functions themselves, which
   follow glibc's steps for PHP's last bit, take most of it) and
   `number-bases` (20.6%) and, interpreted, `float-functions` (42.7%).
0. **Epic 17's parts.** Improvement 17.1 has to be measured on the
   i5-10400 first: by its estimate every part meets the interpreted
   goal, four of them within 5 points (`number-forms`, `value-choices`,
   `colon-forms`, `string-forms`). Compiled `string-forms` (25.2%) still
   misses: half its time is in the two routines that join a string's
   parts and compare a string with them (`nphp_join_parts`,
   `nphp_compare_parts`), about 120 and 150 instructions a call.
   Compiled `colon-forms`, `value-choices` and `loop-jumps` add a
   comparison to a total (`$total + ($value > 1)`), which takes the loop out
   of its copy with no type checks: a loop of whole numbers that knew
   `true` and `false` too would keep them in it. In interpreter mode
   `script-overall.php` runs in the interpreter's own loop of steps,
   where each of epic 17's lines costs a step: its loop is left for the
   loop of numbers only where a turn starts, or at a text or a random
   number with 24 number steps or more after it.
1. **Arrays** (improvement 18.1, #231): **`nested-arrays.php`
   interpreted is at its limit** (49.3% with main's build, 50.1% to
   50.8% with story 4's, the same day on the Xeon): each of its turns
   makes and frees three arrays and walks four paths of two or three
   keys, about 60 instructions for each key and 70 for each array, in
   code that has no step left to join. It needs a shorter way for a
   path of keys the script names, or for arrays made and freed in one
   turn. `table-labels.php` interpreted is next (48.5%). With story 5
   it took 50.3% (51.2% before the story's own work), `table-labels.php`
   48.7%, and story 5's three parts 35.0 to 37.8% interpreted and 11.5
   to 14.0% compiled. What story 5 leaves: an array the script writes
   and never reads again as an array is still made
   (`$first_list = [$first_number, 2, 3];` in `array-spreads.php`, three
   a turn), and `call_user_func_array` with a name and a known list is
   still a call found by its name. Every other
   part is below its time
   goal in both modes since improvement 18.2's tenth round, each by 2.4
   points or more after story 3 (the nearest is compiled
   `nested-arrays.php`, at 22.6%; `array-copies.php` takes 39.4% and
   19.7%); and
   `script-epic-18.php` (44.5% interpreted and 21.6% compiled after
   story 5, with the story's lines in it; 43.7% and 20.8% after
   story 3, which gave it more to do, on the Xeon; 44.5% and 20.3% after
   improvement 18.2's twelfth round; 46.6% and 22.0%
   after its eleventh, which CI measured at 49.2% and 23.4%; 47.5% and
   23.2% after its tenth, which CI measured at 43.3% and 23.6%, with
   every check passing since then; 50.7% and
   23.2% after its ninth, which CI measured at 51.3% and 23.6%; 51.4% and 27.6% after its eighth, which
   CI measured at 51.5% and 28.5%; 53.4% and
   37.2% after its seventh round, 57.0% and
   36.8% after its sixth, 63.0% and
   37.1% after its fifth, 73.9% and 39.4%
   after its fourth, 74.8% and 40.7%
   after its third, 80.6% and 41.1% after its second,
   on the Xeon; 85.1% and 46.5% after 18.1's second).
   Its first round took the block made and freed for each
   array written again, and for each list emptied, out of both modes;
   its second the hash of a whole-number key found again, and the block
   of an empty array (see "Improvement 18.1" above, with the list of
   what each kind of line still costs). The script needs about half the
   instructions it runs, in both modes, and no piece is more than a
   tenth of them: improvement 18.2 (#240) changes how the steps of
   arrays run. Left: in interpreter mode each read
   or write of an element is a step outside the loop of numbers, which
   copies or counts the value, and `nested-arrays` pays about 200
   instructions for each path of keys, whatever its keys; in
   both modes a key that is a whole number, or isn't written in the
   script, is hashed at each read, and an array made new in each turn
   (`$new['a']['b'][] = ...`, `(array) $number`) is a block taken and
   given back for each level.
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
