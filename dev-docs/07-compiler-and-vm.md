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

Paths are part of that rule: `__FILE__` and `__DIR__` compile to an
instruction (`FetchUnitPath`) that asks the VM where the unit was loaded
from, so a compiled file can run from another folder. A unit test checks
that the same file compiled under two different paths gives identical
bytecode. (Later, a whole site will be compiled ahead of time into one
bundle; see issue #20.)

## The compiler

`crates/nphp_compiler/src/script_compiler.rs` walks the syntax tree once:

- an expression compiles to an *operand*, the place its value will be;
- a jump whose target isn't known yet (the end of a loop, for example) is
  written with a placeholder and patched when the target is reached;
- `break 2` and `continue` keep a stack of the loops they are inside.
- `goto` is resolved when its function ends (the label may come later),
  as php-src does in pass two: it first frees what each loop around it
  holds (a `foreach` iterator, a `switch` subject), then jumps; the frees
  for loops it doesn't leave become no-ops, and the jump goes through the
  `finally` blocks of the `try` statements it leaves. PHP's errors ("'goto'
  into loop or switch statement is disallowed", "jump into a finally block
  is disallowed", ...) are reported the same way.
- in `function &f()`, `return $variable;` compiles to `ReturnReference`:
  the call hands back its value, and the VM keeps the reference aside
  (`returned_reference`) for `$a = &f()` (`ReferenceSource::CallResult`)
  and for writes through an `ArrayAccess` object whose `offsetGet()`
  returns by reference (`$record['extra']['key'] = 1`).

PHP checks some rules while compiling rather than while parsing, such as
`'break' not in the 'loop' or 'switch' context`. These are reported with
PHP's exact message, as a fatal error, before anything runs.

Some details copied from PHP:

- `$a > $b` is computed as `$b < $a`, after evaluating `$a` first;
- a variable passed to a function is read when it is passed, so
  `f($i++, $i)` sees the new `$i`;
- top-level functions are declared before the script starts, so they can
  be called before their declaration; a function inside an `if` or
  another function is declared when that code runs;
- an operator reads its variables when it runs, so `$a + $a++` gives the
  same result as in PHP.

The compiler doesn't cover the whole language yet; Epic 4 adds it slice
by slice. Code it can't compile stops with "not supported yet" (exit code
3), never with a wrong result.

## The VM

`crates/nphp_vm/src/script_runner.rs` keeps a stack of **frames**, one
per running function: its variable slots, temporaries and constants. It
runs the top frame's instructions in order and follows jumps. The call
stack is data, not Rust recursion, so deep PHP recursion (100,000 calls
and more) can't overflow the Rust stack.

**Temporaries are freed after their last read**, as php-src frees a
`TMP_VAR` when it uses it, so an object in a temporary doesn't outlive
the expression (its destructor runs then, and the cycle collector doesn't
see a stale reference). For each function the VM builds a release table
once (`build_release_table`): a temporary read at exactly one place is
emptied after that instruction runs, unless the read is in a loop that
doesn't set the temporary again. `Instruction::visit_read_temporaries`
lists every variant's reads, so a new instruction can't be forgotten.

**Calls** take three steps, as in PHP:

1. `InitCall` finds the function by name, so "Call to undefined function"
   is thrown before the arguments are evaluated;
2. `SendValue`, `SendVariable` and `SendSpread` pass the arguments, by
   position or by name. A variable passed to a `&$x` parameter is turned
   into a reference, so the function changes the caller's variable;
3. `DoCall` creates the new frame. It fills the parameters, collects
   extra arguments into a variadic `...$rest`, and checks for missing
   ones ("Too few arguments to function f(), 1 passed in ... and exactly 2
   expected").

A function's opening code computes the default value of each optional
parameter that wasn't passed. `static $x` and `global $x` bind the local
variable to a shared reference cell: one cell per static variable, and
the global variable's own cell.

When an exception isn't caught, the VM prints PHP's stack trace, with
each call's line and arguments (`#0 /path/file.php(12): divide(10, 0)`).
Strings are cut to 15 characters, as with PHP's
`zend.exception_string_param_max_len`.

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

**Arrays.** Reading `$a['x'][0]` is one `FetchDimension` per `[...]`,
each with PHP's warnings ("Undefined array key", "Trying to access array
offset on null"), or none inside `isset()` and `??`. Writing goes
through an *element path*: the variable plus its keys, `$a['x'][0][]`.
The VM walks the path once (`element_access.rs`), creating arrays on the
way (a null or unset `$a` becomes an array, `false` too with a
deprecation), and then assigns, applies `.=` or `++`, unsets, or takes a
reference at the end. Strings use the same path for byte offsets
(`$s[1] = 'x'`), with PHP's rules for negative offsets, padding and
errors.

References (`$b = &$a`, `$r = &$a['x']`, `[&$x]`, `&$param`) make the
variable or element hold a shared cell (see
[06-runtime.md](06-runtime.md)). Assigning through any name updates the
cell, and `unset()` only unbinds one name.

**Strings.** The parser already decodes escapes (`\n`, `\x41`,
`\u{1F600}`) and heredoc indentation. An interpolated string such as
`"Hi $name, you have {$count} items"` compiles to its parts: literal text,
and expressions that are each converted to a string right after they are
evaluated, as PHP's "rope" instructions do. `BuildString` then joins
them. A nowdoc is a plain string. `"${var}"` and `"${expr}"` give PHP
8.2+'s compile-time deprecations.

**Files and `include`.** Each file compiles to its own self-contained
unit; compiling one file never looks at another. `include` and `require`
find the file as PHP does: an absolute path as it is, `./` and `../`
from the current directory, other paths in each `include_path` folder and
then in the including file's own folder. The VM compiles the file and
runs its top level in a new frame. Included code uses the includer's
variables, even inside a function: they move to the new frame while it
runs, and each of the unit's variable slots is linked by name to the
includer's variable. When the file returns, the variables move back,
with any new ones it created. Every function and frame knows which file
it came from, so `__FILE__`, warnings and stack traces (including
`include('/path/file.php')` entries) name the right file. `_once`
remembers every file already included.

**Namespaces.** The compiler follows `namespace` and `use` statements in
file order. A function or constant declared in `namespace App` gets the
full name `App\name`. A name used there resolves as in PHP:

- `\name` is global;
- `Sub\name` is `App\Sub\name`, unless `Sub` was imported with `use`;
- an unqualified function or constant uses its `use function` or
  `use const` import if there is one. Otherwise it is `App\name`, with a
  fallback to the global `name` when that doesn't exist (so `strlen()`
  works in any namespace).

The fallback is resolved when the code runs, as in PHP. Constants
declared with `const` are kept by the VM. Their namespace part is
case-insensitive, and redefining one warns. The compile errors and
warnings for misplaced `namespace` statements and conflicting `use`
imports are php-src's.

**`foreach`.** By value, the loop walks a snapshot of the array:
copy-on-write makes that free, and later changes to the variable don't
affect it. By reference, it walks the live array, so elements added
during the loop are visited too. While it does, the array keeps element
positions stable when elements are removed, as php-src's hash iterators
do. Each element becomes a reference bound to the loop variable, which is
why the last element stays bound after the loop (`var_dump` shows it
with `&`).

**Classes and objects.** A class compiles to a description of its
constants, properties and methods. Methods are ordinary compiled
functions; each class constant and property default is a small
*initializer* function, run the first time the value is needed (as
php-src evaluates them when a class is first used). When a class is
declared, the VM *links* it (`script_runner/class_registry.rs`): it
resolves what the class inherits from its parent and interfaces once,
with PHP's checks ("Cannot override final method", "Access level to
B::f() must be public", "Class B contains 1 abstract method ..."). As in
PHP, a top-level class that implements no interface is declared before
the file runs when its parent already exists, so code above it can use
it; other classes are declared when their statement runs.

An object keeps its properties in a table keyed like php-src's: `name`
for public, `\0*\0name` for protected and `\0Class\0name` for private
properties, which is how `var_dump` knows what to print. Property access
follows php-src's visibility rules, including a parent's private
property being invisible (dynamic) in a child, the deprecation for
creating dynamic properties, and `#[AllowDynamicProperties]`.
`self`, `parent` and `static` (late static binding) come from each
frame's class scope and called class.

Magic methods (`__get`, `__set`, `__isset`, `__unset`, `__call`,
`__callStatic`, `__toString`, `__clone`), destructors and initializers
are PHP code that runs in the middle of an instruction. The VM runs such
a *nested call* to completion: it puts the running frame back on the
stack (so stack traces show it), pushes the callee marked as a call
boundary, and runs the frame loop until the callee returns. A guard
stops `__get('x')` from calling itself again when it reads `$this->x`.

Destructors run when an object's last handle goes away (the runtime
queues it, the VM runs it after the instruction). Temporaries that hold
an object are moved out when they are used, so `$a = new A; $a = null;`
and `new A;` destroy the object right away, as in PHP. When the script
ends (or calls `exit`), the VM follows php-src's shutdown order: global
variables holding the only handle of an object (last first), then every
object still alive by id, then the remaining globals and static
properties.

**Traits** are copied into each class that uses them when the class is
linked. The class becomes the declaring class of the trait's methods and
properties, so `self`, `__CLASS__` and private access refer to it, and
each using class has its own static properties and `static` variables
(an inherited method still shares them with its parent, as in PHP 8.1+).
`insteadof` and `as` (aliases and visibility changes) are applied first,
and two traits giving a method of the same name is PHP's "Trait method
... has not been applied ... because of collision" error.

**Enums** are classes whose cases are class constants. A case's object
(with `name`, and `value` for a backed enum, compared only by identity)
is created the first time the case is used, each case on its own, as
php-src evaluates the case's constant, so object ids are PHP's. A backed
enum's first constant read, `from()` or `tryFrom()` creates all its
cases, in order, and checks the backing values ("Duplicate value in enum
...", "Enum case type string does not match enum backing type int"),
again on each use until they pass. `cases()`, `from()` and
`tryFrom()` are built-in methods, with PHP's argument coercion and
errors. Enums implement `UnitEnum` (and `BackedEnum`), can't be created
with `new` or cloned, and their properties are readonly.

**Anonymous classes** (`new class(...) extends A {}`) are declared the
first time the expression runs. As in PHP, the name ends with where the
class was declared (`class@anonymous`, a NUL byte, then
`/path/file.php:3$0`); messages and `var_dump` show the part before the
NUL. The path is added by the VM, so the bytecode stays path-free.

**Constructor promotion** (`__construct(public $x)`) declares the
property and copies the parameter into it before the body runs.
`#[\Override]` is checked when a class is linked. `match` compares with
`===` and throws `UnhandledMatchError` when no arm matches.

**Property hooks** (`public $name { get => ...; set { ... } }`) compile
to functions named `$name::get` and `$name::set`, like methods. A
property is *virtual* (it has no storage, so `var_dump` doesn't show it)
when none of its hooks uses `$this->name`; the compiler notes such uses
while compiling the hooks. Reading and writing go through the hooks,
except inside the property's own hooks on the same object, where
`$this->name` is the stored value. `++` and `.=` read with `get` and
write with `set`, and `$o->hooked[] = 1` is PHP's "Indirect modification
... is not allowed". A redeclared property inherits the hooks it doesn't
redeclare, `parent::$name::get()` calls the parent's hook (or reads the
stored value), and abstract hooks (in interfaces and abstract classes)
must be implemented like abstract methods.

**Closures.** `function () use ($a, &$b) {}` compiles to its own
function, and a `MakeClosure` instruction creates the `Closure` object:
it copies the `use` variables (or makes them references), and keeps
`$this` and the class scope unless the closure is `static`. An arrow
function (`fn ($x) => $x + $y`) captures, by value, every outer variable
its body uses; the compiler finds them by compiling the body first. Each
closure object has its own `static` variables. A closure is named after
where it was written, as in PHP 8.4: `{closure:/path/file.php:3}`, or
`{closure:A::m():3}` inside a method; the VM adds the file path, so the
bytecode stays path-free.

`$callable(...)` calls a closure, a function name, `'A::m'`,
`[$object, 'm']`, `['A', 'm']` or an object with `__invoke`, with PHP's
errors ("Value of type int is not callable"). `f(...)`, `$o->m(...)` and
`A::m(...)` turn the call being prepared into a closure instead of making
it. `Closure::bind()`, `bindTo()`, `call()`, `fromCallable()` and
`__invoke()` are built in, with PHP's warnings for bindings that aren't
allowed, and `var_dump` shows a closure the way PHP does (name, file,
line, captured variables, `$this`, parameters).

**Exceptions.** Every error the VM raises is a real exception object of
PHP's classes (`Error`, `TypeError`, `DivisionByZeroError`, ...), so PHP
code can catch it. `Throwable`, `Exception`, `Error`, `ErrorException`,
the `Error` subclasses and the SPL exceptions (`LogicException`,
`RuntimeException`, ...) are built in, with PHP's properties (in PHP's
order, so `var_dump` matches) and methods. A new exception records where
it was created: file, line and the stack trace that `getTrace()`
returns.

Each `try` statement becomes a region in its function's table: where the
`try` block, the `catch` clauses and the `finally` block start and end.
When an exception is thrown, the VM looks for the innermost region
around the instruction: a `catch` (whose `CatchException` instructions
test the class, and `Rethrow` passes it on when none matches) or a
`finally` block to run first. Without one the function is left and the
search goes on in its caller; a call run in the middle of an instruction
(a magic method, a destructor) hands the exception back to the
instruction that made it. Leaving a `try` or `catch` block through its
`finally` block (at its end, or with `return`, `break`, `continue` or
`goto`)
records what to do next, and the `FinallyEnd` instruction does it (or
the next outer `finally` block runs first). An exception thrown in a
`finally` block gets the pending one as its previous exception, as in
PHP. An uncaught exception prints its `__toString()` (the class's own
when it has one); the locals of the functions left are destroyed first,
and the global objects after the message.

**Types.** A type written in the source (`?int`, `A|B`, `(A&B)|null`,
`static`) compiles to a `TypeDecl`: a mask of built-in types and a list
of classes, with PHP's checks on the written type ("Duplicate type int is
redundant", `void` in a union, ...). `self` and `parent` stay as written
and are resolved when the code runs, so a trait's `self` is the class
using it. The VM checks arguments when a call starts (the `TypeError` is
raised inside the callee, at the parameter's line, "called in" the
caller's file and line), return values at `return`, and values stored in
typed properties, static properties and typed class constants.

In weak mode a scalar is converted to fit, as php-src's
`zend_verify_weak_scalar_type_hint` does: int, then float, then string,
then bool, with the deprecations for conversions that lose precision. A
file's `declare(strict_types=1)` (valid only as its first statement)
makes the calls it makes and the values its functions return strict:
only an int may become a float.

A typed property without a default starts *uninitialized*: its slot in
the property table holds `PhpValue::Uninitialized`, which keeps its
place (so `var_dump` prints `uninitialized(int)` where PHP does) and is
never handed to code; reading it is "must not be accessed before
initialization". `unset()` makes a typed property uninitialized again.

**Readonly and asymmetric visibility.** A readonly property can be set
once, from its class (a public one is implicitly `protected(set)`, as in
PHP 8.4), and again in `__clone`. `$o->p[] = 1` on one is "Cannot
indirectly modify readonly property". `public private(set)` limits who
writes a property. A `readonly class` makes every property readonly and
forbids dynamic properties.

Not supported yet: hooks that return by reference, `foreach` over an
object with hooked properties, and `foreach` by reference over an
object. They stop with "not supported yet". Method signature
compatibility (`Declaration of B::f() must be compatible with A::f()`)
comes with the compile-time errors slice.

**Generators.** The parser marks a function whose body uses `yield` (as
php-src's does), so the compiler knows before compiling the body.
Calling a generator function binds its arguments into a frame but
doesn't run it: the frame goes into a new `Generator` object. Resuming
the generator (`current()`, `next()`, `send()`, `throw()`, `foreach`)
runs the frame as a nested call until a `Yield` instruction stops it;
the frame then goes back into the object with the key and value. Since
frames are plain values, generators need no stack switching. `yield
from` delegates to an array, an `Iterator` or another generator: while
the delegate has values, resuming advances the delegate instead of the
frame. A chain of generators delegating to each other is resumed
without nesting (as php-src's `zend_generator_get_current()` finds the
leaf): the chain is walked down in a list to the innermost generator,
only its frame runs, and what it gives (a value, its return value or an
exception) is handed up the list in a loop, so `yield from` chains of
any depth use a fixed amount of native stack. A suspended generator that
is destroyed runs the `finally` blocks around its `yield`; like php-src,
it first lets go of the generator it delegates to, so the innermost
`finally` runs first (again with a list, not nested calls).

`foreach` over an object that implements `Iterator` calls its methods;
an `IteratorAggregate` gives its iterator first. `Traversable`,
`Iterator`, `IteratorAggregate`, `ArrayAccess` and `Countable` are
built in. A `foreach` releases its iterator when it ends, also through
`break`, so an object it holds is destroyed then, as in PHP. `[...$o]`
and `f(...$o)` iterate a `Traversable` the same way: an int key is the
next element or positional argument, a string key a named one.

**Objects used as arrays.** `$o[$k]` on an `ArrayAccess` object calls its
methods, as PHP's standard object handlers do
(`script_runner/array_access_operation.rs`):

| Code | Calls |
|---|---|
| `$o[$k]`, `[$a, $b] = $o` | `offsetGet($k)` |
| `isset($o[$k])` | `offsetExists($k)` |
| `empty($o[$k])`, `$o[$k] ?? $d` | `offsetExists($k)`, then `offsetGet($k)` when true |
| `$o[$k] = $v`, `$o[] = $v` | `offsetSet($k, $v)`, `offsetSet(null, $v)` |
| `$o[$k] .= $v` | `offsetGet($k)`, then `offsetSet($k, ...)` |
| `unset($o[$k])` | `offsetUnset($k)` |
| `$o[$k]++`, `$o[$k][] = $v`, `&$o[$k]` | `offsetGet($k)`; the change is made to what it returned |

In the last row PHP notes "Indirect modification of overloaded element
of C has no effect" unless `offsetGet()` returned an object (whose own
`ArrayAccess` then takes the rest of the path). The element-path walk
(`element_access.rs`) stops at an object and hands the rest of the path
to the runner, which can call methods. `isset()` and `empty()` mark the
element read they end with (`FetchMode::IssetCheck`,
`FetchMode::EmptyCheck`), so it knows which methods to call. Any other
object throws "Cannot use object of type C as array". `count($o)` calls
`count()` on a `Countable`.

**Dynamic code.** `$$name` finds a variable by name when the code runs:
a read looks the name up in the frame's variables; a write first binds a
hidden slot (one the compiler made for that write) to the named variable
as a reference, so the write itself is an ordinary variable write. The
hidden slot is unset when the write ends, so the variable doesn't stay a
reference.

`$GLOBALS` follows PHP 8.1+: `$GLOBALS['x']` is the global variable `$x`
from any scope (functions, methods, closures, included files), compiled
like `$$name` with a lookup in the global scope (`is_global_lookup`):
reading, writing, `++`, `??=`, `=&`, `unset()`, `isset()`, `foreach` by
reference and passing it by reference all work, and a missing one is
"Undefined global variable $x". An argument `$GLOBALS['x']` creates the
global variable only when the parameter takes a reference
(`JumpIfSendByValue`, like php-src's `FETCH_FUNC_ARG`). `$GLOBALS` itself
is read-only: reading it gives a copy of the global variables
(`FetchGlobalsArray`, php-src's `zend_proptable_to_symtable()`), and
writing to it is PHP's compile error ("$GLOBALS can only be modified
using the $GLOBALS[$name] = $value syntax", "Cannot append to
$GLOBALS", "Cannot acquire reference to $GLOBALS").

`eval()` compiles its code as a unit of its own, named like PHP's
`/path/file.php(3) : eval()'d code`, and runs it with the current
variables, as `include` does; a syntax error in it is a `ParseError`.

The engine's functions for dynamic code are built in: `compact()`,
`extract()`, `get_defined_vars()`, `func_get_args()`, `call_user_func()`,
`is_callable()`, the `*_exists()` functions, `get_class()`, `is_a()`,
`get_object_vars()`, `get_class_methods()`, `class_alias()`, `define()`,
`constant()`, `gettype()` and SPL's autoloading. When code uses a class
that isn't declared (`new`, `A::`, `extends`, `implements`, `use`,
`class_exists()`), the `spl_autoload_register()` callbacks run, in
order, until one declares it.

**Saving compiled units.** `nphp_compiler::unit_file` saves a compiled
unit to bytes and loads it back. The bytes start with a header that
records what the unit was compiled with (the format version, the nphp
version and the PHP version), and a unit whose header doesn't match is
refused; truncated or corrupt bytes are an error, never a panic. The
code for every bytecode type is generated from `bytecode.rs` by
`tools/generate_unit_codec.py` (run it after changing the bytecode; a
type it hasn't seen is a compile error). `nphp run --unit-round-trip`
compiles each file (and `eval` code) under a made-up path, saves and
loads the unit, then runs the loaded unit at its real path, and CI runs
every test in the pass list that way: they all give the same result, so
the bytecode holds no file paths and loses nothing when saved. The
bundle format (#20) builds on this.

**Compile-time errors.** A method that overrides another (from the
parent class, an interface, or a trait's abstract method) is checked
when its class is linked, as php-src's
`zend_do_perform_implementation_check` does: no more required
parameters, at least as many parameters, the same by-reference ones,
contravariant parameter types and a covariant return type. The error
shows both declarations the way PHP writes them (types with `self`
resolved, defaults such as `1`, `'text'`, `null`, `[]`, `Foo\BAR`). A
type naming a class that isn't declared yet can't be compared, so that
check is skipped rather than reported. The engine's interfaces
(`Traversable`, `Iterator`, `IteratorAggregate`, `ArrayAccess`,
`Countable`, `Serializable`, `Stringable`, `UnitEnum`, `BackedEnum`) are
declared from their own stub (`crates/nphp_vm/src/engine.stub.php`,
written by `tools/generate_engine_stub.sh` from PHP's reflection) before
any extension, so they have their abstract methods: `class A implements
ArrayAccess {}` is PHP's "Class A contains 4 abstract methods ..." error,
and `ReflectionClass` shows them. Stubs mark a tentative return type
(PHP 8.1+) with `/** @tentative-return-type */`, as php-src's stubs do:
an override whose return type is missing or incompatible gets the
deprecation "Return type of A::current() should either be compatible
with Iterator::current(): mixed, or the #[\ReturnTypeWillChange]
attribute should be used to temporarily suppress the notice" (none with
that attribute), a tentative type isn't checked when a built-in method
returns, and reflection shows it as `getTentativeReturnType()`. A class
using `Serializable` without `__serialize()` and `__unserialize()` gets
PHP 8.1's deprecation. Typed class constants keep a
compatible type when redeclared, `#[\Override]` on a property needs a
parent or interface property, and magic methods follow PHP's signature
rules (argument counts, static or not, declared types). Some errors
PHP's parser finds (duplicate modifiers) are reported as its fatal
errors, without a stack trace; `f() = 1` is "Can't use function return
value in write context". `var_dump` shows `__debugInfo()`'s array.

**Fibers.** A fiber runs its function as a nested call, like a
generator. Since frames are plain values on the VM's own stack,
suspending needs no stack switching: `Fiber::suspend()` stops the run,
and the frames above the fiber's base (its function and everything it
called) move into the `Fiber` object; resuming puts them back, with the
value as the result of the `suspend()` call. A destroyed suspended fiber
is unwound by an exception no `catch` takes, which runs its `finally`
blocks (php-src's "graceful exit"). The one limit: a fiber can't be
suspended from inside a call the VM makes in the middle of an
instruction (a magic method, a callback a built-in calls, a generator
resumed by a method), since that call's caller is on the Rust stack; it
stops with "not supported yet". A fiber started or resumed inside
another one runs nested in that one's run: when less than 1 MiB of
native stack is left, it runs on a new 16 MiB stack segment (php-src
gives each fiber its own C stack), and nesting more than 10,000 fibers
throws PHP's "Maximum call stack size" `Error`. Like php-src, a started
fiber holds a 16 KiB VM stack page until it ends, which counts in
`memory_get_usage()` and against `memory_limit`; its native stack
doesn't.

**Lazy objects** (PHP 8.4, made through `ReflectionClass`) live in
`lazy_object_operation.rs`, after php-src's `zend_lazy_objects.c`. A
lazy object's state (`LazyState` on the object) holds its initializer
and the table keys of the properties that are still lazy; those are
uninitialized in its property table, so declaration order is kept and
`var_dump` shows the typed ones as `uninitialized(int)`. The property
paths (read, write, `isset`, `unset`, the roots of `$o->p[...]` and
`$o->p++`) initialize the object when they reach a lazy property, or
when they fall through to "undefined" after `__get`/`__set` (which win,
as in PHP); `foreach`, `get_object_vars()`, `clone`, `==`,
`serialize()`, `json_encode()` and `var_export()` initialize it first,
while `var_dump()` and `(array)` don't. A ghost gets its defaults, then
its initializer runs on it; if that throws, the object goes back to how
it was. A proxy's factory returns the instance it then forwards every
property access to (checked as php-src checks it). Neither an
uninitialized lazy object nor a proxy runs its own destructor.

**PHP 8.5 additions.** `$value |> $callable` evaluates the value first
and calls the callable with it as the only argument (`|> f(...)` calls
`f` directly). `clone($object, ['p' => $v])` clones, then sets the
properties on the copy as `__clone` would, so readonly ones may change
once; a non-object is a `TypeError`. `#[\NoDiscard]` makes a call whose
result is dropped warn (unless it is cast with `(void)`), and
`#[\Deprecated]` (PHP 8.4) raises the deprecation for functions,
methods, closures and class constants. Static closures and `f(...)` are
allowed in constant expressions. The `(array)` and `(object)` casts are
built in.

**Errors, shutdown and output.** Every warning, notice and deprecation
goes through one place, as in php-src's `php_error_cb`: it is remembered
for `error_get_last()`, handed to the `set_error_handler()` callback
when that one wants the level (a handler returning `false` lets PHP show
it anyway), and shown when `error_reporting` includes it. A handler that
throws makes the exception come from the instruction that raised the
warning. `@` lowers `error_reporting` to the fatal errors while its
expression runs; a `catch` ends the `@` expressions the exception left.
`trigger_error()`, `error_reporting()`, `ini_get()`/`ini_set()` (for
the settings the engine follows), `set_exception_handler()` and PHP
8.5's `get_error_handler()` and `get_exception_handler()` are built in.

Output goes through the `ob_start()` buffers (with their callbacks and
phases) before reaching standard output; displayed errors do too. When
the script ends, PHP's request shutdown runs: the error that stopped the
script is shown, then the `register_shutdown_function()` callbacks run
(also after a fatal error), then the global objects are destroyed (not
after a fatal error), then the buffers are flushed.

**Built-ins.** The standard library is roadmap step 3. The VM already
has the core constants (`PHP_EOL`, `PHP_INT_MAX`, `E_ALL`, ...),
`var_dump()`, because nearly every php-src test uses it to show results,
and `count()`, which PHP compiles to its own instruction.

## Speed of a request

WordPress's front page runs about 360,000 PHP calls (230,000 of them to
built-in functions) and 9 million instructions. What keeps that fast
enough for Site Health's page-cache test (W11: a median response under
600 ms):

- **Compiled files are kept between requests** in a server
  (`crates/nphp_vm/src/unit_cache.rs`, turned on by `nphp -S` and
  `nphp fpm`): a unit is plain data (see Bytecode above), so the next
  request runs the same `Arc<CompiledScript>`, on any worker thread of
  `nphp fpm`. An `include` checks the file's `stat()` (device, inode,
  size, modification and change times to the nanosecond) as OPcache's
  settings say (`opcache.validate_timestamps`, `opcache.revalidate_freq`,
  by default at most every 2 seconds): a changed file is compiled again.
  The cache's size, limits and OPcache API are in
  [10-web-server.md](10-web-server.md#the-bytecode-cache-and-the-opcache-api). What a
  request builds from a unit (its functions, classes, constants, static
  variables) is the request's own, so nothing leaks into the next one
  (`check_server_reuses_compiled_files_without_leaks` in
  `crates/nphp_cli/tests/php_cli_test.rs`). The real path of an included
  file is kept for two minutes, as php-src's realpath cache does
  (`realpath_cache_ttl`). Every server's worker threads (`nphp fpm`,
  `nphp-cgi -b`, `nphp serve`, `nphp -S` with
  `PHP_CLI_SERVER_WORKERS`) share one cache.
  On the command line nothing is cached between runs. Within one run, a
  file included again with the same source, or `eval()` of the same code
  at the same place, runs the unit compiled the first time
  (`reused_unit_map` in `script_runner.rs`): a unit stays alive until the
  request ends (caches are keyed by its address), so a long-running
  script that boots an application again and again (a test runner, a
  queue worker: Laravel reads its `config/*.php` at every boot) grew by
  every copy, 800 KB per Laravel boot. A unit entered again (reused
  here, or a server's cached unit included again in one request) starts
  its top-level `static` variables again, as a unit php-src compiles or
  loads anew does (before, a server's cached file kept them: 1, 2, 3
  where php-fpm gives 1, 1, 1); an
  anonymous class in a reused file is the same class (as with OPcache);
  `eval()`'d code that declares an anonymous class is compiled every
  time, so each is a new class, as in php-src (see
  [Long-running scripts](#long-running-scripts-epic-9-part-b)).
- **Frames are reused** (`script_runner/frame_pool.rs`): a returning
  frame, box and buffers (variables, temporaries, passed parameters,
  `foreach` iterators, trace arguments, pending calls), and the call's
  argument list go back to a pool, emptied in the order dropping the
  frame would release them, and the next call fills them in. Pooled memory doesn't count in
  `memory_get_usage()`, so a call leaves the numbers as they were.
- **Calls do less**: a function handle is an `Rc` of its unit (no atomic
  count on every call), a call's name is shared with the constant it
  comes from, the "Class::method" label is built only for a message,
  arguments whose value has exactly a type the parameter lists skip the
  type check, the engine's name tables (functions, classes, methods,
  properties, array keys) use a fast hash (`nphp_runtime::fast_hash`,
  rustc's "Fx" hash) instead of SipHash, and the allocation counter
  updates its counts without locked instructions.
- **More instructions run in the fast loop** (`run_fast_instruction_items`,
  for the cases that can't warn, throw or release anything): sending a
  by-value argument, `$array[key]` on an existing key, `isset($var)`,
  `!`, `(bool)`, `$this`, and the jump over a passed optional parameter's
  default.

Measured on the reference WordPress (front page, a warm worker, one
request at a time, CPU time per request): 1.13 s before (every file
compiled on every request), 0.77 s with the unit cache, 0.55 s with the
rest; `php -n` takes 0.04 s (no OPcache). The time is now spread over the
whole interpreter: the next steps are those of roadmap step 7 (inline
caches, fewer and cheaper instructions per call).

### The hot paths (epic 8, part 3a)

A sampling profile of a busy `nphp serve` worker on the WordPress front
page (and on Laravel's welcome page) showed no single hot spot: the
time was in the frame loop, the call path (about 490,000 calls a
request, 320,000 of them to built-in functions) and the slow path of
instructions the fast loop didn't take (3.7 million of 7 million). What
changed, in order of payoff:

- **Each function's call data is found without hashing**: a request
  makes a `FunctionCache` per function at its first call (its
  constants as runtime values, its release table, its extension), and
  the unit notes it by function index. The release table is derived from
  the bytecode only, so `CompiledFunction::read_release_table()` makes
  it once for every request and worker (a `OnceLock` not saved in unit
  files).
- **A call site keeps the function it found** (`InitCall`), as php-src's
  run-time cache does: functions are never removed, and php-src keeps
  the global fallback of a namespaced call too.
- **Finished frames are kept whole** in the pool, emptied in the order
  dropping them released their values, instead of moving their buffers
  into a new 528-byte frame and the frame into a box on every call.
- **Type checks don't build messages**: a typed property write and a
  return type check accept a value of a type the declaration names
  exactly before making any text, and an object notes its class's
  number so finding its class doesn't hash its name.
- **More of the slow path is fast**: assignments of any value but a
  reference, the next element of `foreach` by value over an array, `.`
  of strings and ints, `===`/`!==` of strings, and `isset()`/`empty()`
  of an element run in the fast loop (releasing what they read last
  when it is a scalar or a string); the frame loop doesn't enter the
  fast loop for an instruction it has no case for; the check for user
  streams waiting to close is one flag; warnings are flushed only when
  there are some.
- **Fewer copies on the way**: `global $x` remembers each name's global
  slot, `call_user_func()` builds its stack trace entry only when it is
  shown, a call hands its result on without unwrapping it, and
  `getenv('NAME')` finds one variable instead of copying the whole
  environment (Laravel's `env()`).

`tools/run_benchmarks.py --nphp target/release/nphp` times the scripts
in `tools/benchmarks/` with nphp and `php -n` (median CPU time) and
checks both print the same.

Before and after, on this machine (12 cores, loaded by other work; the
release build of `epic-8-server` against this one, runs interleaved):

| Measure | Before | After |
|---|---|---|
| WordPress front page, `ref.sh fpm nphp` (behind nginx, 50 requests, two rounds) | median 594 / 593 ms, p90 640 / 647 ms; W11 fails | median 493 / 495 ms, p90 515 / 553 ms; 12 of 12 pass |
| WordPress front page, `ref.sh serve` (50 requests) | median 595 ms, p90 630 ms | median 501 ms, p90 529 ms |
| WordPress front page with 10 long posts, `nphp serve`, one worker, CPU per request | 830 ms | 690-695 ms |
| Laravel 13 welcome page, `nphp serve`, one worker (50 requests) | median 152 ms, CPU 140 ms | median 120-124 ms, CPU 110 ms |

| `tools/benchmarks/` (median CPU of 5 runs) | Before | After | `php -n` |
|---|---|---|---|
| `array_access` | 0.274 s | 0.200 s | 0.051 s |
| `call_builtin_function` | 1.406 s | 1.069 s | 0.078 s |
| `call_callback` | 1.146 s | 0.900 s | 0.055 s |
| `call_method` | 2.687 s | 1.624 s | 0.075 s |
| `call_user_function` | 0.814 s | 0.632 s | 0.041 s |
| `string_build` | 0.924 s | 0.888 s | 0.116 s |

A call still costs nphp about 300 ns (php-src: 20 ns), and each slow
instruction goes through the frame loop's bookkeeping. The next large
steps: a frame-free path for built-in functions whose arguments need no
default (a third of all instructions on the WordPress front page
belong to built-in calls), property access through per-instruction
caches (slots, not hash tables, for declared properties), a cached hash
in `PhpString` for array keys, keeping the built-in classes of a worker
between requests (5 ms of every request, and part of the 12% Laravel
spends freeing the request), and OPcache's inheritance cache for
Laravel's class linking (about 18% of its welcome page).

## Long-running scripts (epic 9, part B)

A queue worker, a test runner or a long CLI script runs one request for
hours, so whatever a loop leaves behind must be freed while it runs.
Epic 9 checked it with loops of millions of iterations making cyclic
garbage of every shape, Laravel's `artisan queue:work` and the Laravel
test app's suite repeated 41 times (2,050 tests in one PHPUnit run), each
compared with php (results in
[10-web-server.md](10-web-server.md#part-b-of-epic-9-december-2026)).
What grew, and what changed:

- **Cycles through a generator, a fiber, `SplObjectStorage` or a
  `WeakMap` were never collected**: their payloads didn't show the cycle
  collector what they hold (`ObjectPayload::visit_held_values()`, php-src's
  `get_gc` handlers), so a generator whose closure captured the object
  holding it (`$this->items = $this->generate()` with a `use`) stayed
  until the request ended: 1.7 KB per cycle, past `memory_limit` within
  200,000. They do now, as php-src's `zend_generator_get_gc`,
  `zend_fiber_object_gc`, `spl_object_storage_get_gc` and
  `zend_weakmap_get_gc` do: a suspended generator's or fiber's frames
  (`CallFrame::visit_held_frame_values()`: variables, temporaries,
  `$this`, the caught exception), its current key and value, its return
  value and its `yield from` delegate; the fiber's function and the
  arguments of the `Fiber::suspend()` it waits in; the storage's objects
  and their data; the map's values (its keys are weak). A running
  generator's or fiber's frame is on the engine's stack, not in the
  payload, and keeps what it holds alive, as in php-src.
- **Garbage freed by its destructors wasn't counted**: a generator's
  destructor closes its frame, which breaks its cycle, so reference
  counting frees the garbage during the collection and the passes
  counted none; php-src's threshold adjustment (`gc_adjust_threshold()`)
  then saw collections that freed nothing and raised the threshold by
  10,000 roots after each, so garbage piled up between ever rarer
  collections (over 30 MB within 80,000 two-generator cycles, and
  growing). The automatic collection now gives the threshold adjustment
  the objects freed while it ran (`run_requested_collection()`), and the
  threshold stays where php-src's does; `gc_collect_cycles()` still
  returns the passes' count, which is php-src's (`gc_028.phpt`,
  `bug76427.phpt`: a first try counted the freed objects there too, and
  those tests caught it).
- **Included files and `eval()`'d code**: see the bytecode cache above.

`tests/differential_run/language_class/cycle_collection_long_run.php`
(every shape freed by `gc_collect_cycles()`, and 60,000 of each left to
the automatic collection: collected, bounded, flat, the threshold kept)
and `language_include/repeated_include_memory.php` hold these, with
php's answers.

Two differences found on the way are left as they are: a closure written
outside a class shares its `static` variables with the other closures
made from the same code (php-src gives each closure object its own), and
those variables are kept until the request ends.

## Progress on Epic 4

| Slice | Status |
|---|---|
| Expressions, `echo`, variables, control flow | done |
| Functions | done |
| Arrays and `foreach` | done |
| String interpolation, heredoc, nowdoc | done |
| `include`/`require`, namespaces | done |
| Classes: the core object model (6a) | done |
| Classes: traits, enums, anonymous classes, promotion, `match` (6b) | done |
| Classes: property hooks (6c) | done |
| Closures, arrow functions, first-class callables | done |
| Exceptions and `finally` | done |
| Types, coercion, `strict_types` | done |
| Warnings, error handlers, shutdown functions, output buffering | done |
| Generators | done |
| Dynamic features (`eval`, `$$var`, `extract`, autoloading) | done |
| PHP 8.5 additions (`\|>`, `clone` with changes, `#[\NoDiscard]`) | done |
| Fibers | done |
| Compile-time errors | done (the most common ones) |
| Save and load check | done |

php-src tests that pass: 2,939 of the 5,553 `Zend/tests` and
`tests/lang` tests that run (5 before the VM, then 65, 108, 279, 324,
425, 844, 1,104, 1,201, 1,322, 1,557, 2,064, 2,203, 2,313, 2,631, 2,712 and 2,745 after slices 1 to 14). Most of the rest use something a
later slice adds. Of the tests that run but fail, most need standard
library functions, or are compile-time errors and parse errors that PHP
words differently.
