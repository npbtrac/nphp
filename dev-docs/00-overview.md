# nphp: overview

nphp is being rebuilt from nothing (epic 12, #79). The new nphp is a very
simple PHP engine, written in Rust, that runs **two scripts and nothing
else**, and runs them fast from the first day. The old engine, which ran
WordPress and Laravel, is kept on the
[`legacy/main`](https://github.com/npbtrac/nphp/tree/legacy/main) branch and
in the history; none of its code is used.

## What it runs

**Script 1**, `loop_sum.php`, adds 25 million random numbers:

```php
<?php
$sum = 0;
for ($i = 0; $i < 25000000; $i++) {
    $sum = $sum + rand(1, 10);
}
echo $sum;
```

**Script 2** is two files in one folder. `index.php`:

```php
<?php
$sum = rand(1, 100) + rand(1, 100);
echo include('view.php');
```

and `view.php`:

```php
<strong> Value is <?php echo $sum ?>
```

PHP 8.5.13 answers Script 2 with, for a sum of 98, `<strong> Value is 981`:
the `1` is what `include` returns, printed by the `echo` in `index.php`.

## What nphp understands

The list is complete: anything else is refused before the script runs, with
the file, the line and what is not supported.

| | What | Used by |
|---|---|---|
| Tags | `<?php` and `?>`; text outside them is printed as it is; `<?=` prints a value | all; `<?=` from epic 17 (#127), story 7 |
| Values | whole numbers and floats as PHP writes them: in decimal (`12`, `1.5`, `.5`, `1e3`, `.5e-3`), hex (`0x1A`), binary (`0b101`) and octal (`017`, `0o17`), with `_` between digits (`1_000_000`); a whole number too large for 64 bits is a float, as in PHP; `true`, `false`, `null` (any case), strings in `'...'`, `"..."`, heredoc (`<<<TEXT`) and nowdoc (`<<<'TEXT'`), with a `b` before them or not, with every escape of PHP and with variables in them (`"$name"`, `"{$name}"`, `"${name}"`), one character of a string (`$text[0]`, `$text[-1]`), read and changed ([strings](02-values.md#strings-and-joining)) | all; the written forms of numbers from epic 17 (#127), story 2; heredoc and nowdoc, variables in strings, the other escapes and `$text[0]` from story 5 |
| Variables | `$name`, and `=` to give one a value; `+=`, `-=`, `*=`, `/=`, `%=`, `**=`, `.=`, `&=`, `\|=`, `^=`, `<<=` and `>>=`, which work on the value it has, and `??=`, which gives one only to a variable with none or `null`; giving a value is itself a value, anywhere in an expression (`$a = $b = 1`, `if (!$found = find_item())`); a variable found by its name, `$$name` and `${expression}`, which can make a variable, with all of these and `++` and `--`; `isset($a, $b)`, `empty($a)` and `unset($a, $b)`, of a variable, one found by its name and a character of a string ([below](02-values.md#casts-isset-empty-and-unset)) | all; `$$name` from epic 15, story 2; all but `=` from epic 17 (#127), story 3; `isset`, `empty` and `unset` from story 6 |
| Operators | `+`, `-`, `*`, `/`, `%`, `**`, `-`, `+` and `~` before a value, the casts `(int)`, `(float)`, `(string)`, `(bool)` and `(void)` (and the old names `(integer)`, `(double)`, `(boolean)` and `(binary)`, with PHP's deprecation), `&`, `\|`, `^`, `<<`, `>>`, `.` to join, `==`, `!=`, `<>`, `===`, `!==`, `<`, `<=`, `>`, `>=`, `<=>`, `!`, `&&`, `\|\|`, `and`, `or`, `xor`, `? :`, `?:`, `??`, `++` and `--` before and after a variable, with PHP's order of operators (`**` groups from the right and binds tighter than a sign before it: `-2 ** 2` is `-4`; `and`, `or` and `xor` bind less than `=`; two `? :` in a row need parentheses, or PHP's fatal error stops the script before it runs); `??` gives no warning for a variable with no value; `&`, `\|`, `^` and `~` on strings work byte by byte, as in PHP; INF, NAN and -0.0 print as PHP prints them; `**` on floats gives glibc's `pow()` to the bit, as PHP gets it | Script 4; `**`, `~`, `&`, `\|`, `^`, `<<`, `>>` and `+` before a value from epic 17 (#127), story 2; casts from story 6; `++` and `--` before a variable from story 3; `<=>`, `<>`, `and`, `or`, `xor`, `? :`, `?:` and `??` from story 4 |
| Conditions | `if (...) { ... }`, then any number of `elseif (...) { ... }` or `else if (...) { ... }`, and one `else { ... }`; any value is a condition (`false`, `0`, `0.0`, `''`, `'0'` and `null` are false); `switch` with `case` and `default`, which compares with `==` and falls through; `match`, which compares with `===`, gives a value and stops with PHP's `UnhandledMatchError` when nothing is identical; `if (...): ... elseif (...): ... else: ... endif;` and `switch (...): ... endswitch;` ([below](02-values.md#switch-match-and-jumps)) | Script 3; `switch`, `match` and the forms with `:` from epic 17 (#127), story 7 |
| Loops and jumps | `while (...) { ... }`; `do { ... } while (...);`; `for (start; condition; step) { ... }`, each part with several expressions or none; `while (...): ... endwhile;` and `for (...): ... endfor;`; `break` and `continue`, with how many loops and `switch`es they leave (`break 2`); `goto name` and `name:` in the same function or file, not into a loop or a `switch` | Script 3, Script 1; all but `while` and `for` from epic 17 (#127), story 7 |
| The end of a script | `exit`, `exit(3)`, `exit('text')` and `die`, from any depth, also from a function, an included file and `eval`: the functions for the end run, and the process ends with the number's low byte | epic 17 (#127), story 7 |
| Function | `rand(min, max)`; `call_user_func(name, ...)`, `function_exists(name)`, `is_callable(name)`, and inside a function `func_num_args()` and `func_get_arg(position)`; `define(name, value)`, `defined(name)`, `constant(name)` | Script 1, Script 2; the others from epic 15, stories 3 and 4 |
| Constants | a constant `define` made, read by its name (`TAX_PERCENT`, case-sensitive), anywhere, once `define` has run; `true`, `false` and `null`; `PHP_INT_MAX`, `PHP_INT_MIN`, `PHP_FLOAT_EPSILON`, `PHP_FLOAT_MAX`, `PHP_FLOAT_MIN`, `PHP_FLOAT_DIG`, `NAN`, `INF` and `PHP_EOL`; `const NAME = value;` at the top level of a file, with a value PHP can work out from numbers, strings, constants and operators; `declare(strict_types=1);` is accepted (what it changes comes in epic 19) | `const` and `declare` from epic 17 (#127), story 7; `define` from epic 15, story 4; PHP's constants of numbers from epic 17 (#127), story 2 |
| Functions | `function name($a, $b) { ... }` at the top level of a file (an included file's exist once its `include` has run), calls to it, `return`, and calls of a function by itself or in a circle, at least 100,000 deep ([functions written in PHP](03-functions.md)); a function found by its name, `$name(...)`, in any case and with a leading `\` | Script 4 (epic 14, story 5); `$name(...)` from epic 15, story 3 |
| Code made while the script runs | `eval(code)`: the code (without `<?php` at its start; `?>` and text after it are printed) is read and checked when the `eval` runs, and runs in the scope of the `eval` (it reads, changes and makes that function's variables, or the script's); it can call the script's functions and declare functions, which exist from then on for the whole script; `return value;` ends it and `eval` gives the value, otherwise `null` (`false` for no code); `eval` inside `eval`, 64 deep. In a compiled program, the program carries nphp's reader and interpreter for it | epic 15, story 5 |
| Output | `echo` with one value or several, separated by commas; `print`, which gives `1` | all; `print` from epic 17 (#127), story 7 |
| Warnings and errors | PHP's warnings, notices, deprecations and errors, printed as `php -n` prints them ([below](#when-nphp-refuses-a-script-or-stops)); `error_reporting(level)`, `trigger_error(message, level)` and `user_error`, `error_log(message, type, destination)` (types 0, 3 and 4), `@` before an expression; `E_ALL`, `E_WARNING`, `E_NOTICE`, `E_DEPRECATED`, `E_USER_ERROR`, `E_USER_WARNING`, `E_USER_NOTICE`, `E_USER_DEPRECATED` and PHP's other levels | Script 4; epic 16 (#126), story 2 |
| Settings | `ini_get(name)`, `ini_set(name, value)` and `ini_alter`, `ini_restore(name)`, `get_cfg_var(name)`, `php_ini_loaded_file()`, `php_ini_scanned_files()`, `ini_parse_quantity(text)`, as PHP gives them; the settings `display_errors` (on the output, on the error output with `stderr`, or off), `log_errors` (each message also on the error output, `PHP Warning:  ...`), `error_reporting`, `memory_limit` and `max_execution_time` ([below](#settings)) | epic 16 (#126), story 4 |
| Time | the time limit, `max_execution_time` (`0`, none, when nothing sets it): a script that works longer ends with PHP's `Maximum execution time of N seconds exceeded` error and runs its functions for the end; `set_time_limit(seconds)` ([below](#the-time-limit)) | epic 16 (#126), story 6 |
| Memory | the memory limit, `memory_limit` (`128M` when nothing sets it, `-1` for none): a script that passes it ends with PHP's `Allowed memory size of N bytes exhausted` error and runs its functions for the end; `memory_get_usage(real)`, `memory_get_peak_usage(real)`, `memory_reset_peak_usage()` ([below](#the-memory-limit)) | epic 16 (#126), story 5 |
| Functions for a warning and for the end | `set_error_handler(name, levels)` with a function's name (or `null`) and the levels it takes, `restore_error_handler()`, `get_error_handler()`, and `register_shutdown_function(name, values...)`, as PHP runs them: the handler gets the level, the message, the file and the line, runs with no handler set, and PHP prints the warning too when it gives `false`; `E_USER_ERROR` ends the script unless a handler takes it; functions for the end run after the script ends, also after an error ends it, in the order they were given, and one can give another; a function the script declares, code from `eval` declares, or one of nphp's own | epic 16 (#126), story 3 |
| Comments | `// ...` and `# ...` (to the end of the line or `?>`), `/* ... */` | Script 3 |
| Files | `include('name')` with a fixed file name in the same folder; the included file sees the variables of the scope that includes it (the script, or a function), and `include` gives `1` | Script 2 |
| Files found while the script runs | `include`, `include_once`, `require` and `require_once` of any expression, with or without parentheses; a path that is not absolute is looked for in the folder of the file that includes (subfolders and `..` too); `return value;` at a file's top level ends it and its `include` gives a copy of the value (in the script's own file it ends the script); the `_once` words run a file once, by any path to it, and give `true` after. A fixed name, or `__DIR__` (or `__FILE__`) joined with fixed texts, is read before the script runs, and compiled into the program; a worked-out path is read when its `include` runs, also by a compiled program, which looks in [the place it runs in](#what-a-compiled-program-reads-when-it-runs) | epic 15, story 6; `__DIR__ . '/name.php'` compiled in from epic 16, story 1 |
| The script's place | `__FILE__` (the full path of the file it is written in, with every link followed), `__DIR__` (its folder) and `__LINE__` (its line), in any case, and `__FUNCTION__` (the name of the function it is in, or `''`; from epic 17, story 7); in an included file, that file's; inside `eval`, the file and line of the `eval` followed by ` : eval()'d code` (`__DIR__` the file's folder), and the line inside the code. A compiled program gives [the place it runs in](#what-a-compiled-program-reads-when-it-runs): its root and each file's part below the root | epic 15, story 7; the place a program runs in from epic 16 (#126), story 1 |

A value is a whole number (64 bits), a float, a string, `true`, `false`
or `null`, with PHP's rules ([values of several types](02-values.md)): a whole
number that overflows becomes a float, `/` gives a float unless the
division is exact, `true` and `false` count as 1 and 0 and `null` as 0,
floats print as PHP prints them (`0.3`, `1.0E+25`, `INF`, `-0`), and a
string that is a number (`'5'`, `' 1.5e3 '`) counts as one.
PHP's warnings, notices and deprecations are printed as `php -n` prints
them, on the output, with the file's full path and the line, and the
script goes on: a variable read before it has a value, `--` on `null`,
printing or joining `NAN`, a string that only starts with a number
(`'5 apples' + 1`), a float with a fraction where a whole number is
wanted, an include whose file can't be opened, and the others PHP gives
for what is on the list (epic 16, #126, story 2). An error PHP throws or
a fatal error ends the script as PHP ends it: `Fatal error: Uncaught
DivisionByZeroError: Division by zero in /site/index.php:7`, the stack
trace with each call's values, `thrown in ...`, and exit code 255, after
what it printed. `error_reporting()` chooses what is reported, `@`
silences an expression, and `trigger_error()` gives a script's own. The
settings are `php -n`'s unless the script or its owner change them
([settings](#settings)).
A function set by `set_error_handler()` takes the warnings first, and
the functions given to `register_shutdown_function()` run when the
script ends (story 3): after its last line, after `exit` (epic 17, story
7) or after an error ends it. `exit` in one of them skips the others.

nphp's own limits stop a script with nphp's message on the error output
(`nphp: error: ...`), naming the file and the line, and exit code 255:
strings that would take more than 1 GiB together, calls nested deeper
than 4,000,000 or whose variables would take more than 1 GiB (both only
with no memory limit or a very high one: PHP's limit stops a script
first, [the memory limit](#the-memory-limit)), more than 1,048,576
variables made by name in one scope or constants made by `define`, a
superglobal found by its name (`${'_GET'}`, an array in PHP), a name PHP
has that nphp doesn't yet (a function, `$name = 'strlen'`, also in
`function_exists`, or a constant, `PHP_VERSION`), `func_get_arg()` called
by name, `define` with a third value, a file over 64 MiB, and `eval` and
`include`, with calls between their code and the script, nested more
than 64 deep (a file that includes itself by a worked-out path, as PHP
runs out of memory); in a compiled program, code from `eval` (or a file
included by a worked-out path) too large for the program's heap to read
and run (64 MiB of code needs more than the heap's largest block).
Code from `eval` that is wrong or uses something not on the list is
refused when the `eval` runs, naming `file.php(N) : eval()'d code` and
the line inside the code, as PHP does.
`rand(min, max)` gives each number from min to max with the same chance,
seeded differently on each run, as PHP's does; when min is above max it
picks from max to min, as PHP does.

### Settings

nphp reads its settings as PHP's command line reads them (epic 16, #126,
story 4): an ini file given with `-c file` or `-c folder` (its
`php-cli.ini`, then its `php.ini`), else the one `PHPRC` names; then the
`*.ini` files of the folders `PHP_INI_SCAN_DIR` names (separated by
`:`); then each `-d name=value`. `-n` reads no ini file, no `PHPRC` and
no scan folder. nphp has no built-in folder of its own for them, as PHP
has (`/etc/php/8.5/cli` here): an empty part of `PHP_INI_SCAN_DIR`, which
names PHP's, is left out. An ini file is read as PHP reads it: sections
(`[HOST=...]` and `[PATH=...]` are for web servers and left out),
comments, quotes, `${NAME}` and `${NAME:-default}` from the environment,
`on`, `off` and the others, `E_*` constants and `| & ^ ~ !` with
parentheses. `nphp compile` takes the same options and reads the same
files; the program has those settings and reads no ini file, no `PHPRC`
and no scan folder when it runs ([compiler mode's trade-offs](#the-two-modes)).

nphp has five settings of its own: `display_errors`, `log_errors`,
`error_reporting`, `memory_limit` ([the memory limit](#the-memory-limit))
and `max_execution_time` ([the time limit](#the-time-limit)). Every other
setting PHP 8.5.13 has (213 of them, without extensions) has PHP's
built-in value: `ini_get('precision')` gives `14`. An ini file, `-d` or
`ini_set` that gives one of them another value is nphp's error, until
epic 30 (#140) brings them; so is an ini line nphp can't read yet (an
array, `list[] = 1`, or a PHP constant other than `E_*`), and a line PHP
finds wrong, where PHP prints a syntax error and reads none of the rest.

### The memory limit

`memory_limit` is the most memory a script may hold (epic 16, #126,
story 5): `128M` when nothing sets it, `-1` for no limit, set with `-d`,
an ini file or `ini_set`, in both modes. A script that passes it ends
with PHP's error, exit status 255, and its functions for the end still
run:

```text
Fatal error: Allowed memory size of 8388608 bytes exhausted (tried to allocate 8388608 bytes) in /site/mem.php on line 6
Stack trace:
#0 {main}
```

As in PHP, the stack trace shows only the call that ran, and a function
that calls itself without end is stopped by this limit.

nphp counts what a script holds as PHP would count the same things, and
never more: the bytes of its strings (PHP adds a header to each), and
for each call that runs, PHP's 80 bytes of a call's header and 16 bytes
a variable (interpreter mode) or the stack the call takes (compiler
mode). So a script that runs within a limit under PHP 8.5.13 runs within
it under nphp. nphp's own memory (the code it read, its tables) is not
counted. Counting must cost the script nothing it would notice:
interpreter mode counts strings and frames 64 KiB ahead at a time (for
each thread's strings and each interpreter's frames), so most strings
and calls don't touch the script's count, and what is counted ahead and
not used yet, at most 128 KiB for each, is far less than the headers
nphp leaves out. A compiled program checks a string with one comparison
while it holds less than 2 MiB, and its calls check only the stack
limit they always checked, which the runtime moves as strings come and
go. The numbers are nphp's own: `memory_get_usage()` and
`memory_get_peak_usage()` give its count, and the bytes in "tried to
allocate", and how deep calls got when they passed the limit, are not
PHP's. With `true`, `memory_get_usage(true)` and
`memory_get_peak_usage(true)` give the count in whole pieces of 2 MiB,
never less than one, as PHP's real usage: 2097152 for a small script, as
in PHP.

A limit below that real usage is refused, as PHP refuses it: `ini_set`
gives `false` with PHP's warning `Failed to set memory limit to N bytes
(Current memory usage is 2097152 bytes)`, and the old limit stays; set
with `-d` or an ini file, the warning is printed when the script starts,
`in Unknown on line 0`, and PHP's built-in `128M` stays (a compiled
program prints it each time it starts). A value that is not well written
gives PHP's `Invalid "memory_limit" setting` warning first.

### The time limit

`max_execution_time` is the most time a script may work, in seconds
(epic 16, #126, story 6): `0` (none) when nothing sets it, as `php` on
the command line has it, set with `-d`, an ini file or `ini_set`, in
both modes. `set_time_limit(seconds)` sets it too and gives `true`;
both start the count again from zero. A value is read as PHP reads it
(`' 7x'` is 7, `'abc'` is 0, and 0 or less is none). As in PHP on
Linux, the limit counts the time the script works, not the time it
waits. A script that passes it ends with PHP's error, exit status 255,
and its functions for the end still run:

```text
Fatal error: Maximum execution time of 1 second exceeded in /site/loop.php on line 5
Stack trace:
#0 {main}
```

As in PHP, a timer sends a signal when the time passes, and the script
stops at the next place PHP stops it: where a loop jumps back to (the
error names the line of the loop's first step) or the start of a
function. Interpreter mode looks before each step whether a script on
any thread passed its limit, one read, and stops only at those places;
its timer counts the time of the thread the script runs on, so each
script of the web server has its own. A compiled program's timer counts
the program's time; the head of each loop looks for the signal's mark
in the program's memory, and the signal also sets the stack limit every
call already checks, so calls look for nothing more. A program whose
script can't set a limit (no `set_time_limit`, `ini_set`, `ini_alter`,
`ini_restore`, `eval`, worked-out `include` or call by a worked-out
name) and that was compiled with none has no look at all: Scripts 1 and
3 are such programs.

### When nphp refuses a script or stops

A script is read and checked whole, with every file it includes, before
any of it runs. Anything not on the list stops it there, with the file,
the line and the thing that isn't supported, and the exit code 255, as
PHP's for a fatal error:

```text
nphp: not supported: the operator "|>" in loop_sum.php on line 4
nphp: syntax error: unexpected end of file, expecting ";" in view.php on line 1
```

A function declared twice, a parameter named twice, or two `? :` in a
row without parentheses, is PHP's fatal error, which PHP finds before the script runs, in PHP's words:

```text
Fatal error: Cannot redeclare function add_two() (previously declared in /site/lib.php:2) in /site/index.php on line 5
Stack trace:
#0 {main}
```

While the script runs, PHP's warnings and errors come as PHP prints
them ([above](#what-nphp-understands)), and nphp's own limits as
`nphp: error: the strings would take more than 1 GiB of memory in
index.php on line 7`; what the script printed before stays printed.
Hostile scripts are refused, never crash nphp: a file over 64 MiB,
nesting deeper than 1000 levels (parentheses, `+` chains, loops), and
fixed-name includes deeper than 64 files. A file that includes itself
by a fixed name, directly or through others, is included again when the
include runs, as any worked-out path, up to that same limit.

What differs from PHP, in both modes, until a later story or epic:

- a syntax error is in nphp's words: PHP's parser names the tokens it
  expects from its own grammar;
- a function declared twice in an included file is refused before
  anything runs, where PHP prints what came before the `include`;
- a stack trace shows only the parameters' values of a function that
  doesn't ask for its call's values (`func_get_arg`), where PHP shows
  every value the call gave;
- when both go to one terminal, `error_log()`'s lines (on the error
  output) and the page (on the output) may come in another order than
  PHP's, which writes its output at once;
- in a compiled program, a stack trace through code from `eval` that
  calls the script's functions misses the frames of those calls;
- `call_user_func` given to `register_shutdown_function()`: an error
  in the function it calls misses the frame of `call_user_func` itself
  in the stack trace;
- a script that passes its memory limit: the bytes it asked for, and
  how deep its calls got, are nphp's own numbers, as are those of
  `memory_get_usage()` and `memory_get_peak_usage()` ([the memory
  limit](#the-memory-limit)); with `true`, a script that holds more
  than 2 MiB may get fewer pieces of 2 MiB than in PHP, which holds
  more;
- a script that passes its time limit inside a function that calls
  itself, with no loop: where it stops (the line and the frames of the
  stack trace) is nphp's own, as the signal comes at any moment; a
  compiled program names the line of the call it stops at, where PHP
  names the first line of the function;
- a function for the end that loops without end after the time limit
  stopped the script runs until it sets a limit of its own, where PHP
  stops it after 2 more seconds.

### Hostile input and nphp's limits

A script, code from `eval` and an included file are input nphp must
survive (epic 16, #154): whatever they hold, both modes end with PHP's
error, nphp's refusal or the script's result, never with a signal, a
panic, a hang or memory that grows without end. Each limit, and what
happens past it, the same in both modes:

| Limit | Value | Past it |
|---|---|---|
| `memory_limit` | `128M` (PHP's) | PHP's `Allowed memory size of N bytes exhausted` ([the memory limit](#the-memory-limit)): strings, calls' frames, a function for the end set aside (80 bytes and 16 for each value, as PHP counts it) and a handler set aside for `restore_error_handler` (16 bytes) all count |
| `max_execution_time` | none (PHP's on the command line) | PHP's `Maximum execution time of N seconds exceeded` ([the time limit](#the-time-limit)), also in a loop with no step of its own (`while ($i < 5) {}`) |
| error handlers that run inside each other (a handler that sets itself and raises a warning) | 10,000 | PHP's error for its C stack, which PHP reaches after about 9,600: `Uncaught Error: Maximum call stack size of 8339456 bytes (zend.max_allowed_stack_size - zend.reserved_stack_size) reached. Infinite recursion?`, with PHP's default numbers |
| calls nested inside each other | 4,000,000 | `nphp: error: ...`; the memory limit stops a script long before, unless it is off |
| `eval` and `include`, with calls between their code and the script, nested | 64 | `nphp: error: eval and include, with calls between their code and the script, nest more than 64 deep` |
| nesting in a file or code from `eval` (parentheses, blocks, `+` chains) | 1,000 levels | `nphp: not supported: nesting deeper than 1000 levels` |
| a file's size | 64 MiB | `nphp: cannot read a file: ...: the file is larger than 64 MiB` |
| constants made by `define` | 1,048,576 | `nphp: error: more than 1048576 constants made by define()` |
| variables made by name in one scope | 1,048,576 | `nphp: error: more than 1048576 variables made by name in one scope` |
| strings together | 1 GiB | `nphp: error: the strings would take more than 1 GiB of memory`; the memory limit stops a script long before, unless it is off |

`crates/nphp/tests/hostile_input_test.rs` runs each case of the list
in both modes, each limit at its value and one past it, and 600 scripts
made at random from the comparison's own scripts (lines put in, taken
out, swapped or given edge values; bytes cut, repeated or replaced),
from a fixed seed, so a failure shows again on any machine. A longer
run is for one's own machine:

```bash
NPHP_RANDOM_CASES=100000 NPHP_RANDOM_SEED=7 cargo test --release --test hostile_input_test -- --ignored
```

Every `unsafe` block of the compiled program's runtime
(`crates/nphp/runtime/`) says why it holds, and a `panic!`, `unwrap` or
`expect` left there says why no script reaches it: a panic in a
compiled program would end it with no PHP message. Every test that
starts nphp or a program waits a limited time for it, and every CI job
has a time limit, so a hang fails a test instead of holding CI.

What differs from PHP, in both modes:

- a script that nests error handlers past the limit: the stack trace
  shows the handler's call with the two values the script's handler
  takes, where PHP shows `[internal function]` and all four;
- a script whose handlers or functions for the end pass the memory
  limit: the bytes it asked for are nphp's own numbers.

### Float power

`**` on floats (and on whole numbers whose power doesn't fit 64 bits)
calls the C library's `pow()` in PHP, so its last bit is glibc's
(epic 17, #127, story 2). nphp has glibc's `pow()` (since glibc 2.28,
Arm's optimized-routines, MIT licensed) ported step by step with its
tables, in `crates/nphp/src/float_power.rs`, for both modes: a compiled
program has no C library to call. glibc builds it twice, and takes the
build that fuses a product and a sum into one step (`fma`) on a
processor with FMA and AVX2, the other build on any other; the two
round a few results in a million apart in the last bit. nphp asks the
processor the same way when it runs, once, so on any machine its result
is PHP's there: 24,000,000 powers of every kind gave glibc 2.43's bits
in both builds. (On AMD's processors with FMA4 and no FMA, of 2011 and
2012, glibc takes a third build and nphp the one without fused steps.)
The crate's test `match_c_library` checks 200,000 of them against the
machine's glibc (`f64::powf`) on every run of `cargo test`.

## The two modes

```bash
# Interpreter mode: read the script and run it, as php does.
nphp loop_sum.php

# Compiler mode: write a machine code program, then run it, with no nphp
# and no PHP installed.
nphp compile loop_sum.php -o loop_sum
./loop_sum

# A site whose script is below its root (Laravel's public/index.php):
# the program, put in the root, finds the site's files there; --root
# when running names another folder.
nphp compile public/index.php --root . -o site
./site
./site --root /var/www/site
```

### Which mode to choose

- **Interpreter mode is the flexible one.** It runs a script as `php`
  does, also where PHP decides something while the script runs: a file
  is read each time it runs, so a change shows at once, and a setting is
  read when the script starts.
- **Compiler mode is the optimised one.** It gives the most speed and the
  least memory, and trades some of that flexibility for them: what PHP
  decides while a script runs, compiler mode may decide once, when it
  compiles.

Both modes print what PHP prints, and both must be faster than PHP and
hold less memory ([the targets](#the-targets)). They differ in the
trade-offs of compiler mode, which this table lists:

| What | Interpreter mode | Compiler mode |
|---|---|---|
| A PHP file of the site | read each time it runs: a change shows at once | built into the program: a change shows after compiling again (a file included by a worked-out path is still read when it runs) |
| Settings (`memory_limit`, `max_execution_time` and the others; from epic 16, #126, story 4) | read when the script starts: `-d name=value`, `-c`, `PHPRC` and `PHP_INI_SCAN_DIR` ([settings](#settings)) | the values `nphp compile` read with the same options: the program reads no ini file, no `PHPRC` and no scan folder when it runs (`${NAME}` in an ini file is read when compiling), and a setting is changed by compiling again; `ini_set` still changes one while it runs |
| The web server | a change to a script shows on the next request | a change shows when the folder is compiled again |
| What the machine needs | nphp | nothing: no nphp and no PHP |

What a script does to itself while it runs works in both modes, as in
PHP: `ini_set`, `eval`, `define`, an `include` with a worked-out path.

A new trade-off is allowed only in compiler mode, only when it makes the
program faster or smaller, only for what describes the site's code or
its settings, and only with a line in this table. Interpreter mode is
never made less flexible than PHP to gain speed.

### What a compiled program reads when it runs

A site is built in one folder and on one machine, and runs in another:
compiled in `/build/site`, it runs in `/var/www/site`. So the rule for
compiler mode has two halves:

- **what describes the site's code may be fixed when compiling:** the
  PHP files and the settings, as the table above says;
- **what describes the place and the moment the program runs is read
  when it runs,** always. Nothing of this list is ever written into a
  program when it is compiled:

| What | Examples | Comes with |
|---|---|---|
| Where the site is | `__FILE__`, `__DIR__`, and every path PHP gives for a file of the site: in a warning or an error, `get_included_files()`, `debug_backtrace()`, an exception's `getFile()` | epic 16 (#126), story 1 |
| How the program was started | `$argv`, `$argc`, `$_SERVER['SCRIPT_FILENAME']`, `SCRIPT_NAME`, `PHP_SELF`, `DOCUMENT_ROOT`, `PHP_BINARY`, `php_sapi_name()`, the working folder (`getcwd()`) | epics 27 and 30 |
| Files that are not compiled code | a file the site reads or writes (uploads, caches, logs, `.env`), and a PHP file included by a worked-out path that is not in the program: whether it is there, what it holds, when it changed | built for `include`; the rest with epic 27 |
| Environment variables | `getenv()`, `$_ENV`, `putenv()` | epic 30 |
| The machine | `gethostname()`, `php_uname()`, `sys_get_temp_dir()`, `getmypid()`, the user (`get_current_user()`, `getmyuid()`), the free space of a disk | epics 27 and 30 |
| The clock | `time()`, `microtime()`, `hrtime()`, `date()`, `$_SERVER['REQUEST_TIME']` | epic 28 |
| The request | `$_GET`, `$_POST`, `$_COOKIE`, `$_FILES`, `$_SERVER`, the headers and the body | built for Script 2; the rest with epic 30 |
| Chance and use | random numbers; the memory and the time the script has used | `rand()` built; the rest with epics 16 and 26 |

Two things look like the place and are settings, so they are fixed when
compiling: the time zone (PHP takes it from the setting `date.timezone`,
`UTC` when nothing sets it, and never from the machine) and a path given
in a setting (`error_log`, `include_path`). A path in a setting that is
not absolute is looked for from the place the program runs in.

**Where the site is** (epic 16, #126, story 1). The program keeps, for
each compiled file, only the part of its path below the site's root
(`wp-includes/load.php`). The root when compiling is the folder of the
script given to `nphp compile`, or the folder given with `--root`
(Laravel's script is `public/index.php`, and its root is one folder up).
The program finds its root once: the folder given with
`./program --root <folder>` when it starts (with every link followed; a
folder that can't be opened ends the program with exit code 2), or else
the folder the program file is in, with every link followed
(`/proc/self/exe`), the first time a path asks for it, so a program
that asks for none (Scripts 1 and 3) never touches the page the root is
kept in. The option comes before the web server's, which still follow
it.
`__FILE__` and `__DIR__` are that root and the compiled part, and so are
the paths of code from `eval` and of a file an `include` with a
worked-out path reads, which is looked for in the place the program runs
in. Each text `__FILE__` and `__DIR__` give is put together once, when
the program starts; a program whose script asks for none builds none.
The compiler knows that `__DIR__ . '/wp-load.php'` names a file it
compiled, whatever the root turns out to be, so such an `include` stays
compiled in, and the file need not be beside the program. A file
compiled in from outside the root keeps the full path it had when it was
compiled, and `nphp compile` says so. PHP's warnings and errors name a
file by its full path, the root it runs in joined with the file's part
(epic 16, story 2); nphp's own messages, by the part below the root
(`lib/part.php`).

Both modes share one front end, which reads and checks a script, so a
script is refused in one place with one message. Interpreter mode then
runs it; compiler mode writes machine code for it (Linux on x86-64).

Interpreter mode works as PHP's own engine does: it turns each file into
a flat list of instructions over numbered slots (variables first, then
the temporary values of expressions), and one loop runs them. Script 1's
loop is four instructions a turn: `rand`, add, increment, and the jump
back while `$i < 25000000`. An instruction reads a variable when it runs,
as PHP's do, so `$a + ($a = 5)` is 10 with `$a` at 1, as in PHP, and a
variable passed to `rand()` is read when it is passed.

Compiler mode starts from the same instructions and writes x86-64
machine code for each of them, so the two modes can't drift apart. nphp
writes the program's ELF file itself: no assembler, no linker and no libc
are involved, and the program makes Linux system calls directly. Script
1's program is about 66 KB, most of it the runtime (PHP's printing of
floats and reading of numbers in strings above all) and the web server;
it uses only the pages it runs. Each PHP file becomes a routine that
`include` calls; texts outside the tags are copied into the program, so
it needs no PHP file next to it when it runs, except those it includes by
a worked-out path: it reads them when it runs, with its piece for `eval`. The program carries a small
runtime of its own:

- a 64 KiB output buffer, written when it is full and at the end; a
  reader that goes away (`./loop_sum | head`) ends the program quietly
  with 0, as in interpreter mode;
- `rand()` with the same generator as interpreter mode, seeded by the
  `getrandom` system call;
- the same run-time error messages and exit code (255) as interpreter
  mode, after it writes what the script printed before;
- a web server (below).

## The web servers

Both modes serve a folder's scripts over plain HTTP, for a browser or a
test, or over FastCGI, which Apache (`mod_proxy_fcgi`) and nginx
(`fastcgi_pass`) speak, so one way covers both:

```bash
# Interpreter mode: the folder's scripts, read again on every request,
# so a change shows on the next one.
nphp serve comparison/script2 --http 8080
nphp serve comparison/script2 --fastcgi 127.0.0.1:9000

# Compiler mode: the compiled program is the server; a change shows
# only when the folder is compiled again.
nphp compile comparison/script2/index.php -o index
./index --http 8080
./index --fastcgi 9000
```

The address is `[host:]port`, the host an IPv4 address, 127.0.0.1 when
left out. The rules are the same in both modes, and the answers are the
same bytes:

- `/` is `index.php`; `/name.php` is that file in the folder, when the
  name has only letters, digits, `.`, `_` and `-` and doesn't start with
  `.`; anything after `?` is not read. Any other path gets 404, so a
  request never reaches a file outside the folder or one that isn't a
  script. The 404 is PHP-FPM's answer for a missing script, byte for
  byte: `Content-Type: text/html; charset=UTF-8` and `File not found.`. A compiled program serves the files it was compiled from that
  are in the first file's folder.
- A page is `200` with `Content-Type: text/html; charset=UTF-8`. Only GET
  is served (405 otherwise); no request data reaches the script: no query,
  no body, no headers.
- PHP's warnings and errors are in the page, as PHP-FPM prints them with
  `display_errors` on (`php -n`'s setting), and the page is 200. A
  script that stops at one of nphp's own limits gets 500 with a short
  body; the full message goes to the server's error output. When a compiled page is
  longer than its 64 KiB output buffer, the 200 head and the first part
  are already sent when the error comes, so the page ends there instead.
- Hostile requests never crash or hang a server: a request line that
  isn't `method target HTTP/1.x`, a head over 8 KiB, or a request cut
  off gets 400; FastCGI records of another version or role, or
  parameters over 64 KiB, end the connection; a client that sends
  nothing is dropped after 10 seconds.
- HTTP answers one request a connection (`Connection: close`); FastCGI
  answers requests one after another on a connection the web server
  keeps (`FCGI_KEEP_CONN`).

Interpreter mode's server gives each connection a thread with a small
stack, which reads its requests and writes their answers; the scripts
run on 16 worker threads with large stacks, each request with its own
variables and its own `rand()` seed. The compiled program's server is
written in machine code like the rest of it, with processes instead of
threads: the first process starts 16 workers, and starts a new one when
one ends; a worker takes a connection and forks a process for it (for
FastCGI, one for each request on it), which seeds `rand()` again, runs
the script from a clean copy of the program's memory and ends with the
request, even when the script stops with an error. Every process ends
when the one that started it ends, so stopping the first one stops them
all.

Slow clients can't hold the servers up: a request must arrive whole
within 10 seconds, however it is spread out, or its connection is
closed (in a compiled program, an `alarm` ends the connection's
process); a silent or slow client holds only its own connection, never
a worker. Both servers keep at most 1024 connections open at once
(interpreter mode closes the next one; a compiled program's workers wait
for one to end, so the next waits in the listen queue).

## The same answers as PHP behind nginx and Apache

CI checks that a web server in front of nphp answers Script 2 as it does
in front of PHP 8.5.13
([`web_server_comparison_test.rs`](../crates/nphp/tests/web_server_comparison_test.rs),
in the [comparison image](01-comparison-image.md)). PHP is served the
usual way, by PHP-FPM (`php-fpm -n`: no php.ini) over FastCGI; nphp is
served both ways it can be, and in both modes:

| Route | nginx | Apache |
|---|---|---|
| PHP, the reference | `fastcgi_pass` to PHP-FPM | `SetHandler "proxy:fcgi://..."` (`mod_proxy_fcgi`) to PHP-FPM |
| nphp over FastCGI | the same, to `--fastcgi` | the same, to `--fastcgi` |
| nphp over plain HTTP | `proxy_pass` to `--http` | mod_rewrite's `[P]` (`mod_proxy_http`) to `--http`, for the same requests as `SetHandler` |

FastCGI is the way to put nphp behind a web server: it is how PHP is put
there, so the web server's configuration is PHP's with another port.
Plain HTTP proxying works too, and gives the same answers.

Each request (`/`, `/index.php`, `/index.php?name=value&other=1`,
`/missing.php`, `/.hidden.php`, `/folder/index.php`) is sent three times
to PHP's route and to every nphp route of the same web server: that is
16 nphp routes, 288 answers. Each must be PHP's:

- the same status line;
- the same headers, in any order, but `Date`, which changes every second,
  and `X-Powered-By: PHP/8.5.13`, PHP's own advertising, which nphp
  doesn't send;
- the same body, byte for byte. Script 2's sum is random, so its page is
  compared with the sum taken out, once checked to be from 2 to 200; a
  copy of Script 2 with `rand(49, 49) + rand(49, 49)` is compared whole.

On a difference the check fails and prints, for each answer, the route,
the request, the status lines, the headers only one side sent and both
bodies, with the first byte that differs.

Not compared, on purpose: `view.php` alone, where PHP and nphp print
PHP's warning about `$sum` with the file's full path, which for a
compiled program is below the root it runs in, and methods other than
GET, which nphp doesn't serve. By hand, on any Linux machine with
PHP-FPM 8.5.13 (`php-fpm`, `php-fpm8.5` or `PHP_FPM_BINARY`), nginx and
Apache:

```bash
cargo test --release --test web_server_comparison_test -- --ignored --nocapture
```

## The targets

Scripts 1, 3 and 4 are compared with `php -n` on PHP 8.5.13 (no
OPcache, no JIT), which needs about 0.8 s and 17 MB for Script 1,
0.9 s and 17 MB for Script 3 and 8.4 s and 17 MB for Script 4 on one
machine. The limits are the same for all three, on the average of 3
rounds (5 before epic 17, story 6); only the averages decide:

| Every script | Average time | Average memory |
|---|---|---|
| interpreter mode, `nphp <script>` | not more than 80% of PHP's | not more than 25% of PHP's |
| compiler mode, the compiled program | not more than 50% of PHP's | not more than 25% of PHP's |

These limits are the least nphp must do, in both modes and for
everything it learns. Memory matters most: nphp is written in Rust to
hold far less memory than PHP, not just to stay under the limit, so a
change does not make nphp hold more memory without need, even when the
limit still holds.

Script 3 (`comparison/script3/loop_types.php`, epic 13) gives one
variable a whole number, then a float or a string, 25 million times,
and must print what PHP prints, byte for byte, in every round:
`12500000 76562500.5 n9`. Script 4 (`comparison/script4/call_function.php`,
epic 14, rewritten at the end of epic 16) runs everything epics 12 to 17
built in each turn of a loop that runs 100,000 times. `rand()` chooses
the numbers, the letter and the files of every turn, so nothing nphp or
PHP worked out or compiled for one turn serves the next. A turn does:

- Script 3's work, with values that change type, through functions the
  loop calls directly, by their name (`$label_function(...)` and
  `call_user_func`, with `func_num_args()` and `func_get_arg()` inside)
  and by themselves (a recursion up to 3 deep);
- a constant made by `define` with a worked-out name, read by
  `constant()` after `defined()`, and a variable made by `$$name`;
- `include` of one of five files, which gives a value, and
  `require_once` of one of five others, whose function the turn then
  calls;
- `__FILE__`, `__DIR__` and `__LINE__`;
- a read with `@` of a variable that has no value and a notice of its own
  (`trigger_error`), which an error handler, set with `set_error_handler`
  and taken back with `restore_error_handler` in the turn, counts;
- `ini_set`, `ini_get`, `error_reporting`, `set_time_limit`,
  `function_exists`, `is_callable` and `memory_get_usage()`;
- what epic 17 brought: `&`, `<<`, `**` and a number in hex (story 2);
  `+=`, `.=` and `++` before a variable (story 3); `? :`, `??` and `<=>`
  (story 4); a label `"{$label_letter}{$loop_value}"`, its first
  character and a heredoc (story 5); `(int)`, `isset`, `empty` and
  `unset` (story 6); `switch` that falls through, `match` and
  `do ... while` with `continue` (story 7);
- all of it again in code from `eval`, about 80 lines with the turn's
  random numbers, letter and files written into them, with totals of its
  own.

At the end each total of the turns must be that of their `eval`s. In a
compiled program the turns are machine code and the `eval`s are
interpreted, so each checks the other. The last turn gives a function
for the end (`register_shutdown_function`; one given in each turn would
only fill PHP's memory), which prints `messages: 400000` after the notice
the script ends with, which the handler leaves to PHP; the last `eval`
gives a second one. What it prints is the same in every run:

```text
100000 400000 200000 200000 200000
even: same
float: same
last: same
depth: same
named: same
included: same
required: same
bits: same
choice: same
whole: same
given: same
empty: same
pick: same
eval: same
random
100000
peak under 8 MB

Notice: done in <its full path> on line 279
messages: 400000
messages: 400000
```

The comparison compiles it in its own folder and runs the program from
another. The time to compile is not counted. Most of PHP's time for it
is compiling: `php -n` has no OPcache, so it reads and compiles the
included files and the code of the `eval` in every turn. So does nphp:
it keeps code from `eval` only while its text stays the same, and here
it never does.

**Script 4 does not keep its time limit since then** (2026-12-17). At
first nphp took 4.1 times PHP's time in interpreter mode and 3.3 times
in compiler mode: before, each turn's `eval` had the same text and nphp
read it once, which hid how slowly nphp read new code. It reads new code
in less time than PHP since (the next rows of the table below), and takes
0.78 to 0.81 times PHP's time in both modes; the limits are 0.8 and 0.5.
What made it faster:

- code that arrives while the script runs is read straight into
  instructions, in one pass (`direct_lexer.rs`, `direct_reader.rs`), with
  no tree in between. What that reader doesn't know (a function's
  declaration, a mistake) goes to the other one, from the start. A test
  reads thousands of random programs both ways, and the instructions must
  be the same;
- tokens borrow their text from the source, and keywords and operators
  are numbers (`source_words.rs`), not texts to compare;
- code that arrives while the script runs shares the names of its
  scope's variables (`scope_names.rs`) instead of copying them;
- small blocks of memory come from lists of freed ones
  (`small_blocks.rs`, `script_allocator.rs`);
- the real paths of files are kept for two minutes, as PHP keeps them
  (`path_store.rs`, PHP's `realpath_cache_ttl`);
- instructions are joined into faster steps only where they run again:
  in loops and functions;
- code from `eval` is kept read only when the same text comes again;
- the tokenizer reads names and blanks 16 bytes at a time, and finds a
  keyword by comparing one number;
- a new time limit takes no system call when the last one is a few
  milliseconds old: the timer's signal counts seconds;
- every interpreter that runs a piece of code reads the same constants,
  and a small table says for most names that they are none of PHP's;
- code from `eval` gets its scope's variables as one block and gives them
  back when it ends, after a failure too, and the variables made by name
  are handed over, not copied;
- a value that is one variable, number or text goes straight into its
  instruction; names and texts are compared eight or sixteen bytes at a
  time;
- nphp reads files with the few system calls a compiled program uses
  (`runtime/source_files.rs`).

What each part of a turn took before the last three of these, in
microseconds, found by timing
10,000 turns without the `eval`, with one that does nothing, with one
that returns at once, and whole:

| | PHP | Interpreter mode | Compiler mode |
| --- | --- | --- | --- |
| the turn, without its `eval` | 16 | 19 | 17 |
| starting an `eval` | 5 | 5 | 5 |
| reading its code (2,300 bytes) | 52 | 33 | 32 |
| running its code | 18 | 23 | 29 |
| the whole turn | 90 | 80 | 82 |
| the limit | | 72 | 45 |

The whole turn takes about 66 in interpreter mode and 67 in compiler mode
since, where PHP takes 84. About 10 of them are Linux opening and reading
the two included files.
The rest of the time is spread over many small steps; none stands out.

Time is the whole process, from start to end; memory is the most the
process holds while it runs (its peak resident memory, `VmHWM`, read just
before it exits). Both come from the operating system, measured from
outside the process, the same way for PHP and nphp.

The numbers that count come from the test of story 8
(`crates/nphp/tests/php_comparison_test.rs`), which CI runs in the
[comparison image](01-comparison-image.md) on every pull request: 3
rounds per script and mode, PHP then nphp in each round, on the same
machine. It prints every round's time and memory for PHP and nphp, the
averages, and whether each limit is met. By hand, on any Linux machine
with PHP:

```bash
cargo test --release --test php_comparison_test -- --ignored --nocapture
```

On one machine (Dec 2026, averages of 5 rounds, of 3 from epic 17, story 6, on; an
Intel i5-10400) it
gave:

| | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| Script 1 | 311.5 ms, 16.9 MB | 80.4 ms, 1.8 MB (26% and 11% of PHP's) | 58.7 ms, 92 KB (19% and 0.5%) |
| Script 3 | 385.3 ms, 16.9 MB | 166.0 ms, 1.8 MB (43% and 11%) | 92.8 ms, 100 KB (24% and 0.6%) |
| Script 4 | 558.4 ms, 17.0 MB | 290.2 ms, 2.1 MB (52% and 13%) | 198.3 ms, 649 KB (36% and 3.8%) |
| Script 4, rewritten at the end of epic 16, with the turn's work again in code from eval (Dec 13, 2026, an Intel i5-10400) | 44,117 ms, 16.3 MB | 10,013 ms, 2.2 MB (22.8% and 13.5%) | 9,847 ms, 1.1 MB (22.2% and 7.0%) |
| Script 4 with `&`, `<<`, `**` and a hex number in each turn (epic 17, story 2; Dec 15, 2026, the same machine) | 45,978 ms, 16.8 MB | 10,212 ms, 2.4 MB (22.2% and 14.3%) | 10,324 ms, 1.2 MB (22.6% and 7.1%) |
| Script 1, fifty million turns (epic 17, story 3; Dec 16, 2026, the same machine) | 1,499 ms, 16.6 MB | 383.5 ms, 2.2 MB (25.6% and 13.4%) | 249.5 ms, 146 KB (16.6% and 0.9%) |
| Script 3, fifty million turns (the same day) | 1,892 ms, 16.6 MB | 721.9 ms, 2.2 MB (38.1% and 13.4%) | 433.8 ms, 152 KB (22.9% and 0.9%) |
| Script 4, five million turns, with `+=`, `.=`, `++$name` and `$a = $b = 0` (the same day) | 235,816 ms, 16.8 MB | 54,051 ms, 2.4 MB (23.0% and 14.0%) | 54,636 ms, 1.2 MB (23.1% and 7.2%) |
| Script 1, 25 million turns (epic 17, story 4; Dec 16, 2026, the same machine) | 767.5 ms, 17.3 MB | 212.9 ms, 2.3 MB (27.5% and 13.5%) | 140.9 ms, 153 KB (18.5% and 0.9%) |
| Script 3, 25 million turns (the same day) | 958.8 ms, 17.4 MB | 349.6 ms, 2.3 MB (36.1% and 13.5%) | 227.5 ms, 157 KB (23.9% and 0.9%) |
| Script 4, two million turns, with `? :`, `??` and `<=>` (the same day) | 98,203 ms, 17.6 MB | 21,445 ms, 2.5 MB (21.7% and 14.1%) | 21,806 ms, 1.3 MB (22.4% and 7.4%) |
| Script 1, with faster comparisons (epic 17, after story 4; Dec 16, 2026, the same machine) | 748.1 ms, 17.3 MB | 202.9 ms, 2.3 MB (27.4% and 13.6%) | 124.6 ms, 159 KB (16.5% and 0.9%) |
| Script 3, the same | 959.8 ms, 17.4 MB | 368.1 ms, 2.4 MB (38.5% and 13.6%) | 212.9 ms, 161 KB (22.1% and 0.9%) |
| Script 4, the same | 97,776 ms, 17.6 MB | 20,714 ms, 2.4 MB (21.2% and 13.8%) | 21,180 ms, 1.3 MB (21.7% and 7.4%) |
| Script 1 (epic 17, story 5; Dec 16, 2026, the same machine) | 790.0 ms, 17.3 MB | 208.3 ms, 2.5 MB (26.3% and 14.4%) | 128.5 ms, 161 KB (16.3% and 0.9%) |
| Script 3 (the same day) | 979.3 ms, 17.4 MB | 413.3 ms, 2.5 MB (41.5% and 14.4%) | 200.2 ms, 169 KB (20.8% and 1.0%) |
| Script 4, with a label built by `"n{$loop_value}"` and its first character read (the same day) | 111,153 ms, 17.5 MB | 23,517 ms, 2.6 MB (21.1% and 15.0%) | 22,962 ms, 1.4 MB (20.7% and 8.1%) |
| Script 1 (epic 17, story 6; Dec 16, 2026, the same machine) | 751.7 ms, 17.3 MB | 197.9 ms, 2.4 MB (26.3% and 14.1%) | 121.7 ms, 171 KB (16.2% and 1.0%) |
| Script 3 (the same day) | 950.9 ms, 17.4 MB | 374.1 ms, 2.4 MB (39.9% and 14.1%) | 198.3 ms, 179 KB (20.6% and 1.0%) |
| Script 4, 100,000 turns, before story 6's lines (the same day) | 5,231 ms, 17.6 MB | 1,127 ms, 2.6 MB (21.8% and 14.6%) | 1,093 ms, 1.5 MB (20.7% and 8.3%) |
| Script 4, with `(int)`, `isset`, `empty` and `unset` (the same day) | 5,874 ms, 17.5 MB | 1,161 ms, 2.6 MB (19.7% and 15.0%) | 1,148 ms, 1.5 MB (19.6% and 8.7%) |
| Script 1 (epic 17, story 7; Dec 17, 2026, the same machine) | 748.5 ms, 17.4 MB | 194.8 ms, 2.6 MB (26.3% and 14.9%) | 130.0 ms, 173 KB (17.2% and 1.0%) |
| Script 3 (the same day) | 946.2 ms, 17.3 MB | 363.7 ms, 2.6 MB (38.3% and 15.0%) | 208.1 ms, 176 KB (22.1% and 1.0%) |
| Script 4, before story 7's lines (the same day) | 5,619 ms, 17.6 MB | 1,139 ms, 2.6 MB (20.2% and 14.6%) | 1,110 ms, 1.5 MB (19.9% and 8.7%) |
| Script 4, with `switch`, `match`, `do ... while` and `continue` (the same day) | 6,737 ms, 17.6 MB | 1,174 ms, 2.8 MB (17.3% and 15.8%) | 1,215 ms, 1.6 MB (18.1% and 9.3%) |
| Script 4, with random numbers and files, and no code from `eval` twice the same (the same day) | 8,446 ms, 17.6 MB | 35,167 ms, 4.3 MB (413.4% and 24.3%) | 27,616 ms, 3.6 MB (329.3% and 20.5%) |
| Script 1, with new code read faster (the same day) | 774.3 ms, 17.3 MB | 199.7 ms, 2.7 MB (25.8% and 15.5%) | 132.7 ms, 173 KB (17.4% and 1.0%) |
| Script 3, the same | 965.6 ms, 17.4 MB | 371.8 ms, 2.7 MB (38.5% and 15.6%) | 208.8 ms, 176 KB (21.5% and 1.0%) |
| Script 4, the same | 9,046 ms, 17.5 MB | 12,268 ms, 3.1 MB (135.6% and 17.7%) | 11,982 ms, 1.4 MB (132.4% and 8.2%) |
| Script 4, with the tokenizer and the time limit made faster | 9,104 ms, 17.6 MB | 11,821 ms, 3.0 MB (130.0% and 17.3%) | 11,325 ms, 1.5 MB (124.2% and 8.2%) |
| Script 1, with arriving code read straight into instructions (the same day) | 784.2 ms, 17.3 MB | 202.1 ms, 2.8 MB (26.1% and 16.1%) | 136.8 ms, 173 KB (17.2% and 1.0%) |
| Script 3, the same | 994.0 ms, 17.4 MB | 381.3 ms, 2.8 MB (38.4% and 16.0%) | 214.4 ms, 179 KB (21.5% and 1.0%) |
| Script 4, the same | 9,207 ms, 17.6 MB | 8,155 ms, 3.2 MB (88.3% and 18.1%) | 8,438 ms, 1.5 MB (91.9% and 8.6%) |
| Script 1, with variables handed over and short values read in fewer steps (the same day) | 756.8 ms, 17.3 MB | 200.1 ms, 2.6 MB (26.2% and 15.0%) | 131.9 ms, 173 KB (17.6% and 1.0%) |
| Script 3, the same | 936.3 ms, 17.4 MB | 359.3 ms, 2.6 MB (38.4% and 15.0%) | 201.4 ms, 181 KB (21.5% and 1.0%) |
| Script 4, the same | 8,438 ms, 17.7 MB | 6,549 ms, 3.1 MB (77.7% and 17.3%) | 6,702 ms, 1.5 MB (79.4% and 8.6%) |

Script 4's row is for the script as epic 15 changed it (before: 530.8 ms
for PHP, 197.9 ms and 99.3 ms for nphp). Its compiled program carries
nphp's reader and interpreter for `eval`: 610,328 bytes, against
77,181 before the change; Script 1's program, which uses none of epic
15's features, is 68,182 bytes (68,525 before epic 15). With the
reader of epic 17, story 7, Script 4's program is 1,325,160 bytes
(1,206,792 just before it).

Scripts 1 and 3 loop 25 million times since epic 17, story 4, and
Script 4 100,000 times since story 6 (it does more in each turn with
every story): long enough that PHP's own start (about 8 ms)
is about 1% of the time of every script, and short enough for CI.
Before, Scripts 1 and 3 looped a million times (epic 12 to epic 14,
story 5), ten million, then fifty million (epic 17, story 3); Script 4
ten million times, then, doing far more in each turn, a million (from
the end of epic 16), five million (epic 17, story 3) and two million
(story 4). What makes Script 4's
calls fast is in
[functions written in PHP](03-functions.md#fast-calls).

What makes Script 3 fast (epic 13, story 7, and epic 15, story 8):
- in interpreter mode, `$loop_value = $loop_index % 100;` and
  `if ($loop_value % 2 == 0)` are one step of the loop
  (`ModuloTwiceJump`): on CI's machine Script 3 had come to about 80%
  of PHP's time, at the limit, and this step brings it to about 36% of
  PHP's time on the machine below (45% before);
- `%` and `/` by a whole number written in the script never divide
  when the left side is from 0 to 2^32 - 1: two multiplications give
  the remainder and the quotient (Lemire, Kaser and Kurz, "Faster
  remainder by direct computation", 2019); a 64-bit `idiv` takes about
  40 cycles on this processor, and Script 3 needs three a turn;
- compiled code works out `+`, `-`, `*` and `/` on whole numbers and
  floats itself, and calls the runtime only for other types;
- in interpreter mode, `$a % 2 == 0` and its jump are one step, a
  comparison with a whole number jumps by a mask worked out before the
  run, the loop reads each instruction in place instead of copying it,
  and a jump to the end of a loop is a copy of that end, which saves a
  step;
- in interpreter mode, a jump that may or may not be taken picks the
  next step with a branch, which the processor predicts, never with a
  conditional move: with one, each step waited about 20 cycles for the
  last one's value to be loaded and compared before it could start
  (Script 3: 246 ms to 193 ms for ten million turns);
- in interpreter mode, an instruction with no faster form gets the
  index of the next one and gives back the index after it, instead of
  a reference to the loop's own: the loop then keeps that index in a
  register rather than writing it to memory on every step (Script 3:
  193 ms to 185 ms);
- in interpreter mode, `$a % 2 == 0` writes the remainder only when it
  goes to a variable, or when something else reads it too (the value of a
  `switch` or a `match`);
- in interpreter mode, a comparison whose jump goes to the end of a
  loop (an `elseif` at the end of a `while`) runs that end in the same
  step, and `'n' . $v` is built in one step of its own, without the
  general join (ten million of them: 476 ms to 258 ms, PHP 268 ms);
- a string of up to 22 bytes lives in the same memory as its count of
  users, so making one takes one allocation, not three; and each thread
  counts its strings' bytes against the 1 GiB limit on its own, taking
  64 KiB at a time from the count all threads share, so a string costs
  no atomic update (`'n' . $v` from 45 ns to 37 ns);
- `%` and `/` by a power of two are a mask and a shift in both modes,
  and a quotient with a fraction is a product with the exact inverse
  (`$a / 8` is `$a * 0.125`, the same bits);
- in compiled code, a comparison of two whole numbers in an `if` or a
  `while` jumps at once, with no 1 or 0 in between; a jump to a jump
  goes straight to the last one's target; and what seldom runs (other
  types, letting go of a string) is placed after all the code, so the
  code that runs jumps over nothing;
- in compiled code, a conditional jump never crosses or ends at a line
  of 32 bytes, with the comparison it runs as one with: many of Intel's
  processors decode such a jump again each time it runs. Script 1's loop
  came to lie like that when the runtime before it grew, and took 144 ms
  in place of 124 ms, with the same instructions (epic 17, story 7).

What makes interpreter mode fast and small:
- nphp is linked statically (`.cargo/config.toml`): no dynamic loader
  and no shared libraries to map at start, which halves its memory; it
  needs glibc's `libc.a` (libc6-dev, part of build-essential);
- each instruction is made into a form that knows its operands' kinds
  before the script runs (a sum of two variables, `rand()` with
  constant bounds whose range is measured once), and a `for` loop's
  `$i++` and test run as one step. Script 2 must give the right
answer behind Apache, behind nginx and on nphp's own web server, in both
modes.

## Roadmap: epic 12's stories

1. **A clean start**: the repository holds the new nphp only. *(done)*
2. **The scripts and a Docker image** with everything the
   comparison needs. *(done: `comparison/` and
   [the comparison image](01-comparison-image.md))*
3. **Interpreter mode runs both scripts.** *(done)*
4. **Interpreter mode runs Script 1 faster than PHP, with less memory.**
   *(done on one machine: 40% of PHP's time, 15% of its memory)*
5. **Compiler mode turns both scripts into machine code programs.**
   *(done)*
6. **Compiler mode runs Script 1 faster than PHP, with less memory.**
   *(done on one machine: 14% of PHP's time, 2.3% of its memory)*
7. **Script 2 on Apache, nginx and nphp's own web server, in both
   modes.** *(done: [the web servers](#the-web-servers); the tests run
   nginx and Apache when they are installed, as on CI)*
8. **The comparison with PHP is a test in CI, one of the checks a pull
   request must pass, and one command runs it by hand.** *(done: CI's
   comparison job)*

Work follows this order. Anything not on the list above is out of scope
for this epic: other operators and functions, strings, arrays, classes,
floats, warnings, request data, frameworks.

## Roadmap: epic 13's stories

Epic 13 (#97) adds values of several types and basic control flow, still
faster than PHP.

1. **One way to hold a value of any type**, in both modes.
   *(done: [values of several types](02-values.md))*
2. **Floats, `true`, `false`, `null` and arithmetic.**
   *(done: [values of several types](02-values.md#arithmetic-and-printing))*
3. **Strings**, and `.` to join them.
   *(done: [values of several types](02-values.md#strings-and-joining))*
4. **Comparisons and logic.**
   *(done: [values of several types](02-values.md#comparisons-and-logic))*
5. **`if`, `while`, comments and `echo` with several values.**
   *(done)* `if` and `while` without `{ }`, and their forms with `:`,
   are refused.
6. **The same output as PHP, byte for byte**, checked in CI.
   *(done: [the same output as PHP](#the-same-output-as-php))*
7. **Script 3 in the comparison with PHP.** *(done: [the
   targets](#the-targets); only the averages decide)*

## Roadmap: epic 14's stories

Epic 14 (#108) adds functions written in PHP, in both modes
([functions written in PHP](03-functions.md)).

1. **Declaring and calling a function.** *(done)*
2. **`return`**, with a value or none, at any depth inside `if` and
   loops. *(done)*
3. **Recursion and functions that call each other**, at least 100,000
   calls deep. *(done)*
4. **Functions in included files**, and `include` inside a function.
   *(done)*
5. **Script 4 in the comparison with PHP.** *(done: [the
   targets](#the-targets), [fast calls](03-functions.md#fast-calls))*
6. **Scripts 1 and 3 loop 10,000,000 times again.** *(done: [the
   targets](#the-targets))*

## Roadmap: epic 15's stories

Epic 15 (#107) lists everything in PHP 8.5.13 that can block compiler
mode, with a way for each entry
([what can block compiler mode](04-compiler-blockers.md)), and resolves
groups 1, 2 and 3 as far as variables and functions go.

1. **The list is in the repository, complete and checked against PHP.**
   *(done: [the list](04-compiler-blockers.md), its marks, and CI's
   check)*
2. **A variable found by its name** (`$$name`, `${...}`). *(done)*
3. **A function found by its name** (`$name()`, `call_user_func`,
   `function_exists`, `is_callable`, `func_num_args`, `func_get_arg`).
   *(done)*
4. **Constants made while the script runs** (`define`, `defined`,
   `constant`). *(done)*
5. **`eval`.** *(done)*
6. **`include` and `require` with a path worked out while the script
   runs.** *(done)*
7. **`__FILE__`, `__DIR__` and `__LINE__`.** *(done)*
8. **Script 4, changed to use these features, keeps its limits.**
   *(done)*
9. **Every other entry has its way and its place in the plan.** *(done:
   [the 8 ways](05-compiler-ways.md), and the rule in
   [CONTRIBUTING.md](../CONTRIBUTING.md))*

## Roadmap: epic 16's stories

Epic 16 (#126) brings the place a compiled program runs in, PHP's
warnings and errors, the functions a script sets to handle them, and
the settings `memory_limit` and `max_execution_time`, in both modes.

1. **A compiled program finds where it is when it runs.** *(done:
   [where the site is](#what-a-compiled-program-reads-when-it-runs))*
2. **Warnings, notices and deprecations.** *(done:
   [what nphp understands](#what-nphp-understands) and
   [when nphp refuses a script or stops](#when-nphp-refuses-a-script-or-stops))*
3. **Functions the script sets for a warning and for the end.** *(done:
   [what nphp understands](#what-nphp-understands))*
4. **Settings a script and its owner can change.** *(done:
   [settings](#settings))*
5. **The memory limit.** *(done:
   [the memory limit](#the-memory-limit))*
6. **The time limit.** *(done:
   [the time limit](#the-time-limit))*

Before the epic closes, a security pass (#154): hostile input can't
crash or hang nphp or a compiled program *(done:
[hostile input and nphp's limits](#hostile-input-and-nphps-limits))*.

## Roadmap: epic 17's stories

Epic 17 (#127) brings the rest of the operators, statements and string
forms, and from its first story on PHP's own tests say how much of PHP
nphp matches.

1. **PHP's own tests, from now on.** *(done:
   [PHP's own tests](#phps-own-tests))*
2. **Numbers in every written form, and the operators on numbers.**
   *(done: [what nphp understands](#what-nphp-understands); `**` on
   floats is [glibc's `pow()`, to the bit](#float-power))*
3. **Giving a value in every way.** *(done:
   [what nphp understands](#what-nphp-understands); a string grows
   [in place](02-values.md#strings-shared-counted-freed) with `.=`)*
4. **Comparing and choosing.** *(done:
   [what nphp understands](#what-nphp-understands); PHP's rules for two
   values: [comparing](02-values.md#comparing-and-choosing))*
5. **Strings in every written form.** *(done: [strings and
   joining](02-values.md#strings-and-joining))*
6. **Casts, and asking about a variable.** *(done: [casts, `isset`,
   `empty` and `unset`](02-values.md#casts-isset-empty-and-unset))*
7. **The other statements.** *(done: [what nphp
   understands](#what-nphp-understands); [`switch`, `match` and
   jumps](02-values.md#switch-match-and-jumps))*

## The same output as PHP

`comparison/same_output` holds small scripts that go over what nphp
understands: every arithmetic operator with every pair of number-like
values, every comparison with every pair of 26 values, floats that are
hard to print, strings and their escapes, strings in every written form
(epic 17, story 5: `string_forms.php`), which values count as true,
every operator that gives a variable a value with every pair of 29,
`<=>` and the other comparisons with every pair of 61 (epic 17, story 4),
choosing and the words `and`, `or` and `xor`,
every cast of every kind of value, `isset`, `empty` and `unset` (story 6:
`casts.php` and `variable_checks.php`), the other statements (story 7:
`statements.php` and `jumps.php`),
and every form of `if`, `while`, `for`, comments and `echo`. A test runs
each with `php -n` 8.5.13 and with nphp in both modes, and nphp must
print the same bytes, on the output and on the error output, PHP's
warnings and errors included, and end with the same exit status (epic
16, story 2: `warnings.php` and `uncaught_error.php`; story 3:
`error_handlers.php`; story 4: `settings.php`; story 5:
`memory_limit.php`; story 6: `time_limit.php`; the test runs both with
`-n`, so no ini file of the machine counts). CI runs it
in the comparison image, in the comparison job, on every pull request;
by hand, on any machine with PHP 8.5:

```bash
cargo test --test same_output_test -- --ignored --nocapture
```

A script added to the folder is checked from then on.

## PHP's own tests

From epic 17 on, PHP's own tests (the `.phpt` files of php-src at the
tag of 8.5.13) say how much of PHP nphp matches. Of the 14,029 tests of
the core's folders, PHP 8.5.13 passes **12,883** here, and nphp passes
**131** of them in both modes (60 after epic 17, story 1; 68 after
story 2; 69 after story 3; 71 after
story 4; 83 after story 5; 88 after story 6; 131 after story 7). Most of the others it refuses (`not supported`): they use
arrays, classes or functions nphp doesn't have yet. Every later epic
makes the 131 more.
[PHP's own tests](07-php-tests.md) says how they run, how each ends,
and the counts for each folder; CI fails when a test of the list of
passing tests stops passing.

## Building and checking it

You need the Rust that `rust-toolchain.toml` pins; `rustup` installs it on
the first `cargo` command.

```bash
cargo build --release
target/release/nphp --help
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test
```

## How the code is organized

```text
Cargo.toml                 the workspace
rust-toolchain.toml        the pinned Rust
crates/nphp/               the nphp program
  src/main.rs              its command line, and interpreter mode's run
  src/script_server.rs     interpreter mode's web server
  src/request_protocol.rs  both servers: HTTP and FastCGI rules and
                           answers
  src/source_lexer.rs      the front end: splits a file into tokens
  src/source_words.rs      the front end: PHP's keywords and operators,
                           as numbers
  src/script_reader.rs     the front end: reads and checks a script and
                           the files it includes into a ScriptProgram
  src/direct_lexer.rs      both modes: splits code that arrives while the
                           script runs into small tokens
  src/direct_reader.rs     both modes: reads them straight into
                           instructions
  src/script_program.rs    the ScriptProgram both modes take
  src/scope_names.rs       both modes: the names of a scope's variables
  src/name_hasher.rs       the hash of nphp's maps by name
  src/path_store.rs        both modes: the real paths of included files
  src/small_blocks.rs      small pieces of memory, kept in lists; in nphp
                           given by src/script_allocator.rs
  src/script_error.rs      the one error message both modes give
  src/script_bytecode.rs   both modes: turns a ScriptProgram into
                           instructions
  src/script_interpreter.rs  interpreter mode: runs the instructions
  src/script_value.rs      interpreter mode: a value of any type
  src/value_rules.rs       both modes: PHP's rules for values
                           (arithmetic, comparing, printing floats)
  src/native_compiler.rs   compiler mode: turns the instructions into a
                           Linux x86-64 program (code, runtime, ELF file)
  src/native_server.rs     compiler mode: the program's web server
  src/x86_assembler.rs     compiler mode: encodes x86-64 instructions
  src/native_layout.rs     compiler mode: where things are in a program,
                           shared with the runtime
  runtime/                 compiler mode: the runtime every program
                           carries, in Rust with no standard library
                           (dev-docs/02-values.md), and its piece for
                           variables, functions and constants found by
                           name, which only a program that uses them
                           carries (names_runtime.rs, with
                           variable_names.rs, function_names.rs and
                           constant_names.rs), and its piece for `eval`
                           (eval_runtime.rs, with eval_glue.rs: nphp's
                           reader and interpreter, built from src/ with
                           no standard library, `--cfg nphp_runtime`),
                           which only a program that uses `eval` carries;
                           site_places.rs finds the site's root when a
                           program starts and puts together the texts of
                           `__FILE__` and `__DIR__`
  build.rs                 builds the runtime's pieces into bytes nphp
                           copies
  src/random_source.rs     rand(min, max)
  tests/                   tests that run the built program;
                           php_tests/ holds the runner of PHP's own
                           tests and its small tests
comparison/                Scripts 1 to 4, and the
                           image's check (check_image.sh);
                           php_tests/ fetches PHP's own tests and lists
                           those that pass
docker/Dockerfile          the comparison image
dev-docs/                  this documentation
  04-compiler-blockers.md  what can block compiler mode, and its way
  04-compiler-blocker-marks.txt
                           every function and class of PHP's core,
                           marked; tests/blocker_marks_test.rs checks it
  05-compiler-ways.md      the 8 ways: how each works, what it costs,
                           what a later epic must not do
  07-php-tests.md          PHP's own tests: how they run, how each ends,
                           the counts for each folder
.github/workflows/         ci.yml, the checks on every pull request (the
                           tests, and the comparisons with PHP), and
                           comparison-image.yml, which builds and checks
                           the image when it or the scripts change
```
