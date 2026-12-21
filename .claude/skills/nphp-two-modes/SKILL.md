---
name: nphp-two-modes
description: What nphp's two modes promise (interpreter mode is flexible like PHP, compiler mode is optimised with trade-offs) and its targets (faster than PHP, far less memory). Use when designing, building or reviewing a feature, writing an epic or a story ticket, or deciding how compiler mode treats something PHP decides while a script runs (files, settings, includes, names, caches), or anything about the place a program runs in (`__FILE__`, `__DIR__`, paths, the environment, the machine, the clock).
---

# nphp's two modes, and what each promises

The owner's rule, in one sentence: **people who want PHP's flexible way of
running use interpreter mode; people who want the most speed and the
least memory use compiler mode, and accept its trade-offs.**

## Interpreter mode: flexible, as PHP is

Interpreter mode behaves as `php` does, also where PHP decides something
while a script runs:

- a file is read each time it runs, so a change shows at once;
- a setting is read when the script starts (`-d name=value`, an ini file);
- nothing has to be built before a script runs.

Never make interpreter mode less flexible than PHP to gain speed. It still
has to meet its targets.

## Compiler mode: optimised, with trade-offs

Compiler mode may decide once, when it compiles, **what describes the
site's code**, when that makes the program faster or smaller. Decided so
far:

- a PHP file with a fixed name is built into the program: changing it
  means compiling again;
- settings are the values given to `nphp compile`: the program reads no
  ini file when it runs (the owner's decision, 2026-12-10).

The list that counts is the table in
[dev-docs/00-overview.md](../../../dev-docs/00-overview.md#which-mode-to-choose).

## What a compiled program always reads when it runs

A site is compiled in one folder and on one machine and runs in another
(`/build/site`, then `/var/www/site`). So **what describes the place and
the moment the program runs is never fixed when compiling** (the owner's
decision, 2026-12-10):

- where the site is: `__FILE__`, `__DIR__`, and every path PHP gives for
  a file of the site (messages, `get_included_files()`, backtraces);
- how the program was started: `$argv`, `$_SERVER['SCRIPT_FILENAME']`,
  `DOCUMENT_ROOT`, `PHP_BINARY`, `php_sapi_name()`, `getcwd()`;
- files that are not compiled code: what the site reads and writes, and
  a PHP file included by a worked-out path that is not in the program;
- environment variables: `getenv()`, `$_ENV`;
- the machine: host name, `php_uname()`, the folder for temporary
  files, the process id, the user;
- the clock;
- everything of the request;
- random numbers, and the memory and time the script has used.

The full list, with the epic that brings each, is in
[dev-docs/00-overview.md](../../../dev-docs/00-overview.md#what-a-compiled-program-reads-when-it-runs).

The program keeps only the part of each compiled file's path below the
site's root, and finds the root when it starts (the folder the program
file is in, or `--root`). The compiler still knows which file
`__DIR__ . '/name.php'` names, so the `include` stays compiled in.
Until epic 16 (#126), story 1, is built, `main` still writes the full
paths of the moment of compiling into a program.

Not on the list, because PHP takes them from settings and not from the
machine: the time zone (`date.timezone`, `UTC` when nothing sets it) and
a path given in a setting.

What a script does to itself while it runs still works in compiler mode,
as in PHP: `ini_set`, `eval`, `define`, an `include` with a worked-out
path. [dev-docs/05-compiler-ways.md](../../../dev-docs/05-compiler-ways.md)
has the 8 ways to compile such things.

## How to decide a new case

When PHP decides something while a script runs, and you have to say what
compiler mode does with it:

1. Does the script itself change it while running (`ini_set`, `eval`, a
   name worked out in the script)? Then it works in compiler mode too,
   by one of the 8 ways.
2. Does it describe the place or the moment the program runs (a folder,
   a path, the environment, the machine, the clock, the request, a file
   that is not compiled code)? Then it is read when the program runs,
   always. Ask: "is the answer still right when the program is copied to
   another folder on another machine?" If not, it is not fixed.
3. Does it describe the site's code or its settings (a PHP file with a
   fixed name, what it declares, a setting's starting value)? Then
   compiler mode may fix it when compiling, if that makes the program
   faster or smaller.
4. A new trade-off gets a line in the table of the overview, in the same
   pull request, and a line in the ticket. Do not ask the owner again for
   each case of kind 3: decide by this rule and say what you decided.
5. Test a thing of kind 2 by compiling in one folder and running the
   program in another.

Do not add a trade-off to interpreter mode.

## The targets: faster than PHP, and far less memory

Both modes must be faster than PHP 8.5.13 and hold less memory, for
everything nphp learns. The limits CI checks are in
[dev-docs/00-overview.md](../../../dev-docs/00-overview.md#the-targets):
time not more than 80% of PHP's in interpreter mode and 50% in compiler
mode, memory not more than 25% in both; `script-overall.php` not more
than 50% and 20% interpreted, 25% and 10% compiled. Each part of an epic has
stricter goals (below 50% and 20% interpreted, 25% and 10% compiled):
see [the benchmarks skill](../nphp-benchmarks/SKILL.md).

**Memory matters most.** nphp is written in Rust to hold far less memory
than PHP, not just to stay under the limit:

- choose the layout that holds less memory when the time limit still
  holds with it;
- a change that makes nphp hold more memory says why in its pull request,
  even when the limit still holds;
- a pull request gives PHP's and nphp's time and memory as absolute
  numbers, not only as percentages.
