# The 8 ways to compile what PHP decides while it runs

[What can block compiler mode](04-compiler-blockers.md) puts every
blocker of PHP 8.5.13 in one of 8 groups, and gives each group a way.
This page describes each way: how it works (built in epic 15, #107, or
only designed), what it costs in program size and speed, and what a
later epic must not do, so the way stays open.

The costs were measured with the comparison scripts of that time (Scripts
1 to 4, removed by improvement 12.1, #196) on one machine (Dec 2026, an Intel i5-10400,
release build). A compiled program that uses none of these features is
the same as before epic 15: a script that echoes one variable compiles
to 66,930 bytes, and Script 1 to 68,182 (68,525 before epic 15).

| | Group | The way | Built |
|---|---|---|---|
| 1 | Code that does not exist yet when the script is compiled | the program carries nphp's interpreter | `eval`, includes with a worked-out path |
| 2 | The script's own text and files, read while it runs | the program keeps the text of its files | no: designed |
| 3 | Names that are only known while the script runs | tables of names | variables, functions and constants |
| 4 | Functions and classes declared only in some runs | everything compiled ahead, switched on when declared | functions of included files (epic 14), and those declared inside `if`, loops and functions (epic 19) |
| 5 | A script that looks at itself | the program carries a description of itself | `__FILE__`, `__DIR__`, `__LINE__` |
| 6 | Code that pauses, or runs at a moment the compiler doesn't see | state outside the stack; checks at fixed points | no: designed |
| 7 | Things that hide a value's type | only that function uses general values | `$$name`, `eval`, `include` |
| 8 | Settings and facts that can change after compiling | each marked fixed or read while running | no: designed |

## 1. The program carries nphp's interpreter

**How it works.** nphp's reader (`script_reader.rs` and the files it
uses) and its interpreter (`script_interpreter.rs`) build without
Rust's standard library, with `--cfg nphp_runtime`, into the runtime's
piece for `eval` (`runtime/eval_runtime.rs`, with `runtime/eval_glue.rs`).
PHP's functions on strings, and those that build or change an array, are
in it as data, and become code that can run at the first call of one of
them (`runtime/late_code.rs`): some machines read all the code of a
program into memory when it starts, so code that a script never runs
would count.
nphp copies that piece into a program only when its script uses `eval`
or an include with a worked-out path; it is linked at its own address
below the program's memory, and its own allocations come from the
program's heap. When the code arrives:

- the compiled code calls `nphp_run_eval` with the code (or the path and
  the include's word), the place of the `eval` (file, real path, line),
  and the scope: the first slot of its frame and the table of its
  variables' names;
- the piece reads and checks the code with the same front end and the
  same messages, declares its functions, and runs it in an interpreter
  of its own, with a copy of the scope's variables, found by their
  names; the variables the code leaves are copied back, by name, and
  those it made go into the scope's place for variables made by name;
- code from `eval` calls the script's compiled functions through the
  table of functions and their general entrance; compiled code calls a
  function `eval` declared through the piece (`nphp_call_eval_function`),
  which a function's number of 2^40 or more stands for;
- `define` in either writes the program's one table of constants;
  `include_once` reads the program's marks of the files it carries
  (one byte each) and the piece's own list of the others.

**What it costs.** The piece is about 530 KB: a program that uses `eval`
is 598,040 bytes, against 66,930 without. It costs nothing to a program
that doesn't use it, and nothing to the rest of a program that does:
Script 4 (changed in story 8) runs its loop in 199 ms in compiler mode,
`eval` only at its end. Each `eval` reads, checks and prepares its code
as interpreter mode does, and copies the scope's variables in and out:
its cost grows with the code's length and the scope's variables, not
with the program. Code that arrives runs at interpreter mode's speed.

**What a later epic must not do.**
- Build anything in the reader or the interpreter that needs Rust's
  standard library (files, threads, `HashMap`'s random seed) outside a
  `#[cfg(not(nphp_runtime))]` part with a runtime twin: the piece would
  no longer build.
- Give compiled code and interpreted code two copies of anything that is
  shared: functions, constants, the files that ran, and later classes,
  static properties and `static` variables. Each has one table in the
  program's memory, which both read and write.
- Keep a value in a form only compiled code understands across a call
  into the piece: values cross as 16-byte cells, by the rules of
  [values](02-values.md).

## 2. The program keeps the text of its files

**How it works (designed, not built).** A program keeps the text of a
file only when its script uses an entry of group 2 on that file (reading
`__FILE__`, `highlight_file`, `php_strip_whitespace`, a `__halt_compiler`
data part). Questions about a compiled file (does it exist, when was it
changed, its size) are answered with what was true when it was compiled,
as PHP with OPcache's `validate_timestamps` off does. Files the program
reads by a worked-out path are on the disk, and are asked about there.

**What it costs.** The file's bytes, once, in the program's constants;
nothing for a script that doesn't ask.

**What a later epic must not do.**
- Answer a question about a compiled file from the disk without the
  mark: the program can run on a machine without the file.
- Keep the text of every file in every program: Script 1's size is
  measured, and must not grow.

## 3. Tables of names

**How it works.** The program keeps tables of names only for what the
script can reach by name:

- **variables**: a function that uses `$$name`, `${...}`, `eval` or an
  include with a worked-out path keeps a table from each of its
  variables' names (sorted by their bytes) to its slot (the frame's name table), and a place for
  variables made by name while it runs; every other function keeps
  none;
- **functions**: a script that calls a function by its name
  (`$name()`, `call_user_func`, `function_exists`, `is_callable`) or
  uses `eval` keeps a table of its functions by their lower-case names,
  with a mark for those on from the start; each function has a plain entrance, for the calls the compiler
  sees, and a general one, which checks the values and goes to the
  plain form when they fit ([functions](03-functions.md));
- **constants**: one table by name; a read of a constant by its plain
  name caches the value at that place once the constant exists, since a
  constant never changes; `define` adds to the table.

The runtime's piece for names (`runtime/names_runtime.rs`) finds names
in these tables, and is copied only into programs that use them.

An extension's functions, constants and settings are found the same way;
[a program carries](10-extensions.md#which-extensions-a-compiled-program-carries)
the extensions it names, and all that could have a name it works out.

**What it costs.** About 109 KB for the piece: a program with `$$name`,
a call by name or `define` is 176,296 bytes. A variable found by name
costs a search of its frame's sorted table; a call by name, a search of
the table of functions and the general entrance's checks; a constant
read by its plain name, one search the first time at that place and a
load from its cache after. Script 4 calls
`make_label` by name half a million times and reads `SCALE_DIVISOR` five
million times, and stays at 52% of PHP's time in interpreter mode and
36% in compiler mode: interpreter mode reads a cached constant in one
step of its loop, and a call by name there remembers the last name it
found.

**What a later epic must not do.**
- Drop a name the program can be asked for: an object's properties
  must stay reachable by their names, a class's methods and constants
  too, and arrays' string keys are names in the same sense.
- Take a function's plain entrance away because it can also be called
  by name: every script that calls anything by name would lose its
  speed.
- Keep tables for code that can't be reached by name: a function that
  uses none of these features stays a frame of numbered slots.

## 4. Everything compiled ahead, switched on when declared

**How it works.** Every function a script can declare is compiled into
the program, whether its declaration runs or not. A declaration that
runs switches its name on: one byte per function in the program's
memory, set when the `include` of its file runs (epic 14). A call of a
function that is off stops with "call to undefined function", as PHP's.
A function declared inside `if`, a loop or another function works the
same way (epic 19, story 6): two declarations of one name are both
compiled, and the one that runs is switched on. Classes will too.

**What it costs.** One byte per function, and one check at a call of a
function that isn't on from the start; nothing for the others. A name
with several declarations is called by its name
([way 3](#3-tables-of-names)), and carries the piece for names.

**What a later epic must not do.**
- Compile only the declarations that are sure to run: which one runs is
  known only then.
- Let a name stand for two bodies at once: switching one on while the
  other is on is PHP's "cannot redeclare".

## 5. The program carries a description of itself

**How it works.** The program carries the files, lines, names,
parameters and comments a script can ask about, and only those it asks
about. Built: `__LINE__` is a value written into the program when it is
compiled; `__FILE__` and `__DIR__` are the site's root, found once when
the program starts (the folder its file is in, or `--root`), and the
part of the path below the root that the program keeps for each file
(epic 16, story 1): the place where a site runs is never written into
it. Each such text is put together once, when the program starts. In
code that arrives while running they are worked out when the code is
read. Every instruction that can fail already knows
its file and line (epic 12). Later: `__FUNCTION__`, `__CLASS__`,
`__METHOD__`, Reflection, attributes and doc comments, as tables of
constants built from the front end's tree.

**What it costs.** Nothing at run time: a value written in the
program. Its size grows only with what the script asks about.

**What a later epic must not do.**
- Throw away the front end's files, lines, names or comments before the
  compiler has written what the script asks about.
- Answer from the disk at run time: the program gives the paths of the
  moment it was compiled, also after the folder moves.

**What changes (epic 16, #126, story 1).** A site is compiled in one
folder and runs in another, so the full path is the wrong thing to
write: the program will keep the part of each path below the site's
root, and find the root when it starts
([the overview](00-overview.md#what-a-compiled-program-reads-when-it-runs)).
The cost stays nothing in a loop: each path a script asks for is put
together once, when the program starts. The rule above then reads: do
not ask the disk for the name of a compiled file, and do not write the
folder of the moment of compiling into a program.

## 6. State outside the stack; checks at fixed points

**How it works (designed, not built).** A generator or a fiber keeps its
frame in memory of its own, not on the machine's stack, so it can stop
and go on: its slots, the place it stopped at (a number the function's
code jumps on), and the values in flight. What comes from outside while
the script runs (`pcntl_signal` handlers, `register_tick_function`, a
timeout, a client that went away) is checked at fixed points: the end
of a loop's turn and a call, with one load and one jump. Shutdown
functions and destructors run in the order PHP runs them, from a list
the program keeps.

**What it costs.** For a function that pauses, its frame's slots in
memory instead of on the stack, and one jump on entry. The checks cost
one load and one jump at each loop end and call, only in a script that
registers something to check.

**What a later epic must not do.**
- Keep a pausing function's values in machine registers or on the
  stack across a point where it can pause.
- Add checks to every program: only a script that registers a handler
  pays for them.

## 7. Only that function uses general values

**How it works.** Every nphp value carries its type (epic 13), and the
compiler works on plain machine numbers wherever it can prove a type.
`$$name`, `eval` and an include with a worked-out path can change any
variable of the function they are in, so that function's variables keep
their types in their cells and are found by name too; the functions that
use none of them keep their plain numbers (built in epic 15, stories 2,
5 and 6). Later, `&`, `global`, `static`, `extract` and the built-in
functions that write into a variable they are given make the variables
they reach general in the same way, and only those.

**What it costs.** For the function that falls back, each operation
checks its operands' types, as interpreter mode does; nothing for the
others. Script 4's `show_totals` falls back; its loop and its three
other functions keep their speed.

**What a later epic must not do.**
- Make a whole script general because one of its functions uses one of
  these: only that function, or only the variables a reference
  reaches.
- Assume a variable's type across a call into code that arrives while
  running (`eval`, an include): that code can write any variable of the
  function.

## 8. Each setting marked fixed or read while running

**How it works (designed, not built).** Each setting (`ini_set`,
`set_include_path`, `date_default_timezone_set`, `setlocale`,
`error_reporting`) and each fact about the machine (`PHP_OS`,
`php_uname`, `getenv`, `sys_get_temp_dir`, the working folder) is marked
either "fixed when compiling" or "read while running". A setting's
starting value is fixed when compiling: it describes the site, and the
program has the values it was compiled with (`ini_set` still changes it
while the script runs). A fact about the place or the moment the
program runs (the folder, the environment, the machine, the clock, the
request) is read while running, always, by
[the list in the overview](00-overview.md#what-a-compiled-program-reads-when-it-runs):
a program is compiled in one place and runs in another. A value read
while running is asked for at the moment the script needs it; a setting the script can change is kept
in the program's memory and read where it applies.

The settings of an extension follow the same rule, each with its mark in
the extension's description ([extensions](10-extensions.md#4-constants-and-settings)).

**What it costs.** A setting read while running is a load from the
program's memory where it applies, or a system call the first time;
nothing for one fixed when compiling.

**What a later epic must not do.**
- Fix a value when compiling that PHP lets a script change, or that
  depends on the machine that runs the program (the time zone, the
  working folder, the environment).
- Read a setting at every operation when it can change only through
  one function: read it where the change happens.
