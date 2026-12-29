# How nphp keeps arrays, references, objects and closures

The design of epic 18 (#128), story 1. Epics 18, 19 (#129), 22 (#132)
and 25 (#135) build on it. A story that must change it changes this
document first, in its pull request, and gives what the change costs in
time and memory.

Built so far: strings (epics 13 and 17) and arrays (stories 2 and 3). Each other
part names the story that builds it.

## In short

- Every value stays 16 bytes: its type, and a whole number, a float or
  the address of a **block**.
- A block is a string, an array, a reference or an object (a closure is
  an object). All start with the same 8 bytes: a **count of uses**, and
  the block's kind.
- An array is **one block**: a 32-byte header, then its values one after
  the other, 16 bytes each. A list has nothing else. A table has the
  keys, their hashes and an index after the values. So a loop over the
  values is the same for both.
- An array is copied when it is written to and something else uses it.
- One thread works on a request, so a count is a plain number.
- For the values a real page holds at its end, the design takes **4.5 MB
  where PHP takes 7.6 MB** (WordPress' front page) and **3.3 MB where PHP
  takes 3.7 MB** (Laravel's welcome page): 12% and 13% of all the memory
  PHP uses for the page.

## The header every counted block has

| Bytes | Field | What it is |
|---|---|---|
| 0 to 3 | `use_count` | how many places use the block; all ones: never counted, never freed |
| 4 | `block_kind` | 0 string, 1 array, 2 reference, 3 object |
| 5 | `block_form` | an array's form (0 list, 1 table, 3 a table written in a compiled program); 1 for an object that is a closure |
| 6 | `key_marks` | a table's: 1 when every key it ever had is a whole number, 2 when every one is a string, else 0 (see "Large tables"). A list's: the room PHP's own array has for it, as a power of two in the six bits above those two, 0 for a list that never had more than 8 places (see "A list becomes a table") |
| 7 | `collector_marks` | the collector's colour, and whether the block is on its list (epic 22) |

A compiled program's string has 8 bytes of count, 4 of length, 4 of the
block's size (see "A string"). Read with the new fields, its kind is 0 and its marks
are 0, so its count is the same number whether 4 or 8 bytes are read. **No
instruction for strings changes, so the header costs a string nothing**, in
time or memory.

A count of 4 bytes can't be passed: a place takes 16 bytes, so 4 billion
of them take 64 GiB, and all the strings and arrays of a script together
may hold 1 GiB, even with no memory limit (`MAX_TEXT_TOTAL`, the limit
strings have had since epic 13). Past it the script ends with PHP's error
for memory.

One part of the runtime gives, counts, measures and frees every block, in
each mode: `runtime/text_heap.rs` in a compiled program, nphp's allocator
(`script_allocator.rs`) and Rust's owned types in interpreter mode. The
rules of arrays themselves are in one file that both modes build
(`array_blocks.rs`, story 2), as `value_rules.rs` is today: a rule is
written once, and works on 16-byte values of either mode.

## A string

16 bytes and the string's own in a compiled program: 8 of count, 4 of
length and 4 of the block's size (24 until improvement 18.3, as PHP's: all
the strings of a program are at most 1 GiB, so a length fits in 4). In
interpreter mode (`script_value.rs`: `TextValue`), since improvement 18.3, a string is one
block: 4 bytes of count, 1 byte that says its length, and the string's
bytes from there on, so

| The string | Block in interpreter mode | PHP's block |
|---|---|---|
| up to 7 bytes | 16 bytes | 32 |
| 8 to 11 bytes | 16 | 40 |
| 12 to 27 bytes | 32 | 40 to 56 |
| longer | 16 and the string's own | 24 and the string's own, and 1 |

A longer string has 255 in that byte, and its length in 8 bytes after it.
The bytes a short string does not use are 0, so two of them are compared
as two or four numbers, with no loop. (Until improvement 18.3 a string
took 48 bytes at least: the count was the library's shared pointer, which
keeps a second count that a string never uses, and a string of more than
22 bytes had a second block.)

**The sizes blocks come in.** A compiled program's blocks, for strings
and arrays alike, are every multiple of 8 bytes up to 128, then 4 sizes to
each doubling (160, 192, 224, 256, 320, ...), since improvement 18.3 and
story 6, which came to the same sizes apart:
each size PHP's own memory has is one of them, and a string's header is no
larger than PHP's, so no block is larger than PHP's would be. Until then they
were powers of two (32, 64, 128, ...): for the strings of the two pages
below that held 2.46 MB where PHP holds 2.04, and 3.28 where PHP holds
2.41, 21 and 36% more than PHP; in the new sizes it is 1.95 and 2.33 MB, 5
and 3% less. A string that grows out of its block moves to one half as
large again at least, so `.=` in a loop copies it a few times, as it did
when each block was twice the one before. A block of 64 KiB or more that
is grown out of gives its memory back to Linux at once.

The interpreter a compiled program carries for `eval` and `include` takes
its memory from this heap: a block of its own for what is over 512 bytes,
and small pieces cut from larger blocks. A block for small pieces is first
one the heap has free, the smallest of 1 KiB to 64 KiB, and a new block of
16 KiB only when it has none (`take_piece_block`): with four sizes for each
doubling, a block that a list of the interpreter grew out of is seldom
asked for again at its own size, and would stay in its list, held and
unused.

Interpreter mode's blocks went from steps of 16 bytes to 8 with story 6
(`small_blocks.rs`). For strings as they were kept before improvement 18.3
that takes the two pages' from 2.48 to 2.16 MB, and from 2.73 to 2.51.
(All of these are worked out from the lengths of the pages' strings, not
measured in nphp, which can't run the pages yet.)

## An array

One block:

| Bytes | Field | What it is |
|---|---|---|
| 0 to 7 | the header | above |
| 8 to 11 | `element_count` | what `count` gives |
| 12 to 15 | `used_count` | places used, those of elements taken out included |
| 16 to 19 | `room_count` | places there is room for |
| 20 to 23 | `pointer_place` | the array's own pointer (`current`, `next`; story 4) |
| 24 to 31 | `next_key` | the key `$list[] = ...` takes |
| 32 on | values | 16 bytes for each place |
| after them, a table only | keys | 8 bytes each: a whole number, a string of up to 7 bytes itself, or the address of a longer string's block |
| | hashes | 4 bytes each; one bit says the key is a string |
| | index | at least 1.5 places for each element, a power of two: 1 byte each up to 128 elements, 4 past that. A place of 4 bytes has the element's place in its low bits and the top bits of the key's hash above them |

- **A list** has the keys 0, 1, 2, ... in order: an element's place is its
  key. A place whose element was taken out keeps no value (its type says
  so), and the array stays a list, as in PHP. A list is what PHP calls a
  packed array, and nphp's arrays are lists exactly where PHP's are
  packed, because a script can tell the two apart by the key
  `$list[] = ...` takes:
  - a list ends at its last element: when that one is taken out, the
    places before it that hold nothing go with it, and the next key
    stays;
  - a value written by a key past the end makes the next key the one
    after it, also when the list had a later key before
    (`$t = [1, 2, 3]; unset($t[2]); unset($t[1]); $t[1] = 5; $t[] = 6;`
    gives the keys 0, 1 and 2). A table keeps its largest key.
- **A table** keeps the elements in the order they came. Its index gives a
  key's place: the hash picks where to look first, then the next ones in
  turn. The index has no place of an element that was taken out: taking
  one out moves each place that follows it back to where a search for
  its key still reaches it, so a table whose elements are taken out and
  added by turns keeps its searches as short as they were.
- **A list becomes a table** when it gets a key that is a string or below
  0, the key of an element that was taken out of its middle (the order of
  the keys would change), or a key too far past its end, by PHP's rule:
  the list stays one for a key below the room PHP's own array has for it
  (8 places, and twice as many each time the list outgrew it), and for
  one below twice that room when more than half of it holds elements.
  nphp's blocks have the room they need, not PHP's, so the room PHP has
  is worked out: the next power of two from the places used, 8 at least.
  When a list is made shorter, that number is kept in one byte of the
  header that was spare (`key_marks`, as a power of two), for PHP's
  array never gets smaller. A table never becomes a list again, but for
  one with no element that is copied: PHP's copy of an array with no
  element is a new array that keeps only the next key, and so is nphp's.
  The values don't move within the block, only the block grows.
- **Room** doubles when it runs out (4, 8, 16, ...). An array written in
  the code, or a copy, has just the room it needs. A block over 1 MiB
  grows where it is or is moved by Linux without a copy (`mremap`), as a
  long string does today. When the room runs out and more than one place
  in 33 of those used has no element, the places are closed up where they
  are and the room is not made larger: PHP's own rule. When the last
  elements are taken out, their places are given back at once, so adding
  and taking out the last element by turns never closes anything up.
- **An empty array** is one block that all share and nobody counts.
- An array written in the code is a list when its keys make one in PHP
  (`[0 => 'a', 1 => 'b']`, and `[5 => 'a']`, with five places that hold
  nothing), and a table from its first element when one of its written
  keys is a string that is no whole number.
- An array written in the code, whose values are all written too, is a
  block in the program's constant data that is never counted. When its
  keys are all written and different and some values are not, up to 256
  elements, that block has `null` in their places: a copy of it is taken,
  and each value put in its place, with no key looked for.
- A table in a compiled program's constant data has its hashes worked out
  when compiling, so with a number that is the same for every run (form
  3). A copy that gets a new key makes its hashes again with the
  process's own number.

### Why values and keys are apart

The values are in the same place in a list and in a table, so `foreach`,
a copy and freeing have one way for both, in the interpreter and in the
code the compiler writes. An element of a table takes 28 bytes and 2 or 8
for its index, where PHP takes 32 and 4.

### Short keys are in the table itself

Since improvement 18.3 (`key_texts.rs`), in both modes: a string key of up
to 7 bytes (`name`, `id`, `k9999`) is kept in the 8 bytes a table has for
each key, its lowest byte twice the length and one more. A block's address
is even, so that byte says which of the two it is (a compiled program
puts the strings written in the script at even addresses of its constant
data for the same reason). Such a key takes no
memory of its own, and a search reads nothing outside the table to
compare it. A short key is never kept as an address, so two keys are the
same exactly when their 8 bytes are, or when both are addresses of
strings with the same bytes.

`foreach ($rows as $key => $value)` has to give `$key` a string, so one is
made when a short key is read. For a key read twice, the string is kept
and given again (16 at most, see "What nphp keeps" in the overview): the
usual loop over rows with the same few keys makes no string for each row.
Each is kept at the place its key has in its table, not by a hash of the
key: by a hash, two keys of one row could share a place, and each then
took the other's on every row.

### Why the index starts at one element

Nine out of ten tables of a WordPress page have 8 elements or fewer, so a
table with no index was measured: looking at each hash in turn.

| Elements | Each hash in turn | By the index |
|---|---|---|
| 4 | 2.6 ns | 1.0 ns |
| 8 | 6.2 ns | 1.7 ns |
| 16 | 9.3 ns | 2.6 ns |

The index wins at every size, and 1-byte places make it 4 to 16 bytes.

**Two functions make tables with no index** (epic 21, story 1).
`array_column` with an index column and `array_count_values` make a table
in every call, and a script often looks for nothing in it. When it has 2
to 64 keys, all whole numbers or all packed strings, the first byte of
its index says that there is none (`UNMADE_INDEX` in `array_blocks.rs`)
and its hashes only say of which kind its keys are. A search in such a
table compares the key with all of its keys, four at a time with AVX2.
Whatever needs a hash or the index (an element added or taken out, more
room, a spread, a search on another processor or for a key that isn't
there) makes both first, once, in `make_index`. The room for them is
there from the start, so the table takes no more memory and no less.

### Large tables

What improvement 18.3 changed, for tables whose keys no longer fit what
the processor keeps near (10,000 keys and more). A search of such a table
waits for memory, not for instructions, so each piece of memory a search
does not read counts:

- **The hash's top bits are in the index.** A search compares them before
  it reads anything of the table: with 10,000 keys 17 bits are kept, so a
  search reads the key of the element it looks for, and no other.
- **A table knows what its keys are** (`key_marks`). In a table of whole
  numbers only, or of strings only, a search does not read the row of
  hashes to know what a key is, and a key of the other kind is not looked
  for at all.
- **No place is kept for each key of a large table.** The 2,048 places
  where keys were last found are used by a table only while it is
  small enough: up to 16,384 used places for a whole number or a string
  written in the script, up to 1,024 for a string worked out when the
  script runs. A larger table found another key's place there more
  often than its own, and looking at it was a wait for memory with
  nothing found: one read for a whole number, two for a string (the
  table's key, then that key's bytes), which is why a string's limit is
  lower. Both limits were timed, on 10,000 keys: with 16,384 for all
  keys the part of `isset` and `unset` took a sixth longer compiled,
  with 1,024 for all the part of whole numbers a sixth longer. For the
  keys it used last (the statement after `$labels[$key] = $text` reads
  `$labels[$key]`) a larger table has 32 places of 8 bytes: 256 bytes,
  the same for a table of a million keys. Each has a number that says
  whose it is, so a search reads nothing of the table for another key.
- **A string key is hashed once** where a script takes an element out
  (`unset($labels[$key])`) or writes one that is not there: the search
  that finds nothing gives the place of the index to write.
- **The last string key a table did not have is kept**, one for a thread
  or a program (`LastMiss`, 32 bytes), for tables of every size:
  `isset($labels[$key])`, then `empty` and `??` of the same key, or
  writing it, asks for it again, and the answer reads nothing of the
  table and hashes nothing. It is forgotten when the index of any table
  changes and when any table's memory is given back or used again.

The time goals of small arrays hold up to about 1,000 whole-number keys
and 10,000 string keys. From 3,000 to 30,000 keys nphp waits for memory
more than PHP does: it reads the index, the key and the value from three
rows where PHP reads its index and one element, and its index is twice
as large. At 100,000 keys both wait as long, and nphp's lead is what its
shorter instructions leave. The numbers, and what would come next (the
key, the hash and the value of an element in one piece), are in
`08-benchmarks.md`.

### Lists of plain whole numbers or floats

They could be kept 8 bytes each, with no type. They are **not**: of the
3,047 lists that aren't empty in the two pages, 420 hold only whole
numbers and none only floats, and with few elements each. Reading the
type of each value costs a loop 0.11 ns for each element (0.52 against
0.41), and a second form would cost every read and write of every array a
check. A compiled `foreach` reads the values straight from the row, with
the type looked at in its loop.

### When a copy is made

`$copy = $list`, a parameter and `return` add 1 to the count. A write
first looks at the count: 1, and the array is written to where it is; more,
and the variable first gets a copy of its own. A copy takes the values,
adds 1 to the count of each block among them, and copies keys, hashes and
index as they are. **Arrays inside are shared, not copied**, until they are
written to. The look at the count and at the bounds costs a write 0.18 ns
(0.57 against 0.39).

A function that only reads an array copies nothing.

### `foreach`

A `foreach` holds the array itself, as one more use of it, and the place
it is at, in two slots of its own. It never copies the array: when the
loop's code writes to the variable, that write makes the copy, as any
write to a shared array does, and the loop goes on over the array as it
was. The array is let go of when the loop ends, by `break`, `continue`
or `return` out of it too; after a `goto` out of it, when the function
ends or the loop starts again.

### An array's own pointer

`current`, `key`, `next` and the others use a place in the array's header
(`pointer_place`). Moving it is a write: a shared array is copied first,
and, as in PHP, a copy of an array whose pointer is past the end starts
again. A write that finds nothing to change (`next` with one element,
`unset` of a key that isn't there, `+=` that adds nothing) makes that copy
too, but only when the pointer is past the end (`leave_end`), as nothing
else shows it.

A pointer past the end of a list that is made a table keeps its number, as
in PHP, while the places that hold nothing are closed up
(`find_closed_end`): after `$items = [7 => 1]; next($items); $items[] = 2;`
it is at place 8 of an array with two elements, so `key($items)` is `null`,
and it is at an element again only once there are nine. It takes no memory
(the same four bytes), and only a rebuild that finds the pointer past the
end works it out.

What is left to differ is **a table** (not a list) that lost elements,
whose places are closed up while its pointer is past the end or on an
element that was taken out. PHP closes them up when its own room is full,
or when it copies the array, and the pointer keeps its number: with
`$items` of the 8 keys `'a'` to `'h'`, after `unset($items['b']);
end($items); next($items); $items['i'] = 9;`, `key($items)` is `null` in
PHP and `'i'` in nphp. nphp's room is smaller, and not the same in both
modes, so its pointer stays as far from the end as it was, or goes to the
next element there is: no script can tell when the places were closed up,
and the modes agree. To do as PHP does, an array would have to hold PHP's
room and PHP's count of places, or as much room as PHP's. In 15,000
scripts of random moves and new elements, with nothing taken out, both
modes printed what PHP 8.5.13 printed; of 15,000 that take elements out
too, half of them with copies, 305 differed, all in this way.

A temporary value that is a variable's own array (`(array) $list ===
$other`, `($is_first ? $list : $other)[0]`, what a call gives back,
`[$list] == $other`) goes when its statement ends, and one of a condition
at the condition's jump (`BlockCompiler::note_held_value`), as what a call
is given goes when the call ends, also where its body is copied. That is so
in every scope that changes an array in place
(`UnsetScope::changes_arrays`), and only where the value may be an array; a
compiled program leaves a string there, whose room the next one takes. Kept
until the same place ran again, such an array made the next write to
`$list` copy it all, where PHP copies nothing, `next($list)` with the
pointer past the end start again, and, in an array whose elements were all
taken out, a small key written next the one that `$list[] = ...` goes on
from: PHP's copy of an array with no element is a new one
(`held_array_uses.php`).

Three are still held longer than in PHP:

- an array read from another one (`$rows[0] == $other`, then
  `$rows[0][] = 1`), until the same place runs again: letting go of each
  element read would cost every loop that reads some;
- those in an array made only to be taken apart
  (`[$first, $second] = give_pair($list, 1)`), which is filled again where
  it is: variables have what is in it;
- one that the rest of its own statement writes, until that ends.

(The key `$list[] = ...` takes after the last elements of a list were taken
out and a smaller key was written was a second one: it is PHP's since story
3.)

### Keys

The rules are PHP's (`'8'` is 8, `'08'` is a string, `true` is 1, `null` is
`''`, a float loses its fraction with a deprecation). A key written in the
code is made ready when the code is read, with its hash. The hash is
nphp's own (`name_hasher.rs`), started with a number picked for each
process, so nobody can prepare keys that all fall in one place. PHP shows
the order keys came in, never the order of its hashes, so no script can
tell.

In a compiled program, equal strings of the code are one block, and a
place in the code that reads or writes a written key remembers the place
in the array where it was last. It looks there first: the same address at
that place means it is found, with no hash and no call. It is a guess that
is checked each time, never an answer that is kept.

## A reference (epic 19, story 3)

A block of 24 bytes: the header, then one value. `$second = &$first` makes
one, moves the value into it, and puts its address, with the type
"reference", into both variables. Every read and write of a variable goes
through it when the type says so; the compiler knows for most variables
that it can't be one.

An array holds a reference as it holds any value. A copy of the array
shares it, so a write through one array is seen in the other: PHP's
behaviour. A reference used by one place only is taken apart where the
array is copied, also as PHP does.

A bit of the array's form says that it may hold references. The quick
ways to an element compare the form first, so an array with none pays
nothing for it.

A `foreach` by reference keeps a record of 40 bytes while it runs
(`walk_records.rs`): the array, the place it goes to next and the last
element it made a reference. Where an array's elements are moved (a key
taken out, more room), the records of the loops over it are told. The
loop moves its one reference on from element to element when nothing else
has it: a loop over a million elements makes one block, not a million.

## An object (epic 22)

A block: the header (8 bytes), its class (8), its number (4,
`spl_object_id`), how many properties it has places for (4), the table of
properties it got beyond those its class declares (8, usually none), then
16 bytes for each declared property, in the class's order. The variable
holds the address and counts as one use: two variables with the same
object share it, and a write never copies. `clone` makes a new block and
copies the properties as an array's copy does; the table of others is
shared until written to.

## A closure (epic 19, story 5)

A block of its own (`closure_blocks.rs`), of 24 bytes: its uses (4), how
many values it holds (4), its function's number (8), the program the
function is of (4: the script, or code from `eval`) and whether it is a
named function turned into a value; then 16 bytes for each variable it
takes and each `static` one its function has. One taken by value is a copy
of the value; one taken by `&`, and a `static` one, is a reference. PHP
takes 384 bytes for a closure.

Epic 22 makes it an object of the class `Closure`, with `$this` and the
class it may see the inside of (16 more bytes): nothing can ask a closure
for them before there are classes.

## Circles (epic 22, story 7)

Arrays, objects and references can hold each other in a circle, so their
counts never reach 0. Strings can't, and are never looked at.

- When the count of an array, object or reference goes down and isn't 0,
  the block goes on the collector's list, once (`collector_marks`). An
  array whose values are all plain or strings doesn't.
- The collector runs when the list has 10,001 blocks, as PHP's does, when
  the script calls `gc_collect_cycles`, and never in between: only at the
  end of a statement, where no instruction is half done.
- It takes away, in counts of its own, the uses that come from inside the
  group. A block left with none is only held by the circle.
- Then `__destruct` runs for each object of the circle in the order the
  objects were made; the ones still unused after it are freed.
- At the end of the script the variables of the top level are let go of in
  the order they were made, and what each was the last to use is
  destroyed there; then every object that is left, in the order they were
  made.

## One request, one thread at a time

A block belongs to one request. A count is changed by a plain addition:
no lock, no atomic instruction, in both modes. Two checks hold this from
this story on:

- nphp doesn't build if a value could be handed to another thread
  (`script_value.rs`);
- a test reads the machine code of a compiled program and of the runtime
  it carries, and fails at an instruction with the `lock` prefix.

What requests share is only read, never counted and never changed:

| Shared | Where |
|---|---|
| a compiled program's code, and its constant data: strings and arrays written in it, names, paths, settings | the program's file, mapped to be read only |
| PHP's own tables: functions, constants, settings | nphp's program |

In interpreter mode each thread reads and prepares files for itself, and
keeps what it prepared for itself. Nothing is shared between threads but
nphp's own state: the listening socket and how many bytes all strings
hold.

## Compiled code

- **In registers**: whole numbers of loops, as today, and a `foreach`'s
  place. A block's address may be in a register only between two
  instructions that can't write to its variable; the count is always in
  memory, so a warning's handler, `eval` or the collector sees it.
- **Written in place, with no call**: reading a list by a whole number, a
  written key found where it was last, writing over an element of a list
  only one variable uses, `count`, each turn of `foreach`.
- **By a call to the runtime**: making and growing an array, any other
  key, copying, freeing, comparing.

## What it takes for granted of the machine

Addresses of 8 bytes; the lowest byte of a number first; pages of 4 KiB;
a value read and written as two 8-byte halves. Only the runtime's memory
file and the part of the compiler that writes machine code know these, so
a second kind of processor changes those (epic 33, story 10).

## The bytes each takes

For a million elements. The design's are worked out, the room that
doubling leaves over included (1,048,576 places); the others were measured
on Dec 23, 2026 (story 6), all the same way: how much the process holds
at its peak, less what the same script holds without the array.

| Each element | PHP 8.5 | The design | Interpreter mode | Compiled |
|---|---|---|---|---|
| a whole number in a list | 17.9 | 16.8 | 16.1 | 17.1 |
| a string of 10 bytes in a list | 56.2 | 56.8 | 56.2 | 57.1 |
| an element with a text key of 10 bytes | 80.8 | 77.8 | 77.4 | 78.4 |
| an array of 3 numbers, in a list | 236.5 | 96.8 | 96.2 | 97.2 |
| an object with 3 properties, in a list | 121.2 | 96.8 | no objects yet | no objects yet |

Compiled, an element takes up to half a byte more than the design: the
smaller blocks the array grew from, which nothing else has asked for.
Before the sizes above changed, a compiled program held 80.9, 102.3 and
145.0 bytes for the strings, the text keys and the arrays, and interpreter
mode 63.8, 85.2 and 96.0. `arrays_test`
(`take_the_bytes_the_design_says`) fails when an element of either mode
takes more than 17.4, 57.4, 78.7 or 97.4 bytes.

## A real page

`comparison/page_values/` counts what a request holds when it ends: every
string, array, object, closure and reference PHP can still reach, each
once, with the bytes PHP's own allocator gave it. It runs after the page
(`auto_append_file`), so no file of the site changes. It is in C, called
by a short PHP file, because a PHP script can't see which variables share
a string or an array.

WordPress 7.1.5, front page after a fresh installation:

| | How many | PHP | The design |
|---|---|---|---|
| strings | 36,842 | 2,041,200 | 1,947,528 |
| lists | 2,565 | 530,112 | 176,560 |
| tables | 10,461 | 4,712,536 | 2,087,584 |
| objects | 1,446 | 304,240 | 252,464 |
| closures | 8 | 3,072 | 480 |
| references | 311 | 9,952 | 7,464 |
| **all** | 51,633 | **7,601,112** | **4,472,080** (59%) |

Laravel 13.44.1, welcome page:

| | How many | PHP | The design |
|---|---|---|---|
| strings | 19,504 | 2,407,408 | 2,331,112 |
| lists | 649 | 127,936 | 40,800 |
| tables | 503 | 969,928 | 837,632 |
| objects | 921 | 85,928 | 71,776 |
| closures | 212 | 81,408 | 12,224 |
| references | 51 | 1,632 | 1,224 |
| **all** | 21,840 | **3,674,240** | **3,294,768** (90%) |

PHP uses 36.7 MB in all for WordPress' page and 25.5 MB for Laravel's: the
rest is the site's code, prepared to run. The design's values are **12.2%
and 12.9%** of that, so the 25% of a page's memory leaves nphp as much
again for the site's code. Strings are the largest part of Laravel's page
(1.7 MB of its 2.3 are the strings' own bytes), which no header changes.

Two things would bring it down further, if a real site shows the need:
a string's header of 16 bytes (WordPress' strings 1.64 MB in place of
1.95), and values that are not kept twice. Neither is planned.

To count again, with the site running on any database:

```bash
gcc -O1 -shared -fPIC $(php-config8.5 --includes) comparison/page_values/count_page.c -o /tmp/count_page.so
```

```bash
cd <the site's public folder> && PAGE_COUNTER=/tmp/count_page.so PAGE_VALUES=/tmp/page.txt php8.5 -d ffi.enable=1 -d auto_append_file=<this repository>/comparison/page_values/count_page.php index.php > /dev/null
```

```bash
python3 comparison/page_values/sum_page.py /tmp/page.txt
```

## Six scripts, step by step

What each prints is PHP 8.5's output. The story that builds each part
makes its script a test.

### A copy, then a write (story 3)

```php
$list = [1, 2];
$copy = $list;
$copy[] = 3;
echo count($list), ' ', count($copy), "\n";   // 2 3
```

1. `[1, 2]` is written in the code: a block that is never counted. `$list`
   holds its address.
2. `$copy` gets the same address; nothing is counted.
3. `$copy[] = 3` finds a block it can't write to: it makes a copy with
   room for 4 and a count of 1, puts its address in `$copy`, and writes 3
   at place 2.
4. `$list` still has the first block: 2 elements.

An array is copied only when two places really have it. Three places
would have a use of it for no reason, and give it up before the write
(`array_copies.php` and `share_arrays_until_a_write` fail when one
doesn't):

- `$$name[] = 3` works on a temporary value: the array is **moved** there
  (`ReadByName` with `is_taken`), the variable has `[]` meanwhile, and
  gets it back after the change. An error in between stops the script
  today; when `try` comes, what catches it must find the array back in
  the variable.
- A short function that changes one element of its parameter and gives
  it back (`$changed = change_copy($kept, $place, $value)`) has its body
  copied where it is called, and what it gives back is **moved** to
  `$changed`. From the second turn on, `$changed` holds the copy the
  turn before made: when nothing else uses it and it has the keys of
  `$kept` at the same places, the values of `$kept` and the new one are
  written over its own, and no block is asked for or given back. A
  string or an array among the values is shared and counted as in any
  copy. What shares the earlier copy (`$seen[] = $changed`) keeps it:
  the block is then not `$changed`'s alone, and a new one is made
  (`changed_copies.php`).
- `+` of two arrays gives the left one itself when the right one adds
  nothing, with no copy, but for an array that holds `NAN` at its top:
  PHP's sum is always a new array, and one with `NAN` in it is not equal
  to the array it was made from, so nphp makes that copy
  (`split_unequal_copy`, `nan_arrays.php`). An array written in the
  script with `NAN` in it is never shared with another written the same
  way, for the same reason.
- Code from `eval` in a compiled program gets the arrays of the
  variables it can reach moved to it, and gives them back when it ends,
  also when it stops.
- A compiled call by name (`$name($list)`, `call_user_func`) lets go of
  the arrays it was given as soon as the call ends.

### `&`, then a write (epic 19, story 3)

```php
$first = 1;
$second = &$first;
$second = 2;
echo $first, "\n";   // 2
```

1. `&$first` makes a reference with the value 1. Both variables hold its
   address: count 2.
2. `$second = 2` sees the type "reference" and writes 2 inside it.
3. Reading `$first` goes through the same reference: 2.

### A reference inside an array that is copied (epic 19, story 3)

```php
$value = 1;
$list = [&$value, 10];
$copy = $list;
$copy[0] = 2;
$copy[1] = 20;
echo $value, ' ', $list[0], ' ', $list[1], "\n";   // 2 2 10
```

1. `$value` and place 0 of `$list` hold one reference: count 2.
2. `$copy = $list`: the array's count is 2.
3. `$copy[0] = 2` makes the copy first, as the count is not 1. Place 0 of
   both arrays has the reference now (count 3). The write goes through it:
   `$value` and `$list[0]` are 2.
4. `$copy[1] = 20` writes in the copy only: `$list[1]` is still 10.

### Two objects that hold each other, then dropped (epic 22, story 7)

```php
class Node {
    public $other;
    public function __destruct() { echo "gone "; }
}
$first = new Node;
$second = new Node;
$first->other = $second;
$second->other = $first;
$first = $second = null;
echo 'dropped ', gc_collect_cycles(), "\n";   // dropped gone gone 2
```

1. Each object is used by its variable and by the other's property: 2.
2. `= null` takes each down to 1, not 0: both go on the collector's list.
3. `echo` prints `dropped `, then `gc_collect_cycles()` runs. Taking away
   the uses inside the group leaves 0 for both, so only the circle holds
   them.
4. `__destruct` runs for the first, then the second. Neither is used
   again, so both are freed: 2.

### A closure that takes a variable by `&` (epic 19, story 5)

```php
$count = 0;
$add = function () use (&$count) { return ++$count; };
$add();
$add();
echo $count, "\n";   // 2
```

1. `use (&$count)` makes a reference: `$count` and the closure hold it.
2. Each call gives its own `$count` the same reference, and `++` writes
   inside it.
3. `$count` outside reads 2.

### `__destruct` at the end of the script (epic 22, story 7)

```php
class Named {
    public function __construct(public $name) {}
    public function __destruct() { echo $this->name, ' '; }
}
$first = new Named('first');
$second = new Named('second');
$kept = $first;
echo "end\n";   // end, then: second first
```

1. The first object has 2 uses, the second 1.
2. At the end the variables are let go of in order. `$first`: 2 to 1.
   `$second`: 1 to 0, so its `__destruct` runs. `$kept`: 1 to 0, so the
   first object's runs.
