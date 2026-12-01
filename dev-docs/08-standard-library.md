# The standard library

Roadmap step 3 ([issue #5](https://github.com/npbtrac/nphp/issues/5)): enough
of PHP's built-in functions and classes for Composer and PHPUnit to run,
and an `nphp` command that works wherever a tool expects `php`.

## What to write first: the census

PHP has thousands of built-in functions and classes, and the applications
use a fraction of them. `tools/census_builtin.php` counts the ones they
use, so they are written in that order:

```sh
php8.5 tools/census_builtin.php --nphp target/debug/nphp
```

It reads the corpus (see [00-overview.md](00-overview.md#real-world-corpus)):
WordPress, Laravel's `vendor/` without PHPUnit, PHPUnit, and Composer (the
`composer` phar on `PATH`). It tokenizes every file with PHP's own lexer,
resolves names as PHP does (`use` imports, namespaces, and the global
fallback that functions have and classes don't), and counts each built-in
function that is called and each built-in class that is created, extended,
implemented, caught, checked with `instanceof` or named in a type.

The report, [builtin_census.txt](builtin_census.txt), has one section per
project. Each lists what that project uses and the projects before it
don't, most used first, with the extension each name belongs to. With
`--nphp`, every name is also checked with `function_exists()` and
`class_exists()` under nphp and marked `done` or `missing`.

Run it again after adding functions, and commit the new report with them.

## How an extension is built

Every extension registers through one crate, `nphp_ext_api`, the same way
an extension from another repository would. Each is its own crate
(`nphp_ext_standard`, ...) and a Cargo feature of `nphp_cli`
(`ext-standard`, ...), on by default, so a build can leave it out.

An extension is an `ExtensionModule`:

- **a stub**: PHP declarations of its constants, functions and classes.
  Stubs are generated from PHP 8.5's own reflection, so every parameter
  name, type and default value is PHP's:

  ```sh
  php8.5 tools/generate_extension_stub.php standard > crates/nphp_ext_standard/src/standard.stub.php
  ```

- **handlers**: a Rust function for each function and method it
  implements, listed by name.

The engine compiles the stub once per process and runs its top level (the
`const` statements). Each function or method with a handler gets a
`CallNative` instruction in place of its empty body, after the code that
fills in default values. So a built-in function is called like a PHP
function: a frame is made, the arguments are bound to the parameters and
checked against their types. Named arguments, defaults, by-reference
parameters and variadics need nothing special, and the handler reads
arguments that already have the declared type.

What differs for a built-in function (`CompiledFunction::is_internal`) is
done by the engine, as PHP does:

- too few or too many arguments throw `ArgumentCountError`: "str_repeat()
  expects exactly 2 arguments, 3 given";
- a `TypeError` has no "called in ... on line ..." suffix;
- in weak mode, null passed to a non-nullable scalar parameter is
  deprecated ("Passing null to parameter #1 ($string) of type string is
  deprecated") and becomes `""`, `0`, `0.0` or `false`;
- warnings and exceptions point at the line that called the function, and
  a callback it calls shows as `[internal function]` in stack traces.

A function without a handler isn't declared, so `function_exists()`
reports what nphp can actually run. A method without a handler stops the
script with "not supported yet".

A handler gets a `NativeContext`: its arguments, output, warnings
(`report_warning()` adds the "func(): " prefix), calling PHP callables,
`__toString()`, creating objects, constants, INI settings and per-request
state. An error is a `NativeError`: an exception to throw, or an error
from PHP code the handler called, which the engine carries on with.
