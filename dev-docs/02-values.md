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
less. The last use frees the block. There are no arrays or objects, so no
value can point back at itself, and counting uses is enough: a loop that
makes a new string on every turn uses no more memory on its last turn
than on its first.

- **Interpreter mode:** `TextValue`, an `Rc` of the bytes.
- **A compiled program:** the runtime's heap (`runtime/text_heap.rs`).
  Blocks of up to 1 MiB come in sizes that are powers of two, from 32
  bytes up. Each size has a list of the blocks freed, which are used
  again first. They are cut from 1 MiB pieces of memory asked from Linux.
  Larger blocks are asked from Linux one by one and given back when
  freed. A string written in the script lives in the program's constant
  data and is never counted or freed.

All the strings of a run may hold 1 GiB together (`MAX_TEXT_TOTAL`), in
both modes. A script that would need more stops with an error instead of
running out of memory.

## Why every value carries its type

The epic proposed keeping a variable as a plain machine number when the
front end can tell that it only ever holds whole numbers. In PHP, though,
almost no variable can be proven to hold only whole numbers: an addition
or `++` that doesn't fit 64 bits gives a float. Script 1's `$sum` and
`$i` could become floats on a long enough run.

So every value carries its type, and the instructions check it:

- the check on a whole number's type costs what epic 12's check that a
  variable has a value cost (one compare of a byte, and a jump that is
  never taken);
- each instruction has a fast path for the types it is likely to meet
  (whole numbers, floats), written inline;
- every other case goes to a general routine.

Script 1 stays the same instructions, and keeps its limits (story 1's
test).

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
