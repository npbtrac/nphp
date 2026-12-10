---
name: nphp-two-modes
description: What nphp's two modes promise (interpreter mode is flexible like PHP, compiler mode is optimised with trade-offs) and its targets (faster than PHP, far less memory). Use when designing, building or reviewing a feature, writing an epic or a story ticket, or deciding how compiler mode treats something PHP decides while a script runs (files, settings, includes, names, caches).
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

Compiler mode may decide once, when it compiles, what PHP decides while a
script runs, when that makes the program faster or smaller. Decided so
far:

- a PHP file with a fixed name is built into the program: changing it
  means compiling again;
- settings are the values given to `nphp compile`: the program reads no
  ini file when it runs (the owner's decision, 2026-12-10);
- `__FILE__` and `__DIR__` are the paths the files had when compiled.

The list that counts is the table in
[dev-docs/00-overview.md](../../../dev-docs/00-overview.md#which-mode-to-choose).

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
2. Does it come from outside the script (a file on the disk, an ini
   file, the machine)? Then compiler mode may fix it when compiling, if
   that makes the program faster or smaller.
3. A new trade-off gets a line in the table of the overview, in the same
   pull request, and a line in the ticket. Do not ask the owner again for
   each case of kind 2: decide by this rule and say what you decided.

Do not add a trade-off to interpreter mode.

## The targets: faster than PHP, and far less memory

Both modes must be faster than PHP 8.5.13 and hold less memory, for
everything nphp learns. The limits CI checks are in
[dev-docs/00-overview.md](../../../dev-docs/00-overview.md#the-targets):
time not more than 80% of PHP's in interpreter mode and 50% in compiler
mode, memory not more than 25% in both.

**Memory matters most.** nphp is written in Rust to hold far less memory
than PHP, not just to stay under the limit:

- choose the layout that holds less memory when the time limit still
  holds with it;
- a change that makes nphp hold more memory says why in its pull request,
  even when the limit still holds;
- a pull request gives PHP's and nphp's time and memory as absolute
  numbers, not only as percentages.
