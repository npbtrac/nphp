# The compiler and the VM

Running a PHP file takes three steps:

```
source ──► parser ──► syntax tree ──► compiler ──► bytecode ──► VM ──► output
         (nphp_syntax)              (nphp_compiler)           (nphp_vm)
```

The **compiler** turns the syntax tree into **bytecode**: a flat list of
small instructions. The **VM** (virtual machine) is a loop that runs them
one by one. PHP's own engine works the same way: its bytecode is called
"opcodes", and OPcache is a cache of them.

`nphp run file.php` does all three steps. See
[05-test-harness.md](05-test-harness.md) for how its results are compared
with real PHP.

## Bytecode

`crates/nphp_compiler/src/bytecode.rs`. This statement:

```php
echo $a + 1;
```

compiles to two instructions:

```
Binary  { Add, Variable(0), Constant(0) -> Temporary(0) }
Echo    { Temporary(0) }
```

An instruction reads from three kinds of places:

- **variables** (`$a`): each variable name a function uses gets a
  numbered slot, so the VM doesn't look names up while running (php-src
  calls these "compiled variables");
- **temporaries**: numbered slots for in-between results, like `$a + 1`
  before it is echoed;
- **constants**: the function's literals (`1`, `"text"`), stored once in
  a pool.

`if`, loops, `&&`, `?:` and `switch` become jumps: "go to instruction
12", or "go to instruction 12 if this value is false".

**Design rule: bytecode is plain data.** It holds no PHP values from a
running script and no reference-counted pointers, only numbers, bytes and
instructions. That makes it safe to share between threads (the web server
step will share one bytecode cache between workers) and possible to save
to a file and load again later (for CGI and shared hosting). The VM turns
the constant pool into runtime values when a function starts.

## The compiler

`crates/nphp_compiler/src/script_compiler.rs` walks the syntax tree once:

- an expression compiles to an *operand*, the place its value will be;
- a jump whose target isn't known yet (the end of a loop, for example) is
  written with a placeholder and patched when the target is reached;
- `break 2` and `continue` keep a stack of the loops they are inside.

PHP checks some rules while compiling rather than while parsing, such as
`'break' not in the 'loop' or 'switch' context`. These are reported with
PHP's exact message, as a fatal error, before anything runs.

Some details copied from PHP:

- `$a > $b` is computed as `$b < $a`, after evaluating `$a` first;
- a variable passed to a function is read when it is passed, so
  `f($i++, $i)` sees the new `$i`;
- an operator reads its variables when it runs, so `$a + $a++` gives the
  same result as in PHP.

The compiler doesn't cover the whole language yet; Epic 4 adds it slice
by slice. Code it can't compile stops with "not supported yet" (exit code
3), never with a wrong result.

## The VM

`crates/nphp_vm/src/script_runner.rs` keeps one **frame** per running
function: its variable slots, temporaries and constants. It runs
instructions in order and follows jumps, until the function returns, the
script calls `exit`, or an exception nobody catches stops it.

`value_operation.rs` implements PHP's operators on the values from
`nphp_runtime` (see [06-runtime.md](06-runtime.md)). It follows php-src's
`zend_operators.c` for PHP 8.5:

- `"5" + 3` is 8; `"5 apples" + 3` is 8 with the warning "A non-numeric
  value encountered"; `"apples" + 3` throws
  `TypeError: Unsupported operand types: string + int`;
- `%`, `<<`, `>>`, `&`, `|`, `^` and `~` work on ints, and a float with a
  fraction gives the deprecation "Implicit conversion from float 1.5 to int
  loses precision";
- `&`, `|`, `^` and `~` on two strings work byte by byte;
- an int result that overflows becomes a float; `/` gives an int when the
  division is exact;
- `++`/`--` follow PHP 8.3+, with "Increment on type bool has no effect"
  and the other warnings and deprecations, and Perl-style string increment
  (`"Az"` becomes `"Ba"`).

**Messages.** Warnings are printed right after the operation that raised
them, in PHP's format:

```

Warning: Undefined variable $x in /path/file.php on line 3
```

An uncaught error ends the script with exit code 255:

```

Fatal error: Uncaught DivisionByZeroError: Division by zero in /path/file.php:2
Stack trace:
#0 {main}
  thrown in /path/file.php on line 2
```

`@` hides warnings. `nphp run` takes PHP's `-d name=value` options, and
the VM follows `precision`, `serialize_precision`, `error_reporting`,
`display_errors` and `fatal_error_backtraces`.

**Built-ins.** The standard library is roadmap step 3. The VM already
has the core constants (`PHP_EOL`, `PHP_INT_MAX`, `E_ALL`, ...) and
`var_dump()`, because nearly every php-src test uses it to show results.

## Progress on Epic 4

| Slice | Status |
|---|---|
| Expressions, `echo`, variables, control flow | done |
| Functions | next |
| Arrays and `foreach` | |
| String interpolation, heredoc, nowdoc | |
| `include`/`require`, namespaces | |
| Classes and the rest of the object model | |
| Closures, arrow functions, first-class callables | |
| Exceptions and `finally` | |
| Types, coercion, `strict_types` | |
| Warnings, error handlers, shutdown functions, output buffering | |
| Generators | |
| Dynamic features (`eval`, `$$var`, `extract`, autoloading) | |
| PHP 8.5 additions (`\|>`, `clone` with changes, `#[\NoDiscard]`) | |
| Fibers | |
| Compile-time errors | started (`break`/`continue`) |

php-src tests that pass: 65 of the 5,553 `Zend/tests` and `tests/lang`
tests that run (from 5 before the VM). Most of the rest use something a
later slice adds. Of the tests that run but fail, most need standard
library functions, or are compile-time errors and parse errors that PHP
words differently.
