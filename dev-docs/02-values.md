# Values of several types (epic 13, story 1)

From epic 13 (#97), a variable can hold a whole number, a float, a
string, `true`, `false` or `null`, and can be given a value of another
type at any time. This page describes how both modes hold such a value.

## One value: a type and 8 bytes

Every value, in both modes, is 16 bytes: its type, and 8 bytes that hold
the value itself.

| Type | The 8 bytes |
|---|---|
| no value yet (a variable never assigned) | nothing |
| `null`, `false`, `true` | nothing: the type says it all |
| a whole number | the number |
| a float | the float |
| a string | the address of the string's block |

- **Interpreter mode:** `ScriptValue` (`src/script_value.rs`), a Rust
  enum of 16 bytes.
- **A compiled program:** a 16-byte cell for each variable and each
  temporary value. The number, float or address is at offset 0. The byte
  at offset 8 says the type: 0 for no value, then `null`, `false`, `true`,
  whole number, float, string (`src/native_layout.rs`). A program's
  memory starts as zeros, so every variable starts with no value.

`include` still shares the variables: every file's variables are slots of
the same table.

## Strings: shared, counted, freed

A string is a block: how many places use it, its length, and its bytes.
Assigning a string to another variable shares the block and counts one
more use. Giving the variable another value, of any type, counts one use
less. The last use frees the block. Arrays (epic 18) are blocks counted
the same way ([how they are kept](06-memory-design.md)). There are no
references or objects yet, so no value can point back at itself, and
counting uses is enough: a loop that makes a new string on every turn uses no more memory on its last turn
than on its first.

- **Interpreter mode:** `TextValue`, an `Rc` of the bytes. A string of
  up to 22 bytes is kept in the same memory as its count of uses, so
  making it takes one allocation; a longer one has memory of its own.
- **A compiled program:** the runtime's heap (`runtime/text_heap.rs`).
  Blocks of up to 1 MiB come in sizes that are powers of two, from 32
  bytes up. Each size has a list of the blocks freed, which are used
  again first. They are cut from 1 MiB pieces of memory asked from Linux.
  Larger blocks are asked from Linux one by one and given back when
  freed. A string written in the script lives in the program's constant
  data and is never counted or freed.

A string that only one variable uses grows in place when `.=` adds to
it, as in PHP: in interpreter mode its memory is made larger; in a
compiled program it takes what is left of its block, and a block asked
from Linux on its own is made larger without copying it (`mremap`). So
building a string bit by bit costs the same for each bit: 300,000 times
`$text .= 'abcdefgh'` takes 0.01 s in both modes, as in PHP, where a
copy each time took 23 s and 90 s. A string with another use is copied
first, and so is one whose variable is found by its name (`$$name .=`),
every time: there the 300,000 turns take 25 s and 89 s, where PHP takes
0.01 s.

All the strings of a run may hold 1 GiB together (`MAX_TEXT_TOTAL`), in
both modes. A script that would need more stops with an error instead of
running out of memory. In interpreter mode, each thread takes 64 KiB at
a time from the count all threads share and counts its own strings from
that, so most strings are counted without an atomic update; bytes
another server worker has taken and not used yet (64 KiB to 128 KiB at
most) count as used.

## Why every value carries its type

The epic proposed keeping a variable as a plain machine number when the
front end can tell that it only ever holds whole numbers. In PHP, though,
almost no variable can be proven to hold only whole numbers: an addition
or `++` that doesn't fit 64 bits gives a float. A sum in a
long enough loop could become one.

So every value carries its type, and the instructions check it:

- the check on a whole number's type costs what epic 12's check that a
  variable has a value cost (one compare of a byte, and a jump that is
  never taken);
- each instruction has a fast path for the types it is likely to meet
  (whole numbers, floats), written inline;
- every other case goes to a general routine.

In a loop that works with whole numbers, a compiled program looks at the
types once a turn and then runs a copy of the loop with no checks
([what makes compiled loops fast](00-overview.md#the-targets)).

## The compiled program's runtime, written in Rust

Before epic 13, nphp wrote every routine of a compiled program by hand,
as machine code. Printing floats as PHP does, reading numbers in strings,
and managing strings' memory are too large to write that way. They are
written once in Rust instead:

- `runtime/native_runtime.rs` and the files it includes use only `core`
  (no standard library, no C library);
- `crates/nphp/build.rs` compiles them with the same Rust compiler, links
  them with `ld` at a fixed address (`RUNTIME_ADDRESS`, the page after
  the program's headers), and turns them into bytes with `objcopy`;
- nphp copies those bytes into every program it compiles, before the
  code it writes for the script, which calls the runtime's `nphp_...`
  routines as C functions;
- the runtime keeps no state of its own: what it needs, such as the heap
  state, is in the program's memory at an address both sides know.

The rules of PHP's values (conversions, arithmetic, comparisons) are
written once in that Rust and also built into nphp for interpreter mode,
so the two modes can't give different results.

Building nphp needs `ld`, `objcopy` and `nm`. They come with binutils,
which every Linux machine that builds Rust has.

## Arithmetic and printing

`src/value_rules.rs` holds PHP 8.5's rules for values, once for both
modes: interpreter mode calls it, and the runtime of compiled programs
is built from the same file.

- `+`, `-`, `*`: on two whole numbers, a whole number, or a float when
  it overflows; with a float, a float.
- `/`: a whole number when the division is exact, otherwise a float
  (`PHP_INT_MIN / -1` is a float); by `0` or `0.0`, PHP's
  `DivisionByZeroError`, which ends the script.
- `%`: on whole numbers (a float without a fraction counts as one);
  `PHP_INT_MIN % -1` is 0; by 0, `DivisionByZeroError`; a float with a
  fraction loses it, with PHP's deprecation, and one beyond the whole
  numbers is PHP's error.
- `-<value>` is `<value> * -1`, as PHP compiles it.
- `true`, `false` and `null` count as 1, 0 and 0 in arithmetic; `++` on
  `null` gives 1; `--` on `null` leaves it `null`, with PHP's warning.
- `$a += $b` and the others work out the right side first, then read `$a`:
  when neither has a value, `$b`'s warning comes first, where `$a + $b`
  warns about `$a` first. `??=` reads its variable with no warning, and
  works out its right side only when it needs it.
- `echo` prints a float with 14 significant digits, as PHP's `precision`
  setting does: `0.1 + 0.2` is `0.3`, `1e15` is `1.0E+15`, `0.00001` is
  `1.0E-5`, and `INF`, `-INF` and `-0` as PHP prints them. `NAN` prints
  `NAN`, with PHP's warning. `true` prints `1`; `false` and `null` print nothing.
- Arithmetic on values written in the script is worked out once, before
  the script runs, unless it fails: `1 / 0` stays, to stop the script
  only if the line runs.

Both modes do the common case themselves and call the rules for the
rest. Interpreter mode's faster instructions check for whole numbers.
Compiled code checks the type byte of each operand, does `+`, `-`, `*`,
`++`, `--` and `<` on whole numbers with the machine's instructions, and
jumps to the runtime (`nphp_compute_arithmetic`, `nphp_step_value`,
`nphp_compare_values`, `nphp_view_text`, `nphp_read_argument`) for any
other type, an overflow, `/` and `%`. A routine that warns prints the
warning with the place of the instruction that called it and returns;
one that fails writes its message into the program's memory and gives
its length; the program prints it with the file, the line and the stack
trace, as interpreter mode does, and stops with 255 (epic 16, story 2).

## Comparing and choosing

`compare_loosely` gives -1, 0 or 1 for two values; `<=>`, `==`, `!=`,
`<>`, `<`, `<=`, `>` and `>=` all come from it, with PHP 8's rules:

- two numbers: as numbers (with NAN, `<=>` gives 1 either way);
- a number and a string: as numbers when the whole string is one, with
  spaces before or after it (`1 == ' 1 '`); else the number's text
  against the string (`'abc' == 0` is false);
- two strings: as numbers when both are (`'1e3' == '1000'`), else byte by
  byte. A string that starts with a byte above `9` is no number, so most
  words are told apart at once. Two whole numbers too large for 64 bits
  that give the same float are compared byte by byte, as in PHP:
  `'9223372036854775808' == '9223372036854775809'` is false. With 20
  digits or more before a `.` or an `e`, so are numbers written with one
  (`'99999999999999999999' == '99999999999999999999.0'` is false, with 19
  digits it is true);
- `null` and a string: `null` counts as `''`;
- `null`, `true` or `false` and anything else: both as `true` or `false`.

`<=>` and `xor` are arithmetic operators in the bytecode, so both modes
have their checks and their general routine already. `xor` gives 1 or 0,
then a comparison with 1 makes it `true` or `false`; when both sides are
comparisons, `!`, `&&` or `||`, it is `!==` of the two. `a ? b : c`,
`a ?: b` and `a ?? b` are jumps: one side only is worked out, straight
into where the result goes, so a string is not copied on the way. `??`
on a variable is `JumpIfPresent`, which looks at its type and never
warns.

In interpreter mode, a test and the copy after it are one step
(`CopyIfMissing` for `??`, `CopyIfTrue` for `?:`, a copy and the jump
over the other side for `? :`), and comparing two variables, or a variable
and a string, has a step of its own (`JumpCompareSlots`,
`JumpCompareText`), which loops such as `$i < $count` use too.

When such a comparison is the last `if` of a loop, the end of the loop is
in the same step (`JumpLoopEnd`), and so is what the `if` and its `else`
do, when each is one `$a = $b;`, `$a++;` or `$a += 2;` (`SmallStep`). Two
comparisons joined by `&&` or `||` are one step too (`JumpTwice`), and so
are two additions at the end of a loop (`AddTwiceLoop`: `$i++; $t += 2;`
in a `while`).

A loop that is nothing else turns inside its one step, until it ends:
`JumpLoopEnd`, `JumpTwiceLoopEnd`, and `CountLoop` for a loop with
nothing in it. Going from one step to the next is most of what a short
loop costs, so this is where the time is won. Three things keep it right:

- each turn looks at the time limit, and the variables always hold what
  the turns so far gave them;
- a step that changes the loop's own number or its limit is not joined,
  so the limit is read once;
- anything the step has no fast way for (a variable with no value, a sum
  past the greatest whole number, the last turn) runs the steps it stands
  for, which stay in the block.

`comparison/same_output/comparison_loops.php` and `joined_loops.php` go
over them with every type.

Two strings are the same when they hold the same bytes, so that is
looked at first, with no call to another function: interpreter mode
compares two short strings (up to 22 bytes) whole, as the bytes they
don't use are 0; a compiled program compares up to 8 bytes in one read.
Compiled code calls `nphp_is_equal` for `==` and `!=`,
`nphp_is_identical` for `===` and `!==`, and `nphp_compare_with` for the
rest.

## Strings and joining

- A string is written in `'...'` (only `\'` and `\\` are escapes) or
  `"..."`, with all of PHP's escapes: `\n \t \r \v \e \f \\ \$ \"`, octal
  `\101`, hex `\x41` and `\u{1F600}` (written as UTF-8). A `\` before
  anything else stays (`"\q"` is `\q`).
- `<<<TEXT` (heredoc) is read as `"..."` is, and `<<<'TEXT'` (nowdoc) as
  it stands, with no escapes. The spaces or tabs before the closing word
  are taken off every line; a line with fewer is PHP's parse error.
- A variable inside `"..."` or a heredoc is `"$name"`, `"{$name}"` or
  `"${name}"` (with PHP's deprecation message); `"$text[0]"` and
  `"{$text[0]}"` read one character. `"$name->property"` is refused before
  the script runs: it comes with objects (epic 22).
- `$text[0]` is the first byte and `$text[-1]` the last. Reading outside
  the string gives PHP's warning and an empty string. `$text[3] = 'x'`
  changes one byte, filling with spaces when the string is shorter; an
  offset before the start gives PHP's warning and changes nothing. What
  PHP refuses (`$text[] = 'x'`, a `'abc'` offset) is PHP's error.
  `f()[0] = 'x'` (writing at an offset of what a call gives) is refused
  by nphp, where PHP runs it.
- A string is a row of bytes: any byte, of any length within the limits.
- The parts of a string with variables in it are joined at once
  (`JoinParts`, up to 8 parts a step), in one new string of the right
  length, or in the memory of the target's old string when nothing else
  uses it. `"$name"` alone shares the string. `$text[0] === 'n'` before a
  jump compares the byte itself and makes no string.
- `.` joins the texts of two values: a string's bytes, a number as `echo`
  prints it, `1` for `true`, nothing for `false` and `null`. `.` binds
  less tightly than `+` and `-`, as in PHP 8: `'a' . 1 + 2` is `a3`.
- A string counts as a number in arithmetic, `++`, `--` and `rand()` when
  it is one as PHP reads it: white space, a sign, digits with a `.` and an
  exponent, white space (`' 5 '`, `'1e3'`, `'.5'`). `'0x1A'` and `'5
  apples'` only start with a number: PHP and nphp warn and use the
  number. `'abc'` and `''` are not numbers: arithmetic on them is PHP's
  `TypeError`, which ends the script.
- A new string takes exactly the memory it needs (one made by `.=` in a
  compiled program may keep room in its block). All strings together
  may hold 1 GiB; a join past that stops the script.
- Interpreter mode builds the joined bytes and counts them; compiled
  programs call the runtime's `nphp_join_values`, which writes them into
  a block of the program's own string heap. Strings written in the script
  are part of the program and never freed.

## Casts, `isset`, `empty` and `unset`

Since epic 17, story 6. `cast_value` (`value_rules.rs`) holds PHP's
results of a cast for both modes:

- `(int)` of a string reads the number at its start, with no warning:
  `'12abc'` is 12, `'1e3'` is 1000, `'abc'` is 0. A whole number too
  large for 64 bits, or a float such as `'1e19'`, gives the largest (or
  the smallest) one; `'1e1000'`, which is INF, gives 0.
- `(int)` of a float cuts what is after the point. One that doesn't fit
  wraps around 2^64, NAN and INF give 0, each with PHP's warning `The
  float ... is not representable as an int, cast occurred`.
- `(string)` of a float has 17 digits at most, as `echo`; of NAN, and
  `(bool)` of NAN, with PHP's warning.
- `(bool)` is the same question as an `if`: in a condition it costs
  nothing.
- A cast of a value written in the script is worked out before it runs,
  unless it gives a warning.
- A cast under an old name (`(integer)`) gives PHP's deprecation when the
  file is read. `(array)` and `(object)` wait for epics 18 and 22.

`isset`, `empty` and `??` read a variable that has no value, or a
character past a string's end, with no warning. For a key that only
starts with a number they differ, as in PHP: `isset($text['1x'])` is
`false` with no warning, and `$text['1x'] ?? 0` reads the character at 1
with PHP's warning `Illegal string offset`. A name that
has no value warns all the same in `isset($$name['x'])`, not in
`isset($$name)`.

`unset` gives the slot back its "no value" tag and lets go of the string
it held. Before story 6 a variable that surely had a value kept it to the
end of its function, and both modes skip the "no value" check of such a
variable. Now `script_bytecode.rs` forgets this at each `unset` of it, at
the head of a loop and after a branch that may run one, and after an
`eval`, an `include` or an `unset` by name that can reach any variable.
Scripts with no `unset` keep every check they
skipped, and their speed.

`unset` of a character is PHP's error `Cannot unset string offsets`; code
from `eval` and included files take away the variables of the scope that
runs them.

The superglobals (`$_GET`, `$_SERVER`; `$GLOBALS` works since epic 18,
story 6) are refused when the
script is read (`not supported`): `isset($_GET)` is `true` in PHP, and
nphp would have said `false`.

## `switch`, `match` and jumps

Since epic 17, story 7. `script_bytecode.rs` turns all of them into the
comparisons and jumps both modes already run:

- `switch` works out its value once and compares it with each `case` by
  `==`, `match` by `===`, in the order they are written, and stops
  comparing at the first that holds. A `case` is worked out only when it
  is reached.
- A value that more than one comparison reads stays in its slot: a step
  of interpreter mode that joins `%` with the comparison after it
  normally drops the remainder, and keeps it here.
- A `match` with no arm for its value runs `StopUnmatched`, which gives
  PHP's `UnhandledMatchError`.
- `break 2` and `continue 2` count `switch` as a loop, as PHP does.
- `goto` can go anywhere in its function or file but into a loop or a
  `switch`. After a label no variable counts as surely having a value,
  as a `goto` can come from where it has none.
- `exit` ends the script from any depth; a string is printed, a number is
  the exit status (its low byte).

## Comparisons and logic

- `==`, `!=`, `<`, `<=`, `>`, `>=` follow PHP 8's comparison of every
  pair of types (`compare_loosely` in `value_rules.rs`, PHP's
  `zend_compare`):
  - two numbers as numbers; NAN is neither equal, below nor above
    anything;
  - `null` or a boolean against anything as booleans, but `null`
    against a string is equal to `''` and below any other string;
  - a number against a string as numbers when the string is one, else
    the number's text against the string, byte by byte;
  - two strings as numbers when both are, else byte by byte.
- `a > b` is worked out as `b < a`, as PHP compiles it.
- `===` and `!==` compare the type and the value (`1.0 === 1` is false,
  `0.0 === -0.0` is true).
- `!`, `&&` and `||` give `true` or `false`; `&&` and `||` leave their
  right side alone when the left one decides, so a variable there with
  no value stops nothing.
- Operators bind as in PHP 8: `||`, then `&&`, then `==` and the like,
  then `<` and the like, then `.`, `+` and `-`, `*`, `/` and `%`, then
  `!` and `-` before a value. `a < b < c` and `a == b == c` are syntax
  errors, as in PHP.
- A test against PHP's own answers covers 25 values of every type,
  paired with each other, with each operator.
- A condition (`for`, and `if` and `while` later) jumps on a comparison
  directly, without making `true` or `false` first. Compiled code
  compares two whole numbers itself and calls the runtime
  (`nphp_is_equal`, `nphp_is_identical`, `nphp_compare_with`,
  `nphp_test_value`) for the rest.
