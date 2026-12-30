# nphp: overview

nphp is being rebuilt from nothing (epic 12, #79). The new nphp is a very
simple PHP engine, written in Rust, that runs **what its list says and
nothing else**, and runs it fast from the first day. The old engine, which
ran WordPress and Laravel, is kept on the
[`legacy/main`](https://github.com/npbtrac/nphp/tree/legacy/main) branch and
in the history; none of its code is used.

## What it runs

It began with two scripts (epic 12): a loop that adds random numbers, and
a page of two files, which is still the one the web servers are tested
with. `comparison/script-web.php`:

```php
<?php
$sum = rand(1, 100) + rand(1, 100);
echo include('view.php');
```

and `view.php`:

```php
<strong> Value is <?php echo $sum ?>
```

PHP 8.5.13 answers it with, for a sum of 98, `<strong> Value is 981`:
the `1` is what `include` returns, printed by the `echo`.

Each epic since adds to the list below, and to the scripts that compare
nphp with PHP ([the targets](#the-targets)).

## What nphp understands

The list is complete: anything else is refused before the script runs, with
the file, the line and what is not supported.

| | What | Since |
|---|---|---|
| Tags | `<?php` and `?>`; text outside them is printed as it is; `<?=` prints a value | all; `<?=` from epic 17 (#127), story 7 |
| Values | whole numbers and floats as PHP writes them: in decimal (`12`, `1.5`, `.5`, `1e3`, `.5e-3`), hex (`0x1A`), binary (`0b101`) and octal (`017`, `0o17`), with `_` between digits (`1_000_000`); a whole number too large for 64 bits is a float, as in PHP; `true`, `false`, `null` (any case), strings in `'...'`, `"..."`, heredoc (`<<<TEXT`) and nowdoc (`<<<'TEXT'`), with a `b` before them or not, with every escape of PHP and with variables in them (`"$name"`, `"{$name}"`, `"${name}"`), one character of a string (`$text[0]`, `$text[-1]`), read and changed ([strings](02-values.md#strings-and-joining)) | all; the written forms of numbers from epic 17 (#127), story 2; heredoc and nowdoc, variables in strings, the other escapes and `$text[0]` from story 5 |
| Arrays | `[1, 2]`, `array(1, 2)`, `['key' => value]`, with a comma after the last or not, in any depth; an element read (`$list['key']`, `$list[0][1]`), written (`$list['key'] = value`, with every operator that gives a value, `++` and `--`), added (`$list[] = value`), also in arrays that don't exist yet (`$list['a']['b'][] = value`), asked about (`isset`, `empty`, `??`) and taken out (`unset($list['key'])`), with PHP's rules for keys and its messages; `count(array, mode)` and `sizeof`; an element in a string (`"$list[key]"`, `"{$list['key']}"`); `(array)`; an array as a condition, printed (`Array`, with PHP's warning), compared, added to another (`+`) and as a constant's value (`const`, `define`); arrays are values: a copy (`$copy = $list`, a value given to a function or given back by one) stays as it is when the other changes, and is made only when one of the two changes ([how arrays are kept](06-memory-design.md)); an array's own pointer: `current`, `pos`, `key`, `next`, `prev`, `reset` and `end` (the last four not yet by a name in a variable, `$name($list)`); an array taken apart: `[$first, $second] = $pair`, `list($first, , $third) = $list`, with keys (`['name' => $name] = $list`), one in another, into an element, a variable by its name or `$list[]`, and two variables swapped (`[$first, $second] = [$second, $first]`), with PHP's `null` and messages for what isn't there; other arrays in one being made, `[...$first, ...$second]`, also with strings for keys | epic 18 (#128), stories 2 to 5 |
| Variables as an array | `$GLOBALS['name']` and `$GLOBALS[$name]`, read, written, asked about and taken out from anywhere, and `$GLOBALS` itself, a copy; `compact(names, ...)`, `extract(array, flags, prefix)` with every flag but `EXTR_REFS` (in a file with `strict_types` a prefix that is no string stops the script, as in PHP), and `get_defined_vars()`, on the variables of the scope that calls them; `get_included_files()`, `get_required_files()`, `get_defined_functions()` and `get_defined_constants(categorize)`, which list what nphp has. The superglobals, `$argv` and `$argc` are in none of them yet. Only a function that uses one of these can have its variables found by name; the others are as fast as before | epic 18 (#128), story 6 |
| `foreach` | `foreach ($list as $value)` and `foreach ($list as $key => $value)`, with `{ }`, one statement or `endforeach;`, over the array as it was when the loop began, in the order its keys came in; the value and the key go into a variable, an element (`$list['key']`, `$list[]`) or a variable by its name; `break`, `continue` and `goto` out of it; of anything but an array, PHP's warning and no turn; an array of each turn taken apart (`foreach ($pair_items as [$first, $second])`); by reference (`foreach ($list as &$value)`) | epic 18 (#128), stories 4 and 5; by reference from epic 19 (#129), story 3 |
| References | `$second = &$first`, also of elements (`$name = &$list['key']`, `$list[] = &$value`, `[&$first, 'key' => &$second]`), which are made when they aren't there, and of arrays taken apart (`[&$first, , &$third] = $list`); `foreach` by reference; `function name(&$value)`, also with a type, a default value and as `&...$rest`, given any argument: a variable, an element, the values of an array (`name(...$list)`), or a value, with PHP's error or notice; `function &name()`, also giving an element it adds (`return $list[];`); `unset` ends the sharing; an array that is copied shares its references, as in PHP; an array can hold itself; all of it also with a variable found by its name, `&$$name`, `$$name = &$value`, `&$GLOBALS[$key]`. [What is refused](03-functions.md#references) | epic 19 (#129), story 3; names from its story 4 |
| `global` and `static` variables | `global $name, $other;` in a function, also of a name worked out while the script runs (`global $$name`), and `static $count = 0, $list;` with any value to start with, kept between the calls, in a function that calls itself too; in an included file and at the top of a file as well. [How, and what is refused](03-functions.md#global-and-static-variables) | epic 19 (#129), story 4 |
| Closures | `function ($x) use ($a, &$b) { ... }` and `fn($x) => $x * $a`, with types, default values, `&`, `...$rest` and `static` variables as any function; `static function`, `static fn`; a function as a value, `name(...)` and `$name(...)`; any value called, `$list['key'](...)`, `(expression)(...)`; the pipe, `$value \|> name(...)`; a closure in a default value and in `const`; the types `callable` and `Closure`, `is_callable`; given to `call_user_func`, `call_user_func_array`, `set_error_handler` and `register_shutdown_function`; also in included files and `eval`. [How, and what is missing](03-functions.md#closures-arrow-functions-and-functions-as-values) | epic 19 (#129), story 5 |
| Variables | `$name`, and `=` to give one a value; `+=`, `-=`, `*=`, `/=`, `%=`, `**=`, `.=`, `&=`, `\|=`, `^=`, `<<=` and `>>=`, which work on the value it has, and `??=`, which gives one only to a variable with none or `null`; giving a value is itself a value, anywhere in an expression (`$a = $b = 1`, `if (!$found = find_item())`); a variable found by its name, `$$name` and `${expression}`, which can make a variable, with all of these and `++` and `--`; `isset($a, $b)`, `empty($a)` and `unset($a, $b)`, of a variable, one found by its name and a character of a string ([below](02-values.md#casts-isset-empty-and-unset)) | all; `$$name` from epic 15, story 2; all but `=` from epic 17 (#127), story 3; `isset`, `empty` and `unset` from story 6 |
| Operators | `+`, `-`, `*`, `/`, `%`, `**`, `-`, `+` and `~` before a value, the casts `(int)`, `(float)`, `(string)`, `(bool)`, `(array)` and `(void)` (and the old names `(integer)`, `(double)`, `(boolean)` and `(binary)`, with PHP's deprecation), `&`, `\|`, `^`, `<<`, `>>`, `.` to join, `==`, `!=`, `<>`, `===`, `!==`, `<`, `<=`, `>`, `>=`, `<=>`, `!`, `&&`, `\|\|`, `and`, `or`, `xor`, `? :`, `?:`, `??`, `++` and `--` before and after a variable, with PHP's order of operators (`**` groups from the right and binds tighter than a sign before it: `-2 ** 2` is `-4`; `and`, `or` and `xor` bind less than `=`; two `? :` in a row need parentheses, or PHP's fatal error stops the script before it runs); `??` gives no warning for a variable with no value; `&`, `\|`, `^` and `~` on strings work byte by byte, as in PHP; INF, NAN and -0.0 print as PHP prints them; `**` on floats gives glibc's `pow()` to the bit, as PHP gets it | epic 14; `**`, `~`, `&`, `\|`, `^`, `<<`, `>>` and `+` before a value from epic 17 (#127), story 2; casts from story 6; `++` and `--` before a variable from story 3; `<=>`, `<>`, `and`, `or`, `xor`, `? :`, `?:` and `??` from story 4 |
| Conditions | `if (...) { ... }`, then any number of `elseif (...) { ... }` or `else if (...) { ... }`, and one `else { ... }`; any value is a condition (`false`, `0`, `0.0`, `''`, `'0'`, `null` and an array with no element are false); `switch` with `case` and `default`, which compares with `==` and falls through; `match`, which compares with `===`, gives a value and stops with PHP's `UnhandledMatchError` when nothing is identical; `if (...): ... elseif (...): ... else: ... endif;` and `switch (...): ... endswitch;` ([below](02-values.md#switch-match-and-jumps)) | epic 13; `switch`, `match` and the forms with `:` from epic 17 (#127), story 7 |
| Loops and jumps | `while (...) { ... }`; `do { ... } while (...);`; `for (start; condition; step) { ... }`, each part with several expressions or none; `while (...): ... endwhile;` and `for (...): ... endfor;`; `break` and `continue`, with how many loops and `switch`es they leave (`break 2`); `goto name` and `name:` in the same function or file, not into a loop or a `switch` | epics 12 and 13; all but `while` and `for` from epic 17 (#127), story 7 |
| The end of a script | `exit`, `exit(3)`, `exit('text')` and `die`, from any depth, also from a function, an included file and `eval`: the functions for the end run, and the process ends with the number's low byte | epic 17 (#127), story 7 |
| Function | `rand(min, max)`; `call_user_func(name, ...)`, `function_exists(name)`, `is_callable(name)` (true for each function of PHP's, also one nphp can't call yet), and inside a function `func_num_args()`, `func_get_arg(position)` and `func_get_args()`; `call_user_func_array(name, array)`, its two values also given by name, in any order; `define(name, value)`, `defined(name)`, `constant(name)` | epic 12; the others from epic 15, stories 3 and 4; `func_get_args` and `call_user_func_array` from epic 18 (#128), story 5 |
| Constants | a constant `define` made, read by its name (`TAX_PERCENT`, case-sensitive), anywhere, once `define` has run; `true`, `false` and `null`; `PHP_INT_MAX`, `PHP_INT_MIN`, `PHP_FLOAT_EPSILON`, `PHP_FLOAT_MAX`, `PHP_FLOAT_MIN`, `PHP_FLOAT_DIG`, `NAN`, `INF` and `PHP_EOL`; `const NAME = value;` at the top level of a file, with a value PHP can work out from numbers, strings, constants and operators; `declare(strict_types=1);` ([types](03-functions.md#types-of-parameters-and-of-returned-values)) | `const` and `declare` from epic 17 (#127), story 7; `define` from epic 15, story 4; PHP's constants of numbers from epic 17 (#127), story 2 |
| Functions | `function name($a, $b) { ... }` at the top level of a file (an included file's exist once its `include` has run), and inside `if`, a loop, `switch` or another function (it exists once that line has run, and several can have one name: [functions declared only in some runs](03-functions.md#functions-that-are-declared-only-in-some-runs)), calls to it, `return`, and calls of a function by itself or in a circle, at least 100,000 deep ([functions written in PHP](03-functions.md)); a function found by its name, `$name(...)`, in any case and with a leading `\`; default values of parameters (`$size = LIMIT * 2`), any value PHP can work out from numbers, strings, arrays, constants and operators, and values given by the names of the parameters (`name(size: 3)`), to the script's functions and to nphp's own, also through `$name(...)` and `call_user_func` ([below](03-functions.md#default-values-and-arguments-given-by-name)); types of parameters and of the returned value but classes, with PHP's conversions or `strict_types` ([types](03-functions.md#types-of-parameters-and-of-returned-values)); the values past the parameters in a list, `function name($first, ...$rest)`, and a call with the values of an array, `name($first, ...$list)` (not yet with strings for keys, which name parameters; not yet with a value given by its name after it, and a name no parameter has is not yet added to `$rest`: nphp stops with PHP's `Unknown named parameter`) | epic 14 (epic 14, story 5); `$name(...)` from epic 15, story 3; inside `if` and functions from epic 19 (#129), story 6; default values and names from epic 19 (#129), story 1; types from its story 2; `...` from epic 18, story 5 |
| Code made while the script runs | `eval(code)`: the code (without `<?php` at its start; `?>` and text after it are printed) is read and checked when the `eval` runs, and runs in the scope of the `eval` (it reads, changes and makes that function's variables, or the script's); it can call the script's functions and declare functions, which exist from then on for the whole script; `&`, `global` and `static` work in it and beside it, but for functions with `&` parameters ([how](03-functions.md#beside-eval-and-files-whose-names-are-worked-out)); `return value;` ends it and `eval` gives the value, otherwise `null` (`false` for no code); `eval` inside `eval`, 64 deep. In a compiled program, the program carries nphp's reader and interpreter for it | epic 15, story 5 |
| Output | `echo` with one value or several, separated by commas; `print`, which gives `1` | all; `print` from epic 17 (#127), story 7 |
| Warnings and errors | PHP's warnings, notices, deprecations and errors, printed as `php -n` prints them ([below](#when-nphp-refuses-a-script-or-stops)); `error_reporting(level)`, `trigger_error(message, level)` and `user_error`, `error_log(message, type, destination)` (types 0, 3 and 4), `@` before an expression; `E_ALL`, `E_WARNING`, `E_NOTICE`, `E_DEPRECATED`, `E_USER_ERROR`, `E_USER_WARNING`, `E_USER_NOTICE`, `E_USER_DEPRECATED` and PHP's other levels | epic 14; epic 16 (#126), story 2 |
| Settings | `ini_get(name)`, `ini_set(name, value)` and `ini_alter`, `ini_restore(name)`, `get_cfg_var(name)`, `php_ini_loaded_file()`, `php_ini_scanned_files()`, `ini_parse_quantity(text)`, as PHP gives them; the settings `display_errors` (on the output, on the error output with `stderr`, or off), `log_errors` (each message also on the error output, `PHP Warning:  ...`), `error_reporting`, `memory_limit` and `max_execution_time` ([below](#settings)) | epic 16 (#126), story 4 |
| Time | the time limit, `max_execution_time` (`0`, none, when nothing sets it): a script that works longer ends with PHP's `Maximum execution time of N seconds exceeded` error and runs its functions for the end; `set_time_limit(seconds)` ([below](#the-time-limit)) | epic 16 (#126), story 6 |
| Memory | the memory limit, `memory_limit` (`128M` when nothing sets it, `-1` for none): a script that passes it ends with PHP's `Allowed memory size of N bytes exhausted` error and runs its functions for the end; `memory_get_usage(real)`, `memory_get_peak_usage(real)`, `memory_reset_peak_usage()` ([below](#the-memory-limit)) | epic 16 (#126), story 5 |
| Functions for a warning and for the end | `set_error_handler(name, levels)` with a function's name (or `null`) and the levels it takes, `restore_error_handler()`, `get_error_handler()`, and `register_shutdown_function(name, values...)`, as PHP runs them: the handler gets the level, the message, the file and the line, runs with no handler set, and PHP prints the warning too when it gives `false`; `E_USER_ERROR` ends the script unless a handler takes it; functions for the end run after the script ends, also after an error ends it, in the order they were given, and one can give another; a function the script declares, code from `eval` declares, or one of nphp's own | epic 16 (#126), story 3 |
| Functions on numbers | `abs`, `ceil`, `floor`, `round(num, precision, mode)` (the mode as a number, `PHP_ROUND_HALF_UP` and the others; `RoundingMode` comes with enums), `sqrt`, `pow`, `fpow`, `intdiv`, `fmod`, `fdiv`, `exp`, `log(num, base)`, `log10`, `pi`, `hypot`, `deg2rad`, `rad2deg`, `min` and `max` of several values or of a list, `is_finite`, `is_infinite`, `is_nan`; `bindec`, `decbin`, `hexdec`, `dechex`, `octdec`, `decoct`, `base_convert`; `mt_rand`, `rand`, `mt_srand`, `srand`, `random_int`, `random_bytes`, `getrandmax`, `mt_getrandmax`, `lcg_value`; the constants `M_PI`, `M_E` and the other `M_` ones ([below](#functions-on-numbers)) | epic 20 (#130), story 6 |
| Types of values | `is_array`, `is_bool`, `is_int`, `is_integer`, `is_long`, `is_float`, `is_double`, `is_string`, `is_null`, `is_object`, `is_resource`, `is_numeric`, `is_scalar`, `is_countable`, `is_iterable`; `gettype`, `get_debug_type`; `intval(value, base)`, `floatval`, `doubleval`, `boolval`, `strval`; `settype` of a variable or an element of one, to every type but `"object"` ([below](#types-of-values)) | epic 20 (#130), story 1 |
| Printing a value | `var_dump` of one or more values, `print_r(value, return)`, `var_export(value, return)`; `printf`, `sprintf`, `vprintf`, `vsprintf` with every conversion, width, precision, padding and place (`%2$s`); `number_format`; `sscanf`, as a list and into variables and elements ([below](#printing-a-value)) | epic 20 (#130), story 2 |
| Measuring, comparing, searching and cutting a string | `strlen`, `ord`, `chr`, `count_chars`, `str_word_count`; `strcmp`, `strncmp`, `strcasecmp`, `strncasecmp`, `strcoll`, `strnatcmp`, `strnatcasecmp`, `substr_compare`, `version_compare`; `strpos`, `stripos`, `strrpos`, `strripos`, `str_contains`, `str_starts_with`, `str_ends_with`, `substr_count`, `strspn`, `strcspn`; `substr`, `strstr` and `strchr`, `stristr`, `strrchr`, `strpbrk`, `strtok`, `substr_replace` (of a list of strings too) ([below](#measuring-comparing-searching-and-cutting-a-string)) | epic 20 (#130), story 3 |
| Changing a string | `trim`, `ltrim`, `rtrim` and `chop`; `strtoupper`, `strtolower`, `ucfirst`, `lcfirst`, `ucwords`; `str_replace` and `str_ireplace` (of arrays too, with a variable for the count), `strtr` with bytes or an array; `implode` and `join`, `explode`, `str_split`, `str_getcsv`; `str_pad`, `str_repeat`, `strrev`, `wordwrap`, `nl2br`, `chunk_split`, `str_shuffle`, `str_rot13`, `str_increment`, `str_decrement`, `hebrev`, `strip_tags`; `similar_text` (with a variable for the percentage), `levenshtein`, `soundex`, `metaphone` ([below](#changing-a-string)) | epic 20 (#130), story 4 |
| Functions that look into an array | `in_array`, `array_search`, `array_key_exists` and `key_exists`, `array_keys`, `array_values`, `array_key_first` and `array_key_last`, `array_first` and `array_last`, `array_is_list`, `array_count_values`, `array_sum` and `array_product`, `array_column`, `array_rand` and `range`, with every parameter, given by name too, and PHP's rules for each kind of value ([below](#functions-that-look-into-an-array)); `array_column` of rows that are arrays: objects come with classes (epic 22) | epic 21 (#131), story 1 |
| Functions that build an array | `array_merge` and `array_merge_recursive`, `array_replace` and `array_replace_recursive` (of any number of arrays, `...$lists` too), `array_combine`, `array_fill`, `array_fill_keys`, `array_pad`, `array_flip`, `array_slice`, `array_chunk`, `array_reverse`, `array_unique` with each of its `SORT_` flags, and `array_change_key_case`, with every parameter, given by name too ([below](#functions-that-build-or-change-an-array)) | epic 21 (#131), story 2 |
| Functions that change an array | `array_push`, `array_pop`, `array_shift`, `array_unshift` and `array_splice` of a variable, of an element (`array_push($rows['new'], $row)`), of a parameter taken by reference and of a `global` one; a `foreach` by reference over that array goes on where PHP's does; given to `call_user_func` they warn and change a copy, as in PHP ([below](#functions-that-build-or-change-an-array)) | epic 21 (#131), story 2 |
| Extensions | `get_loaded_extensions(zend_extensions)`, `extension_loaded(name)` and `get_extension_funcs(name)`, which say what nphp has: `Core`, `ctype`, `standard` and `random` ([the rule](10-extensions.md#names-php-knows-and-nphp-doesnt)). Every extension to come is added [in one way](10-extensions.md) | epic 34 (#155), story 1 |
| `ctype` | `ctype_alnum`, `ctype_alpha`, `ctype_cntrl`, `ctype_digit`, `ctype_lower`, `ctype_graph`, `ctype_print`, `ctype_punct`, `ctype_space`, `ctype_upper` and `ctype_xdigit`, each with `$text`: whether a string has bytes and all are of that kind, as in the C locale; a value that is no string gives PHP's deprecation, a whole number from -128 to 255 being the code of a character | epic 34 (#155), story 3 |
| Comments | `// ...` and `# ...` (to the end of the line or `?>`), `/* ... */` | epic 13 |
| Files | `include('name')` with a fixed file name in the same folder; the included file sees the variables of the scope that includes it (the script, or a function), and `include` gives `1` | epic 12 |
| Files found while the script runs | `include`, `include_once`, `require` and `require_once` of any expression, with or without parentheses; a path that is not absolute is looked for in the folder of the file that includes (subfolders and `..` too); `return value;` at a file's top level ends it and its `include` gives a copy of the value (in the script's own file it ends the script); the `_once` words run a file once, by any path to it, and give `true` after. A fixed name, or `__DIR__` (or `__FILE__`) joined with fixed texts, is read before the script runs, and compiled into the program; a worked-out path is read when its `include` runs, also by a compiled program, which looks in [the place it runs in](#what-a-compiled-program-reads-when-it-runs) | epic 15, story 6; `__DIR__ . '/name.php'` compiled in from epic 16, story 1 |
| The script's place | `__FILE__` (the full path of the file it is written in, with every link followed), `__DIR__` (its folder) and `__LINE__` (its line), in any case, and `__FUNCTION__` (the name of the function it is in, or `''`; from epic 17, story 7); in an included file, that file's; inside `eval`, the file and line of the `eval` followed by ` : eval()'d code` (`__DIR__` the file's folder), and the line inside the code. A compiled program gives [the place it runs in](#what-a-compiled-program-reads-when-it-runs): its root and each file's part below the root | epic 15, story 7; the place a program runs in from epic 16 (#126), story 1 |

A value is a whole number (64 bits), a float, a string, an array, `true`,
`false` or `null`, with PHP's rules ([values of several types](02-values.md)): a whole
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
strings and arrays that would take more than 1 GiB together, calls nested deeper
than 4,000,000 or whose variables would take more than 1 GiB (both only
with no memory limit or a very high one: PHP's limit stops a script
first, [the memory limit](#the-memory-limit)), more than 1,048,576
variables made by name in one scope or constants made by `define`, a
superglobal found by its name (`${'_GET'}`, an array in PHP), a name PHP
has that nphp doesn't yet (a function called, `$name = 'serialize'`, or a
constant, `PHP_VERSION`), `func_get_arg()` called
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
nphp leaves out. A compiled program counts its strings and arrays
64 KiB ahead too (since improvement 18.2): one comparison for each that
is taken or given back, and the limit, the most held and the stack's
limit worked out when the 64 KiB are used or when more than 128 KiB
were given back. Its calls check only the stack limit they always
checked, which follows the bytes counted ahead: so a call may be
stopped by the memory limit up to 128 KiB before the bytes held ask for
it (the same headers left out cover it), while a string or an array is
stopped at the limit exactly, as near the limit nothing is counted
ahead. The numbers are nphp's own: `memory_get_usage()` and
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
name) and that was compiled with none has no look at all.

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

- an array stored in itself through its name (`$$name[] = $list` where
  `$name` holds `'list'`): PHP writes the array into its own new place,
  so the element is the array itself, with that place, without end
  (`$list[2][2][2] === $list`). An array of nphp can't hold itself (its
  blocks are counted, and such a circle would never be freed): the
  element is a copy of the array as it was before, as `$list[] = $list`
  gives in PHP too;
- `$list = $list + $other` where `$list` is an array emptied with
  `unset` that nothing else holds: PHP's sum is a copy of the left
  array, and its copy of an array with no element is a new array, which
  keeps the next key only. nphp adds to the array the variable holds, as
  PHP and nphp both do for `$list += $other`: the two are the same
  instruction, and telling them apart would cost every `$sum = $sum + 1`.
  It shows only in the key a later `$list[] = ...` takes, and only when
  the emptied array was a table, or a list longer than 8 elements once
  ([the rules](06-memory-design.md#an-array)). With any other variable
  on the left (`$sum = $list + $other`) the sum is PHP's;
- the array's own pointer, past the end or on an element that was taken
  out, of an array that is no list and lost elements: when PHP closes up
  the places of those (it makes the array larger, or copies it), the
  pointer may be at another element than in nphp, or at none
  (`unset($items['b']); end($items); next($items); $items['i'] = 9;` on
  an array with the 8 keys `'a'` to `'h'`: `key($items)` is `null` in PHP
  and `'i'` in nphp). It depends on the room PHP's array has, which nphp
  would need more memory to keep ([the array's own
  pointer](06-memory-design.md#an-arrays-own-pointer)). So is the element
  a `foreach` by reference goes on with after `array_splice` changed such
  an array in the loop;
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
- a warning in a statement over several lines can name another line of
  that statement: of `echo eval('...'), ";";` with code over several
  lines, PHP names the first line and nphp the last;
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

### Functions on numbers

The functions on numbers (epic 20, #130, story 6) are written once, in
`crates/nphp/src/number_functions.rs`, for both modes. A compiled program
carries them as a runtime piece of its own (`runtime/numbers_runtime.rs`,
about 170 KiB), only when its script can call one: by its name, or by a
name worked out while it runs. A program that carries the piece for
`eval` has them there already, for the code it reads: when its script
names none itself, calls by a worked-out name use those, and it carries no
second copy (`nphp_call_eval_number`).

- **To the last bit.** `exp`, `log`, `log10`, `hypot` and `fmod` give
  glibc's bits, as PHP does by calling its C library: their steps are
  ported as those of [`pow()`](#float-power) are, in
  `crates/nphp/src/float_functions.rs`, with the same choice of build by
  the processor. The crate's test `match_c_library` compares them with
  the machine's C library on every `cargo test`.
- **Two ways through a call.** `call_quick_function` does a call whose
  values are numbers already (or plain digits, for `hexdec` and those
  like it) with no conversion and no message; it gives up on any other
  value, and `call_number_function` then converts, warns or throws as
  PHP does. Interpreter mode joins the copies of a call's values, the
  function's number and the call into one step, which holds the address
  of a routine for that one function
  (`crates/nphp/src/direct_calls.rs`). A compiled program works out the
  shortest functions (such as `abs`, `min`, `intdiv` and `is_nan`) itself
  and calls an entry of the runtime for each of the others; a float goes
  to and from the entry in a register, and the next step takes it from
  there. A value that is a number for certain is read from its variable,
  with no copy made for the call. `max` and `min` of up to eight whole
  numbers, and of two numbers that may be floats, are comparisons with no
  jump, and `dechex`, `decoct` and `decbin` of a whole number take it in a
  register.
- **Random numbers.** After `mt_srand` or `srand`, `mt_rand` and `rand`
  give PHP's own row of numbers for the seed
  (`crates/nphp/src/seeded_source.rs`), made ready 624 at a time as PHP
  makes them; a compiled program takes each with no call. With no seed they take nphp's own
  random numbers, as `rand` did before. `random_int` and `random_bytes`
  ask the system for each number, as PHP does, and never follow a seed.
- **Not there yet.** `sin`, `cos`, `tan`, `asin`, `acos`, `atan`,
  `atan2`, `sinh`, `cosh`, `tanh`, `asinh`, `acosh`, `atanh`, `expm1`
  and `log1p` are refused with `not supported`: each needs its own port
  of glibc's steps to give PHP's last bit.

### Types of values

The functions that say what a value is, or make it another type (epic 20,
#130, story 1), are in `crates/nphp/src/type_functions.rs`, for both
modes.

- **No call where PHP makes none.** `is_int($value)` and the others with
  one value are a cast (`CastKind`), as `(int)` is: `intval`, `floatval`,
  `boolval` and `strval` are the casts themselves, and a test of a type
  looks at the value's tag. The interpreter's loop of numbers joins a test
  and the `if` on it into one step (`JumpType`).
- **Names of types.** `gettype` and `get_debug_type` number the value's
  type, then read the name in a list written in the program: no string is
  made.
- **`settype`** is an assignment of what a cast gives, when the type is
  written in the script; else the runtime finds the type. Under a name in
  a variable, `call_user_func`, `...` or with its values given by name in
  another order nphp says it can't yet, and so for `$$name`, an element of
  `$GLOBALS` and the type `"object"`.
- **Not there yet.** `is_resource` is always `false`, as nphp makes no
  resource. The functions that find a function by a name in a variable
  call these too, by the ways of the functions on numbers.

### Printing a value

The functions that print a value, format values as a string or read values
from one (epic 20, #130, story 2) are written once, for both modes:
`text_functions.rs` (which function a call is), `value_printers.rs`
(`var_dump`, `print_r`, `var_export`), `text_formats.rs` (`printf` and the
others, `number_format`), `text_scans.rs` (`sscanf`) and `text_maker.rs`
(where the bytes go). A compiled program carries them as a runtime piece
of its own (`runtime/texts_runtime.rs`), only when its script can call
one.

- **The usual calls take a shorter way** (`quick_texts.rs`): values of the
  right types, a string of up to 496 bytes, `%s`, `%d`, `%x` and `%f` with
  a width and up to 9 digits after the point, `sscanf` with `%d`, `%s` and
  `%[...]` when the string has all of them. It gives up, with nothing done,
  for anything else and for every error, and the call is then made as
  described below. `eval`'s code has only that.
- **Short strings need one copy.** A string is made in 512 bytes on the
  stack and copied once, into a block of the right size; only a longer
  one grows in the script's memory, counted by `memory_limit`. What is
  printed goes to the output as it is made.
- **No recursion.** An array in arrays is printed with a list of the
  arrays that are open, so its depth can't crash nphp.
- **A format of only `%s`, `%d` and `%%`** written in the script, with as
  many values, is joined as a string with variables in it, with no call,
  as PHP does; its variables are read when it is joined.
- **`sscanf` with variables** is an assignment: the call gives how many
  fields it read and the values, and the script's code writes them to the
  variables or elements in turn. The call is made twice when the first,
  which isn't told what the variables have, can't read them all. nphp refuses what that can't do: the
  same variable twice, `$list[]`, `$$name`, a key that isn't written or a
  plain variable, `...`, values given by name, and the call by a name in a
  variable. `sscanf` into one character of a string writes that
  character, where PHP throws.
- **Not there yet.** `debug_zval_dump` shows how often PHP's own engine
  uses each value, which nphp doesn't count the same way. Objects can't be
  printed: a closure stops the script with nphp's message.

### Measuring, comparing, searching and cutting a string

The functions of epic 20 (#130), story 3 are written once, for both
modes: `text_parts.rs` has the functions with PHP's rules for places,
lengths and case, and `text_searches.rs` what they have in common, on
bytes alone. `text_functions.rs` calls them with the functions that print
or format, and a compiled program carries them in the same runtime piece
(`runtime/texts_runtime.rs`).

- **Two ways through a call**, as for the functions that print: with
  values of the right types and nothing to warn of, `run_part_quickly`
  does it; for anything else it gives up with nothing done, and the call
  is made with PHP's conversions, warnings and errors.
- **16 bytes at once.** A search looks at 16 places at a time for the
  first and the last byte of what it looks for, and compares the rest
  only where both are.
- **An entry for each function.** Compiled code calls the function
  itself, not one routine that picks it, and has `strlen` of a string in
  itself. The interpreter's loop of numbers has a routine for each, too.
- **A cut string that is only cast or compared is not made** in compiled
  code (`(int) substr($text, 4)`, `substr($text, 0, 5) === 'name='`): the
  bytes are read where they are. For anything unusual the code runs as
  written.
- **`strtok` keeps the string** it was given last, and where it stands in
  it, until another is given, the string is used up or the script ends.
  It is the only one here that keeps anything between calls; code from
  `eval` shares it with the script.
- **The sign of a comparison.** For two strings that differ, `strcmp`,
  `strncmp` and `strcoll` give the difference of the first two bytes that
  do. PHP gives what the C library's `memcmp` does, which on some
  processors is another number: only its sign means anything.
- **The C locale.** `strcoll` compares bytes as `strcmp` does, and
  `str_word_count` knows the letters from A to Z only, as in PHP when no
  locale is set: there is no `setlocale` yet.

### Changing a string

The functions of epic 20 (#130), story 4 are called as those above, by the
same two ways: `text_changes.rs` has those that give one string of
another, `text_lists.rs` those that take an array or give one (`implode`,
`explode`, `str_replace`, `strtr`, `str_getcsv`), and `text_codes.rs`
those on how alike strings are or sound, `hebrev` and `strip_tags`.

- **Written where it stays.** A string whose length is known first is
  written into its own block; a short one of unknown length is made on
  the stack and copied once.
- **Over the string it replaces.** In `$name = trim($line);` the string
  `$name` held goes when the call ends. When nothing else uses it, the
  call doesn't read it and it has the room, the new one is written over
  it: no block is given back and none is asked for.
- **A list over the list it replaces.** In a loop with
  `$parts = explode(',', $line);`, a compiled program writes the pieces
  over those `$parts` held, when it is a list of as many, nothing else
  uses it and the call doesn't read it; a piece something else uses, or
  one too short for the new bytes, is made anew. `(int) $parts[1]` keeps
  nothing of the element once the number is read, so the next call finds
  the piece free.
- **Short strings at once.** `str_replace` of one string that is found
  once, `explode` at one byte and `trim` with no list of bytes look at a
  string of up to 16 bytes in one read (`trim`: of any length), before the
  call's values are put in a list as other calls need them. `strtoupper`
  and `strtolower` change 2 to 16 bytes at once, `strpos` and
  `str_contains` compare 16 bytes with one byte looked for, and a result
  of `str_replace` of up to 16 bytes is put together in a register. A
  string is read as a number 4 to 8 digits at a time.
- **No string when none is kept.** `(int) str_pad($n, 5, '0')` and
  `trim($line) === $name`: a compiled program casts or compares the bytes
  where they are, as it does for those a function cuts out of a string.
- **A list written in the call.** `implode(', ', [$first, $other])` is one
  join, as `"$first, $other"` is, with no array made: with up to eight
  parts, when each value is written there or is a variable that surely
  holds a string, a number, a truth value or `null`. An array among them
  would give a warning in its turn, so any other call is made as written.
- **PHP's instructions.** `trim`, `implode`, `strtr` and `str_replace`
  written by their names are instructions of PHP, which show a call's
  values in an error as they were given and refuse some that the same
  function takes by a name in a variable; so nphp has a number for each
  of the two calls.
- **A variable for a second result** (the count of `str_replace` and
  `str_ireplace`, the percentage of `similar_text`): the call gives both
  and the script's code writes the second one, as with `sscanf`. By a name
  in a variable, with `...`, and with argument names out of order, nphp
  says it can't yet.
- **`str_shuffle`** takes its numbers from the seed the script gave
  (`mt_srand`), in PHP's order, or else from the random numbers `rand()`
  uses.
- **`str_getcsv` reads UTF-8**, as PHP's command does: a separator or a
  quote inside a character isn't one, and a byte that is part of none is
  passed over when PHP looks for the end of a line.
- **The C locale**, as above: only the letters from A to Z change.
- Nothing is kept between calls but where the random numbers stand.

### Functions that look into an array

The functions that look into an array (epic 21, #131, story 1) are
written once, in `crates/nphp/src/array_functions.rs`, for both modes. A
compiled program carries them as a runtime piece of its own
(`runtime/arrays_runtime.rs`, about 225 KiB), only when its script
can call one, by its name or by a name worked out while it runs.

- **No copy of the values.** A call's values stay where they are: in a
  variable, in the script's constants or in the slot of the expression
  that gave them. So a list given to `in_array` has no use counted, and
  the function reads it in place.
- **Two ways through a call.** `crates/nphp/src/quick_arrays.rs` does a
  call with ordinary values: an array where the function wants one, a
  whole number or a string where it wants a key, and nothing to convert
  or to warn of. It gives up on any other, with nothing done, and
  `array_functions.rs` then converts, warns or throws as PHP does.
- **What a loop over the values does at once.** With AVX2, up to 16
  places of an array are looked at in one step
  (`crates/nphp/src/item_scans.rs`): 16 to search a whole number, eight
  for `min` and `max` of an array, and fewer to add and to see whether an
  array that is let go of holds any string or array. A processor without
  AVX2 looks at them one by one.
  A sum of whole numbers is looked at for 64 bits after each 256 values,
  and added again one by one when it may have passed them. A string is
  compared by its length and its first bytes, then as a whole.
- **Arrays made at once.** `array_column` and `array_count_values` fill
  their array with nothing else using it
  (`crates/nphp/src/array_fillers.rs`), and write its header last.
  `array_count_values` counts up to 255 values at a time on the stack
  (4.3 KiB while it runs), each at the place its bits give among 256, in
  one pass with nothing to guess; two values that share a place are
  counted in the table instead. The rows of `array_column` were most
  often made by the same line, so the element is looked at first where
  the row before had it (`crates/nphp/src/row_keys.rs`), and with a key
  for each value 64 rows are read before their values are written (1 KiB
  of the stack).
- **A new array takes the block of the one it replaces.** In
  `$keys = array_keys($items);` the array `$keys` held goes when the call
  ends. When nothing else uses it, the function doesn't read it, it has
  the same form and the same room, and it holds no arrays, the new array
  is written in its block: no block is given back and none is asked for.
  Interpreter mode moves the old array out of the variable for the call
  (`call_with_spare` in `crates/nphp/src/array_items.rs`); a compiled
  program writes the variable's address in a field of its memory
  (`SPARE_CELL_FIELD`). An array written with keys
  (`$pair = [$name => 1, 'last' => $size];`) takes the block of the one
  its variable held in the same way, when its elements are added with no
  message. A call that leaves the quick way does so with the
  old array still whole. Nothing is kept from one call to the next, so
  this is no cache and takes no memory.
- **A result that is only looked into is not made.** In
  `$keys = array_keys($items); echo $keys[$place], count($keys);` nothing
  needs the array: the answers are worked out from `$items`. When a script
  is compiled, `crates/nphp/src/looked_results.rs` finds such variables:
  each use is an element read or a `count`, `array_sum` and the like, in
  the same list of statements as the call and after it, with nothing in
  between that could change the variable or what the call was given. It
  does so for `array_keys`, `array_values`, `array_column`, `range` and
  `array_count_values`, for `count(array_keys($items, 5))` with no
  variable, and for an array written in the script that only
  `array_first` and the like read. The call then looks at the array once
  and says whether it can be left out
  (`crates/nphp/src/array_looks.rs`); when it can't, for a row without the
  column or any value that takes a warning, or when a look asks for a key
  that isn't there, the function is called and the array is made as
  always, with PHP's messages. A result that is kept, given to another
  function, walked by `foreach` or read in a loop of its own is always
  made. Nothing is kept from one call to the next.
- **Whether an array has a key is found with nothing to guess.** Four
  places of a table's index are looked at together, and no jump depends on
  what they hold; `<test> ? 1 : 0` is the test as a number. A key that is
  a text joined with a number (`array_key_exists('k' . $number, $items)`)
  is looked for with no string made.
- **In interpreter mode's loop of numbers** these calls have a routine
  each, as those of the functions on numbers do
  (`crates/nphp/src/direct_calls.rs`): the call finds no function while
  it runs, and lets go of the values worked out for it. What comes after
  the call is often done in the same step: `if (in_array(...)) { $found++;
  }` is one step, and so are a remainder or two strings compared and then
  counted, two numbers added one after the other, a product and what is
  added to it, `'abc'[$place]`, and `$total += (int) $text`. The steps
  that were joined stay where they were, for a jump to them and for a
  value the joined step doesn't know: a float, a number past the largest,
  or an error goes the usual way from there
  (`join_step_pair` in `crates/nphp/src/number_steps.rs`).
- **A key of up to 7 bytes is hashed as the word a table keeps for it**
  (`hash_key_word` in `crates/nphp/src/array_blocks.rs`), in one
  multiplication, as a whole number is. So every lookup by a short
  string, in these functions and out of them, takes fewer steps.
- **`array_key_exists` is no call**, as in PHP: its messages show no
  frame in a stack trace. A compiled program looks for a whole number or
  a short string in its own code, as `isset` does, and calls the function
  for any other key. `array_rand` picks as PHP does after
  `mt_srand`, and from nphp's own random numbers with no seed.

### Functions that build or change an array

The functions of epic 21's story 2 (#131) are written once for both modes
too, and are in the same runtime piece of a compiled program.

- **Two ways through a call, as above.** `array_builders.rs` and
  `array_edits.rs` do any call as PHP does. `quick_builds.rs` does those
  that build an array of lists and of tables whose keys are all short
  strings, and `quick_changes.rs` those that change a list or a small
  table; each gives up with nothing done for any other array.
- **Whole runs of values.** A new array gets its values two at a time and
  its keys as they are (`array_copies.rs`), and then one use more is
  counted for each string and array in it. A table of 2 to 64 keys that
  are known to differ is left with no index
  ([tables](06-memory-design.md#why-the-index-starts-at-one-element)).
- **A result written over the one before it.** As for the functions that
  look into an array, a loop that builds an array of the same size again
  and again uses one block. The old values are let go of in the pass that
  writes the new ones. A list may also take the block of a longer one of
  up to 64 places (1 KiB), so a variable whose lists have another length
  each turn keeps one block too. `array_chunk` does so for the lists in its
  list, and the recursive functions for the arrays inside the settings
  they join (`array_renewals.rs`): what stays the same is not written.
- **An array is changed where it is.** `array_push` and the others are an
  instruction of their own, like `next` and `end`: the variable's array is
  changed in place when nothing else uses it, and copied first when
  something does. `array_shift` moves the values of a list down in one
  pass, two at a time; PHP does the same.
- **`array_push($list, $value)` as a statement** counts nothing: the number
  it gives is only made when something reads it.
- **`[<key> => <value>]`**, which `array_replace` and `array_merge` are
  often given, makes its block once its key is known: before, it made one
  for a list and then another for a table.
- **Arrays written in the call are not made.** In
  `$x = array_merge($a, ['k' => $v])` and the same with `array_replace`,
  up to 8 written elements in all go to the function as keys and values,
  and are moved into the new array (`find_written_join` in
  `script_bytecode.rs`, `join_written_items` in `quick_builds.rs`). A call
  that has a spread, a reference or a key worked out by code with an effect
  makes its arrays as before.
- **A key made of a text and a variable makes no string.** In
  `array_merge($a, ['k' . $n => $v])` the function gets the two parts, and
  `$a['k' . $n] = $v` looks for the key by its bytes, in both modes: the
  string is only made when the key is new or too long to be kept in the
  table itself.
- **A list joined into its own variable** in a compiled program,
  `$list = array_merge($other, $list)` or the other way around, stays in
  its block when that has room for both and nothing else uses it: its
  values are moved up, or the others are written after them
  (`nphp_join_own_list`).
- **An array written inside another one** in a loop,
  `$x = ['size' => ['height' => $h]]`, is written over the one that was at
  the same place a turn before, when nothing else holds it
  (`compile_nested`, `take_inner_array`): its keys are there already, so
  only values are written.
- **`array_push` and `array_pop` of a list are steps of the interpreter's
  loop of numbers**, with no general call.
- **Keys that rise need no comparing with each other.** The keys of most
  arrays do, so that is looked at first (`has_rising_words` in
  `array_fillers.rs`): whole numbers by what they are, strings by their
  length and then their bytes.

Nothing is kept from one call to the next, so none of this is a cache.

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
  that changed is read again when it runs, so a change shows at once, and a setting is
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
| A PHP file of the site | checked each time it runs, and read again when it changed: a change shows at once | built into the program: a change shows after compiling again (a file included by a worked-out path is still looked at when it runs) |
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
| The request | `$_GET`, `$_POST`, `$_COOKIE`, `$_FILES`, `$_SERVER`, the headers and the body | built for `script-web.php`; the rest with epic 30 |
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
that asks for none never touches the page the root is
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
the temporary values of expressions), and one loop runs them. A loop
that adds `rand(1, 10)` is four instructions a turn: `rand`, add,
increment, and the jump back while `$i < $n`. An instruction reads a variable when it runs,
as PHP's do, so `$a + ($a = 5)` is 10 with `$a` at 1, as in PHP, and a
variable passed to `rand()` is read when it is passed.

Compiler mode starts from the same instructions and writes x86-64
machine code for each of them, so the two modes can't drift apart. nphp
writes the program's ELF file itself: no assembler, no linker and no libc
are involved, and the program makes Linux system calls directly. The
smallest program is about 140 KB, most of it the runtime (PHP's printing of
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
nphp serve comparison --http 8080
nphp serve comparison --fastcgi 127.0.0.1:9000

# Compiler mode: the compiled program is the server; a change shows
# only when the folder is compiled again.
nphp compile comparison/script-web.php -o index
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

CI checks that a web server in front of nphp answers `script-web.php` as it does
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
- the same body, byte for byte. `script-web.php`'s sum is random, so its page is
  compared with the sum taken out, once checked to be from 2 to 200; a
  copy of it with `rand(49, 49) + rand(49, 49)` is compared whole.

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

nphp is compared with `php -n` on PHP 8.5.13 (no OPcache, no JIT) on
these scripts, in `comparison/`. All but the one of `include` run their
work 1,000,000 times, and every number comes from `rand()`, so nothing
worked out for one turn serves the next. `include` is in no script with a
long loop: the loop would show only how fast a file is the second time.

| Script | What it has |
|---|---|
| `script-epic-12.php` | everything epic 12 built but `include`, in many cases: `rand`, `=`, `+`, `++`, `for`, `<`, `echo`, text outside the tags. Its numbers and loops are timed on their own too |
| `script-epic-12-include.php` | `include`, on the 100 files of `parts-epic-12-include/`: 10 pages that include 3 blocks each, each with 2 items. Every file is included once, so nothing kept from an earlier include can help: 50 by written names, 50 by worked-out paths. It is the only script for `include`: later epics add their lines to its files, and each item declares a function (epic 14) and calls it above its declaration, and checks `__FILE__` against `__DIR__`, adds `__LINE__` and ends with `return 1;` (epic 15); each block includes with `require` and `include_once`, and each page with `require_once` |
| `script-epic-13.php` | everything epic 13 built, in many cases: floats, strings in both quotes, `true`, `false`, `null`, `-`, `*`, `/`, `%`, `.`, every comparison, `!`, `&&`, `\|\|`, `--`, `if`, `elseif`, `else`, `while`, comments, `echo` with several values. Floats are eighths, so their totals are exact in any order |
| `script-epic-14.php` | everything epic 14 built, in many cases: functions with no parameter up to three, a call in a call, `return` of every type, `return;`, no `return`, names in mixed case, calls above the declaration, extra values worked out and dropped, parameters that are copies, functions that call themselves and each other, `return` from inside `if`, `while` and `for` |
| `script-epic-15.php` | everything epic 15 built but `include`, in many cases: `$$name` and `${...}`, `$name()` and `call_user_func` in any case, `func_num_args`, `func_get_arg`, `function_exists`, `is_callable`, `define`, `defined`, `constant`, `eval` with new code in each turn and its `return`, `__FILE__`, `__DIR__`, `__LINE__` |
| `script-epic-16.php` | everything epic 16 built, in many cases: PHP's own warning (a variable with no value) read with `@` and without, `trigger_error` and `user_error` at a level from `rand()`, `display_errors` set and read, deprecations printed, `error_reporting` read and changed, `set_error_handler` with and without a mask, `get_error_handler`, `restore_error_handler`, `register_shutdown_function`, `ini_get`, `ini_set`, `ini_alter`, `ini_restore`, `ini_parse_quantity`, `set_time_limit`, `memory_limit`, `memory_get_usage` and `memory_get_peak_usage`. What it prints after its totals is the function for the end's line |
| `script-epic-17.php` | everything epic 17 built, in many cases: numbers in hex, binary, octal and with `_`, the operators on bits, `**`, every way to give a value, `? :`, `?:`, `??`, `<=>`, `xor`, strings with variables in them, heredoc, one character of a string read and changed, casts, `isset`, `empty`, `unset`, `switch`, `match`, `do ... while`, `break 2`, `continue 2`, `goto`, the forms with a colon, `print`, `<?=`, `const` and `__FUNCTION__` |
| `script-epic-18.php` | what epic 18 has built, in many cases: arrays written with `[...]` and `array(...)`, a small array of labels written and read by its key, a list that grows, arrays in arrays made on the way, `isset`, `empty`, `??` and `unset` of a key, elements in a string, `count`, `sizeof`, an array as a condition, `(array)`, an array in a constant, an array given to a function that gives back a changed copy, `foreach` over the keys and values of a small array, `next`, `end` and `key`, and two values a function returns, taken apart, swapped and given to a function with `...$rest`, `compact` and `extract` once in each pass, and a total kept in `$GLOBALS`. Its 1,000,000 turns are 10,000 passes of a `foreach` over a list of 100 values from `rand()`, made anew for each pass. Its time and its memory meet the limits ([08-benchmarks.md](08-benchmarks.md)) |
| `script-epic-19.php` | what epic 19 has built: a function with a default value, called with and without it, arguments given by name, out of order and with one left out, names given to a function found by its name, to `call_user_func` and to `count`, default values worked out at the call (a constant, and an array the function changes), a function declared inside `if (!function_exists(...))`, functions with a body in each branch, most with types of parameters and of the returned value, a loop by reference over a list, functions that change a list and a number they are given by reference, a counter in a `static` variable, a total of the script's own that a function adds into with `global`, and two totals whose names are worked out, reached with `global $$name` and given by reference |
| `script-epic-20.php` | what epic 20 built so far, the functions on types (story 1): tests of a value's type and `intval` in each turn; `sprintf` in each turn and `number_format` (story 2); `strlen`, `substr`, `strpos` and `str_contains` in each turn (story 3); `strtoupper`, `str_replace`, `trim`, `str_pad`, and `implode` with `explode` in each turn (story 4); and the functions on numbers (story 6), in many cases: whole division, rounding, the least and the greatest value, functions on floats, numbers in other bases, and a row of numbers made twice from one seed |
| `script-epic-21.php` | what epic 21 built so far, the functions that look into an array (story 1), in many cases: sums, the least and the greatest value, searches of whole numbers and of strings, keys that are there or not, all keys and values, first and last ones, counts, columns, keys at random and ranges; and some of the functions that build or change one (story 2): two lists joined, a part of a list, each value once, and values put after the last one and taken off again |
| `script-epic-34.php` | what epic 34 has built: the 11 functions of `ctype`, each on a string of its own put together from two random pieces (digits, letters, both, spaces, punctuation, control characters, or nothing) |
| `script-overall.php` | some of what each epic built, together; each epic adds its lines |
| `parts-epic-N/*.php` | each part of `script-epic-N.php` alone (epics 12 to 20, and 34), in its loop, with the values the other parts give it; measured by hand with `compare_parts.py` (not by the test); the numbers are in [08-benchmarks.md](08-benchmarks.md) |

Every epic since epic 12 gets its own script, one at a time, with its own
ticket for speed ("Improvement 12.1" is epic 12's). Until improvement 12.1
(#196) there were three others (Scripts 1, 3 and 4); the last of them is
kept as a check of the output, `comparison/same_output/every_feature.php`.

The limits are on the average of 3 rounds; only the averages decide.
Since 2026-12-22 they are the goals of each part (the owner; until then
80% and 50% of PHP's time and 25% of its memory, and these for
`script-overall.php` only):

| Every script | Average time | Average memory |
|---|---|---|
| interpreter mode, `nphp <script>` | not more than 50% of PHP's | not more than 20% of PHP's |
| compiler mode, the compiled program | not more than 25% of PHP's | not more than 10% of PHP's |
| `script-epic-12-include.php`, interpreter mode | not more than 70% of PHP's | not more than 20% of PHP's |
| `script-epic-12-include.php`, compiler mode | not more than 30% of PHP's | not more than 10% of PHP's |

Each part of an epic, measured alone, has the same goals (the owner,
2026-12-19: "we need to be greedy"): below 50% of PHP's time and 20% of
its memory in interpreter mode, below 25% and 10% in compiler mode; for
`eval` 70% and 30% of the time (2026-12-22).
[08-benchmarks.md](08-benchmarks.md) has every part's numbers, and the
parts that miss a goal, and
[the benchmarks skill](../.claude/skills/nphp-benchmarks/SKILL.md) the
rules.

These limits are the least nphp must do, in both modes and for
everything it learns. Memory matters most: nphp is written in Rust to
hold far less memory than PHP, not just to stay under the limit, so a
change does not make nphp hold more memory without need, even when the
limit still holds.

`include` has a script of its own because it says more about files than
about numbers: `php -n` has no OPcache, so PHP opens, reads and compiles an
included file each time.

### What nphp keeps, and when it looks again

A cache can make a comparison look better than real use, so each one is
listed here, and in the pull request that changes it:

| What is kept | Where | Memory | When it looks again |
|---|---|---|---|
| A file the script includes by a written name, read before the script starts | interpreter mode (`runtime/source_files.rs`) | its instructions; its bytes only if it changed less than 2 seconds before it was read | at each `include`: one `stat` call, about 0.46 µs; a file that changed is read again, or stops a script that uses `&`, `global` or `static` |
| The code of a file included again by a worked-out path, from its second include on (a file included once is not kept) | both modes (`included_code.rs`) | its instructions, for at most 256 pieces of code from at most 128 KiB of files (up to about 1.2 MiB); when it is full, one newcomer in 16 takes the oldest's place | at each `include`: one `stat` call, as above; a file that changed is read again |
| The real paths of included files | both modes (`path_store.rs`), as PHP's `realpath_cache` | a path each, at most 4,096 | after 120 seconds, PHP's `realpath_cache_ttl` |
| The real paths of the folders of included files | both modes (`path_store.rs`), as PHP's `realpath_cache` | a path each, at most 4,096 | after 120 seconds |
| The value of a constant read by its name | both modes, at each place that reads it | a value for each place | never: a constant can't change |
| The default value of a parameter that is worked out when a call needs it (`$size = LIMIT * 2`), when it is no string and no array (since epic 19, story 1) | both modes, for each such parameter | a value each, beside those of the constants | never: a constant can't change |
| The functions called by a worked-out name (since improvement 15.1), and those `set_error_handler` was given by a plain name (since improvement 16.2) | interpreter mode | the last 8 names, each with the string it was (shared, not copied) and the kind of lookup; a ninth takes the oldest's place | never: a function can't go away, and a name is compared with all its bytes |
| Where a variable read or written by a worked-out name (`$$name`, `${'v_' . $number}`) was found, for each step that does it (since improvement 15.2), and that links it (`global $$name`, `&$$name`; since epic 19, story 4) | interpreter mode (`NamedPlaceList`) | the last 4 names of 1 to 16 bytes (or the number on the right of a joined name) with their places, about 200 bytes a step; a fifth takes the oldest's place | at each read and write: a place is used only when the name has all the same bytes and the variables made by name and the depth of calls are as they were when it was found (a number changes each time a scope starts or ends, or a variable made by name is added, taken or replaced) |
| The function each step that calls one by a worked-out name (`$name()`, `call_user_func`) found (since improvement 15.2) | interpreter mode (`FoundPlaceList`) | the last 4 names of 1 to 16 bytes (or the number on the right of `'<text>' . $number`, when only the call reads the name) with their functions, about 160 bytes a step; a fifth takes the oldest's place; a name not found is not kept | never: a function can't go away, and a name is compared with all its bytes |
| What each step that reads a constant by a worked-out name (`defined($name)`, `constant('LIMIT_' . $number)`) found (since improvement 15.2) | interpreter mode (`ConstantPlaceList`) | 16 places, one for each name by its hash, each with a name of 1 to 16 bytes (or the number on the right of a joined name) and `true` or the value, about 800 bytes a step; a name with `::` and a name no constant has are not kept | never: a constant, once made, can't change or go away, and a name is compared with all its bytes |
| Where a variable read or written by a worked-out name was found, for each place in the code that does it (since improvement 15.2), and that links it (since epic 19, story 4) | compiled programs (`NameSiteCache`, `runtime/variable_names.rs`) | the last 4 names of 1 to 16 bytes (or the number on the right of a joined name) with the frame and the cell, 208 bytes a place, in the program's memory; a fifth takes the oldest's place | at each read and write: a cell is used only for the same name in the same frame, while the tables of variables made by name have the same shape (a count each table that grows or is let go of adds 1 to) |
| What the last run of code from `eval`, or of a file whose name is worked out, found, or a call of a function it declares: the functions and constants its names meant, and the memory of its lists of calls (since epic 19, story 3) | both modes (`script_interpreter.rs`: `PreparedProgram::kept_run`), once the code runs a second time | one for each such piece of code, with the places it finds things by name in | never: a function can't go away and a constant can't change. A run that stops with an error keeps nothing, and what it knew of variables is looked for anew |
| How many references the scripts of a thread made or linked (since epic 19, story 4) | interpreter mode (`reference_blocks.rs`: `count_links`; a loop's first form keeps the number of its last look in a slot, `JumpIfShared`) | 8 bytes for a thread, one slot a loop | after each statement that may link a variable: while the number is the same, no variable got a reference, and the loop doesn't look at them |
| The function each place in the code that finds one by `'<text>' . $number` found (`$name()`, `call_user_func`; since improvement 15.2) | compiled programs (`FunctionSiteCache`, `runtime/function_names.rs`) | the last 4 numbers with their functions, 208 bytes a place, in the program's memory; a fifth takes the oldest's place; a name not found is not kept | never: a function can't go away, and the place's text with a number names the same one each time |
| The functions found by a worked-out name, a call or a check that finds one (since improvement 15.1) | compiled programs (`runtime/function_names.rs`) | the last 8 names of at most 32 bytes, with the kind of lookup, in 392 bytes before the functions' switches; a ninth takes the oldest's place; a name not found is not kept | never: a function can't go away, a string names the same one each time, and a name is compared with all its bytes |
| The names `ini_get`, `ini_set` and `ini_restore` took as strings, and what each names (since improvement 16.2) | interpreter mode (`SettingStore`) | the last 8 names, each with the string it was (shared) and one of nphp's settings, or the value of one of PHP's or `false`; a ninth takes the oldest's place | never: the names nphp has don't change, PHP's settings it doesn't have can't change (a script that changes one stops), and a name is compared with all its bytes |
| The strings of the values of nphp's own settings (since improvement 16.2) | interpreter mode (`SettingStore`) | the last 2 for each of the 5 settings, shared | at each read: given only when its bytes are the value now |
| The string of the last message of PHP's own a handler took (since improvement 16.2) | interpreter mode | one string | at each message: given only when its bytes are the message |
| Strings of the values of nphp's own settings, of PHP's settings by name, and of the last levels `error_reporting` set (since improvement 16.2) | compiled programs (`runtime/program_settings.rs`) | for each of the 5 settings, one string beside its value (the value a change replaced, or the start value once read); the last 4 names of PHP's settings with their values; the last 2 levels with their strings | at each read and change: a setting's string is given only when its bytes are the value, a level's only for that level; PHP's settings can't change |
| A block for the messages that wait, and the string of the last message a handler took (since improvement 16.2) | compiled programs with a handler (`runtime/error_handlers.rs`) | one block of 8 KiB, and one string the handler kept none of | at each message: the block is emptied, the string written again, or a new one made when it is too small or used |
| The steps of loops of numbers in the form their own loop runs (since improvement 14.4) | interpreter mode (`NumberProgramList`) | 24 bytes a step of the block, from its first such loop to its last, made when one first turns; counted with the code of an `include` or `eval` that is kept | never: they are the block's own steps, and go when the block's steps go or a number is written into them (`eval`) |
| The place of an element read or written by a key written in the code (`$list['name']`; since epic 18, story 2) | compiled programs (`native_arrays.rs`) | 4 bytes for each such place in the code, and 4 more since epic 21, story 2: a loop is in the program twice, and each copy has its own | at each read and write: the place is used only when the array has that very key there; else the key is looked for by its hash |
| The room of a list given `[]` (`$list = []`) or, since epic 19, a list of up to 8 values written in the script (`$list = [1, 2]`), the room of such a list in a variable of a function whose body is copied into its caller (an array default the body adds to) from one call to the next, and the array a variable holds when the same array written in the script is given to it again (`$pair = [$first, $second]`; since improvement 18.1), or when a copy of another array changed at one key is (`$changed = change_copy($kept, $place, $value)` with a short function that writes one element of its parameter and gives it back, or the same three steps written out; since story 3 of epic 18) | both modes (`array_blocks.rs`: `empty_list`, `refill_list`, `find_refilled_items`; `number_steps.rs`: `write_changed_copy`; `nphp_write_changed_copy` in the runtime) | nothing more than the variable held: a list's room for at most 128 values (2,080 bytes; 64 and 1,056 until epic 21) stays the variable's while it is empty, where PHP gives it back; an array written again is the same block | at each such statement: only for an array nothing else uses, and since epic 21 also for a list that had references, unless a `foreach` by reference walks it: its values are taken out, those of a copied body when the body ends as in PHP, and new ones written as the script says; and for one written again only when it has the very keys of the one written (or of the array copied), at the same places, with none taken out (elements added after them since, as `$row[] = 5` adds one, are let go of and their room stays, for blocks of at most 128 places; since epic 21), and for a changed copy only when the key changed is one of them; else a new array is made as before |
| The place of the element last found by a key in a table: a whole number (`$totals[$number]` where the array is no list; since improvement 18.1's second round), in interpreter mode a string written in the script (`$item['name']`; since improvement 18.2), or a string worked out when the script runs (`$labels['k' . $number]`; since improvement 18.2's eighth round) | both modes (`array_blocks.rs`: `find_table_place`, `find_known_place`, `find_text_hint`, `find_number_hints`; a compiled program's own code tries a whole number's before any call, `native_arrays.rs`: `emit_hint_search`, since improvement 18.2, and its runtime a string's with no call inside, `find_hinted_text`, since improvement 18.2's ninth round) | 2,048 places of 2 bytes (256 of 4 bytes until improvement 18.2's fifth round, 64 until its second), by the key (a string's length and its first or last bytes, or its hash) and the array's address: 4 KiB, in a compiled program's fixed memory; the three kinds of keys share the places. Since improvement 18.3 a table reads and writes them only while it uses up to 16,384 places, for a whole number or a string written in the script, and up to 1,024 places for a string worked out when the script runs: a larger table found another key's place there more often than its own, and looking at that place (and, for a string, at that key's bytes) was a wait for memory | at each lookup: the place is used only when it is within the array, holds an element, and that element's key is the one asked for; any other lookup searches the table and writes the place it finds, as a key put in the table does. Never emptied: a place that is wrong is just not used |
| The places of the keys a table too large for the places above found last: a whole number in a table of more than 16,384 used places, a string in one of more than 1,024 (`$labels[$key] = $text;` then `$labels[$key]`; since improvement 18.3) | both modes (`array_blocks.rs`: `find_recent_place`, `read_recent_place`, `write_recent_place`) | 32 places of 8 bytes, 256 bytes for a thread or a program, however many keys a table has: each has a place of the table and a number of 32 bits worked out of the table's address and the key | at each lookup: the place is used only when its number is the one of this table and key, it is within the table, holds an element, and that element's key is the one asked for (a string is compared with all its bytes); any other lookup searches the table by its hash. Never emptied |
| The last string key a table was searched for and does not have, or that was just taken out of it (`isset($labels[$key])`, then `$labels[$key] ?? 0`; `unset($labels[$key])`, then a write of the same key; since improvement 18.3) | both modes (`array_blocks.rs`: `LastMiss`) | one for a thread or a program, 32 bytes: the table's address, the key itself (of up to 16 bytes, others are not kept), its hash and where it would go in the index | at each lookup that finds nothing near: used only for the same table and the very same key. Forgotten when the index of any table changes (since epic 21 also when a table's first place is written or emptied: until then a key added after could hide another one) and when any table's memory is given back |
| The strings of the short keys a script read as strings (`foreach ($rows as $key => $value)`: a key of up to 7 bytes is kept in the table itself, with no string of its own; since improvement 18.3) | both modes (`key_texts.rs`: `share_kept_key`) | 64 places (16 until epic 21, story 1, which gives them to `array_keys`), each with a key of 8 bytes and the address of its string: a key is kept at the place it has in its array (its 65th key at the first again), so the keys of a row of up to 64 never take each other's; 1 KiB and at most 64 strings of up to 7 bytes; a string is made only when the same key is read a second time | at each read of a short key: given only when it is the very same key. A string is let go of when another key takes its place |
| The strings of one byte that `range('a', 'z')` gives (since epic 21, story 1) | interpreter mode (`array_items.rs`: `BYTE_TEXTS`); a compiled program has all 256 in its file, 6 KiB with the piece for the functions on arrays, and makes none | the address of a string for each byte, 2 KiB for a thread, and each string `range` gave once, at most 256 of 24 bytes | never: a string that several places use is copied before it is changed |
| The first block of an array of one element that was let go of, for the next array made with one element (`$new['a']['b'][] = $item`; since improvement 18.2's fifth round) | both modes (`array_blocks.rs`: `keep_first_block`, `insert_first`, `take_kept_table`; since improvement 18.2's eighth round also where an array is written with its one key, `['name' => $value]`, and in the arrays a compiled program makes on the way to an element) | 9 blocks at most: one list's (96 bytes) and eight tables' by their key, all of its bytes (152 bytes each), 1.3 KiB for a thread or a program, counted in the script's memory; a table whose key is a string longer than 32 bytes is not kept | at each array made with one element: the block is taken only when its key is the one asked for (the same number, or a string of the same bytes), and is written again as a new array; a block is given back when another takes its place |
| The variable each key of `extract`'s array was last found for (`extract($row)`, `extract($row, EXTR_PREFIX_ALL, 'new')`; since epic 18, story 6), and in interpreter mode the script's variable a name worked out for `$GLOBALS[$name]` was last found for | both modes (`scope_rules.rs`: `find_hinted_place`; `script_interpreter.rs`: `find_global_slot`) | nothing more: they are among the 2,048 places of 2 bytes of the row above, by where the key's bytes and the prefix's are in memory, the scope and the prefix's length (`extract`), or by the name's length and its first and last bytes (`$GLOBALS[$name]`) | at each element and each read or write: the place is only tried, and the variable's name is compared with the key (after the prefix and `_`), or with the name; a place that is not right changes nothing, the name is looked for as before and its place kept |
| Where the first 8 elements of the array given to `extract` at one place in the code go, by the key's own string, or a short key itself (since epic 18, story 6; `extract` with no flag, `EXTR_SKIP`, `EXTR_IF_EXISTS`, or `EXTR_PREFIX_ALL` or `EXTR_PREFIX_INVALID` with a prefix written in the script, of an array in a variable) | both modes (`script_interpreter.rs`: `ExtractPlaceList`; `runtime/scope_uses.rs`: `ExtractSiteCache`) | interpreter mode: 8 keys with their slots for each such call in the script, about 130 bytes, and a use of each key's string, which the script's own array holds too; compiled programs: 8 entries of 24 bytes in the 208 bytes each place that finds a variable by name has in the program's memory, so nothing more (a place past the room for those keeps nothing) | at each call: used only when every key of the array is the very string kept for its place, the same block in memory (a string written in the script: interpreter mode holds a use of it, and a compiled program's is never let go of, so no other string can be there), in the same frame with the same prefix, and none names the array's own variable; any other array (keys made as the script runs, other keys, more than 8 elements, one taken out) is searched as the row above says, and takes the list's place when all its keys are such strings |
| The variable `$GLOBALS['text' . $number] += ...` found for a number (since epic 18, story 6; the name and the sum read nowhere else) | both modes (`script_interpreter.rs`: `find_joined_global`; `runtime/variable_names.rs`: `find_number_cell`, `keep_number_cell`) | nothing more: interpreter mode keeps the slot among the 2,048 places of 2 bytes of the arrays' hints, by the number and where the text is; a compiled program keeps the cell in the 208 bytes the place already has, a number in the one entry of the 4 it may be in | at each such statement: interpreter mode only tries the slot kept and compares its name with the text and the number; a compiled program uses the cell only for the same number in the same frame, while the tables of variables made by name have the same shape; anything else puts the name together and looks for it as before |
| The array `get_defined_vars()` gives in a function that names its variables where they are written (since epic 18, story 6): its keys, the names, in the order PHP gives them | both modes (`script_bytecode.rs`: `find_name_template`), a constant of the program beside the arrays written in the script | one array of the names for each such function that calls `get_defined_vars()`, with no values | never: a function's names are written in its code; a call copies the array and puts each variable's value in its place, and takes the long way when a variable has no value or one was made by name |
| The list `get_included_files()` and `get_required_files()` gave last (since epic 18, story 6) | both modes (`SharedWorld::list_file_array`; `runtime/included_files.rs`: `list_included_files`, the field `FILE_LIST_ADDRESS`) | one array with the paths of the files included, for the run; counted in the script's memory | at each call: given again only while as many files are included as when it was made; one more file makes the next call list them anew. A script that changes the array it was given copies it first, as with any array two places hold |
| Where the values given by name go in the function a call by a worked-out name called last (`$name(size: 3)`, `call_user_func('scale', size: 3)`; since epic 19) | interpreter mode (`script_interpreter.rs`: `place_named_values`) | one function for each such call in the script, 16 bytes | at each call: used only when the call is of the same function, with as many values without a name; a function's parameters never change while the script runs, and which function the name means is looked for each time |
| The names and paths of each place with `eval` | a compiled program that uses `eval` (`eval_glue.rs`) | a small table for each place | never: they don't change while it runs |
| The code `eval` read, by its text, its place (file and line) and the variables of the scope that runs it (since improvement 15.1) | both modes (`eval_code_store.rs`) | at most 512 KiB (1.5 MiB in a compiled program until improvement 15.2's fifth round), from at most 64 places, and no text longer than 4,096 bytes; texts of one place that differ only in whole numbers share one set of instructions and keep their text and their numbers, which are written into it before it runs, so the 2,002 texts of `script-epic-15.php` take about 250 KiB as the store counts them (texts that declare a function never share: a second declaration of it stops the script); when it is full, one newcomer in 16 takes the place of the code of another text | never: the same text at the same place is the same code (an `eval` inside itself with other numbers is read again); its functions are declared, and its messages given, each time it runs |
| How a short function that code from `eval` declares, or a short piece of such code itself, can run with no interpreter of its own (since Dec 28, 2026): which steps it has, and for code that is one call of a function, which function that is | both modes (`quick_bodies.rs`: `QuickBody`, `QuickCode`) | 16 bytes for each function, and a list of its arguments for code that is one call; with the kept code itself, and gone with it | never: the code's steps don't change, and a function can't go away. Whether the values allow it is looked at in each call |
| Where the last `eval` was and which of its place's texts it ran, and whether the numbers written into the steps are that text's (since Dec 28, 2026) | both modes (`eval_code_store.rs`: `last_place`, `last_piece`, `number_address`) | 3 numbers for a program, and 2 for each place and each set of steps | at each `eval`: the place is used only for the same step of the script with the same variables, the text only when all its bytes are the same; else both are looked for as before |
| The function of the program that code from `eval` called last (since Dec 28, 2026) | compiled programs (`runtime/eval_glue.rs`: `CalledFunction`) | one name with its function | at each such call: used only when the name has the same bytes; a function can't go away |
| Which parameters of the functions asked about last take a reference (a call that may find a function of code from `eval` asks; since Dec 28, 2026) | compiled programs (`runtime/closure_calls.rs`: `find_asked_entry`) | 4 functions with the address of what the program already knows of each, 64 bytes of its fixed memory; a fifth takes the oldest's place | never: a function's parameters don't change |

Code from `eval` is kept only as the table says: code that doesn't fit is
read each time it runs, and its memory is freed when it ends. (Until
improvement 12.1 the same text was read once, with no limit; from 12.1 to
15.1 nothing was kept.) A compiled program has the files included by a written name in it,
as machine code: that is compiling, not a cache, and a change needs
compiling again.

Time is the whole process, from start to end; memory is the most the
process holds while it runs (its peak resident memory, `VmHWM`, read just
before it exits). Both come from the operating system, measured from
outside the process, the same way for PHP and nphp.

The numbers that count come from the test of story 8
(`crates/nphp/tests/php_comparison_test.rs`), which CI runs in the
[comparison image](01-comparison-image.md) on every pull request: 3
rounds per script and mode, PHP then nphp in each round, on the same
machine. PHP runs with its output buffered (`-d output_buffering=65536`),
as nphp buffers its own: with none, PHP writes each `echo` with a system
call of its own, and its time says how often a script prints
([08-benchmarks.md](08-benchmarks.md#phps-output-buffered-dec-29-2026)). It prints every round's
time and memory for PHP and nphp, the averages, and whether each limit is
met. By hand, on any Linux machine with PHP:

```bash
cargo test --release --test php_comparison_test -- --ignored --nocapture
```

On one machine (Dec 19, 2026, after improvement 16.1, averages of 3
rounds, an Intel i5-10400, with other programs running, PHP 8.5.14) it
gave:

| | PHP | Interpreter mode | Compiler mode |
|---|---|---|---|
| `script-epic-12.php`, only numbers and loops | 1,051 ms, 16,743 KiB | 336 ms, 2,873 KiB (31.9% and 17.2% of PHP's) | 101 ms, 212 KiB (9.6% and 1.3%) |
| the whole script | 2,433 ms, 16,696 KiB | 436 ms, 2,933 KiB (17.9% and 17.6%) | 128 ms, 280 KiB (5.3% and 1.7%) |
| `script-epic-12-include.php` | 11.07 ms, 16,939 KiB | 3.72 ms, 3,619 KiB (33.6% and 21.4%) | 1.86 ms, 2,187 KiB (16.8% and 12.9%) |
| `script-epic-13.php` | 5,818 ms, 16,843 KiB | 1,575 ms, 3,005 KiB (27.1% and 17.8%) | 1,017 ms, 328 KiB (17.5% and 1.9%) |
| `script-epic-14.php` | 3,361 ms, 16,879 KiB | 1,694 ms, 2,983 KiB (50.4% and 17.7%) | 440 ms, 315 KiB (13.1% and 1.9%) |
| `script-epic-15.php` | 7,147 ms, 16,899 KiB | 3,130 ms, 3,683 KiB (43.8% and 21.8%) | 1,717 ms, 2,921 KiB (24.0% and 17.3%) |
| `script-epic-16.php` | 9,746 ms, 16,884 KiB | 3,464 ms, 2,967 KiB (35.5% and 17.6%) | 1,556 ms, 491 KiB (16.0% and 2.9%) |
| `script-overall.php` | 4,207 ms, 16,895 KiB | 1,820 ms, 3,001 KiB (43.3% and 17.8%) | 715 ms, 485 KiB (17.0% and 2.9%) |

Each part of the scripts of epics 12 to 17 alone, with the time and
memory of PHP and of both modes, against the goals of each part, and
what to look at next, is in [08-benchmarks.md](08-benchmarks.md).

Most of interpreter mode's memory is its own program's code, which Linux
counts once its pages are read. How Linux keeps a program's file in
memory changes that count: on this machine, after many runs, the same
program counts about 1 MiB more than a fresh copy of it (2,650 KiB for
`script-overall.php` over 40 runs of a fresh copy, as before improvement
13.1). The interpreter mode memory in the table above is about 130 KiB
more than a day before, with the same scripts; fresh copies of the two
programs, run one after the other, hold 2,604 and 2,768 KiB for
`script-epic-12.php`, against 2,704 and 2,804 KiB for the older one.

Most of PHP's time for `script-epic-12-include.php` is PHP starting. Less
the time of a script that only prints 1, its 100 includes take about
2.0 ms in PHP, 1.4 ms in interpreter mode and 0.8 ms in compiler mode
(averages of 300 runs, by hand).

The scripts' compiled programs are 188,864, 1,465,136 (it carries nphp's
interpreter, for the worked-out paths), 230,600 and 165,184 bytes.

What makes compiled loops fast (improvement 12.1):

- a loop that works with whole numbers is written twice. The second copy
  (`whole_loops.rs`) has no type checks: its values are in the same
  places, so it can be entered and left at any instruction. Each turn
  looks once at the types of the loop's variables; a sum that doesn't fit
  64 bits, `%` by 0 and the like go on at the same instruction of the
  ordinary copy, before anything changed. What an instruction can write
  is known for each of them, also inside an included file; `eval` and a
  variable found by its name may write any, so nothing is known after
  them. The ordinary code (`slot_types.rs`) forgets less: in a function
  or file with such a variable (`$$name`), temporary values keep their
  types, and a variable's type is known from each write of it to the
  next instruction that may write any or run a function of the script,
  an error handler's included. A loop gets a copy when at least a quarter of its instructions
  gain from it, and the copy is at most 2,048 instructions long;
- a whole number is printed straight into the output buffer, two digits at
  a time, with multiplications in place of a division for each digit; a
  short text is copied with a few moves in place of `rep movsb`, which
  takes about 30 cycles to start (two numbers and a text, 3 million
  times: 485 ms to 57 ms);
- `rand()` with two written numbers is made in place: its range is known,
  so only the generator's two multiplications are left.

What makes interpreter mode's sums fast (improvement 12.1): three to seven
variables added in a row are one step (`AddChain`), and a written number
on the left of `+`, `<` and the other comparisons takes the same step as
one on the right. The steps of loops of whole numbers also run in a loop of
their own (`number_steps.rs`): it knows so few kinds of steps that all it
needs stays in the processor's registers. It leaves a step it doesn't know,
or whose values are not numbers, to the interpreter's loop, with nothing of
it done. Getting there takes a few nanoseconds, so only a loop whose turn
starts with 8 such steps, or is made of nothing else, goes there
(`mark_number_loops`).

Since improvement 14.4 that loop has steps of its own (`NumberStep`):
half the size of the interpreter's (24 bytes against 48), made from them
when a loop of numbers first turns, with every choice known by then made
already (which operator, which way a comparison jumps, which side is the
written number). It also knows floats, comparisons used as numbers, and
two pairs as one step (`$n % 2 == 0` then the jump; a copy then `==`), so
a `return` from inside an `if` put in its caller stays in it. The state of
`rand()` is in registers while it runs. A step it has no code for, but
which needs nothing but the variables and the script's constants (a string
joined with a number, strings compared, two comparisons in one `if`,
`null`), is run by one function outside it (`run_aside_step`), and the
loop goes on: before, it left for the rest of the turn. Such steps don't
count among the 8 a turn has to start with, so a loop of strings stays in
the interpreter's own.

The end of epic 17 (#127) gives that loop the rest of what the epic built:
`**`, `~`, `<=>`, casts, `unset`, `isset`, `??`, `?:`, a string of up to
four parts put together or compared, one character of a string, and
eleven pairs of steps as one (a sum added to a total, two comparisons of
one variable in a `switch`). Each kind of step makes the loop a little
slower for those that have none of it, by 7 to 18%, so the loop is
compiled twice (`turn_number_steps`): a plain one, with the steps it had
before, and a wide one with all of them. Which one runs a script's steps
is chosen once, when they are made (`choose_loop`); a compiled program's
`eval` has the wide one alone. Since epic 19, story 5
there is a third, the wide one with the steps on closures: with those in
the wide loop itself, scripts without a closure took up to a tenth longer.
It runs the loops where one step in 64 or more is on a closure; in a
longer loop with few of them the wide one runs, and they are done outside
it (`run_closure_aside`).

Improvement 17.1 (#127) makes the steps of that loop cheaper. Each step
ends by reading the step after it and going there, where all of them went
back to one place before: the processor then learns, for each kind of
step, which kind comes after it. In the wide loop more steps are one: a
counter's step with the comparison after it (`$i++` then `< $limit`,
`AddTwiceThenJumpBelow` for two counters), `+=` of a variable, and a
string written in the script with the parts added to it (`$text = 'a';
$text .= $b;`); the three casts to a number and to `true` or `false` are
steps of the loop, where one function outside it ran them.

`(int)` of a string made just before from a whole number, which nothing
else reads (`(int) (string) $n`, `(int) ($n . ' pieces')`,
`(int) "$n pieces"`), gives the number with no string made
(`find_whole_cast`): in a compiled program everywhere
(`emit_whole_cast`), in interpreter mode in the loop of numbers
(`WholeCastPlace`, `CopyWholePast`). It is taken only when the part
written after the number can't change it: one that starts with a digit,
`.`, `e` or `E` (`$n . '5'`, `$n . 'e2'`) is joined and read as before,
and so is any value that is no whole number. A compiled loop of whole
numbers keeps `**` and `~` in its copy with no type checks
(`gives_whole_number`): a power that doesn't fit 64 bits, or below 0,
goes on in the ordinary copy.

What was tried there and left:

- that cast as a step of the interpreter's own loop too: a new kind of
  step there lays the loop's code out anew, and the `echo-values` parts
  of epics 15 and 16, which have no cast, took 4 to 6% longer (with the
  step sharing another's code, `script-overall.php` took 4% longer). The
  interpreter's loop is as it was, and the places of such casts are kept
  beside the steps, for the loop of numbers only;
- a string compared with a join that nothing else reads
  (`$a === 'n' . $b`), part by part with no string made, in interpreter
  mode: 11% fewer instructions in `string-forms`, yet 7 to 14% more time
  (150 against 160 to 172 ms on an Intel Xeon); why was not found;
- going back into the loop of numbers in the middle of a turn after every
  step it leaves for: each entry costs about what three steps do, and
  the interpreter's own loop runs a simple step as fast. Since story 6 of
  epic 20 (#130) it goes back only where that pays: at a text or a random
  number with 24 number steps or more after it (`LEAST_STEPS_TO_LEAVE`,
  `mark_number_loops`).

What makes the first `include` of a file fast (improvement 12.1):

- the real path of a folder is looked for once, and a file is opened by it,
  refusing a link (`O_NOFOLLOW`): its name then needs no other look, and
  opening, measuring, reading and closing it are 4 calls to Linux. A link
  takes the longer way. PHP keeps the folders' paths too, so a folder whose
  link changes is followed again after the same two minutes;
- a file with text outside the tags is read straight into instructions too;
- a file included by a written name is turned into instructions one at a
  time, and its tree is freed right after.

What makes floats, strings and values of several types fast
(improvement 13.1):

- a float's 14 digits are worked out with whole numbers of 128 bits
  (`find_float_digits` in `value_rules.rs`), exactly and with a half
  rounded to the even digit, as PHP's `zend_dtoa` does, in place of
  Rust's formatting; floats under 10^-9 or from 2^128 on take the long
  way. The text is written byte by byte, with no formatting machinery.
  Both modes share it. A test compares the two ways on 200,000 random
  floats;
- a chain of `.` with three parts or more is one instruction that joins
  up to 8 parts at once, with each written part already joined to the
  next; it keeps PHP's order: a part that runs code, or a variable that
  may be unset, still comes at its turn (`compile_join_chain` in
  `script_bytecode.rs`). In interpreter mode, `$a = $b . $c` is one step
  of its own (`JoinTwoParts`), and floats, `true`, `false` and `null` are
  turned into text on the stack;
- `+`, `-`, `*` and `/` on values that PHP takes as numbers with no
  message (`true`, `false`, `null`, a string that is a number) take one
  short way in both modes (`compute_plain_numbers`) before the general
  one. A written constant of that kind is a number from the start: in
  interpreter mode a step holds it (`ArithmeticKnown`), and in compiler
  mode it is written into the machine code like a written float, so the
  code of whole numbers and floats does the work;
- in compiler mode, `++` and `--` on a float, and `/` of a negative
  whole number by a power of two, are done in the machine code.
- in interpreter mode, a comparison of a whole number with a float, or of
  two floats, is worked out in the step (as floats, as PHP does), and any
  other pair of values goes straight to the rules of comparing
  (`compare_present_cells`), without the general way's setup. Copying a
  written string, float, `true`, `false` or `null` (`CopyConstant`), `!`
  on a variable (`NotSlot`) and `+` with `true`, `false`, `null` or a
  string that is a number are steps of their own too.

What makes calls to functions written in PHP fast in interpreter mode
(improvement 14.1):

- a call whose values are worked out between its start and its end
  (`sum_down($depth - 1)`, `add_two($left, rand(0, 9))`) is made in one
  step too (`CallDirect`), at its `FinishCall`, once the values are
  there; its `StartCall` and `PassArgument`s do nothing
  (`find_direct_call`). A variable passed before other values are worked
  out is read when the call is made only when what follows writes
  temporary values alone: no call, `include` or `eval` that could change
  it (`$k` in `f($k, $k = 7)` takes the long way). Up to 4 parameters;
  numbers and other values written in the script are passed as they are;
- values past the parameters are worked out and dropped; a variable among
  them is only looked at, for PHP's warning when it has no value
  (`CheckArgument`);
- a call enters the function, and a `return` goes back to the caller,
  without leaving the loop of steps; `return` of a value written in the
  script, and `return;`, are a step of their own (`ReturnConstant`).

What makes calls cheaper since improvement 14.2:

- in both modes, the body of a short function (up to 16 instructions)
  is copied where it is called also when it has an `if`, a `?:`, `&&`,
  a loop or a `return` before its end (`copy_body_paths`): each jump
  goes to its copy, each `return` writes the call's value and jumps past
  the copy, and the body's end gives `null`. A body is copied only when
  every variable it reads surely has a value whichever way it went
  there (`find_set_variables`): a copy in a loop would find a variable
  of an earlier turn set where PHP warns. `isset` and `??` in a body
  keep it a call, but for those of a `static` variable;
- since epic 19, story 4, a function that is a call only for its own
  calls of such short functions is copied too, with theirs in it
  (`create_inline_body`, once all others are known). A stack trace still
  names each call: an `InlineSite` names the one it is in
  (`outer_site`), and a compiled program's record of a copied call the
  record of that one (`write_inline_frame`);
- a function whose `static` variable starts with a value that is worked
  out is copied for every call after the first: the copy starts with a
  look at whether that value is there, and calls the function when it
  isn't (`compile_later_call`);
- since story 3 of epic 18, a body that writes an element of a
  variable (`$given_list[$place] = $value; return $given_list;`) is
  copied too, when it has no `if` or loop and the variable surely has a
  value. The array it gives back is then moved to the caller's variable,
  not copied and let go of. Where the three steps left are a copy of an
  array, one element written and the move, and the variable that takes
  the result holds an array nothing else uses, with the keys of the
  array copied at the same places (the changed copy an earlier turn
  made), the values are written over that array's and no array is made
  or freed (`CopyChanged` in interpreter mode's loop of numbers,
  `emit_changed_copy` and `nphp_write_changed_copy` in compiled
  programs). Anything else (a key the array has not, a variable with no
  value, a shared array) runs the three steps as written;
- two lists of as many elements, none taken out, are compared place by
  place with no key looked for, and their whole numbers eight places at
  a time with no jump on what they hold (`compare_whole_lists`): where
  two lists first differ is for the data to say, and a wrong guess of it
  costs more than the few places read for nothing;
- a call with more values than its function has parameters is copied
  too: the extra values are worked out in order and dropped, and a
  variable among them is copied into a slot of its own, for PHP's
  warning and for a stack trace, which shows every value passed;
- `call_user_func('name', size: 1)`, whose function the script names, is
  copied too (since epic 19) when the body changes none of the values it
  gets, and they surely are of the types it takes
  (`are_surely_fitting`): its `InlineSite` keeps what a stack trace
  shows of the call of `call_user_func` (`UserCall`);
- since story 5 of epic 18, the instructions both modes share know what
  an array holds right after the script writes it (`KnownArray`). After
  `$pair = [$left, 2];`, a statement of its own whose elements are
  values written in the script, variables that surely have a value, or
  such arrays again (up to 16 elements, with no keys or with keys that
  stay strings), `$pair[0]` is read from `$left`, `count($pair)` is 2,
  `[...$pair, 3]` is `[$left, 2, 3]` (a later key takes the place of the
  same one before it, as PHP's `...` does), `add_pair(...$pair)` is
  `add_pair($left, 2)`, whose body can then be copied, and
  `[$first, $second] = $pair` gives each variable its value with no
  array read. `$pair` itself is made as written: the script may read it
  later. This holds only from one statement to the next ones that work
  a value out, echo it or give it to a variable, for at most 96
  instructions, and only while none of them changes `$pair`, changes a
  variable an element came from, jumps, is jumped to, calls a function
  that is not copied, or runs an `include`, an `eval` or a write by a
  name: the first of these, and every `if`, loop, `switch` and label,
  forgets every such array (`find_known_array`). An element read this
  way is copied where the script reads it when the same statement
  changes a variable after it. Nothing is kept while the program runs:
  this is known when its code is compiled;
- a body that makes an array and gives it back
  (`return [$left - 1, $left + 1];`) is copied too, and the array it
  made is moved to where the call's value goes. Where the call is the
  value of a list (`[$tens, $ones] = split_number($number)`,
  `['low' => $low] = find_range($number)`), the body has one way
  through, each target is a variable the body's copy doesn't touch and
  each key is written in the script, no array is made at all: each
  value is written into its variable as it is worked out
  (`pass_built_elements`). A list inside a list, written with an array
  in its place (`[$a, [$b, $c]] = [1, [2, 3]]`), is taken apart the
  same way, as the swap `[$a, $b] = [$b, $a]` was;
- a body with `...$rest` or `func_get_args()` is copied when it only
  reads the list's elements by numbers written in the script and counts
  them, has one way through and leaves the parameters as the call gave
  them, for a call that gives at least the values the body reads
  (`ListedArguments`): each read takes the value from where the call
  has it, `count` is a number, and no list is made. A body that does
  more with the list (a loop over it, a key worked out, a write,
  `isset`, giving it back) stays a call;
- what an operation of a copied body gives is put at once where its type
  is checked and it is kept (`retarget_checked_value`, since epic 19,
  story 2), unless a stack trace could show the place's old value; in
  interpreter mode, an operation with a number, that check and an
  addition are one step of the loop of numbers (`CheckedThenAdd`);
- in compiled programs, a list of up to 4 plain values written in the
  script goes into the room of the list a slot holds, and a copied body's
  list is emptied at its end, with no call of the runtime
  (`emit_list_refill`, since epic 19);
- in interpreter mode, the loop of steps takes a kept default value
  itself (`TakeDefault`), fills a list and adds to it in one step
  (`RefillAppend`), and adds what `count` gives in one (`CountThenAdd`;
  since epic 19);
- in interpreter mode, two elements that are only joined or added
  (`$first[$a] . $second[$b]`, `$first[$a] + $second[$b]`) are read where
  they are, in one step with the join, the addition, or the addition and
  its comparison with a whole number in an `if` (`JoinTwoItems`,
  `AddTwoItems`, `JumpTwoItems`): neither element is written to a
  temporary value first. It is for lists and keys that are whole numbers;
  for others the two reads and the step after them run one by one;
- `foreach` and an array's own pointer have short ways of their own
  (since epic 18, story 4), each for the usual case, with the long way
  beside it for any other:
  - a loop that only adds its values or its keys to a total, with or
    without a count and a `break` on a limit, over a list of whole
    numbers, runs all its turns in one step (`WalkTurns` and
    `run_walk_turns` in interpreter mode, `emit_walk_turns` and
    `nphp_walk_turns` in compiled programs), and stops before the first
    element of another kind or a total too large for a whole number,
    where the loop's own steps go on;
  - in interpreter mode, the step to the next element is a step of the
    loop of numbers (`WalkNext`, `StartWalk`), joined with the `+=`
    before it (`AddThenWalk`) and with the key compared after it
    (`WalkThenJumpEqual`, `AddWalkJumpEqual`: `if ($key === 7)` or
    `=== 'name'`, by `walk_to_compared` and `walk_added_run`, which
    read the element first and then write the variables). A loop whose
    turns only add but for one key (`if ($key === 7) { ... } $total +=
    $value;`) runs from its start up to that key in one call
    (`find_whole_walk`, `walk_whole_run`), and from there on in another
    (`find_added_total`, `walk_added_run`). No array is held for the
    walk when what it does for the key is a `break`;
  - in interpreter mode, `$list[] = rand(...)` is one step, which runs
    the turns of a counting loop that is nothing else for as long as
    the list has room (`RandomThenAppend`, `append_random_turns`);
  - in compiled programs, a table's key is read in the program's own
    code (`emit_table_key`), and `=== 'name'` and `=== 7` answer there
    for a value of another type or a string of another length
    (`emit_text_test`);
  - `current`, `key`, `next`, `prev`, `reset` and `end` of an array with
    an element in each place, whose pointer stays on one, read and move
    with no call (`find_moved_place`; the `UsePointer` step in
    interpreter mode, `emit_quick_pointer` in compiled programs), and an
    array written again in each turn keeps its block whatever its
    pointer was (`find_refilled_items`).
  None of them keeps anything: no cache, no memory that was not held;
- in interpreter mode, the usual call that is not copied (a function
  that calls itself) takes a frame kept from an earlier call and enters
  it in a few steps (`start_slot_call`), with values from slots or
  written in the script; anything else takes the long way
  (`start_direct_call`). The call is made at the first step of its
  values, which do nothing;
- a loop whose start is known to be below its limit goes straight into
  its first turn, and a loop of at most 4 turns is not handed to the
  loop of turns, whose setup costs more than it saves there.

What makes calls, and the values they move, cheaper since improvement
14.3:

- a compiled program writes a value's type as the whole 8-byte word that
  holds it (`emit_store_tag`), its other bytes 0, where it wrote one
  byte. A copy of the value reads the word whole, and the processor
  gives a read the value of a write still on its way to memory only when
  the write covers the read: after a 1-byte write the copy waited about
  15 cycles. A step that writes a value and a step that copies it come
  one after the other all the time (a value worked out and then passed
  to a call, a sum and then its `return`). The types of a new frame's
  slots, which are read only as a byte until a value is written whole,
  stay 1-byte writes, which are shorter;
- in a compiled program, `+`, `-` and `*` with `true` or `false` on one
  side or both and a whole number or a boolean on the other are worked
  out where the step runs, as whole numbers (`emit_boolean_arithmetic`);
  past the whole numbers they take the general way, which gives a float.
  Interpreter mode does the same (`read_whole_value`);
- a compiled program copies `true`, `false`, `null`, a whole number or
  a float written in the script with two writes where it called the
  runtime: when it is assigned, passed to a function or returned
  (`find_plain_constant`);
- in interpreter mode, each value a call is given is written where it is
  made, and a call's record (where the caller goes on) is made of whole
  words (`CallRecord`): a value made the same way for every kind of
  value, or a record of 4-byte parts, is built on the stack in parts and
  then copied whole, and the copy waited for the parts in the same way.
  A value of interpreter mode is still a block of 16 bytes, which Rust
  builds on the stack: with a float kept as its bits and `true` and
  `false` as kinds of their own, Rust keeps a value in two registers,
  which made `recursive-calls` 10% faster but other parts 4 to 7%
  slower (`while-loops`, `typed-returns`, `value-comparisons`), so it
  was left for epic 33.
- in interpreter mode, a function of at most 4 slots whose every step is
  a comparison of a variable with a whole number that jumps forward,
  `+` or `-` of whole numbers, a call of another such function with
  values from slots or written as numbers, or a `return` of a slot or of
  a plain constant, is a light function (`find_light_program`). Its
  call (`CallLight`) runs in `run_light_frame`: each call is a call of
  Rust on the thread's stack, with its 4 cells of 16 bytes, and joined
  steps (a sum then the call it is passed to, a call then the `return`
  of its value or of a sum with it, a comparison then the `return` of a
  constant) take one step each. The first value that is not a whole
  number (a float, a string, `true`, a variable with no value, a sum
  past the largest whole number), a call deeper than 500 light calls,
  less room than a frame for the memory limit or the count of calls, or
  a time limit that has passed hands every light frame back to the
  usual loop as the frames and records it makes itself, at the step
  that needs it, which then runs it with PHP's messages. Nothing is
  kept from one call to the next: the light steps are made once, when
  the program is prepared, and take a few hundred bytes. 500 calls take
  about 128 KiB of stack, inside the 1 MiB a compiled program keeps for
  its runtime, where code from `eval` runs;
- a compiled program keeps a value it has just worked out, or a call's
  value, in a register for the next step when that step is a `+` or `-`
  with it, the value passed to a call, or a `return` (`HeldValue`); the
  ordinary form of that step stays, out of the way, for the other
  cases. The float half of `+` and `-` and a function's closing
  `return null` are put out of the way too, and a jump to the next
  instruction is dropped (`place_label`).

What makes error handlers cheaper since improvement 16.2:

- in interpreter mode, a call of one of nphp's own functions named in
  the script is a step of its own (`CallOwnSlots`), and
  `get_error_handler()` and `restore_error_handler()` are steps that do
  their work at once (`ReadHandlerInto`, `RestoreHandlerInto`);
  `set_error_handler` with a name found before and its levels a whole
  number, and `trigger_error` with a string and a level written as a
  number, take a few steps (`run_handler_call`); anything else takes the
  long way, which gives PHP's warnings and errors;
- a message of `trigger_error` whose level no handler takes and
  `error_reporting` leaves out is not made at all, in both modes: it
  would show nothing;
- the message of `trigger_error` goes to the handler as the script's own
  string, with no copy (`user_message_text`), and is printed from it
  when no handler takes it; it is printed, or goes to the handler, as
  soon as the step ends;
- the handler is called the way of a direct call, with a frame kept from
  an earlier call (`start_handler_call`), when its function doesn't keep
  its call's values: its parameters take the first of the four values,
  and the others are dropped;
- in compiled programs, a handler keeps the script's string of its name,
  shared, and `get_error_handler` and `set_error_handler` give it with
  no copy;
- in compiled programs, `get_error_handler()`,
  `restore_error_handler()`, `set_error_handler` of a string (and a
  whole number), `trigger_error` of a string and a level that doesn't
  end the script, `set_time_limit` of a whole number, `ini_restore` of
  a string and `ini_parse_quantity` of a quantity with no warning take
  a short way before the routine for calls by number sets anything up
  (`resolve_quick_call`); anything else takes the long way;
- in compiled programs, the block for the messages that wait and the
  string of the last message a handler took are kept in the handler's
  state for the next message (`spare_pending`, `spare_message`), the
  message of `trigger_error` is copied once (`keep_message_bytes`), and
  the buffers a message is written in are not cleared first;
- in interpreter mode, a message of PHP's own that a handler takes is
  the string of the last one when it is the same message
  (`handler_message_text`), and the notices of a step are copied out
  only when there are some.

What makes the functions for settings cheaper since improvement 16.2:

- in interpreter mode, `ini_get`, `ini_set`, `ini_alter` and
  `ini_restore` of a string (but `ini_set` of `memory_limit` and of
  PHP's settings, which take the long way), `set_time_limit` and
  `error_reporting` of a whole number, `ini_parse_quantity` of a string
  with no warning, and `memory_get_usage()` and
  `memory_get_peak_usage()` take a few steps (`run_setting_call`); a
  setting's name is looked up in the names kept, and its value given as
  a string kept for it, shared;
- in both modes, a setting's new value goes in the memory of the one
  before when it fits, and a quantity of the usual shape (digits, then
  at most one of `k`, `m` and `g`) is read at once
  (`read_plain_quantity`), anything else byte by byte as PHP does;
- in compiled programs, a setting's value is a string of the heap that
  `ini_get` gives as it is, one use more; `ini_set` keeps the script's
  string, with no copy; the value a change replaced, and the start value
  once read, are kept to be given again; so are the values of PHP's
  settings nphp doesn't have, by name, and the strings of the last two
  levels `error_reporting` set, which it takes with no number written or
  read.

What makes finding by name fast (improvement 15.1):

- `$$name` read and written, `function_exists` and `is_callable` are
  steps of their own in interpreter mode (`ReadByName`, `WriteByName`,
  `CheckFunctionNamed`); a name's key is worked out once, its bytes are
  never copied, and a scope's names have a filter of 256 bits, so most
  names it doesn't have are refused at once; the variables a scope made
  by name, and the functions by name, are a short list until there are
  128 (`NamedItems` in `scope_names.rs`);
- names are put in lower case on the stack, and capitals and `::` are
  looked for eight bytes at a time (`has_matching_byte`); the functions
  the last 8 calls by name found are kept with their names' values, not
  copies, and a name is compared by its last 8 bytes and length first;
- a function that reads its call's values (`func_get_arg`) is called in
  one step too, directly and by name, the values past its parameters at
  its frame's end; a call by name moves its values into the new frame;
  `func_num_args()` and `func_get_arg()` of a number written in the code
  are steps of their own (`CountArgumentsIn`, `ReadArgumentAt`); a frame
  given back keeps its length, so the next call of the same function
  only clears it;
- two sums or products in a row, of a number written in the code, are
  one step (`ArithmeticTwice`), and a string written in the code that is
  compared with `===` or `!==` to another right after goes straight to
  where the answer leads (`CopyConstantTo`);
- a failure's message is made only when there is one: a step that reads
  a value no longer builds what describes the failure first;
- `${'<text>' . $value}` read, whose joined name nothing else reads,
  puts the name together on the stack, with no string made, in both
  modes (`ReadByJoinedName`, `nphp_read_by_joined_name`); when the
  variable has no value, or the name is longer than 64 bytes, the join
  and the read run as written, with PHP's warnings;
- `'<text>' . $value` is built where its target is, in interpreter
  mode; in a compiled program, a join takes a string's bytes and a
  whole number's digits at once;
- compiled programs keep the functions the last 8 calls by name found
  (see "What nphp keeps");
- `defined()` and `constant()` of a constant the script made, its name
  a text as written, are answered from the constants in a few steps, in
  both modes; any other name goes the long way, with PHP's messages;
- `defined(<name>)` and `constant(<name>)`, where the name is a variable
  or `'<text>' . $value` that only the call reads, take one step with
  no call and no string joined, in both modes (`ReadConstantNamed`,
  `nphp_read_constant_named`); a constant `define` didn't make, a name
  starting with `\` or longer than 64 bytes runs the code as written;
- `function_exists()` and `is_callable()` of a name of up to 40 bytes,
  or of `'<text>' . $value` that only the check reads, take one step in
  both modes (`CheckJoinedName`, `nphp_check_joined_name`): the name is
  put in lower case on the stack and looked for in the script's
  functions, then nphp's, then PHP's with one hash for both filters; a
  name with `\` or `::`, or a script that uses `eval`, goes the long way
  with its messages;
- arithmetic of a whole number written in the code, on the left, and a
  slot on the right is one step (`TurnedArithmetic`) in interpreter
  mode, with no check of the left side's type;
- in interpreter mode (and `eval`, and files included while running),
  `__FILE__` and `__DIR__` are texts written in the code, so
  `__DIR__ . '/a.php' === __FILE__` is worked out when reading, as PHP
  does; a compiled program still makes them where it runs, once, when it
  starts, with what is joined to them in the code (`__DIR__ . '/a.php'`
  is one text made at start, not a join at each turn);
- compiled programs compare names eight bytes at a time, and a name's
  last bytes, fewer than 8, in two reads that may overlap (the runtime
  has no libc: a slice compare is a call that reads a byte at a time); a
  frame's table of names has a filter of 128 bits, so a name the frame
  doesn't have goes to its hash table with one hash, worked out eight
  bytes at a time, its length spread over all its bits; the hash table
  takes a name's place from the hash's highest bits, which every byte of
  the name reaches (in its lowest, `LIMIT_1` and `LIMIT_2` would share
  one); since epic 18, story 6, a frame's table of names has its
  entries in the order of the slots, 16 bytes each (where the name is,
  its length with a mark for a name that is no plain one, its slot and
  half its hash), and after them an index of at least twice as many
  places of 4 bytes, each the number of an entry: a name is found at the
  place its hash gives or one after, with no walk of the names, and the
  variable in a slot is known without a search, which is what `extract`
  tries first (8 bytes more a name than before, and the index, for each
  frame that finds its variables by name);
- a compiled function's frame is cleared before it runs: the type of
  each cell, a byte, is written with one instruction a cell up to 16
  cells, and in a loop of four cells a turn past that (until epic 18,
  story 6, the processor's own repeated store cleared every byte of a
  larger frame, which took it about 50 nanoseconds a call to start);
  the runtime reads a cell as its two words, never as one read of 16
  bytes, which would wait for the two writes that made it;
- since epic 18, story 6, `extract` of an array in a variable, with
  flags and a prefix written in the script, is one step in both modes
  (`ExtractSlot`; `nphp_extract_slot` in a compiled program): all or
  nothing, it writes each element where its variable is, or leaves the
  call to run as written, with PHP's messages (a key that names no
  plain variable of the function's code, `this`, a whole number, the
  array's own variable, a flag that binds or looks at what exists);
  `count(get_defined_vars())` is one step that counts the variables
  with a value (`CountVariables`, `nphp_count_variables`), and
  `$GLOBALS['text' . $number] += ...` one that reads, adds and writes
  (`AddGlobalJoined`, `nphp_add_by_joined_name`); a short function
  whose body reads or writes `$GLOBALS['name']` is copied into its
  calls as other short bodies are, and where the copy runs in the
  script's own scope its steps are the script's own on that variable,
  and so are those on the variables of `global` and `static`
  (`join_global_steps`, `joined_globals.rs`: `$total += $size;` is one
  step, with no value
  read out and written back); a body that changes the script's variables is
  given a copy of each variable passed to it, as a call gives; see
  "What nphp keeps" for what these steps keep;
- where a name worked out may give a variable a reference (`global
  $$name`, `&$$name`), nphp first follows which strings the name can be,
  through variables, lists, `foreach` and the parameters of functions
  (`known_functions.rs`): when all are known, only the variables of those
  names look for a reference. When they aren't, any of the scope may be
  one, and each loop is there twice (`plain_loops.rs`): without those
  looks, and with them. After each statement that may link a variable the
  loop looks once at all of them; a reference that nothing else has any
  more is the variable's plain value again, and only one that is still
  shared makes the loop go on in its second form, at the same place;
- a function whose `$$name` are all the variable of its one `global
  $$name` has them in a hidden variable of its own (`plain_names.rs`),
  with no table of names, and is copied into its calls as others are;
- `$$name += 1` of a name `global` has just linked is one step
  (`ChangeNamed`), and a compiled program changes a number that has a
  reference where it is, with no call;
- `$name = $value ? 'one' : 'other';` picks its string with nothing for
  the processor to guess (`ChooseText`, `emit_constant_choice`);
- `eval`'s interpreter ends where it is, with no copy of it first;
- the code `eval` read is kept by its text, place and scope
  (`eval_code_store.rs`), within a limit of memory, and pieces read at
  one place share what describes the program.
- in interpreter mode, since improvement 15.2, each step that reads or
  writes a variable by a worked-out name keeps where it found its last 4
  names (`NamedPlaceList`), each `$name()` and `call_user_func` keeps
  the functions its last 4 names found (`FoundPlaceList`), and each
  `defined()` or `constant()` of a worked-out name keeps what it found,
  in 16 places by the name's hash (`ConstantPlaceList`); see "What nphp
  keeps";
- a name joined only for a call to find (`call_user_func('add_' .
  $number, ...)`) is one step with the find (`FindFunctionJoined`): the
  whole number on its right is the whole key, so a function found before
  is found again with no name put together;
- a function found by a worked-out name runs in a light frame, with no
  frame of slots and no record, when it is light, takes as many values
  as it has parameters, each a whole number, a float, `true`, `false` or
  `null`, and has at most 4 slots (`run_light_found_call`); the copy of
  its one value is the same step (`CopyThenCallFound`), and an unset
  variable warns as the copy does;
- a function that reads its own values with `func_num_args()` or
  `func_get_arg()` of a parameter can be light too: its count of values
  is a slot of the light frame, and the values past its parameters are
  worked out and dropped, as nothing in it reads them; such a frame has
  up to 8 slots when the loop calls it, the frames light functions call
  keep 4 (clearing 8 at each call made `recursive-calls` slower);
- `'<text>' . $number` written over a string only that variable holds,
  in place, with one digit and no formatting (`join_number_quickly`);
  a string written in the code copied into a variable that holds that
  same string is not copied again (`copy_constant`); `$a = $b + 1 - 2`
  is one step (`AddTwiceTo`);
- a string made for an element changes places with the short string
  the element held (`swap_moved_text`; `emit_item_store` in compiled
  programs): the old one waits where the new one was made and is
  written over by the next string made there, so a loop that names an
  element again on each turn asks for no memory for it. The old
  string, 22 bytes at most in interpreter mode and in a block of 64
  bytes at most in a compiled program, is held until then, where it
  was freed at once; a longer one is freed at once as before. The
  same happens in an array that is written again (`$form = ['name' =>
  'n' . $number]`; `refill_slot_array`, and `emit_place_store` in
  compiled programs; since improvement 18.2's eleventh round);
- in compiled programs, a short string that a variable alone holds,
  stored in an element whose own string is in a block of 64 bytes at
  most with room for it, which nothing else uses, is written into that
  block and not shared (`nphp_replace_text`; since improvement 18.2's
  eleventh round): the variable's string stays its own, so the next
  one made for it is written where it is, and a loop that keeps what
  it makes in a variable and in an element asks for no memory. The
  element's block is not given back, as it is when the string is
  shared: the program holds what it held before the statement, never
  more, where PHP holds one block less;
- in compiled programs, a block of 64 bytes is used again for a string
  that the smallest block (32 bytes) would hold, where it was given
  back for the smaller one (`LARGEST_KEPT_SIZE`, `reuse_text`; since
  improvement 18.2's twelfth round): a string of 8 bytes and one of 9
  are blocks of two sizes, and a name made from a number (`'label ' .
  $number`) is now one, now the other. **It costs 32 bytes for each
  string that was made again shorter where it was**, until the string
  is let go of;
- a short string made again where it is counts its bytes in one step
  whether it is as long as the one before, longer or shorter
  (`change_short_bytes`; `resize_kept_text` in compiled programs), and
  `if ($list) { $count++; }` in a loop of interpreter mode is one step
  that adds 1 or 0 (`StepIfTrue`), and the count of an array's uses is
  written with no jump on whether the array is one that is counted
  (`find_count_place`): a processor can't guess what follows a random
  number, and a wrong guess costs more than these steps;
- in compiled programs, `__FILE__` and `__DIR__` are not copied into a
  variable that holds them already, and `===` or `!==` of one with a
  variable is one call (`emit_place_compare`);
- in compiled programs, each place that reads or writes a variable by a
  worked-out name keeps the cells its last 4 names found
  (`NameSiteCache`), and each place that finds a function by
  `'<text>' . $number` keeps the functions its last 4 numbers found, with
  no string joined (`FunctionSiteCache`, `nphp_find_joined_function`);
  see "What nphp keeps";
- in compiled programs, a function that reads its own values has room in
  its frame for as many values past its parameters as the calls written
  in the code give it (at least 2, at most 64): they are copied there as
  parameters are, with no list made and none let go of; a call by name
  with more keeps them all in the list, as before. `func_get_arg()` of a
  parameter that holds no string is read with no call;
- in compiled programs, `'<text>' . $number`, written over a string only
  the target holds, writes its bytes there when the string's block is of
  the size the new one takes (`nphp_join_number`; one digit alone until
  improvement 14.4, so any other number paid for the try and then for the
  whole join).

What improvement 14.4 made cheaper in both modes: a variable passed past a
function's parameters is no longer copied when the call's function is put
in its caller, the variable surely has a value, and nothing worked out
after it can change it: a stack trace reads it where it is, as it did a
parameter. A whole number is written four digits for each division, and
where its first digit is comes from comparisons, not branches: how many
digits a number has is hard for the processor to guess.

What improvement 16.3 made cheaper in compiler mode: a call of one of
nphp's own functions the script names. The function's number is known when
compiling, so the program calls its entry in the runtime directly
(`nphp_call_get_handler`, `nphp_call_set_handler`, `nphp_call_get_setting`
and the others in `runtime/function_names.rs`; `nphp_call_known`, with the
number, for those with no entry of their own) and finds the value and its
type in two registers. A new function only needs its case in
`resolve_own_call`; an entry of its own is for one that scripts call often.
A name worked out while running goes through `nphp_resolve_call`, as
before. `trigger_error` and `user_error` call the handler themselves, with
the script's own string; a message the handler declined waits with a mark
(`DECLINED_LEVEL_FLAG`), so that it is printed and not given to the handler
again.

What improvement 15.3 made cheaper: in compiler mode a join of three to
eight parts of up to 256 bytes together (`gather_parts` in
`runtime/native_runtime.rs`) is made in one pass on the stack, then copied
into its string, or compared; one with a part PHP says something about, or
a longer one, goes the way it did (`join_long_parts`,
`compare_long_parts`). A condition tests `true`, `false` and whole numbers
where it is, and calls `nphp_test_value` for the rest. In both modes a
number is written with no jump on how many digits it has or on its sign
(`format_integer`, `write_scaled_float`). In interpreter mode a string
written in the script and copied into a variable, whose comparison after
it is known, is a step of the loop of numbers (`KeepConstant`).

Three caches before improvement 15.2: the functions the last 8 calls by
name found, in interpreter mode with their names' values and in compiled
programs with their names' bytes (at most 32); a call compares its name
with all its bytes, and a name not kept is looked up again. And in both
modes, the code `eval` read (see "What nphp keeps"). Improvement 15.2
adds what each place that works out a name keeps: three lists in
interpreter mode and two in compiled programs, listed above and in
"What nphp keeps". Each turn of
`script-epic-15.php` builds its names and code with `rand()`, so most
turns look names up again; its `eval` texts repeat (2,002 in all), and
their code is mostly found kept: within the 512 KiB of interpreter mode
some of it, and all of it within the 1.5 MiB of a compiled program.

What makes messages, handlers and settings fast (improvement 16.1):

- `ini_get` of one of PHP's settings that nphp keeps at PHP's value
  finds it in PHP's sorted list by halves, with two tables made when
  nphp is built (`const fn` in `php_settings.rs`): where each line
  starts, and the lines of each first byte; the name is compared in one
  pass (1 µs before, 43 ns now);
- the time limit: a timer set a moment ago goes on when the limit is
  taken back (`ini_restore`, `set_time_limit(0)`), and its signal then
  counts nothing; a timer that isn't running isn't stopped again; so a
  script that sets and takes back its limit in each turn makes no
  system call; when the script ends, the timer stops;
- `set_error_handler` keeps the script's own string as the handler's
  name (shared, not copied), so `get_error_handler` and the value
  `set_error_handler` gives cost no copy;
- the setting functions read the setting's name where it is, and
  `trigger_error` copies its values only for an error, and its message
  once.

What makes reading new code fast (epic 17, story 7):

- code that arrives while the script runs is read straight into
  instructions, in one pass (`direct_lexer.rs`, `direct_reader.rs`), with
  no tree in between. What that reader doesn't know (a function's
  declaration, a mistake) goes to the other one, from the start. A test
  reads thousands of random programs both ways, and the instructions must
  be the same;
- tokens borrow their text from the source, keywords and operators are
  numbers (`source_words.rs`), and the tokenizer reads names and blanks
  16 bytes at a time;
- the code shares the names of its scope's variables (`scope_names.rs`),
  gets the variables as one block and gives them back when it ends;
- small blocks of memory come from lists of freed ones
  (`small_blocks.rs`, `script_allocator.rs`);
- instructions are joined into faster steps only where they run again:
  in loops and functions;
- a new time limit takes no system call when the last one is a few
  milliseconds old: the timer's signal counts seconds;
- nphp reads files with the few system calls a compiled program uses
  (`runtime/source_files.rs`).

What makes a loop with values of several types fast (epic 13, story 7, and
epic 15, story 8; the times are of epic 13's script, Script 3 then):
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
  (`$a / 8` is `$a * 0.125`, the same bits); compiled code works out both
  quotients of a whole number and picks one with no jump, as nothing tells
  which it will be of a number that isn't known;
- in compiled code, a comparison of two whole numbers in an `if` or a
  `while` jumps at once, with no 1 or 0 in between; a jump to a jump
  goes straight to the last one's target; and what seldom runs (other
  types, letting go of a string) is placed after all the code, so the
  code that runs jumps over nothing;
- in compiled code, a conditional jump never crosses or ends at a line
  of 32 bytes, with the comparison it runs as one with: many of Intel's
  processors decode such a jump again each time it runs. Script 1's loop
  came to lie like that when the runtime before it grew, and took 144 ms
  in place of 124 ms, with the same instructions (epic 17, story 7). Not
  in a loop of more than 4 KiB: the instructions that move the jumps cost
  more there than they save;
- the runtime of compiled programs is built with a profile of itself
  (`crates/nphp/runtime_profile.profdata`, all pieces but `eval`'s), as
  nphp is, and the parts of a function no measured run took stand apart
  from it. The functions that one script's loop runs stand side by side
  (`crates/nphp/hot_runtime_functions.txt`), so that they spread evenly
  over the places the processor's caches have for code. That list also
  names what only a part's loop runs of the piece for types: of a listed
  function the compiler shares no instructions with another.
  `crates/nphp/write_runtime_profile.py` writes both files again after a
  change to the runtime a measured loop spends its time in;
- in compiled code, the stack is aligned at the start of each block of
  the script, so a call of the runtime is one instruction, not three; a
  small constant takes one byte; and a value read right after it was
  stored comes from the register it was in.

What makes interpreter mode fast and small:
- nphp is linked statically (`.cargo/config.toml`): no dynamic loader
  and no shared libraries to map at start, which halves its memory; it
  needs glibc's `libc.a` (libc6-dev, part of build-essential);
- nphp is built with a profile of itself
  (`crates/nphp/build_profile.profdata`, which `.cargo/config.toml`
  gives every build): how often each branch was taken while interpreter
  mode ran every script of `comparison/`. The compiler puts the paths
  taken most together and keeps their values in the processor's
  registers; the code and what it does are the same, and the program's
  file is no longer. `crates/nphp/write_build_profile.sh` writes the
  profile again after a change to the code interpreter mode spends its
  time in; a function changed since is built as it was before there was
  a profile, until then (improvement 18.2, sixth round); the loop of
  steps itself was left out of it by epic 18, story 6, and is in it
  again since improvement 18.3, whose settings below turned round which
  of the two is faster;
- the compiler of nphp copies a short end of code (up to 8 instructions)
  into each place that jumps to it, and orders the blocks of a function
  by the jumps that saves (`llvm-args` in `.cargo/config.toml`; the
  runtime of compiled programs has the second only, in `build.rs`):
  interpreter mode takes about 5% less time for it (improvement 18.3);
- a step of the loop of numbers holds its slots as the processor
  addresses them (`StepSlot`, in `step_slots.rs`) and its jumps as the
  bytes from itself, and the list of steps ends with one that leaves the
  loop: so nothing is multiplied, added or checked between two steps. A
  function with more than 32,766 variables runs in the interpreter's own
  loop;
- each instruction is made into a form that knows its operands' kinds
  before the script runs (a sum of two variables, `rand()` with
  constant bounds whose range is measured once), and a `for` loop's
  `$i++` and test run as one step. `script-web.php` must give
the right answer behind Apache, behind nginx and on nphp's own web server, in both
modes.

## Roadmap: epic 12's stories

These lists name the comparison scripts of their time, Scripts 1 to 4
([what replaced them](#the-targets)).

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

The epic ends with its own script, `comparison/script-epic-17.php`, and
its parts, and with `same_output/epic_17_everywhere.php`: everything it
built, in one piece of code, run at the top of a file, in a function, in
an included file and in `eval`.

## Roadmap: epic 18's stories

Epic 18 (#128) brings arrays and `foreach`.

1. **One design for the memory of arrays, references, objects and
   closures.** *(done: [the design](06-memory-design.md))*
2. **Making an array and reading it.** *(done: [what nphp
   understands](#what-nphp-understands))*
3. **Arrays are values.** *(done: [what nphp
   understands](#what-nphp-understands))*
4. **`foreach`.** *(done: [what nphp
   understands](#what-nphp-understands); [the differences from PHP that
   are left](06-memory-design.md#an-arrays-own-pointer))*
5. **Taking an array apart, and `...`.** *(done: [what nphp
   understands](#what-nphp-understands))*
6. **Names and arrays.** *(done: [what nphp
   understands](#what-nphp-understands))*

## Roadmap: epic 19's stories

Epic 19 (#129) brings the rest of functions.

1. **Default values, and arguments given by name.** *(done, but for
   `...`, which comes with epic 18, story 5: [functions written in
   PHP](03-functions.md#default-values-and-arguments-given-by-name))*
2. **Types of parameters and of returned values.** *(done, but for
   classes, which come with epic 22: [functions written in
   PHP](03-functions.md#types-of-parameters-and-of-returned-values))*
3. **References.** *(done, but for functions with `&` parameters beside
   `eval` and files whose names are worked out:
   [references](03-functions.md#references))*
4. **`global` and `static` variables.** *(done: [`global` and `static`
   variables](03-functions.md#global-and-static-variables))*
5. **Closures, arrow functions and functions as values.** *(done:
   [closures](03-functions.md#closures-arrow-functions-and-functions-as-values))*
6. **Functions that are declared only in some runs.** *(done:
   [functions declared only in some
   runs](03-functions.md#functions-that-are-declared-only-in-some-runs))*

## Roadmap: epic 20's stories

Epic 20 (#130) brings PHP's built-in functions for strings, numbers and
values. Its story 6 needs no arrays and came first, before epics 18 and
19.

1. **Types of values.** *(done: [types of values](#types-of-values))*
6. **Numbers.** *(partly done: [functions on
   numbers](#functions-on-numbers); 15 functions, the trigonometric ones
   with `expm1` and `log1p`, are left)*

## Roadmap: epic 21's stories

Epic 21 (#131) brings PHP's built-in functions for arrays. Its story 1
needs no reference and no function given as a value, so it came first,
beside epics 19 and 20.

1. **Looking into an array.** *(done, but for `array_column` of objects,
   which waits for epic 22: [functions that look into an
   array](#functions-that-look-into-an-array))*
2. **Building and changing an array.** *(done: [functions that build or
   change an array](#functions-that-build-or-change-an-array))*
3. **Functions that take a function.**
4. **Sorting.**
5. **Comparing arrays with each other.**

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
`statements.php` and `jumps.php`), arrays (epic 18, story 2:
`array_values.php`, `array_loops.php`, `array_missed_keys.php` and
`array_quick_ends.php`;
story 3: `array_compare.php`,
`array_copies.php`, under a memory limit no needless copy fits in,
`changed_copies.php` for the copies written over the array a variable
holds, `nan_arrays.php` for arrays with `NAN` in them,
`named_warnings.php` for a name that warns, once, where it is used, and
`next_keys.php` for the key `$list[] = ...` takes after elements were
taken out and written back, in lists, lists with holes, arrays with
string keys, arrays written with keys, copies, sums, and arrays written
again over a long list in a loop; story 4: `array_walks.php` and
`array_pointer.php`, and `pointer_past_end.php` for elements added while
the pointer is past the end; story 5: `array_taking.php` and
`array_spreading.php`, and, for what nphp knows of an array the script
has just written, `known_arrays.php`, `built_arrays.php` and
`listed_values.php`; story 6: `globals_by_key.php`,
`scope_functions.php`, `listing_functions.php` and
`epic_18_everywhere.php`, and for its quick ways
`listed_run_functions.php`, `named_array_values.php`,
`known_global_arrays.php`, `compact_known_names.php`,
`defined_variable_lists.php`, `counted_variable_lists.php`,
`extract_named_slots.php`, `extract_prefix_lengths.php`,
`kept_file_lists.php`, `global_named_keys.php`, `isset_as_values.php`,
with types `typed_scopes.php`, `strict_extract.php` and
`turned_typed_names.php`, and, for the frames a compiled program clears in a loop,
`large_function_frames.php`), default values
and arguments given by name (epic 19, story 1: `default_values.php`; of
functions declared only in some runs: `conditional_defaults.php` and
`chosen_functions.php`; of calls whose body is copied:
`copied_calls.php`; of functions found by their names: `found_calls.php`
and `named_found_calls.php`; of parameters left out before the last
value: `skipped_defaults.php`), the sides of `*`, `&`, `|` and `^` in
functions (`turned_sides.php`), an error handler that fails inside a
copied body (`stopped_copies.php`), types (epic 19, story 2:
`typed_parameters.php`, `typed_returns.php` and `strict_types.php`; in
loops: `loop_conversions.php`, `typed_loop_values.php` and
`typed_loop_not_a_number.php`; of parameters the body changes, and of
those a stack trace shows: `typed_changed_parameter.php` and
`typed_shown_argument.php`; of calls of `call_user_func`:
`typed_user_calls.php` and `typed_user_calls_refused.php`; of default
values that read a constant: `typed_constant_defaults.php`; arrays written in the script and changed
in loops and in copied bodies: `kept_lists.php`; of any values compared
in loops: `loop_comparisons.php`; of arrays two places hold, given to
all of these: `shared_call_arrays.php`; with `foreach` and the array's
pointer: `typed_walks.php`, `typed_walks_strict.php` and
`typed_walks_refused.php`; in code given to `eval`: `typed_eval.php`), what
a call was given and no longer holds (`call_held_values.php`),
the functions on numbers with values of every type (epic 20, story 6:
`number_functions.php`, `number_calls.php`, `number_call_loops.php`,
`number_call_results.php`, `number_held_floats.php`, `named_numbers.php`
for values given by name, `conditional_numbers.php` for functions
declared only in some runs, `strict_numbers.php` for calls under
`strict_types`, and `number_global_writes.php` for variables that
functions and an error handler write through `$GLOBALS` meanwhile),
types of values (epic 20, story 1: `type_functions.php`,
`changed_types.php` and `type_choices.php`), printed, formatted and read
values (epic 20, story 2: `printed_values.php`, `formatted_texts.php`,
`scanned_texts.php`, `short_texts.php` and `known_types.php`), strings
measured, compared, searched and cut (epic 20, story 3:
`text_searches.php`, `text_tokens.php`, `text_orders.php` and
`used_parts.php`), strings changed (epic 20, story 4: `text_changes.php`,
`text_lists.php`, `text_codes.php`, `used_texts.php`,
`rewritten_texts.php` and `short_pieces.php`),
references of variables found by their names (epic 19, story 4:
`found_references.php`, `found_globals.php`, `found_plain_names.php`,
`found_shared_values.php`, `global_elements.php`, `link_orders.php`; in
loops and copied calls: `links_in_loops.php`, `links_in_copied_calls.php`,
`linking_handlers.php`, `settled_references.php`; functions chosen by
such variables: `linked_functions.php`), references in functions that
`eval` declares (`references_in_eval.php`, `loops_in_eval.php`),
references, `global` and `static` in `eval`, in files whose names are
worked out, and beside them (`eval_sharing.php`, `eval_shared_calls.php`, `eval_sharing_names.php`,
`eval_short_calls.php`, `reference_to_itself.php`,
`include_sharing.php`, `shared_given_on.php`, `eval_references.php`,
`eval_linked_globals.php`, `links_in_parts.php`; when such variables are
read, and what holds their arrays: `late_reads.php`, `held_arrays.php`,
`added_lists.php`, `added_elements.php`, `failed_additions.php`), a file
that calls the function that included it (`deep_includes.php`), strings
chosen by `?:`
(`chosen_strings.php`),
the functions that look into an array (epic 21, story 1:
`array_lookups.php`; `array_lookup_rows.php` for rows, counts and keys of
many shapes; `array_lookup_targets.php` for results put where another
array was; `array_remakes.php` for arrays written with keys over the ones
their variables held, and `array_regrown.php` for those over arrays that
were added to since; `number_text_comparisons.php` for whole numbers,
floats and strings of digits by every operator; `array_lookup_calls.php` with arrays made at
random once; `array_lookup_references.php` for arrays that hold
references, and `shared_search_values.php` for variables used with `&` that
have no value; `array_looked_results.php` for results that are only looked
into, and those that have to be made after all; `array_key_tests.php` for
joined keys and for tables with an element taken out; `array_missed_keys.php`
for keys looked for, then added after other elements came or went;
`array_quick_ends.php` for `[]` after keys, the next key and sums with
`null` and booleans; `steps_between_numbers.php` for loops of many whole
numbers with `echo`, `@`, short calls, `ctype` functions and variables and
functions by a worked-out name between them;
`light_calls_with_more.php` for calls by such a name with more values than
the function has parameters; `short_text_compare.php` for strings compared with
short ones written in the script; `many_random_places.php` and
`many_seeded_places.php` for ten places with `rand` in one loop;
`list_remade_references.php` for lists given `[]` after a `foreach` by
reference; `reference_sums.php` for sums of references;
`array_index_numbers.php` for ranges from `-0.0` and columns whose index
is a float or a boolean; and `array_joined_steps.php` for the steps that
join a call with what comes after it; story 2: `array_builders.php` for
the functions that build an array, `array_changers.php` for those that
change one, and `array_renewals.php` for settings joined again and again
over the result before, and `single_keys.php` for `[<key> => <value>]`),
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
tag of 8.5.13) say how much of PHP nphp matches. Of the 14,078 tests of
the core's folders and of `ctype`, PHP 8.5.13 passes **13,019** here, and
nphp passes **1,522** of them in both modes (60 after epic 17, story 1; 131
at its end; 146 after epic 18, stories 2 and 3; 150 after epic 19, stories 1 and 6;
214 after its story 2 and epic 18's story 4; 217 after epic 18's story
5; 229 after epic 20's story 6; 262 after epic 19's story 3, 271 after
its story 4, 297 after its story 5, 299 with epic 21's story 1, 301 after
the rest of its story 4, 308 after epic 20's story 1, 1,054 after its
story 2, as most of PHP's tests print with `var_dump`, 1,197 after its
story 3, 1,348 after its story 4, 1,522 after epic 21's story 2). Most of
the others it refuses (`not supported`): they use classes or functions
nphp doesn't have yet. Every later epic makes the 1,522 more.
[PHP's own tests](07-php-tests.md) says how they run, how each ends,
and the counts for each folder; CI fails when a test of the list of
passing tests stops passing.

## What a site needs that nphp lacks

`nphp check <folder>` (epic 34, #155, story 2) reads a site's PHP files,
runs none, and lists the functions, classes, constants and settings of
PHP 8.5.13 they name that nphp doesn't have, and what of [the two
modes](#which-mode-to-choose) they use. [What a site needs](09-site-check.md)
has its rules, what it can't see, and the lists kept for WordPress and
Laravel, which CI compares.

## Extensions

An extension of PHP (`ctype`, `mbstring`, ...) is a crate of its own that
reaches nphp through one interface only, the crate `nphp-extension`; its
functions are described there, and nphp does what is the same for all of
PHP's functions. A compiled program carries the extensions its script
names, and `nphp compile` says which. [How an extension is
added](10-extensions.md) goes through it step by step, with what each is
checked for and what is still open (classes, exceptions, waiting).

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
  src/site_check.rs        `nphp check`: walks a site's folder and prints
                           what nphp lacks (dev-docs/09-site-check.md)
  src/site_reader.rs       `nphp check`: follows PHP's grammar in a file,
                           finds the names it uses and what checks them
  src/site_lexer.rs        `nphp check`: splits a file as PHP does
  src/php_name_catalogue.rs  `nphp check`: PHP's names, and which nphp has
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
  src/name_lists.rs        both modes: the names of PHP's functions,
                           constants and settings
  src/path_store.rs        both modes: the real paths of included files
  src/included_code.rs     both modes: the code of files included again
  src/small_blocks.rs      small pieces of memory, kept in lists; in nphp
                           given by src/script_allocator.rs
  src/script_error.rs      the one error message both modes give
  src/script_bytecode.rs   both modes: turns a ScriptProgram into
                           instructions
  src/script_interpreter.rs  interpreter mode: runs the instructions
  src/number_steps.rs      interpreter mode: runs the steps of loops of
                           numbers, in a form of their own
  src/item_steps.rs        interpreter mode: the usual steps of arrays,
                           done at once
  src/shared_steps.rs      interpreter mode: the steps of variables used
                           with "&"
  src/quick_shared.rs      interpreter mode: the quick ways of those steps,
                           where the values are numbers
  src/linked_variables.rs  settles `global` and `static` variables
  src/joined_globals.rs    both modes: the steps of a copied body on the
                           script's own variables
  src/shared_variables.rs  both modes: finds the variables used with "&"
  src/reference_blocks.rs  both modes: a reference's block of memory
  src/closure_blocks.rs    both modes: a closure's block of memory
  src/closure_steps.rs     interpreter mode: closures made, and entered
                           when they are called
  src/closure_sources.rs   both modes: which functions a value may be
  src/known_functions.rs   both modes: which functions and which names a
                           value may be at all, so that a call's
                           arguments, and variables found by their names,
                           become no references without need
  src/shared_names.rs      both modes: which variables a name worked out
                           may give a reference
  src/plain_names.rs       both modes: `global $$name` with no table of
                           the names a function makes
  src/plain_loops.rs       both modes: a loop with and without the looks
                           for a reference in its variables
  src/settled_paths.rs     both modes: shortens the copy of a function that
                           a value's call runs
  src/walk_records.rs      both modes: where a foreach by reference is
  src/array_blocks.rs      both modes: an array's block of memory: lists,
                           tables, keys, copies
  src/array_items.rs       interpreter mode: a value as an array keeps it
                           (runtime/array_items.rs: a compiled program's)
  src/array_paths.rs       both modes: PHP's rules for reading and
                           changing what is at the end of a path of keys
  src/slot_paths.rs        interpreter mode: those rules on its variables
  src/script_value.rs      interpreter mode: a value of any type
  src/value_rules.rs       both modes: PHP's rules for values
                           (arithmetic, comparing, printing floats)
  src/extension_calls.rs   both modes: a call of an extension's function
  src/extension_registry.rs  both modes: the extensions, found by name
  src/loaded_extensions.rs  both modes: what extension_loaded and the
                           others know
  src/extension_place.rs   interpreter mode: an extension's settings and
                           what it keeps for a request
                           (runtime/extension_place.rs: a compiled
                           program's)
  src/extension_needs.rs   compiler mode: which extensions a script needs
  src/extension_pieces.rs  compiler mode: their pieces
  src/value_types.rs       both modes: types of parameters and returned
                           values, and PHP's rules for them
  src/whole_loops.rs       compiler mode: finds the loops that work with
                           whole numbers, which get a second copy
  src/native_compiler.rs   compiler mode: turns the instructions into a
                           Linux x86-64 program (code, runtime, ELF file)
  src/native_arrays.rs     compiler mode: the code that reads and writes
                           elements with no call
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
                           variable_names.rs, function_names.rs,
                           named_arguments.rs, named_calls.rs and
                           constant_names.rs), its piece for values that
                           don't have the type a function asks for
                           (types_runtime.rs, with type_checks.rs and
                           call_places.rs), which only a program that
                           checks a type while it runs carries, and its
                           piece for `eval`
                           (eval_runtime.rs, with eval_glue.rs: nphp's
                           reader and interpreter, built from src/ with
                           no standard library, `--cfg nphp_runtime`),
                           which only a program that uses `eval` carries,
                           and its piece for the functions on numbers
                           (numbers_runtime.rs), for a program that calls
                           one (what a call gives and its errors are in
                           number_cells.rs, for the piece for `eval` too),
                           and its piece for the functions on arrays
                           (arrays_runtime.rs, with array_cells.rs);
                           site_places.rs finds the site's root when a
                           program starts and puts together the texts of
                           `__FILE__` and `__DIR__`. Each piece but the
                           one every program carries is in two parts,
                           mapped apart: its constant data, only to be
                           read, and its code
  build.rs                 builds the runtime's pieces into bytes nphp
                           copies; build_extensions.rs those of the
                           extensions, library_builds.rs the commands
  extension_checks.rs      what build.rs checks of each extension
  extensions.txt           the extensions nphp has; loaded_extensions.txt
                           PHP's order of all; extension_interface.txt
                           and extension_exceptions.txt, the two kept
                           lists (dev-docs/10-extensions.md)
  src/random_source.rs     rand(min, max)
  src/seeded_source.rs     both modes: the row of numbers a seed gives,
                           and the system's random bytes
  src/number_functions.rs  both modes: PHP's functions on numbers
  src/type_functions.rs    both modes: is_int, gettype, intval, settype
                           and the others on types
  src/text_functions.rs    both modes: var_dump, sprintf, sscanf and the
                           others that print or format
                           (value_printers.rs, text_formats.rs,
                           text_scans.rs; text_maker.rs: where the bytes
                           go; quick_texts.rs: the usual calls; in a
                           compiled program the piece
                           runtime/texts_runtime.rs, with text_cells.rs)
  src/text_parts.rs        both modes: strlen, substr, strpos, strcmp and
                           the others that measure, compare, search and
                           cut a string (text_searches.rs: the loops over
                           bytes)
  src/text_changes.rs      both modes: trim, strtoupper, str_pad and the
                           others that change a string (text_lists.rs:
                           implode, explode, str_replace, strtr and
                           str_getcsv; text_codes.rs: similar_text,
                           levenshtein, soundex, metaphone, hebrev and
                           strip_tags)
  src/array_functions.rs   both modes: PHP's functions that look into an
                           array (quick_arrays.rs: the calls with nothing
                           to convert; item_scans.rs: loops over the
                           places of an array; array_fillers.rs and
                           row_keys.rs, parts of array_blocks.rs: arrays
                           made at once, and rows with the same key;
                           looked_results.rs and array_looks.rs: results
                           that are only looked into, which are not made)
  src/float_functions.rs   both modes: exp, log, fmod and others, as the
                           C library works them out
  tests/                   tests that run the built program;
                           php_tests/ holds the runner of PHP's own
                           tests and its small tests
crates/nphp-extension/     the interface: all an extension can name of
                           nphp
crates/extensions/         the extensions, a crate each; test-probe and
                           test-twins are only in the nphp of the tests
comparison/                the scripts that compare nphp with PHP, one
                           for each finished epic and one for all, the
                           page for the web servers (script-web.php),
                           and the image's check (check_image.sh);
                           parts-epic-N/ has each part of an epic's
                           script alone, and compare_parts.py
                           measures them against PHP;
                           page_values/ counts what a page of a real
                           site holds (06-memory-design.md);
                           php_tests/ fetches PHP's own tests and lists
                           those that pass;
                           extension_calls/ has calls of extensions'
                           functions, with PHP's answers
docker/Dockerfile          the comparison image
dev-docs/                  this documentation
  04-compiler-blockers.md  what can block compiler mode, and its way
  04-compiler-blocker-marks.txt
                           every function and class of PHP's core,
                           marked; tests/blocker_marks_test.rs checks it
  05-compiler-ways.md      the 8 ways: how each works, what it costs,
                           what a later epic must not do
  06-memory-design.md      how arrays, references, objects and closures
                           are kept, counted and freed, and what a real
                           page of WordPress and Laravel needs
  07-php-tests.md          PHP's own tests: how they run, how each ends,
                           the counts for each folder
  10-extensions.md         how an extension is added, and what each is
                           checked for
  08-benchmarks.md         every benchmark against PHP, time and memory
                           in both modes, and what to look at next
.github/workflows/         ci.yml, the checks on every pull request (the
                           tests, and the comparisons with PHP), and
                           comparison-image.yml, which builds and checks
                           the image when it or the scripts change
```
