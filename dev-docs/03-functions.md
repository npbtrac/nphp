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

- `function name($a, $b) { ... }` at the top level of a file, outside any
  `if`, loop or other function. The name is case-insensitive, as in PHP,
  and a function can be called before its declaration in the file.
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
  (up to 200,000).

Refused before the script runs, with the file and the line:

| Script | Message |
|---|---|
| a function declared twice, or with the name of a PHP function (`strlen`, `rand`) | `fatal error: cannot redeclare function f()` |
| two parameters with one name | `fatal error: redefinition of parameter $a` |
| a call to a function no file declares and that PHP has | `not supported: the function "strlen()" (only rand() and the functions the script declares are)` |
| `return` outside a function | `not supported: "return" outside a function` |
| one function declared in two files (PHP stops when the second file's include runs) | `not supported: the function f() declared in two files` |
| a declaration inside `if`, a loop or a function, a function without a name (`function () {}`, `fn () =>`), default values, types, `&`, `...`, named arguments | `not supported: ...` |

Stopped while it runs, as PHP stops, in both modes:

| Script | Message |
|---|---|
| a call to a function no file declares and PHP doesn't have, or to an included file's function before its `include` has run | `error: call to undefined function f()` |
| a file that declares a function included a second time (by the script or by a function) | `error: cannot redeclare function f()`, with the declaration's file and line |
| fewer arguments than parameters | `error: too few arguments to function f(), 1 passed and exactly 2 expected` |
| calls nested deeper than 200,000 levels | `error: calls nested deeper than 200000 levels, in f()` |
| calls whose variables would take more than 1 GiB together (3,000 variables a call stop it at about 21,000 calls) | `error: calls nested so deep that their variables take more than 1024 MiB, in f()` |

More arguments than parameters are worked out and dropped, as PHP does.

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
start and need no check), so Script 4's calls pay nothing for it.
Interpreter mode keeps the switches in a list; compiler mode keeps a byte
for each function after the script's slots.

A file is read once for each scope that includes it: the script's, or a
function's. Each reading has its own block, whose variables are that
scope's: a file included by `show_view()` runs in `show_view()`'s frame,
its temporary values among the function's. A function a file declares
is the same function in every reading, so the second `include` of that
file stops, whichever scope runs it.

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
room. Every call checks the depth against 200,000 and the stack against
its end, and stops with one of the errors above before either runs out.
Interpreter mode keeps the same two limits: it counts the slots of the
running calls' frames, 16 bytes each, against the same 1 GiB, so a
script stops at the same place in both modes and never takes the
machine's memory. It keeps at most 256 finished frames to use again, so
a deep recursion gives its memory back when it ends.
