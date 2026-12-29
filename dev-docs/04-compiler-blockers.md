# What can block compiler mode

Epic 15 (#107) lists everything in PHP 8.5.13 that can block compiler
mode, and gives each entry a way to work in a compiled program with
PHP's result. This page is that list. No entry is left as "cannot be
compiled".

Compiler mode writes the machine code before the script runs. A
*blocker* is something in PHP whose meaning is only settled while the
script runs: which code runs, which variable or function a name stands
for, whether a function exists, what type a value has. Interpreter mode
does not have the problem: it decides everything at the moment it gets
there.

## How much of PHP was checked

PHP 8.5.13's core is the part that cannot be switched off: Core,
standard, SPL, Reflection, pcre, date, json, hash, random, uri and
OPcache. It has 723 functions, and 165 classes with 2,063 methods.

Every function and every class of the core is marked in
[`04-compiler-blocker-marks.txt`](04-compiler-blocker-marks.txt):
`blocks` with the groups below it is in, or `does-not-block`. 252
functions and 53 classes block. CI checks the marks against PHP itself, in
the [comparison image](01-comparison-image.md): a name PHP has with no
mark, or a mark for a name PHP doesn't have, fails the check
(`crates/nphp/tests/blocker_marks_test.rs`). By hand, on any machine
with PHP 8.5.13:

```bash
cargo test --test blocker_marks_test -- --ignored --nocapture
```

Language features are not in the marks: they were found by reading PHP's
grammar, and nothing checks them automatically. The list can miss one.

## The 8 groups

| | Group | Why it blocks | The way |
|---|---|---|---|
| 1 | Code that does not exist yet when the script is compiled | there is nothing to compile | the compiled program carries nphp's interpreter and runs that code with it |
| 2 | The script's own text and files, read while it runs | a compiled program has no PHP file | the program keeps the text of its files when the script uses one of these |
| 3 | Names that are only known while the script runs | machine code works with addresses, not with names | the program keeps tables of names for its variables, functions, classes and members |
| 4 | Functions and classes that are declared only in some runs | the compiler cannot know which body a name has | everything is compiled ahead; a declaration that runs switches its name on |
| 5 | A script that looks at itself | machine code does not remember files, lines, parameters or comments | the program carries a description of itself |
| 6 | Code that pauses, or runs at a moment the compiler does not see | a machine code function runs from start to end | paused functions keep their state outside the machine's stack; checks at fixed points of the code |
| 7 | Things that hide a value's type from the compiler | plain machine numbers need a known type | only the function that uses one of them falls back to general values |
| 8 | Settings and facts about the machine that can change after compiling | the compiler would fix them too early | each one is marked "fixed when compiling" or "read while running" |

## The states

Each entry below has a state:

- **resolved**: both modes give PHP's result, and a test in both modes
  proves it. An entry becomes resolved only in the pull request that
  adds that test;
- **waits for** a part of the language that nphp doesn't have yet:
  arrays, classes, exceptions, built-in functions, settings or request
  data. The epic that brings that part resolves the entry, and is not
  closed with it open ([CONTRIBUTING.md](../CONTRIBUTING.md), rule 2).

A test checks that every entry's state is one of these
(`crates/nphp/tests/blocker_marks_test.rs`). How each group's way
works, what it costs, and what a later epic must not do, so the way
stays open: [the 8 ways](05-compiler-ways.md).

## Group 1: code that does not exist yet when the script is compiled

The way: the compiled program carries nphp's interpreter, and runs that
code with it when it arrives. The code is read and checked at that
moment, by the same front end, with the same messages.

| Entry | Why it blocks | The way for it | State |
|---|---|---|---|
| `eval` | its code is a string made while the script runs | the interpreter in the program reads and runs it, in the scope of the `eval` (compiler mode: the runtime's piece for `eval`, nphp's reader and interpreter with no standard library, which only a program that uses `eval` carries; the scope's variables are copied in and out by their names, a function of the script is called through its entrance for calls by name, and the piece for names finds the functions the code declares) | resolved |
| `include`, `include_once`, `require` and `require_once` with a path worked out while the script runs | which file runs is known only then | the program reads the file from the disk when it is included, and the interpreter runs it (the piece for `eval`, with the include's word; the program's marks of the files it carries and the piece's own list of the others give `_once`); a file with a fixed name is compiled into the program | resolved |
| an `include` of a file that is written or changed after compiling (a cache file, a compiled template) | the program would run an old copy | a worked-out path is read when it runs, so the new file runs; a file with a fixed name runs as it was compiled, and is compiled again to change | resolved |
| an `include` through a stream wrapper: `phar://`, `data://`, `php://`, or one the script registers | the file is not on the disk | the wrapper gives the bytes, and the interpreter runs them | waits for built-in functions |
| `stream_wrapper_register`, `stream_register_wrapper`, `stream_wrapper_unregister`, `stream_wrapper_restore` | a wrapper is a class the script writes | as above | waits for classes |
| `set_include_path`, `get_include_path`, `stream_resolve_include_path` | the folders an `include` looks in can change while the script runs | the path is a setting read while running ([group 8](#group-8-settings-and-facts-about-the-machine-that-can-change-after-compiling)) | waits for settings |
| `chdir` | a relative path is found from the working folder, which can change | the program asks the system for its folder when it includes | waits for built-in functions |
| `spl_autoload` | loads a class's file by the class's name | an include with a worked-out path | waits for classes |
| `opcache_compile_file`, `opcache_invalidate`, `opcache_reset`, `opcache_is_script_cached`, `opcache_is_script_cached_in_file_cache` | they act on PHP's cache of compiled files | a compiled program is its own cache: they answer for the files compiled into it | waits for built-in functions |

## Group 2: the script's own text and files, read while it runs

The way: a program keeps the text of a file only when its script uses an
entry of this group on that file, and answers questions about a compiled
file (does it exist, when was it changed) with what was true when it was
compiled. Nothing of this group is built in epic 15: its entries are
built-in file functions, and are built with them.

| Entry | Why it blocks | The way for it | State |
|---|---|---|---|
| `__halt_compiler` with `__COMPILER_HALT_OFFSET__` | the script reads the bytes of its own file after the marker | the program keeps the bytes after the marker | waits for built-in functions |
| opening `__FILE__` as a file | the compiled program has no PHP file | the program keeps that file's text | waits for built-in functions |
| asking whether a compiled PHP file exists, or when it was changed: `file_exists`, `is_file`, `is_dir`, `is_link`, `is_readable`, `is_writable`, `is_writeable`, `is_executable`, `filemtime`, `fileatime`, `filectime`, `filesize`, `fileinode`, `fileowner`, `filegroup`, `fileperms`, `filetype`, `stat`, `lstat`, `linkinfo`, `realpath` | the file may be gone, or changed, on the machine that runs the program | the answer of the moment it was compiled | waits for built-in functions |
| reading a compiled PHP file: `fopen`, `file`, `file_get_contents`, `readfile`, `fpassthru`, `md5_file`, `sha1_file`, `hash_file`, `hash_hmac_file` | as above | the text the program keeps | waits for built-in functions |
| `highlight_file`, `show_source`, `highlight_string`, `php_strip_whitespace` | they print a PHP file's or a string's tokens | the program keeps the file's text, and the front end's lexer | waits for built-in functions |
| `get_included_files`, `get_required_files` | they give the files included so far | the program keeps its files' paths and, for each, the number it was included as (compiler mode: the files in it and those the piece for `eval` read share one count, so the list is in order) | resolved |
| `getmyinode`, `getlastmod`, `getmyuid`, `getmygid`, `get_current_user` | they describe the main script's file | the answer of the moment it was compiled | waits for built-in functions |
| `getFileName`, `getStartLine`, `getEndLine` of `ReflectionFunctionAbstract` and of `ReflectionClass` | they name a function's file and lines | the program's description of itself ([group 5](#group-5-a-script-that-looks-at-itself)) | waits for classes |

## Group 3: names that are only known while the script runs

The way: the program keeps tables of names for its variables, functions,
classes and members, and only for what the script can reach by name: a
function that uses `$$name`, `eval` or an `include` keeps a table from
each of its variables' names to its slot; a script that calls functions
by name keeps a table of its functions; constants are kept by name.

| Entry | Why it blocks | The way for it | State |
|---|---|---|---|
| `$$name`, `${...}` | the variable is known only by the name the expression gives | the function's table of names, and a place for the variables made by name (compiler mode: a table in the program's constant data, and a piece of the runtime that only a program using `$$name` carries) | resolved |
| `$GLOBALS` | the script's variables, from a function, by name | a name written in the code is the variable's own place; any other goes through the script's table of names, which only a program with such a name (or `eval`) carries | resolved |
| `global $name` | as above | the script's variable itself, or a reference to it ([functions](03-functions.md#global-and-static-variables)) | resolved |
| `$name()`, and a function given as `'name'` (`call_user_func`) | the function is known by name only | the table of functions; a function that can be called by name has a general entrance next to its plain one (compiler mode: the table in the program's constant data, an entrance for each function, and the runtime's piece for names) | resolved |
| `$object->$name()`, `$name::method()`, `Name::$method()`, `'Name::method'`, `[$object, 'method']` | a method known by name only | a table of each class's methods | waits for classes |
| arguments given by name (`name: value`) | a parameter known by name only | each function keeps its parameters' names and default values: a call of a known function puts its values in their places when it is compiled; one of a function found by its name, when it runs (compiler mode: the names and lines of the parameters in the table of functions, the names of the call in the constant data, and the runtime's piece for names; `crates/nphp/tests/default_value_test.rs` and `comparison/same_output/default_values.php`, epic 19, #129, story 1); names with `...` come with `...` (epic 18, #128, story 5) | resolved |
| `new $name`, `new static`, `static::`, `instanceof $name`, `$object->$name`, `$name::CONSTANT`, `$name::$property`, properties added to an object while running | a class or a member known by name only | tables of classes and members | waits for classes |
| `__get`, `__set`, `__isset`, `__unset`, `__call`, `__callStatic`, `__invoke`, `__toString`, `__serialize`, `__unserialize`, `__sleep`, `__wakeup`, `__set_state`, `__debugInfo`, `__clone` | PHP calls them by name | the table of each class's methods | waits for classes |
| `call_user_func`, `function_exists`, `is_callable`, `func_num_args`, `func_get_arg` | they find a function, or a call's values, by name or position | the table of functions; a call keeps how many values it was given, and those past the parameters, in two hidden places of a function that asks for them | resolved |
| `define`, `defined`, `constant`, and a constant read by its name | a constant made, or read, by a name worked out while running | a table of constants by name; each place that reads a constant by its name keeps it once read, as a constant never changes (compiler mode: the table and those places in the program's memory, and the runtime's piece for names) | resolved |
| `func_get_args`, `call_user_func_array`, and `...` in a call and in a function's parameters | the values of a call are an array, of as many values as it has when it runs | a function that asks for its call's values keeps them, as for `func_get_arg`, and makes the list; a call with an array finds its function first, then gives the array's values to the entrance a call by name uses. An array with strings for keys names parameters: that waits for arguments given by name (#129) | resolved |
| `compact`, `extract`, `get_defined_vars` | they turn variables into an array, or back | the function's table of names, which only a function that calls one has; `compact` of names written in the code needs none (`EXTR_REFS` waits for references, #129) | resolved |
| `forward_static_call`, `forward_static_call_array`, `class_exists`, `interface_exists`, `trait_exists`, `enum_exists`, `method_exists`, `property_exists`, `get_class`, `get_called_class`, `get_parent_class`, `is_a`, `is_subclass_of`, `get_class_methods`, `get_class_vars`, `get_object_vars`, `get_mangled_object_vars`, `class_implements`, `class_parents`, `class_uses`, `get_declared_classes`, `get_declared_interfaces`, `get_declared_traits` | they find classes and members by name | tables of classes and members | waits for classes |
| `get_defined_functions`, `get_defined_constants` | they list the tables of names | the tables, given as arrays | resolved |
| `settype` | a type given by its name | a type written in the script is a cast; one worked out while running is compared with the names of the types, in the runtime's piece for the functions on numbers (epic 20, story 1). `"object"` waits for classes | resolved |
| `var_export`, `var_dump`, `print_r` | they name classes and properties | nothing for numbers, strings and arrays (epic 20, story 2); an object needs tables of classes and members, and stops the script with nphp's message until classes come | resolved |
| `serialize`, `unserialize`, `debug_zval_dump` | they name classes and properties | tables of classes and members | waits for arrays |
| `array_map`, `array_filter`, `array_reduce`, `array_walk`, `array_walk_recursive`, `array_find`, `array_find_key`, `array_any`, `array_all`, `usort`, `uasort`, `uksort`, `array_intersect_ukey`, `array_uintersect`, `array_uintersect_assoc`, `array_intersect_uassoc`, `array_uintersect_uassoc`, `array_diff_ukey`, `array_udiff`, `array_diff_uassoc`, `array_udiff_assoc`, `array_udiff_uassoc` | they call a function they are given | the table of functions, through the general entrance | waits for arrays |
| `iterator_apply` | as above, on an iterator | as above | waits for classes |
| `preg_replace_callback`, `preg_replace_callback_array`, `ob_start` | as above | as above | waits for built-in functions |
| `header_register_callback` | as above, for the answer's headers | as above | waits for request data |
| `stream_filter_register` | a filter is a class given by name | tables of classes | waits for classes |
| `Closure` (`fromCallable`, `bind`, `bindTo`, `call`, `getCurrent`), `stdClass`, `AllowDynamicProperties`, `__PHP_Incomplete_Class`, `CallbackFilterIterator`, `RecursiveCallbackFilterIterator` | they hold functions or properties by name | tables of functions, classes and members | waits for classes |

## Group 4: functions and classes that are declared only in some runs

The way: everything is compiled ahead; a declaration that runs switches
its name on. An included file's functions already work this way (epic
14): its `include` switches them on.

| Entry | Why it blocks | The way for it | State |
|---|---|---|---|
| a function or a class declared inside `if` (`if (!function_exists('name')) { function name() { ... } }`) | the name has a body only in some runs | compiled ahead; the declaration switches it on when it runs; functions: resolved in epic 19, story 6 (`conditional_functions.php`, `conditional_function_test.rs`: `stop_calls_before_declaration`, `stop_taken_names`) | waits for classes |
| a function or a class declared inside a function | as above | as above; functions: resolved in epic 19, story 6 (`conditional_functions.php`, `conditional_function_twice.php`, `stop_taken_names`) | waits for classes |
| a function or a class declared in a file that is included only in some runs | as above | the `include` switches it on (epic 14 for functions); functions: resolved in epic 14, and in epic 19, story 6 (`conditional_functions.php`, `stop_calls_before_declaration`: `included-call`) | waits for classes |
| two files that declare the same name, of which one is included | the name has two bodies | both compiled; the one whose declaration runs is switched on; functions: resolved in epic 19, story 6 (`conditional_functions.php`, `run_moved_program`, `stop_taken_names`: `files-first`) | waits for classes |
| a class that extends a class loaded later | the parent is not known when the class is read | the class is linked to its parent when its declaration runs | waits for classes |
| a class loaded at its first use (autoloading) | the class's file is chosen while running | an include with a worked-out path ([group 1](#group-1-code-that-does-not-exist-yet-when-the-script-is-compiled)) | waits for classes |
| a constant whose value is worked out while running | the compiler can't know the value | `define` with any value (resolved in epic 15, story 4); `const NAME = value` and class constants come with classes | waits for classes |
| `spl_autoload_register`, `spl_autoload_unregister`, `spl_autoload_functions`, `spl_autoload_call`, `spl_autoload_extensions`, `class_alias`, and `class_exists` and `unserialize`, which can load a class | they load or name classes while running | as above | waits for classes |
| `define` | it makes a constant while running | the table of constants | resolved |

## Group 5: a script that looks at itself

The way: the program carries a description of itself: the files, lines,
names, parameters and comments a script can ask about, and only those
it asks about.

| Entry | Why it blocks | The way for it | State |
|---|---|---|---|
| `__FILE__`, `__DIR__`, `__LINE__` | machine code doesn't remember files and lines | `__LINE__` is written into the program when it is compiled; for `__FILE__` and `__DIR__` the program keeps each file's part below the site's root, and puts it together with the root it finds when it starts (the folder its file is in, or `--root`; epic 16, #126, story 1); inside `eval` and an include with a worked-out path, read when the code arrives | resolved |
| `__FUNCTION__`, `__CLASS__`, `__METHOD__`, `__NAMESPACE__`, `__TRAIT__`, `__PROPERTY__`, `Name::class` | names of the code they are in | written into the program when it is compiled | waits for classes |
| attributes (`#[...]`), doc comments, the name PHP gives a class without a name | read through Reflection | the program's description of itself | waits for classes |
| every warning and error message, which names a file and a line | machine code doesn't remember them | each instruction that can fail knows its file and line (epic 12 on); a warning is printed and the code goes on; an uncaught error prints its stack trace from each call's place in the program's table of calls (epic 16, #126, story 2) | resolved |
| `debug_backtrace`, `debug_print_backtrace` | the calls that run, with their files and lines | each call keeps its place | waits for arrays |
| `error_get_last`, `error_clear_last` | the last warning, with its file and line | as above | waits for arrays |
| `spl_object_id`, `spl_object_hash` | an object's number | the object's address | waits for classes |
| `get_resources`, `get_resource_id`, `get_resource_type` | the open files and the like | a table of resources | waits for built-in functions |
| `getTrace`, `getTraceAsString`, `getFile`, `getLine` of `Exception` and of `Error` | the place an exception was made | each call keeps its place | waits for exceptions |
| the 26 classes of Reflection, with their 517 methods: `Reflection`, `Reflector`, `ReflectionException`, `ReflectionFunctionAbstract`, `ReflectionFunction`, `ReflectionMethod`, `ReflectionParameter`, `ReflectionType`, `ReflectionNamedType`, `ReflectionUnionType`, `ReflectionIntersectionType`, `ReflectionClass`, `ReflectionObject`, `ReflectionProperty`, `ReflectionClassConstant`, `ReflectionConstant`, `ReflectionEnum`, `ReflectionEnumUnitCase`, `ReflectionEnumBackedCase`, `ReflectionAttribute`, `ReflectionGenerator`, `ReflectionFiber`, `ReflectionReference`, `ReflectionExtension`, `ReflectionZendExtension`, `PropertyHookType` | they describe the script's code | the program's description of itself | waits for classes |
| `Attribute`, `SensitiveParameter`, `SensitiveParameterValue` | attributes, read through Reflection | as above | waits for classes |

## Group 6: code that pauses, or runs at a moment the compiler does not see

The way: paused functions keep their state outside the machine's stack;
checks at fixed points of the code (a loop's end, a call) for what comes
from outside.

| Entry | Why it blocks | The way for it | State |
|---|---|---|---|
| `yield` and `yield from`; `Generator` (`rewind`, `valid`, `current`, `key`, `next`, `send`, `throw`, `getReturn`), `ClosedGeneratorException` | a function that stops in the middle and goes on later | its frame lives outside the machine's stack | waits for classes |
| `throw`, `try` with `catch` and `finally`; `Throwable`, `Exception`, `Error`, `ErrorException` | a jump out of any number of calls | each call checks for an exception after it returns, and jumps to the nearest `catch` or `finally` | waits for exceptions |
| `exit` and `die` | ends the script from any depth, running shutdown functions (no `finally`: PHP skips them) | a compiled program runs its functions for the end and ends the process; in interpreter mode it is a stop that every caller passes on (epic 17, #127, story 7) | resolved |
| `__destruct` | runs when the last use of an object goes away | counting uses, as for strings (epic 13) | waits for classes |
| `@` before an expression | silences warnings inside, at any depth | the reporting level is set aside before the expression and given back after it, and the warnings check it (epic 16, #126, story 2) | resolved |
| `declare(ticks=...)` | runs a function between statements | a check after each statement, in the files that declare it | waits for settings |
| `goto` | a jump the blocks don't show | a jump in the instructions; leaving a `finally` waits for exceptions | waits for exceptions |
| a built-in function that calls back into the script, with an exception that passes through it | the exception crosses machine code that isn't the script's | the built-in function checks for it after each call back | waits for exceptions |
| a script that calls itself deeper than the machine's stack allows | the machine's stack runs out | a stack of its own and a depth limit (epic 14): resolved for functions written in PHP; built-in functions that call back wait | waits for exceptions |
| `trigger_error`, `user_error`, `error_reporting` | they give a warning of the script's own, or choose which are reported | the reporting level in the program's memory, which every warning checks (epic 16, #126, story 2) | resolved |
| `register_shutdown_function`, `set_error_handler`, `restore_error_handler`, `get_error_handler` | they run code at an error or at the end | the handler and the functions for the end kept in the program's memory, each by its number in the table of functions, called at that moment: a warning calls the handler where it is printed, and the program calls the functions for the end after the script's last line or its error (epic 16, #126, story 3) | resolved |
| `set_exception_handler`, `restore_exception_handler`, `get_exception_handler` | they run code when an exception is not caught | the table of functions, called at that moment | waits for exceptions |
| `register_tick_function`, `unregister_tick_function` | as above, between statements | checks at fixed points | waits for settings |
| `gc_collect_cycles`, `gc_enable`, `gc_disable`, `gc_enabled`, `gc_status`, `gc_mem_caches` | values that point back at themselves | only arrays and objects can | waits for classes |
| `connection_aborted`, `connection_status`, `ignore_user_abort` | a client that goes away while the script runs | the web server's state, read when asked | waits for request data |
| `Fiber` (`start`, `resume`, `suspend`, `throw`, `getReturn`, `getCurrent`, `isStarted`, `isSuspended`, `isRunning`, `isTerminated`), `FiberError` | a stack of calls that pauses | each fiber has a stack of its own | waits for classes |
| `WeakReference`, `WeakMap` | a value that goes away when its last use does | counting uses | waits for classes |
| `Iterator`, `IteratorAggregate`, `ArrayAccess`, `Countable`, `Stringable`, `JsonSerializable`, `Serializable` | operators and built-in functions call their methods | the table of each class's methods | waits for classes |

## Group 7: things that hide a value's type from the compiler

These do not stop a script from being compiled. They stop it from being
compiled into plain machine numbers, which the limits against PHP depend
on. The way: only the function that uses one of them falls back to
general values. Every value of nphp carries its type (epic 13), so a
function that falls back changes only how its variables are found.

| Entry | Why it blocks | The way for it | State |
|---|---|---|---|
| `&` in every place (`$a = &$b`, `function name(&$parameter)`, `foreach (... as &$value)`) | two names for one value | only the variables used with `&` are general: every other one, also of the same function, is as fast as before; resolved in epic 19, story 3 (`reference_*.php` in `comparison/same_output/`) | resolved |
| `use (&$variable)` | as above | the closure holds the reference, and gives it to each call ([closures](03-functions.md#closures-arrow-functions-and-functions-as-values)) | resolved |
| `&` of a variable found by its name (`&$$name`, `global $$name`, `&$GLOBALS[$key]`) | which variables share a value isn't known when compiling | the strings a name can be are followed; when any is possible, every variable of the scope looks for a reference, and loops have a second form without those looks, in which they run while none is shared; resolved in epic 19, story 4 (`found_*.php` in `comparison/same_output/`) | resolved |
| `&` beside `eval` or a file whose name is worked out | as above | the scope that runs such code treats its variables as ones that may be references, and the code is read with a look for one when the scope has one; resolved in epic 19, stories 3 and 4 (`eval_references.php`, `eval_linked_globals.php`, `links_in_parts.php` in `comparison/same_output/`). A call that may find a function of the other code asks it, when the call runs, which of its parameters take a reference (`eval_sharing.php`, `eval_shared_calls.php`, `eval_sharing_names.php`, `include_sharing.php`) | resolved |
| `global`, `static` variables | a variable that lives outside the call | a slot in the script's own frame ([functions](03-functions.md#global-and-static-variables)) | resolved |
| `eval`, `include`, `$$name` | they can read or write every variable of the function they are in | that function's variables are found by name too | resolved |
| `extract`, `compact`, `get_defined_vars` | as above | as above | resolved |
| `array_push`, `array_pop`, `array_shift`, `array_unshift`, `array_splice` | they change the array in the variable they are given, wherever it is | a call of one is an instruction of its own that changes the array in place, as `next` is: the variable never changes type (epic 21, story 2) | resolved |
| the other functions that write into a variable they are given: `array_multisort`, `array_walk`, `array_walk_recursive`, `sort`, `rsort`, `usort`, `uasort`, `uksort`, `asort`, `arsort`, `ksort`, `krsort`, `natsort`, `natcasesort`, `shuffle`, `extract` | the variable can change type | the variable is general | waits for arrays |
| `end`, `prev`, `next`, `reset` | they change the array in the variable they are given, wherever it is | a call of one is an instruction of its own that changes the array in place: the variable never changes type (epic 18, story 4). By a name in a variable (`$name($list)`) those four stop with a message: that waits for references | resolved |
| `settype` | as above | a call names the variable, or the element, it changes: the value it gives is written there as any assignment's is, and the types a variable can have count it (epic 20, story 1). By a name in a variable (`$name($value, 'int')`) and with `...` nphp says it can't yet | resolved |
| `sscanf` | as above | the call gives a list of the values, and the script's code writes each to the variable or element named, as `[$a, $b] = ...` does, so the types a variable can have count it (epic 20, story 2). By a name in a variable and with `...` nphp says it can't yet | resolved |
| `str_replace`, `str_ireplace`, `similar_text` | as above | with a variable for the count or the percentage, the call gives both results and the script's code writes the second one, as with `sscanf` (epic 20, story 4). By a name in a variable and with `...` nphp says it can't yet | resolved |
| `parse_str`, `fscanf`, `preg_match`, `preg_match_all`, `preg_replace`, `preg_filter`, `preg_replace_callback`, `preg_replace_callback_array`, `is_callable`, `getopt`, `headers_sent`, `exec`, `system`, `passthru`, `proc_open`, `flock`, `fsockopen`, `pfsockopen`, `stream_select`, `stream_socket_client`, `stream_socket_server`, `stream_socket_accept`, `stream_socket_recvfrom`, `dns_get_record`, `dns_get_mx`, `getmxrr`, `getimagesize`, `getimagesizefromstring` | as above | as above | waits for built-in functions |
| `unserialize`, `json_decode` | a value of a type nobody can know ahead | the value is general | waits for arrays |

## Group 8: settings and facts about the machine that can change after compiling

The way: each one is marked "fixed when compiling" or "read while
running", and the program does what the mark says.

| Entry | Why it blocks | The way for it | State |
|---|---|---|---|
| `declare(strict_types=1)` | changes how functions, the script's and built-in ones, take their values and return them | fixed when compiling: it is part of the file; a call the compiler doesn't see hands its file's rule on (epic 19, #129, story 2: `strict_types.php`, `typed_function_test.rs`) | resolved |
| `PHP_VERSION`, `PHP_OS`, `PHP_OS_FAMILY`, `PHP_INT_SIZE`, `PHP_SAPI`, `PHP_BINARY` | facts about the machine and the program | fixed when compiling: the version nphp copies and the machine it compiles for; `PHP_BINARY` read while running (the program's own path) | waits for settings |
| `$_SERVER['argv']`, `$_SERVER['SCRIPT_FILENAME']` | the command line and the script's path | read while running | waits for request data |
| the setting `precision`, which changes how every float is printed; `zend.assertions`, which decides whether `assert` runs at all | a setting that changes what code does | read while running; `zend.assertions` fixed when compiling, as PHP fixes it at start | waits for settings |
| `ini_set`, `ini_get`, `ini_alter`, `ini_restore`, `get_cfg_var`, `php_ini_loaded_file`, `php_ini_scanned_files`; `-d`, `-c`, `-n`, `PHPRC` and `PHP_INI_SCAN_DIR` | settings a script and its owner change | fixed when compiling: the program has the settings `nphp compile` read (ini file, scan folders and `-d`), kept in its constant data with the loaded file and the scanned files, and reads no ini file, `PHPRC` or scan folder when it runs; `ini_set` and `ini_restore` change them while running, in the program's memory, and `display_errors`, `log_errors` and `error_reporting` decide where each message goes (epic 16, #126, story 4); the settings nphp doesn't use yet keep PHP's built-in value, and changing one is nphp's error until epic 30 (#140) | resolved |
| the memory limit (`memory_limit`), which stops a script from outside; `memory_get_usage`, `memory_get_peak_usage`, `memory_reset_peak_usage` | it stops a script wherever it takes memory; the memory of the moment | the program's own count, in its memory: the strings' bytes, checked where a string is made, and the stack the calls take, checked where a call starts against a stack limit the runtime moves with the strings (code from `eval` counts its calls' frames too); PHP's fatal error, its functions for the end, the limits PHP refuses below 2 MiB, and the warnings of a limit set when compiling, printed when the program starts (epic 16, #126, story 5) | resolved |
| the time limit (`max_execution_time`), which stops a script from outside; `set_time_limit` | it stops a script at any instruction, after the time it worked | a timer on the process's CPU time whose signal only marks the program's memory; the head of each loop looks at the mark, and the signal also sets the stack limit every call checks, so calls stop with no look of their own. A program whose script can't set a limit (no `set_time_limit`, `ini_set`, `ini_alter`, `ini_restore`, `eval`, worked-out `include` or call by a worked-out name) and was compiled with none has no look at all (epic 16, #126, story 6) | resolved |
| `ini_get_all`, `assert`, `assert_options`, `setlocale`, `date_default_timezone_set`, `date_default_timezone_get`, `srand`, `mt_srand`, `php_sapi_name`, `phpversion`, `php_uname`, `zend_version`, `extension_loaded`, `get_loaded_extensions`, `get_extension_funcs`, `phpinfo`, `phpcredits`, `getcwd`, `cli_set_process_title`, `cli_get_process_title`, `opcache_get_status`, `opcache_get_configuration`, `opcache_jit_blacklist`; `AssertionError` | settings and facts | each marked fixed when compiling or read while running | waits for settings |
| `dl` | loads a C extension into PHP | a compiled program can't load one: it stops with an error that names the extension, as PHP does where `dl` is off | waits for settings |
| `proc_open`, `exec`, `system`, `passthru`, `shell_exec`, `popen`, used with `PHP_BINARY` | start another PHP process, and a compiled program has no `php` | `PHP_BINARY` is the program itself, which runs its own script | waits for built-in functions |

## What epic 15 resolves, and what waits

| Group | Resolved in epic 15 | Waits |
|---|---|---|
| 1 | `eval`; `include`, `include_once`, `require`, `require_once` with a worked-out path; both inside functions too, and both able to declare functions | stream wrappers, `include_path`, the OPcache functions |
| 2 | the way is decided and described; nothing is built | every entry: they need built-in file functions and arrays |
| 3 | `$$name`, `${...}`; `$name()`, `call_user_func`, `function_exists`, `is_callable`, `func_num_args`, `func_get_arg`; `define`, `defined`, `constant`, and a constant read by its name | the entries that need arrays, `global`, and everything about classes (arguments given by name: resolved by epic 19, story 1) |
| 4, 6, 8 | nothing | every entry (`declare(strict_types=1)`: resolved by epic 19, story 2) |
| 7 | `eval`, `include`, `$$name`: only the function that uses one falls back | every other entry |
| 5 | `__FILE__`, `__DIR__`, `__LINE__` | every other entry |
