# nphp: overview

nphp is being rebuilt from nothing (epic 12, #79). The new nphp is a very
simple PHP engine, written in Rust, that runs **two scripts and nothing
else**, and runs them fast from the first day. The old engine, which ran
WordPress and Laravel, is kept on the
[`legacy/main`](https://github.com/npbtrac/nphp/tree/legacy/main) branch and
in the history; none of its code is used.

## What it runs

**Script 1**, `loop_sum.php`, adds ten million random numbers:

```php
<?php
$sum = 0;
for ($i = 0; $i < 10000000; $i++) {
    $sum = $sum + rand(1, 10);
}
echo $sum;
```

**Script 2** is two files in one folder. `index.php`:

```php
<?php
$sum = rand(1, 100) + rand(1, 100);
echo include('view.php');
```

and `view.php`:

```php
<strong> Value is <?php echo $sum ?>
```

PHP 8.5.13 answers Script 2 with, for a sum of 98, `<strong> Value is 981`:
the `1` is what `include` returns, printed by the `echo` in `index.php`.

## What nphp understands

The list is complete: anything else is refused before the script runs, with
the file, the line and what is not supported.

| | What | Used by |
|---|---|---|
| Tags | `<?php` and `?>`; text outside them is printed as it is | both |
| Values | whole numbers written in decimal | both |
| Variables | `$name`, and `=` to give one a value | both |
| Operators | `+` on two whole numbers, `<` to compare two, `++` after a variable | both, Script 1, Script 1 |
| Loop | `for (start; condition; step) { ... }` | Script 1 |
| Function | `rand(min, max)` | both |
| Output | `echo` with one value | both |
| Files | `include('name')` with a fixed file name in the same folder; the included file sees the variables of the file that includes it, and `include` gives `1` | Script 2 |

Every value is a 64-bit whole number. An addition that overflows and a
variable read before it has a value each stop the script with an error
(PHP would go on with a float or a warning; neither is in this epic).
`rand(min, max)` gives each number from min to max with the same chance,
seeded differently on each run, as PHP's does; when min is above max it
picks from max to min, as PHP does.

### When nphp refuses a script or stops

A script is read and checked whole, with every file it includes, before
any of it runs. Anything not on the list stops it there, with the file,
the line and the thing that isn't supported, and the exit code 255, as
PHP's for a fatal error:

```text
nphp: not supported: the operator "-" in loop_sum.php on line 4
nphp: syntax error: unexpected end of file, expecting ";" in view.php on line 1
nphp: cannot read a file: include("view.php"): no such file in index.php on line 3
nphp: error: the variable $sum is read before it has a value in view.php on line 1
```

The last kind comes while the script runs: what it printed before stays
printed. Hostile scripts are refused, never crash nphp: a file over
64 MiB, nesting deeper than 1000 levels (parentheses, `+` chains, loops),
includes deeper than 64 files, and a file that includes itself, directly
or through others.

## The two modes

```bash
# Interpreter mode: read the script and run it, as php does.
nphp loop_sum.php

# Compiler mode: write a machine code program, then run it, with no nphp
# and no PHP installed.
nphp compile loop_sum.php -o loop_sum
./loop_sum
```

Both modes share one front end, which reads and checks a script, so a
script is refused in one place with one message. Interpreter mode then
runs it; compiler mode writes machine code for it (Linux on x86-64).

Interpreter mode works as PHP's own engine does: it turns each file into
a flat list of instructions over numbered slots (variables first, then
the temporary values of expressions), and one loop runs them. Script 1's
loop is four instructions a turn: `rand`, add, increment, and the jump
back while `$i < 10000000`. An instruction reads a variable when it runs,
as PHP's do, so `$a + ($a = 5)` is 10 with `$a` at 1, as in PHP, and a
variable passed to `rand()` is read when it is passed.

Compiler mode starts from the same instructions and writes x86-64
machine code for each of them, so the two modes can't drift apart. nphp
writes the program's ELF file itself: no assembler, no linker and no libc
are involved, and the program makes Linux system calls directly. Script
1's program is about 2 KB. Each PHP file becomes a routine that
`include` calls; texts outside the tags are copied into the program, so
it needs no PHP file next to it when it runs. The program carries a small
runtime of its own:

- a 64 KiB output buffer, written when it is full and at the end; a
  reader that goes away (`./loop_sum | head`) ends the program quietly
  with 0, as in interpreter mode;
- `rand()` with the same generator as interpreter mode, seeded by the
  `getrandom` system call;
- the same run-time error messages and exit code (255) as interpreter
  mode, after it writes what the script printed before.

## The targets

| | Must be faster than | Time to beat (Dec 2026, one machine) |
|---|---|---|
| Script 1, interpreter mode | `php -n loop_sum.php`, PHP 8.5.13 | 0.31 s |
| Script 1, compiler mode | the same program in Go (`loop_sum.go`) | 0.08 s |

The numbers that count come from the
[comparison image](01-comparison-image.md) (story 2): the median
of 10 runs of each program, one at a time, in the same container and the
same run. Script 2 must give the right answer behind Apache, behind nginx
and on nphp's own web server, in both modes.

## Roadmap: epic 12's stories

1. **A clean start**: the repository holds the new nphp only. *(done)*
2. **The scripts, the Go program and a Docker image** with everything the
   comparison needs. *(done: `comparison/` and
   [the comparison image](01-comparison-image.md))*
3. **Interpreter mode runs both scripts.** *(done)*
4. **Interpreter mode runs Script 1 faster than PHP.** *(done: 0.12 s
   against `php -n`'s 0.30 s, the median of 10 runs each on one machine;
   the comparison image's numbers come with story 8)*
5. **Compiler mode turns both scripts into machine code programs.**
   *(done: Script 1's program takes 0.04 s, against the Go program's
   0.08 s, the median of 10 runs each on one machine)*
6. Compiler mode runs Script 1 faster than Go: measured in the
   comparison image.
7. Script 2 on Apache, nginx and nphp's own web server, in both modes.
8. The comparison, run by hand or by a `/run-comparison` comment.

Work follows this order. Anything not on the list above is out of scope
for this epic: other operators and functions, strings, arrays, classes,
floats, warnings, request data, frameworks.

## Building and checking it

You need the Rust that `rust-toolchain.toml` pins; `rustup` installs it on
the first `cargo` command.

```bash
cargo build --release
target/release/nphp --help
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test
```

## How the code is organized

```text
Cargo.toml                 the workspace
rust-toolchain.toml        the pinned Rust
crates/nphp/               the nphp program
  src/main.rs              its command line, and interpreter mode's run
  src/source_lexer.rs      the front end: splits a file into tokens
  src/script_reader.rs     the front end: reads and checks a script and
                           the files it includes into a ScriptProgram
  src/script_program.rs    the ScriptProgram both modes take
  src/script_error.rs      the one error message both modes give
  src/script_bytecode.rs   both modes: turns a ScriptProgram into
                           instructions
  src/script_interpreter.rs  interpreter mode: runs the instructions
  src/native_compiler.rs   compiler mode: turns the instructions into a
                           Linux x86-64 program (code, runtime, ELF file)
  src/x86_assembler.rs     compiler mode: encodes x86-64 instructions
  src/random_source.rs     rand(min, max)
  tests/                   tests that run the built program
comparison/                Script 1, Script 2, the Go program, and the
                           image's check (check_image.sh)
docker/Dockerfile          the comparison image
dev-docs/                  this documentation
.github/workflows/         ci.yml, the checks on every pull request, and
                           comparison-image.yml, which builds and checks
                           the image when it or the scripts change
```
