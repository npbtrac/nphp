# Benchmarks: nphp against PHP

Everything nphp is measured on against PHP, with time and memory for
PHP and for both of nphp's modes, to come back to when improving speed
and memory (epic 33, #147). The limits are in
[00-overview.md](00-overview.md): at most 80% of PHP's time in
interpreter mode, 50% compiled, and 25% of PHP's memory in both.

Recorded on Dec 19, 2026, after improvement 15.1 (#202, PR #203), on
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

- **Parts of `script-epic-15.php`**: each part alone, in its loop of
  1,000,000 turns (`comparison/parts-epic-15/`). PHP, interpreter mode
  and the compiled program run in turn, 10 rounds (4 for `eval`), each
  command once timed and once for its memory; the middle run of each.

  ```bash
  cargo build --release
  PHP_BINARY=/usr/bin/php8.5 python3 comparison/parts-epic-15/compare_parts.py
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
| `script-epic-12.php`, only numbers and loops | 1,001 ms, 16,751 KiB | 324 ms (32.3%), 3,000 KiB (17.9%) | 103 ms (10.3%), 212 KiB (1.3%) |
| `script-epic-12.php` | 2,399 ms, 16,735 KiB | 414 ms (17.3%), 3,063 KiB (18.3%) | 123 ms (5.1%), 280 KiB (1.7%) |
| `script-epic-12-include.php` (100 files, each included once) | 10.27 ms, 16,853 KiB | 3.16 ms (30.8%), 3,607 KiB (21.4%) | 1.82 ms (17.7%), 2,049 KiB (12.2%) |
| `script-epic-13.php` | 5,508 ms, 16,932 KiB | 1,490 ms (27.1%), 3,135 KiB (18.5%) | 941 ms (17.1%), 329 KiB (1.9%) |
| `script-epic-14.php` | 3,175 ms, 16,896 KiB | 1,500 ms (47.2%), 3,109 KiB (18.4%) | 425 ms (13.4%), 313 KiB (1.9%) |
| `script-epic-15.php` | 6,880 ms, 16,839 KiB | 2,849 ms (41.4%), 3,744 KiB (22.2%) | 1,584 ms (23.0%), 2,913 KiB (17.3%) |
| `script-overall.php` | 3,120 ms, 16,793 KiB | 1,067 ms (34.2%), 3,051 KiB (18.2%) | 431 ms (13.8%), 469 KiB (2.8%) |

`script-web.php` is not timed: `web_server_comparison_test` checks that
every answer nphp gives behind nginx and Apache is PHP's, byte for byte,
but measures neither time nor memory.

## Parts of `script-epic-15.php`

| Part (file in `comparison/parts-epic-15/`) | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `function_exists`, `is_callable` (`function-checks.php`) | 220 ms, 16,762 KiB | 169 ms (76.6%), 2,960 KiB (17.7%) | 84 ms (38.0%), 384 KiB (2.3%) |
| `define`, `defined`, `constant` (`defined-constants.php`) | 297 ms, 16,824 KiB | 211 ms (70.9%), 2,968 KiB (17.6%) | 129 ms (43.4%), 388 KiB (2.3%) |
| `$$name`, `${...}` (`variables-by-name.php`) | 170 ms, 16,754 KiB | 133 ms (78.0%), 2,956 KiB (17.6%) | 76 ms (44.6%), 384 KiB (2.3%) |
| `$name()`, `call_user_func`, `func_num_args`, `func_get_arg` (`calls-by-name.php`) | 330 ms, 16,796 KiB | 281 ms (85.1%), 2,960 KiB (17.6%) | 136 ms (41.1%), 384 KiB (2.3%) |
| `eval` with new code each turn, and its `return` (`eval-code.php`) | 2,073 ms, 16,708 KiB | 1,468 ms (70.8%), 3,634 KiB (21.8%) | 802 ms (38.7%), 2,810 KiB (16.8%) |
| `__FILE__`, `__DIR__`, `__LINE__` (`place-constants.php`) | 21.6 ms, 16,784 KiB | 16.1 ms (74.5%), 2,952 KiB (17.6%) | 8.9 ms (41.0%), 384 KiB (2.3%) |
| `echo` with four values (`echo-values.php`) | 1,773 ms, 16,760 KiB | 158 ms (8.9%), 3,016 KiB (18.0%) | 79 ms (4.5%), 448 KiB (2.7%) |
| an empty script (`<?php` only) | 8.1 ms, 16,678 KiB | 0.8 ms (10.1%), 2,744 KiB (16.5%) | 0.3 ms (3.9%), 168 KiB (1.0%) |

Each part has what it needs from the others set in its own loop: the
`echo` part sets its four values from `rand()`, and the `eval` part its
`$slot_number`. Before Dec 19, 2026 they didn't, so each turn gave PHP's
warnings about variables with no value (four and two), and the numbers
recorded for those two parts until then were mostly the time to print
warnings.

PHP's `echo` time is mostly PHP writing each `echo` out at once, from
the command line; nphp keeps its output in a buffer and writes it in
large pieces.

## What to look at next

Ordered by how close each is to a limit, or by how much it would bring
to every script.

1. **Interpreter mode's memory floor.** An empty script holds 2,744 KiB,
   16.5% of PHP's before the script does anything; about 2,240 KiB of it
   is nphp's own code, counted once its pages are read. A smaller
   program, or fewer pages read at start, helps every script.
2. **`eval`'s memory.** The `eval` part and `script-epic-15.php` are the
   closest to the memory limit: 21.8% and 22.2% in interpreter mode,
   16.8% and 17.3% compiled. A compiled program that uses `eval` carries
   nphp's interpreter and keeps the code `eval` read (up to 1.5 MiB; see
   "What nphp keeps" in the overview).
3. **`eval`'s time when its text is new.** Each `eval` makes an
   interpreter, gives it the scope's variables and takes them back,
   about 2,300 machine instructions over many small steps.
4. **Calls by name in interpreter mode** (85.1%), and calls in general:
   making and leaving a function's frame (its slots and its call record)
   is most of what is left, and direct calls pay it too.
   `script-epic-14.php`, about functions, is the slowest whole script in
   interpreter mode (47.2%).
5. **Variables by name** (78.0% interpreted, 44.6% compiled): each read
   or write hashes the name and searches the frame's names and the
   variables made by name; compiled, it is the part closest to its time
   limit.
6. **Constants made while running, compiled** (43.4%): each `defined()` or
   `constant()` of a name worked out while running joins the name and
   searches the constants (`resolve_own_call`).
7. **Joins in compiled programs** (`'text' . $value`): over 100 machine
   instructions each (127 before improvement 15.1's last change, not
   counted since), part of them counting the memory taken when the
   target's block can't be used again.
8. **`include`**: 3.16 ms against PHP's 10.27 ms, most of PHP's being
   its start; interpreter mode holds 3,607 KiB (21.4%) for 100 files.
9. **The web page**: `script-web.php` has no numbers yet. A benchmark of
   requests per second and memory behind nginx and Apache, against
   PHP-FPM, would fill the gap.
