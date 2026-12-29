# Functions written in PHP

Epic 14 (#108) lets a script declare its own functions and call them,
in both modes. This page says what nphp understands and how a call works
in each mode.

## What nphp understands

```php
<?php
function add_twice($a, $b) {
    return $a + $b + $b;
}
echo add_twice(1, 2), "\n";
```

- `function name($a, $b) { ... }` at the top level of a file, or in
  braces alone there. The name is case-insensitive, as in PHP, and a
  function can be called before its declaration in the file.
- The same declaration inside `if`, a loop, `switch` or another function
  (epic 19, story 6): the function exists once that line has run, for the
  whole script
  ([below](#functions-that-are-declared-only-in-some-runs)).
- A call `name(value, ...)` anywhere a value can be. Each argument is
  worked out and passed before the next one is, as PHP does.
- Each call has its own variables: the parameters and the variables the
  body uses. A function doesn't see the caller's variables, and the
  caller doesn't see its own.
- `return value;` ends the call, which gives the value; `return;` and
  the end of the body give `null`. A `return` can stand at any depth
  inside `if`, `while` and `for`. `return` outside a function, which in
  PHP ends a file, is refused.
- An included file can declare functions. They exist from the moment
  its `include` runs, for the whole script, and the file can call them
  above their declaration. The script's own functions exist from its
  start.
- An `include` inside a function gives the included file that
  function's variables, as in PHP.
- A function can call itself, and functions can call each other in a
  circle, each call with its own variables, at least 100,000 calls deep
  (as deep as the memory limit allows, as in PHP; up to 4,000,000 with
  no limit).
- A parameter can have a default value, and a call can give values by the
  names of the parameters
  ([below](#default-values-and-arguments-given-by-name)).

Refused before the script runs, with the file and the line:

| Script | Message |
|---|---|
| a function declared twice, or with the name of a PHP function (`strlen`, `rand`) | `fatal error: cannot redeclare function f()` |
| two parameters with one name | `fatal error: redefinition of parameter $a` |
| a call to a function no file declares and that PHP has | `not supported: the function "serialize()" (only rand() and the functions the script declares are)` |
| `return` outside a function | `not supported: "return" outside a function` |
| a function named `assert` or `__autoload`, anywhere, also where it never runs | PHP's fatal error |
| `if (...) function f() {}`, with no braces | `syntax error: unexpected "f", expecting "("`, as PHP refuses it |
| a type that is a class (`Store $store`; `Closure` is one nphp knows), a type before `...$rest` other than `mixed` (`int ...$rest`), a value given by its name after `...$values` in a call | `not supported: ...` |
| a type PHP refuses: one written twice (`int\|INT`), `?mixed`, a `void` or `never` parameter, a default value of another type, a `return` with a value in a `void` function or with none in a typed one | PHP's fatal error, at its line |

Stopped while it runs, as PHP stops, in both modes:

| Script | Message |
|---|---|
| a call to a function no file declares and PHP doesn't have, or to one whose declaration, or its file's `include`, hasn't run | `Call to undefined function f()`, with the name as the call writes it; no value of the call is worked out |
| a declaration that runs for a name that is taken: a function that declares another run twice, a file included a second time, a second file or branch with the same name | `Cannot redeclare function f() (previously declared in FILE:LINE)`, at the line of the word `function` |
| a declaration that runs for a name PHP has (`strlen`) | `Cannot redeclare function strlen()` |
| no value for a parameter with no default value | PHP's `ArgumentCountError`: `Too few arguments to function f(), 1 passed in ... and exactly 2 expected` (`at least 2` when others have default values), or `f(): Argument #1 ($a) not passed` for one left out before a value given by name |
| a name the function has no parameter of, or of one that has a value already | PHP's `Error`: `Unknown named parameter $size`, `Named parameter $size overwrites previous argument` |
| a value of a wrong type, given or returned ([types](#types-of-parameters-and-of-returned-values)) | PHP's `TypeError`: `f(): Argument #1 ($a) must be of type int, string given, called in ... and defined in ...`, `f(): Return value must be of type int, none returned` |
| calls that pass the memory limit (a function that calls itself without end, under PHP's built-in `128M`) | PHP's `Fatal error: Allowed memory size of 134217728 bytes exhausted`, with the call that ran (epic 16, story 5) |
| with no memory limit or a very high one: calls nested deeper than 4,000,000 levels | `error: calls nested deeper than 4000000 levels, in f()` |
| with no memory limit or a very high one: calls whose variables would take more than 1 GiB together (3,000 variables a call stop it at about 21,000 calls) | `error: calls nested so deep that their variables take more than 1024 MiB, in f()` |

More arguments than parameters are worked out and dropped, as PHP does.

### Default values and arguments given by name

Epic 19 (#129), story 1:

```php
<?php
const PAGE_SIZE = 10;
function show_list($title, $size = PAGE_SIZE * 2, $items = []) {
    return "$title: $size, " . count($items);
}
echo show_list('all'), "\n";                       // all: 20, 0
echo show_list(items: [1, 2], title: 'two'), "\n"; // two: 20, 2
```

- A default value is what PHP can work out from numbers, strings, arrays,
  constants and operators. It is worked out when a call needs it, after
  the call's own values: a constant can be made after the function is
  declared, and one that doesn't exist stops only the call that needs it,
  inside the function, as in PHP.
- The parameters a call leaves out before its last value get their default
  values first, in order, before the type of any is checked, so
  `f(d: 3, a: 'x')` stops for a constant that `$b` needs and that doesn't
  exist, not for `$a`'s type. Then all are checked in order, those default
  values too. Each parameter after the last value gets its default value
  just before its own check, after the checks of those before it. A
  parameter that must be given and is not stops the call before any of
  this. All as in PHP.
- A parameter with a default value before one with none must be given a
  value all the same. PHP says so with a deprecation when it reads the
  file, and so does nphp.
- Values with names come after those without, in any order; they are
  worked out in the order they are written. The names are those of the
  function called, compared letter by letter.
- `func_num_args()` counts up to the last parameter the call gives a
  value, and `func_get_arg()` gives a default value for one left out
  before it, as in PHP.
- `$name(size: 3)` and `call_user_func($name, size: 3)` find the parameters
  when they run. nphp's own functions take the names PHP gives their
  parameters: `function_parameter_test` calls each one by the names PHP's
  Reflection gives.
- `func_num_args()` and `func_get_arg()` with a wrong name are refused
  before the script runs, and so are they, and `func_get_args()`, with
  `...$values`.

How it works: each parameter with a default value has steps at the start
of the function's block, which give it one when the call didn't.
`FillParameter` gives a value written in the script; `StartDefault`, the
steps that work a value out, and `KeepDefault` do it for the others, and
keep a value made of constants, when it is no string and no array, for the
next call. A function whose types would be checked too early for a call
that leaves out parameters before its last value has a second start for
such calls (`skipped_block_items`): the same steps for those parameters
with no check, then `EnterBody`, which goes on in the function's block. So
no other call costs more. A call of a function known when the script is read puts each value at its
parameter's place then, and passes the written default values it leaves
out, so it costs what a call with no names does. A call of a function
found by its name checks each name once its value is worked out
(`CheckName`), then puts the values in their places (`CallNamed`). When at
most 4 functions of the program have a parameter for each of the names, the
call compares what it found with each of them first, and calls the one it is
as if the script had written its name; nothing is kept from one call to the
next. `count(value: $list)` counts an array in one step, and is a call only
for PHP's error, whose stack trace shows it.

A parameter is a record of its own (`FunctionParameter` in
`script_program.rs`), with its default value, its type and its line.

### Types of parameters and of returned values

Epic 19 (#129), story 2:

```php
<?php
function make_label(int $number, ?string $end = null): string {
    return $number . $end;
}
echo make_label('5'), "\n";    // the string 5 becomes a whole number
echo make_label(5.0, 7), "\n"; // 57
make_label('five');            // TypeError
```

- The types are `int`, `float`, `string`, `bool`, `array`, `mixed`,
  `null`, `false`, `true`, `callable`, `iterable`, `?` before one of
  them, several with `|`, and for the returned value `void` and `never`.
  A class is refused until epic 22 (#132) brings classes.
- Without `declare(strict_types=1)` a value of another type is converted
  as PHP converts it: `'5'` and `5.0` become 5, 5 becomes `'5'`; 1.5 for
  an `int` gives PHP's deprecation and 1; for several types the order is
  PHP's. What can't be converted stops the call with a `TypeError`.
- With `declare(strict_types=1)` nothing is converted but a whole number
  to a `float`. The file of the call decides for its values, also for
  those of nphp's own functions (`rand('1', 5)`); the file that declares
  the function decides for the returned value. Each file, and each code
  given to `eval`, has its own. What nphp calls itself (an error handler,
  a function for the end) is called without it, as in PHP.
- The function has the converted value: `func_get_arg` gives it, and the
  stack trace shows it, but for the value that stopped the call and those
  after it.
- A default value has the parameter's type when it is written; one that is
  worked out is checked when it is used. `int $a = null` takes `null`, with
  PHP's deprecation.

How it works: a type is a set of bits (`TypeSet` in `value_types.rs`), and
the rules, for both modes, are in the same file. A function's block starts
with a `CheckType` for each parameter whose type is not `mixed`, and each
`return` of a typed function has one for its value. When the compiler
knows that a value has the type (a number written there, a sum, what
another typed function returned), there is no check. A body copied into its caller
has the same checks there, so it is copied with types as without. In
interpreter mode the checks of a call's values are one step
(`CheckSlots`), a comparison of bits for each; in a compiled program a
check compares the value's tag, and only a value of another type goes to
the runtime's piece for types (`types_runtime.rs`), which only a program
with such a check carries. A call that the compiler doesn't see
(`$name()`, `call_user_func`, a handler) hands on the rule of its file.
Nothing is kept from one call to the next.

## How a call works

Both modes start from the same instructions. Each function has its own
list of instructions and its own *frame*: one slot per variable, then
one per temporary value. The script's own frame is shared by every file
it includes. A call is three instructions:

- `StartCall f` checks that `f` exists and prepares a frame for it;
- `PassArgument f, i, value` puts each argument in the new frame, as
  soon as it is worked out;
- `FinishCall f, count, target` checks the count, runs `f` with the new
  frame and puts what it gives in `target`.

`ReturnValue value` ends the function that runs and gives the value.

### Files and their functions

nphp reads every file a script includes before it runs, so both modes
have every function from the start. An included file's functions are
*switched on* when its `include` runs: its block starts with one
`DeclareFunction f` for each function it declares, which stops the
script if `f` is on already, and turns it on. `StartCall` checks the
switch of an included file's function (the script's own are on from the
start and need no check), so calls of those pay nothing for it.
Interpreter mode keeps the switches in a list; compiler mode keeps a byte
for each function after the script's slots.

A file is read once for each scope that includes it: the script's, or a
function's. Each reading has its own block, whose variables are that
scope's: a file included by `show_view()` runs in `show_view()`'s frame,
its temporary values among the function's. A function a file declares
is the same function in every reading, so the second `include` of that
file stops, whichever scope runs it.

### References

Epic 19 (#129), story 3. `&` works as in PHP: two names for one value
([how it is kept](06-memory-design.md#a-reference-epic-19-story-3)).
Before the script runs, nphp finds the variables used with `&` anywhere
in their scope (`shared_variables.rs`): those bound with `= &`, given to
a parameter by reference or gone over by a `foreach` by reference. Only
they are read and written through a look for a reference; a function
that uses no `&` has the same instructions as before.

`$list[$key]` of such a variable takes the array out of the reference into a
temporary value, reads the element and lets go of the array at once: kept
there, it would be copied whole by the next change of the variable
(`reference_read_copies.php`).

What needs no reference has none:

- a call of a small function with `&` parameters is copied into its
  caller, and the parameter is the caller's own variable there; so is
  the element a small `function &name()` gives. Not one that links its
  parameter to something else than its own variables
  (`$list[0] = &$given;`, `static $given;`): that needs the reference
  (`SharedScope::links_others`);
- the array a `foreach` by reference goes over stays in its variable,
  unless something in the loop may unset that;
- a `foreach` by reference whose turns only calculate with numbers
  changes the elements where they are; only its last one becomes a
  reference, which the variable still has after the loop. Its first
  element that is no number goes on in the ordinary turns.

A value where a variable should be gives what PHP gives: the fatal error
before the script runs (`f(1)`), the error `could not be passed by
reference`, or the notice `Only variables should be passed by reference`
for what a call gives; `call_user_func` warns and gives the function a
copy.

Refused, with a message that names it:

- a function with `&` parameters, or that gives a reference, in a script
  with `eval` or with an `include` whose name is worked out, and in the
  code of those;
- in interpreter mode, which looks at a file again when its `include`
  runs, a file that changed since it was read, in a script with `&`,
  `global` or `static`;
- `EXTR_REFS`;
- an element of what a call gives (`f(g()[0])`) for a parameter by
  reference; `[&$name] = f()`;
- `set_error_handler` and `register_shutdown_function` for a function
  with such parameters, and `call_user_func(...$list)`; in a script that
  has such a function, those and `call_user_func_array` found by a name in
  a variable stop when they are called, whatever they would call.

The differences from PHP that are left:

- an element a `foreach` by reference has passed is a plain value again
  at once. PHP keeps a reference used once there, which only shows when
  `call_user_func_array` gives that array to a parameter by reference:
  nphp warns, PHP does not;
- a `foreach` by reference whose variable gets another array in each
  turn, which a second `foreach` by reference goes over there too: PHP
  starts over with each new array, nphp goes on after the element it was
  at;
- two arrays that hold themselves, compared, are not equal; PHP stops
  with `Nesting level too deep`;
- a circle of arrays is freed when the script ends, until epic 22 brings
  PHP's collector.

#### Variables found by their names

`&$$name`, `$$name = &$value`, `&$GLOBALS[$key]`, `global $$name` and
`$$name` given to a parameter by reference work as in PHP, also for a
variable the script makes that way. Which variables may become references
is what decides how fast the others are, so nphp settles that before the
script runs:

- **All names are known** when they come from strings written in the
  script, whatever way they take: a variable, a list, `foreach`, `?:`, a
  parameter (`known_functions.rs`). Only the variables of those names look
  for a reference then, as with `global $total`.
- **Any other name** (joined, read, given by a call nphp can't follow) may
  be any variable of the scope: for `global` and `$GLOBALS`, any of the
  script's own. The variables of all other functions stay as they are.
  Loops of that scope have two forms (`plain_loops.rs`): one as any other
  loop's, which runs as long as none of its variables is shared, and one
  that looks for a reference at each use. Once nothing else shares a
  variable's reference, it is a plain value again (a function that linked
  it with `global` has returned), and the loop stays in its first form.
  A loop of the script's own also takes the second while a handler of
  errors is set, which any warning may run.

What is left to differ from PHP:

- `$$name = $value` with `$name = 'value'` and no `$value` gives the
  warning `Undefined variable $value` once more than PHP;
- `$$name = $value` where `$value` can be a reference, and neither has a
  value: the two warnings come in the other order;
- an operand PHP reads again after a warning: in `$a . $missing . $a`,
  a handler that changes `$a`, itself a reference, changes the first
  `$a` too in PHP, not in nphp.
- in a scope where any variable may be a reference (below, and where a
  linked name is worked out), some warnings of variables with no value come
  in another order or place: `$list[$missing][] = $other` warns of both
  before it looks at `$list`, `[$missing => 1]` gives the deprecation of a
  `null` key too, and a side of an operation over several lines warns on its
  own line, not on the operation's. `$list .= ${"list"}` of an array warns
  once there, where PHP warns for each side.

#### Beside `eval` and files whose names are worked out

The code of `eval`, and of a file whose name is worked out, may use `&`,
`global` and `static`, and so may the script around it. It runs in the
scope that runs it, so it can give any variable there a reference, and
functions it declares or calls can do that to the script's own:

- **The scope that runs such code** treats all its variables as ones that
  may be references, as the scope of an unknown name does (above). Its
  loops have the same two forms: one looks for a reference only once, after
  each `eval`, and works out the text of the next one before that runs, with
  plain variables (`plain_loops.rs`). It looks only when there are more
  links than before (`count_links`): a new reference, one more use of one,
  or an `eval` that leaves one in a variable of the scope. The other
  functions of the script stay as they are.
- **A function or a handler of errors that comes with such code** may link
  the script's own variables too, so the script's loops look after each
  call of a function that isn't the script's (`eval_linked_again.php`).
- **The code itself** is read with a look for a reference at each
  variable only when one of the scope's is one at that moment, or a
  function may link the script's own (`run_eval_in`). Otherwise it has
  the short way it had before, and a program that never uses `&` runs its
  `eval` as fast as it did. Kept code remembers which of the two it is.
- **`global $name` in the script's functions** reads the variable where it
  is each time, as `eval` may give the name another reference meanwhile.
- **`static`** in the code itself starts anew each time the code runs, as
  in PHP, and stays while a function that code calls runs, though the
  script has its variables back meanwhile (`eval_static_values.php`); in
  a function it declares, the value lives as long as the function.
- **Functions with `&` parameters, and those that give a reference**, may
  be declared on one side and called from the other. Which parameters take
  a reference isn't known before the call, so a call that may find a
  function of other code asks when it runs (`AskParameter`): each
  function says it in a few bytes, one bit for each parameter, one mark
  for `function &name()`, and its name and its parameters' names for the
  errors. A name in a call of the script asks only when the script itself
  has no function of that name. Code read while the script runs asks when
  it is read (`PlainFinder`), if the function is there by then: a call of
  one that takes and gives plain values stays as short as it was.
- **A function of such code runs in an interpreter of its own**, as before.
  What it found the last time is kept for its next call
  (`PreparedProgram::kept_run`).

Refused, with a message that names it: a function with `&` parameters of
other code given to `call_user_func`, `set_error_handler` or
`register_shutdown_function` by a name; one with more than 63 parameters;
and one declared in a branch of the script when other code declares the
same name.

### `global` and `static` variables

Epic 19 (#129), story 4. Both give a function a variable that lives
outside the call, in the script's own frame: `global $name` the script's
`$name`, which is `null` from then on if it wasn't there; `static $name`
a slot after the script's variables, which no name finds and which keeps
its value until the script ends. `linked_variables.rs` settles, before
the script runs, how the function reaches it:

- **The variable is that slot.** When the declaration comes before every
  other use of the variable, in the same list of statements, each use
  reads or writes the slot (`ReadGlobal`, `WriteGlobal`), as
  `$GLOBALS['name']` does. Nothing makes a reference, `global` only puts
  `null` in a variable that isn't there (`FillGlobal`), and a small
  function is copied into its caller as any other.
- **The two share a reference**, as in PHP, when that may show: the
  variable is a parameter, is used before, in another branch or with `&`,
  is taken out with `unset`, or is found by a name. The declaration then
  binds it (`ShareGlobal`).
- **It is lent to a small function**, when all that uses it with `&` is
  a statement that calls one like `function add_into(&$total, $size)
  { $total += $size; }`, which changes a number in one step and does
  nothing else. The call then gets a variable of its own with the value,
  written back after it (`lend_values`), and is copied into its caller
  with no reference made. PHP can't tell: when the function stops with
  an error, the variable hasn't changed there either, and an error
  handler finds the value from before the step.

A `static` value written in the script is there from the start. One that
is worked out is worked out when its declaration first runs, and a second
slot says that this happened; when a call in it runs the declaration too,
the value of that inner call stays. The `static` variables of a file's
own code are new each time the file runs. At the top of the script,
`global $name` is `$name ??= null`.

A function without `global`, `static` or `&` has the same instructions as
before.

`global $$name` links the variable of that name in the function and the
script's own of the same name, which are made when they aren't there
([names](#variables-found-by-their-names)).

Both work beside `eval` and in its code
([how](#beside-eval-and-files-whose-names-are-worked-out)). Refused, with
a message that names it: `static $GLOBALS`.

### Closures, arrow functions and functions as values

Epic 19 (#129), story 5: `function ($x) use ($a, &$b) { ... }`, `fn($x) =>
$x * $a`, both with `static` before them, `name(...)`, the calls of any
value (`$name(...)`, `$list['key'](...)`, `(expression)(...)`), the pipe
(`$value |> name(...)`), and closures in a default value and in `const`.

- **A closure is a value**: a counted block with its function's number and
  the values it took ([its layout](06-memory-design.md#a-closure-epic-19-story-5)).
  Its function is compiled as any other; no name finds it, and messages
  call it `{closure:FILE:LINE}`, as PHP does. In a compiled program the
  file's path in that name is that of the place the program runs in.
- **What it takes** is the function's first variables after its
  parameters: a call copies them from the closure when it starts
  (`UseClosure`, `TakeValue`). A `use (&$name)` variable is a reference
  both hold. An arrow function takes each variable of the outer scope that
  it reads and that has a value when it is made.
- **`static` variables** are the closure's own: two closures made on one
  line count apart, a copy of one counts with it. The closure holds a
  reference for each.
- **`name(...)`** is a closure with a number only, for the script's
  functions, nphp's own and those of code from `eval`. Two of one function
  are `==` and not `===`, as in PHP.
- **A call** finds a closure where it finds a name: `$name(...)`,
  `call_user_func`, `call_user_func_array`, `set_error_handler`,
  `register_shutdown_function` and a parameter of the type `callable` take
  both. A closure is kept until its call has started, so a value of the
  call that gives the variable another function changes nothing.
- **Code from `eval` and included files** can make closures, call those of
  the script, and hand theirs to it. A closure keeps the code it is from.

**A call of a value runs a copy of the function, when it can.** The
function `$add(...)` calls is only known when it runs, but it is most
likely one that the script gave that variable:

1. `closure_sources.rs` reads the program and lists, for each variable and
   for what each function gives, the functions it may be: up to four, or
   any. It follows assignments, values of calls, `return`s and the
   elements of arrays.
2. The call looks at the value (`JumpUnlessClosure`). When it is a closure
   of a listed function, a copy of that body runs, as for a
   [small function called by its name](#fast-calls), and reads what
   the closure took from it (`CopyTaken`). Any other value goes on to the
   call that finds a function (`FindFunction`, `CallFound`), so a wrong
   guess costs time and changes nothing.
3. `settled_paths.rs` shortens the copy: `===` and `!==` between two
   values written in the script are settled, a second look at the same
   closure is dropped, a `return` right after a jump is done at once, and
   a value read for the last time is moved into the closure that takes it.
   Only the captured values the copy still reads are taken from the
   closure.

An argument that is a variable is made a reference before a call only when
the function may take it by reference. `known_functions.rs` works out which
functions a called value may be at all; unlike the list above it leaves
none out, and when it can't tell, it says "any function".

A body that calls values is copied too, so in
`apply_twice(fn($x) => $x + 1, 5)` all three calls are copies. A stack
trace shows the calls as PHP does.

A script without closures has the same instructions as before. Interpreter
mode runs the copies in its loop of numbers, which has a form with the
steps on closures; when a call elsewhere in the turn left that loop, the
look at the closure goes back into it (`LookThenTurn`).

**What nphp keeps between calls** for closures is nothing of its own: a
closure's values and its `static` variables are in the closure, and go
with it. The function the last call of a worked-out name found is kept as
before, for names only: a closure says itself which function it is of.

Still missing: a closure's methods (`bind`, `call`, `fromCallable`) and
`instanceof`, which come with classes (epic 22); `==` and the other
comparisons of a closure with a number give what PHP gives, without PHP's
notice; `foo(...)` made in the script and one made in code from `eval` are
not `==`. An arrow function in an arrow function: PHP's outer one also
takes the inner one's parameters along when the outer scope has variables
of those names, which only shows in what it keeps alive. A stack trace
leaves out the values of a call past the function's parameters.

### Functions that are declared only in some runs

A function declared inside `if`, a loop, `switch` or another function
exists from the moment its line runs (epic 19, story 6):

```php
<?php
if (!function_exists('make_label')) {
    function make_label($text) { return "[$text]"; }
}
echo make_label('a');
```

Each declaration is compiled ahead, a function of its own with its own
block and switch, also when several have one name. The line is a
`DeclareFunction f`, which looks for the name among the functions that
are on, those of `eval`, and PHP's, stops the script when it is taken,
and switches `f` on. How a call finds its function is decided when the
script is read:

- **one declaration, on from the start** (the top level of the script's
  own file): the call goes to it with no check, as before;
- **one declaration that a run may not reach**: the call goes to it, and
  checks its one switch first (`StartCall`, or `CheckDeclared` where the
  body is copied into the caller). In interpreter mode that is one step
  before the same one-step call other functions have;
- **several declarations of the name**, or a script with `eval` or an
  include by a worked-out path, which can bring one: the call looks at the
  switches of up to 4 of them, one by one (`JumpUnlessDeclared`), and the
  one that is on is called, or copied, as any other function. When none
  is on, the call finds the function by its name, as `$name()` does, which
  finds one of `eval` or stops as PHP does. The call's values are written
  in each of these branches, so this is only for values that call nothing
  and change no variable, and at most 64 instructions before the last
  branch; other calls find the function by its name at once;
- **another spelling** than the declaration's (`F()` for `f`), for a
  function that isn't on from the start: the same way, since PHP's error
  shows the name as the call writes it;
- **a function that calls itself** checks nothing: it runs, so it is on.

A switch that is on stays on, and no other function of its name can be
switched on then. So a loop of numbers in interpreter mode, whose steps
are made when it first turns, has no step for a switch that is on: only
one that was off then is looked at in each turn.

PHP finds the functions at a file's top level when it compiles the file:
a second one of a name stops the script before a line of that file runs.
nphp does the same when the `include` runs.

**Names of PHP's functions.** `function_exists` and `is_callable` say
yes for every function `php -n` 8.5.13 has on the command line, also for
those nphp can't run yet; `php_function_names.txt` has their names, and
`list_php_names` checks it against PHP. So a script that
brings its own version for old PHPs (`if (!function_exists(
'str_contains'))`) doesn't declare it, as in PHP 8.5, and a call to
`str_contains()` is PHP's: until nphp has it, the script is refused
before it runs, never given another answer than PHP's. A function of an
extension `php -n` doesn't have (`sodium_pad`) doesn't exist, and the
script's own version is declared.

### Interpreter mode

A frame is a list of values. `FinishCall` swaps the caller's frame out
for the function's and keeps what it needs to come back (the caller's
frame, the place to continue and the target slot) on a stack of its own,
as PHP's engine does, so a deep recursion grows that list and not the
Rust stack. `return` moves its value out of the frame (the frame ends,
so a string is not copied), and the loop goes back to the caller, which
puts it in the target slot. Frames that are done are kept to be used
again, so a call in a loop allocates nothing.

### Compiler mode

A function is a routine whose variables live on the machine stack,
addressed from `rbp`. The caller makes room for the function's frame
below `rsp`, writes each argument there as it is worked out, then calls
the routine with `rbp` pointing at the frame. `return` moves its value
into a return cell in the program's memory and jumps to the routine's
end; reaching the end without one puts `null` there. The end releases
the strings the frame still holds, and the caller moves the return
cell's value into the target slot and gives the room back.

The script runs on a stack of 1 GiB of its own, reserved when the
program starts and used only as far as it goes, so deep recursion has
room. Every call checks the depth against 4,000,000 and the stack
against a limit, and stops with one of the errors above before either
runs out. That limit is the memory limit's (epic 16, story 5): the
stack the calls may take is what the limit leaves after the strings,
and the runtime moves it as strings come and go; it is never lower than
the stack's end.
Interpreter mode keeps the same two limits: it counts the slots of the
running calls' frames, 16 bytes each, against the same 1 GiB, and never
takes the machine's memory; for the memory limit it counts each call as
PHP's 80 bytes of a call's header and its slots, so how deep calls get
under the limit differs a little between the modes. It keeps at most 256 finished frames to use again, so
a deep recursion gives its memory back when it ends.

## Fast calls

The numbers here are of epic 14's comparison script, called Script 4, and
of epic 13's, Script 3; improvement 12.1 (#196) removed both, and epic 14
gets a script of its own. Script 4 did Script 3's work with three functions that a loop calls ten million times: 15.5 million
calls. PHP 8.5.13 (`php -n`) needs about 530 ms for it, against 380 ms
for Script 3 at ten million turns: about 10 ns a call. A call made as
above costs nphp about 20 ns in interpreter mode, which would miss the
limit of 80%. Two things make calls fast.

**A small function is copied into its caller**, in the instructions
both modes share, so both get the same result. `check_even($loop_value)`
in Script 4's loop becomes `$loop_value % 2` and one jump on `== 0`, as
if the `if` held that test; `add_scaled()` puts its sum straight into
`$float_total`. A function is copied when:

- the script's own file declares it and the call is in that file, so a
  failure in the copy names the right file and line (the function's);
- its body has at most 16 instructions, with no call, `include`, loop or
  `if`, and `return` only at its end; reading a constant by its name is
  allowed (epic 15, story 8): the copy reads it when it runs, from its
  cache once the constant exists, so `add_scaled()` in the changed
  Script 4 is still copied;
- its body reads no variable before giving it a value, so no failure
  names one of its variables;
- the call passes one value for each parameter, or leaves out only those
  with a default value of at most 16 instructions. One that is worked out
  (`$size = LIMIT * 2`) is worked out where the call is, and kept in the
  same place as for the function's own block, so a warning it gives comes
  once, as in PHP.

Since epic 19 a body may also change arrays (`$list[] = $value`): those its
variables hold go at the copy's end, as they do when a call ends. And
`func_num_args()` in a copy is a number.

Since story 5 of epic 18 a body may make an array and give it back
(`return [$tens, $ones];`): the copy moves it to where the call's value
goes, or, when a list takes it apart at once
(`[$tens, $ones] = split_number($number)`), writes each value into its
variable and makes no array. A body with `...$rest` or
`func_get_args()` is copied when it only reads the list's elements by
numbers written in the script and counts them: each read takes the
value from where the call has it. And `name(...$list)` is a call with
each value written out when the script has just given `$list` an array
it wrote (`$list = [$left, $right];`), or writes one there
(`name($left, ...[$right])`), so its body can be copied too. The rules
for all three are in the overview, under "What makes calls cheaper".

A parameter the body never changes reads the value passed where it is,
when nothing can change that value before the body runs (a constant, a
temporary value, or a variable no later value of the call changes); a
variable read this way is checked to have a value, as passing it
checks. Calls copied this way don't count toward the 4,000,000 levels:
they can't call anything.

**A call of plain variables is one step** in interpreter mode, for a
function of at most two parameters that the script's own file
declares: the loop makes the frame, copies the values, and goes on in
the function's block, and `return $slot` moves the value back, all
without leaving the loop. A function that loops, or calls itself, runs
this way.

### Types across calls

nphp's values carry their type, so a value keeps it across a call:
whatever the call is given is what the parameter holds, and what
`return` gives is what the caller gets, unless a type converts it. In a copied body, the
instructions are the caller's own, so each one takes the fast form its
operands' types allow, as anywhere else: Script 4's `$loop_value % 2` is
worked out on a whole number with no division, `$loop_value / 8` is a
product with `0.125`, and `'n' . $loop_value` is built in one step. A
function called with several types works on each, by PHP's rules,
since each instruction checks the types it gets.

### Script 4's numbers

The numbers below are for Script 4 as epics 14 and 15 wrote it, ten
million turns of three calls. At the end of epic 16 it was rewritten to
run everything epics 12 to 16 built in each turn of its loop; its
last version is `comparison/same_output/every_feature.php`.

On one machine (Dec 2026, averages of 5 rounds, an Intel i5-10400,
`php_comparison_test`):

| | Time | Memory |
|---|---|---|
| PHP 8.5.13, `php -n` | 530.8 ms | 16,984 KiB |
| interpreter mode | 197.9 ms (37.3%, limit 80%) | 1,865 KiB (11.0%, limit 25%) |
| compiler mode | 99.3 ms (18.6%, limit 50%) | 104 KiB (0.6%, limit 25%) |

Before the two changes above, interpreter mode took 1.5 s and the
compiled program 0.23 s.

Changed by epic 15, story 8 (a constant read by name, a call by name,
`eval` and `$$name`; same machine):

| | Time | Memory |
|---|---|---|
| PHP 8.5.13, `php -n` | 558.4 ms | 16,994 KiB |
| interpreter mode | 290.2 ms (52.0%, limit 80%) | 2,170 KiB (12.8%, limit 25%) |
| compiler mode | 198.3 ms (35.6%, limit 50%) | 649 KiB (3.8%, limit 25%; the program carries nphp's interpreter) |

Three things keep interpreter mode there:

- `add_scaled()` is copied into the loop with its read of
  `SCALE_DIVISOR` (without it: about 0.56 s, as long as PHP);
- a constant read by its plain name is one step of the interpreter's
  loop once its value is cached at that place (before: 0.32 s);
- a call by name remembers the last name it found, and its function,
  so `$label_function(...)` looks `make_label` up once (before: 0.36 s).
  A function found stays found: nothing can take it away.

On CI's machine, where PHP is faster (about 320 ms), interpreter mode
was at 82% of PHP's time before the last two.

### Short functions called across `eval`

A function that code from `eval` declares runs in an interpreter of its own
when the script calls it, and so does the code of an `eval`. Making one and
clearing it away took ten times as long as a short body runs (and a compiled
program took longer than PHP). Since Dec 28, 2026 three kinds of bodies
run with no interpreter (`quick_bodies.rs`), directly on the values of the
call or the variables of the scope:

- up to 32 slots of steps on whole numbers, with `if` but no loop
  (`$total += $added;`, `return $a > $b ? $a : $b;`);
- `return $list[$key];` of a function that gives a reference;
- code of an `eval` that is one call of a function, given variables and
  written values (`add_to($total, 5);`, `return give($a);`,
  `$b = give($a);`): the function is called directly.

Nothing is written before the whole body has run. A value that is no whole
number, a sum too large for one, a variable with no value, a type that has to
convert, a value past the parameters, two parameters with one reference, a
limit of time that was reached: the body then runs in an interpreter from its
start, as any other, so warnings, errors and their traces are made in one
place only.

A compiled program copies no function into its caller within code it finds
when it runs (`view_copied_body`): code that declares a function can't run
twice, and what copies them was 47 KiB of the piece for `eval`.

## Ready for the list of blockers (#107)

Three rules keep the way open for what #107 adds; none of them is built
here:

- **A function's variables can be found by name.** Each function keeps
  the names of its variables, by slot (`FunctionBody::variable_names`),
  and every frame can say whose it is (`FrameLayout::function_index`), so
  `eval`, `$$name` or an `include` can find a variable by name while the
  script runs. A function that uses none of them needs no names at run
  time.
- **Every function can be found by its name.** The program keeps each
  function's name with its index (`ScriptProgram::function_items`), and
  each declared function has a block and a switch while the script
  runs, so a table from a name to a function, for `$name()`,
  `call_user_func` and `function_exists`, needs nothing else.
- **A function can come into being while the script runs.** An included
  file's functions are switched on when its `include` runs
  (`DeclareFunction`), and one declared inside `if` or a function when
  its line runs; a function from `eval`, or from a file chosen while the
  script runs, is found by its name from then on.
