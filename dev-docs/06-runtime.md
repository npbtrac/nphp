# The runtime: how PHP values are stored

`crates/nphp_runtime` holds the data structures every PHP value lives in,
and PHP's rules for converting and comparing them. Everything the engine
does later (variables, functions, objects, WordPress, Laravel) is built on
it. These decisions are expensive to change, so each one is explained
here.

Nothing in this crate runs PHP code. The bytecode compiler and VM (roadmap
step 2) will use it.

## Values

A PHP value is a `PhpValue` (`php_value.rs`):

| Kind | Stored as |
|---|---|
| `null`, `true`/`false`, int, float | directly: `Null`, `Bool`, `Int(i64)`, `Float(f64)` |
| string | `String(PhpString)`: shared bytes |
| array | `Array(PhpArray)`: shared ordered map |
| object | `Object(ObjectHandle)`: a handle to shared storage |
| resource | `Resource(ResourceHandle)`: a handle to Rust data an extension owns (a stream, a stream context) |
| reference (`&$x`) | `Reference(PhpReference)`: a shared cell holding one of the above |

Copying a value is always cheap. Strings and arrays are shared, and only
copied when a shared one is changed ("copy-on-write", below). Objects are
never copied by assignment, as in PHP: `$b = $a` gives two handles to the
same object.

## Resources

A resource (`php_resource.rs`) follows php-src's resource list: ids
start at 1 in each request and are never reused, `fclose()` closes it
but the value stays (`resource(5) of type (Unknown)`, "resource (closed)"
to `gettype()`), and it is freed with the last value that holds it,
which closes a file nobody closed. As a value it is its id: `(int)`, a
comparison with a number, an array key (with PHP's warning); no type
declaration but `mixed` accepts one. The command line opens `STDIN`,
`STDOUT` and `STDERR` (ids 1 to 3) after the extensions start.

php-src opens a stream inside many functions (`file_get_contents()`,
`include`, `scandir()`, `DirectoryIterator`, ...), and each of those
uses up an id. nphp reads those files through `FileAccess` without a
stream, and uses up the id itself (`php_stream::consume_stream_id()`),
so the ids a script sees are PHP's.

## Strings are bytes

PHP strings can hold any bytes: binary data, Latin-1, broken UTF-8. Every
PHP string function works on bytes, and `strlen("é")` is 2. So nphp never
uses Rust's `String` for PHP values. A `PhpString` (`php_string.rs`) is
a reference-counted byte vector. Cloning it shares the bytes, and
appending to a shared string copies them first.

`$text .= $more` appends in place when the variable (or array element, or
property) holds the only copy, as php-src's `concat_function()` extends
its result: the VM drops the copy it read before appending, so the
string isn't shared at that point (`append_text_in_place()` in
`script_runner.rs`). The buffer grows by doubling, so a loop of appends
is linear: 200,000 one-byte appends take 0.018 s (php 0.003 s), where
copying the string on every append took 0.53 s
(`tests/differential_run/language_string/concat_assign.php`).

## Arrays: ordered hash maps with copy-on-write

A PHP array is one structure that does the work of a list, a dictionary
and an ordered set. Keys are ints or strings, and iteration follows
insertion order. `PhpArray` (`php_array.rs`) has two forms:

- **Packed list:** for arrays whose keys are 0, 1, 2, … in order, like
  `[1, 2, 3]` or arrays built with `$a[] = ...`. The elements are a plain
  vector, with no hashing.
- **Hash table:** for everything else. Elements sit in a vector in
  insertion order, with an index from key to position. Removing an element
  leaves a hole, so the order of the rest is unchanged. The vector is
  compacted when more than half of it is holes.

A list switches to the hash form by itself when it gets a string key, a
key out of order, or loses an element from the middle.

**Copy-on-write.** `$b = $a` doesn't copy the array: both share the same
storage. The first change through either one makes it a private copy
first. Passing arrays to functions and returning them is therefore cheap,
which matters because WordPress and Laravel pass large arrays around
constantly.

Details copied from PHP:

- **String keys that look like integers become ints.** `"42"` and `"-7"`
  become ints, but not `"042"`, `"+1"`, `"1.0"`, `" 1"` or `"-0"`.
- **The next key for `$a[] = ...`** is one more than the largest int key
  ever used. It doesn't go down when elements are removed. After a
  negative key, `[-5 => 'a']`, the next key is -4. When that key would go
  past `PHP_INT_MAX`, PHP's "Cannot add element to the array as the next
  element is already occupied" applies.
- **The internal pointer** (`current()`, `next()`, `reset()`, `end()`)
  moves the same way as PHP's, including when the current element is
  removed.
- **A reference only one place uses becomes a plain value when the array
  is copied.** This is PHP's `zend_array_dup` rule:
  `$x = 1; $a = [&$x]; unset($x); $b = $a;` gives `$b` its own value.

## References are shared cells

`$b = &$a` makes `$a` and `$b` two names for one cell. `PhpReference`
(`php_reference.rs`) is that cell: a reference-counted, mutable box
holding one value. Every place bound to the reference holds the same
handle, so a write through one is seen through all of them. References
can also sit inside arrays (`$r = &$array['key']`) and object properties.
A reference never holds another reference.

## Memory: reference counting, not a tracing garbage collector

PHP frees a value the moment the last thing using it goes away, and runs
an object's `__destruct` at that exact moment. Both frameworks rely on
that timing, for example to close files and release locks. A tracing
collector (like Java's) would run destructors at some unpredictable later
time, so nphp counts references like PHP does: Rust's `Rc`.

`php_object.rs` copies PHP's object behavior:

- **Object ids** (`spl_object_id()`, the `#3` in `var_dump`) are the
  lowest free ones, and a freed id is reused, most recently freed first.
  Scripts print these ids, so they must match.
- **Destructors:** when the last handle to an object with `__destruct`
  goes away, the object isn't freed yet. It goes into a queue
  (`take_pending_destructor_items()`), and the engine runs the destructor
  right away. Its id is released only once its memory really is freed. A
  destructor never runs twice, even if it stores `$this` somewhere
  ("resurrection").
- **Long chains** of objects (each holding the next) are freed with a
  work list instead of recursion, so they can't overflow the stack.

- **A failed constructor:** when an exception leaves a `new` expression
  before the constructor returned, the engine marks the object as
  destructed and drops it (php-src's `zend_object_store_ctor_failed()`):
  its destructor never runs and its id is free again at once. The
  arguments of calls that were being prepared are released too.
- **Destructors inside built-ins:** a built-in function that releases
  values and then goes on calls `NativeContext::run_released_destructors()`
  after each one, so destructors run where PHP runs them (inside
  `zval_ptr_dtor()`): `SplFixedArray::setSize()` destroys elements one by
  one, and a destructor that resizes the array only records the size, as
  php-src's `cached_resize` does.

**Cycles.** Reference counting can't free a cycle: `$a->self = $a`, or
`$x[0] = &$x`. `cycle_collector.rs` ports php-src's `zend_gc.c`:

- An object or array whose `Rc` count drops to a value other than zero
  (or a reference cell's value, when the cell's count drops) is a
  *possible root*: it goes into the root buffer once (a slot index kept
  in the value, as php-src's `GC_INFO`), and leaves it when it is freed.
  The hot path is a strong count check and a mark check in `Drop`.
- `gc_collect_cycles()`, or the engine at the next instruction once the
  buffer holds 10,000 roots (with php-src's threshold adjustment), walks
  everything the roots reach and subtracts the references that come from
  inside that graph from each value's strong count (trial deletion). What
  is still referenced from outside, and everything it reaches, stays; the
  rest is garbage. An object payload (closures, generators, SPL classes)
  shows what it holds through `ObjectPayload::visit_held_values()`; one
  that doesn't is never collected through its payload (safe, not
  complete). Closures, generators, fibers, `ArrayObject`,
  `ArrayIterator`, `SplFixedArray`, `SplObjectStorage`, `WeakMap` and
  SimpleXML do (generators, fibers, `SplObjectStorage` and `WeakMap`
  since epic 9: see [07-compiler-and-vm.md](07-compiler-and-vm.md#long-running-scripts-epic-9-part-b)).
- The buffer is php-src's slot for slot (reused slots, the two-finger
  compaction, garbage appended in php-src's walk order), so destructors
  run, ids are freed and `gc_status()` counts as in PHP. Garbage objects
  with a destructor have it called first (by the engine, in
  `script_runner/cycle_collection.rs`), what they reach is kept for the
  next pass, and the collection runs once more; an object its destructor
  stored somewhere survives.
- Copies the engine makes only for itself (an operand read, a built-in's
  arguments, a temporary after its last read) are dropped with
  `PhpValue::drop_engine_copy()`, php-src's `zval_ptr_dtor_nogc()`: they
  don't make values possible roots, which keeps the buffer (and
  `gc_status()['roots']`) close to PHP's.

What is left when the request ends is still released by
`request_memory.rs`: `collect_live_object_items()` lists the objects still
alive, in id order, which is the order PHP runs their destructors at
shutdown, and `release_request_memory()` clears every object's properties
and every reference cell.

Everything is single-threaded: one request runs on one thread, so nothing
needs locks. A server (`nphp fpm`) runs several requests at once, one per
worker thread: the runtime's state (object ids, resources, the cycle
collector, the allocation counters) is thread-local, and only compiled
units, which hold no values, are shared between threads.

## `memory_limit`

The `nphp` binary's global allocator (`allocation_counter.rs`) counts the
bytes allocated (`memory_get_usage()`) and enforces `memory_limit` the way
PHP 8.5's memory manager does (`zend_alloc.c`). The counters are
thread-local (a constant-initialized thread-local with no destructor, so
reading it in the allocator is one memory access): each worker thread of
a server counts and limits its own request (and each request reports
its usage from the same start, see
[10-web-server.md](10-web-server.md#the-limits)). The same counters carry the
`max_execution_time` interrupt (see [10-web-server.md](10-web-server.md#the-limits)),
which the engine checks with the memory limit after every instruction. The limit counts what the
request allocates: what was in use when it started (the extensions, which
php-src keeps outside its request heap) isn't part of it. nphp's values,
objects and frames take more memory than php-src's (an object with two
properties, several times more), so the limit allows two of nphp's bytes
for each of PHP's (`FOOTPRINT_RATIO`): a script that fits in PHP's
`memory_limit` fits in nphp's. Messages, `ini_set()`'s check ("Current
memory usage is ...") and `error_get_last()` stay in PHP's numbers. The
allocator
compares one number on every allocation; everything else happens only
once the limit is passed.

A Rust global allocator must not unwind, so it can't stop the script in
the middle of an allocation. PHP 8.5 can't either (its "delayed OOM"):

- passing the limit makes the error *pending*; the allocation succeeds.
  The frame loop checks for a pending error after every instruction and
  stops the script with PHP's `Fatal error: Allowed memory size of N bytes
  exhausted (tried to allocate M bytes)`, at the instruction's line (the
  stack trace shows only the innermost call, as php-src's does). As after
  any fatal error, no destructor runs any more, the output buffers are
  discarded (php-src's `php_error_cb()`), the frames the script stopped in
  are released, and the shutdown functions run; `error_get_last()` sees
  the error. The shutdown gets one 2 MiB chunk of room above the limit:
  php-src hands out small blocks from chunks it already holds without
  checking the limit, nphp counts every byte;
- functions that allocate an amount computed from their input ask first
  (`reserve_memory_room()`, php-src's fallible allocation): `str_repeat()`
  and `range()` stop before allocating, and `json_decode()` and
  `unserialize()` stop building values once the error is pending;
- the hard limit (twice `memory_limit`, or the limit plus 1 GiB above
  1 GiB) ends the process with PHP's `Hard memory limit of N bytes
  exhausted` message on standard error and exit code 137. nphp applies it
  to what is still allocated after the error became pending (php-src also
  to a single huge allocation, which nphp's values, laid out differently,
  can't be compared with), to sizes checked with
  `reserve_required_room()` (a string padded to a huge offset), and to an
  allocation the system refuses past the limit (which would otherwise make
  Rust abort).

The sizes in "tried to allocate" are nphp's own allocations, not php-src's
(which counts in 2 MiB chunks and page-rounded huge blocks); php-src's
tests match them with `%d`.

## Converting values

`value_conversion.rs` is PHP's `(bool)`, `(int)`, `(float)` and
`(string)`:

| From | `(bool)` | `(int)` | `(float)` | `(string)` |
|---|---|---|---|---|
| null | false | 0 | 0.0 | `""` |
| true / false | | 1 / 0 | 1.0 / 0.0 | `"1"` / `""` |
| int | false only for 0 | | exact or nearest | decimal |
| float | false for 0.0 and -0.0 | truncated (see below) | | see "Printing floats" |
| string | false for `""` and `"0"` | its leading number | its leading number | |
| array | false when empty | 0 or 1 | 0.0 or 1.0 | `"Array"`, with a warning |

**Numeric strings** (`numeric_string.rs`) follow PHP 8 exactly:

- **Numeric:** optional whitespace, an int or float, optional whitespace:
  `"42"`, `" 1.5 "`, `"1e3"`, `".5"`, `"5."`.
- **Not numeric:** `"0x1A"`, `"1_000"` and `"abc"`.
- **Leading-numeric:** `"12abc"` reads as 12 in a cast.

PHP 8.5 changed a few conversions, and nphp follows them:

- A float outside the int range wraps around and warns: `(int) 1e20` gives
  7766279631452241920, with "The float 1.0E+20 is not representable as an
  int, cast occurred".
- A numeric string too big for an int is capped instead:
  `(int) "9223372036854775808"` is `PHP_INT_MAX`.
- NAN turned into a bool or a string warns: "unexpected NAN value was
  coerced to string".

Warnings are not printed by the runtime. Each operation adds them to a
list, and the engine reports them the way PHP does (`display_errors`,
`set_error_handler`).

**Int overflow** (`int_arithmetic.rs`): `PHP_INT_MAX + 1` neither wraps
nor fails. The result becomes a float, as in PHP.

## Printing floats

`float_format.rs` prints a float exactly as PHP does. Two settings
choose how many digits:

- `echo`, string conversion and concatenation use **`precision`**
  (default 14): `0.1 + 0.2` prints `0.3`;
- `var_dump`, `var_export` and `json_encode` use **`serialize_precision`**
  (default -1, "the shortest exact form"): `0.1 + 0.2` prints
  `0.30000000000000004`.

Both use the same layout. Very large or very small numbers switch to
exponent form (`1.0E+25`, `1.0E-5`). `var_export` adds `.0` to whole
numbers.

## Comparing values

`value_comparison.rs` is PHP's `zend_compare()`, the rule behind `==`,
`<=>`, `<`, `>` and sorting. The PHP 8 rules in short:

- numbers compare as numbers;
- a number and a numeric string compare as numbers (`1 == "1.0"`); a
  number and a non-numeric string compare as strings (`0 == "abc"` is
  false);
- two numeric strings compare as numbers (`"10" == "1e1"`); other strings
  compare byte by byte;
- null and bools compare as bools, except that null against a string
  compares with `""`;
- arrays compare by count first, then key by key. Arrays with different
  keys are uncomparable: `<=>` gives 1 either way round.
- NAN is never equal to anything.

`===` (`check_strict_identity`) needs the same type and value. Arrays must
have the same pairs in the same order, and objects must be the same
object.

## How it's tested

- Each module has unit tests: run `cargo test -p nphp_runtime`. They were
  written from what `php8.5` actually prints for each case.
- `crates/nphp_runtime/tests/php_truth_table_test.rs` is the table the
  epic asks for:
  - A PHP script, run by real PHP, casts 67 sample values to every type
    and compares every pair with `<=>`, `==`, `===` and `<`, recording the
    warnings each operation raises.
  - It also prints 128 floats with `echo` and `var_export` at five
    precision settings.
  - nphp computes the same 5,196 lines, and every line must match. To try
    a new case, add a sample value to the list in the test.
