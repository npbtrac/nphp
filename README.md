# nphp

An ahead-of-time compiler for PHP, written in Rust, in the spirit of
[KPHP](https://github.com/VKCOM/kphp): compile a whole PHP program into one
fast native binary.

## How it works (target design)

```
PHP files ──► lexer ──► parser ──► name resolution ──► type inference
          ──► typed IR ──► optimizer ──► native code (Cranelift / LLVM)
          ──► link with nphp runtime ──► single executable
```

Core ideas, borrowed from KPHP:

- **Whole-program compilation.** Every file reachable from the entry point is
  compiled together.
- **A strict subset of PHP.** No `eval`, `$$var`, `extract()`, or dynamic
  `include`. Unsupported code is a compile-time error, not a runtime surprise.
- **Static type inference.** Types come from code and phpdoc, so `int`,
  `float` and typed arrays run unboxed. `mixed` is the fallback for values that
  are truly dynamic.
- **Same code runs on regular PHP.** Use `php` for development and `nphp` for
  production.
- **Per-request memory arena.** Memory is reset after each request, so the
  runtime needs no cycle collector.

## Crates

| Crate | Status | Purpose |
|---|---|---|
| `nphp_syntax` | in progress | Lossless lexer (done), parser (next) |
| `nphp_cli` | in progress | The `nphp` command |
| `nphp_hir` | planned | Name resolution, class hierarchy |
| `nphp_restrict` | planned | Rejects unsupported dynamic features |
| `nphp_types` | planned | Whole-program type inference |
| `nphp_mir` | planned | Typed SSA IR and optimizations |
| `nphp_codegen` | planned | Native code generation |
| `nphp_runtime` | planned | Strings, arrays, `mixed`, stdlib, HTTP server |

## Roadmap

1. **Parse the world.** Lexer ✅ → parser → parse all of Laravel, Symfony and
   WordPress without errors.
2. **Hello native.** Compile ints, floats, strings, functions, `if`/`while` and
   `echo` to a working binary. Start with Cranelift (pure Rust, no system
   dependencies), and add LLVM later for maximum optimization.
3. **Arrays and types.** Typed arrays, `foreach`, inference across functions,
   `mixed`.
4. **OOP.** Classes, interfaces, inheritance, traits, enums, exceptions.
5. **Stdlib and server.** The most-used builtins, HTTP worker mode.
6. **Conformance.** Run every test under both `php` and `nphp` and diff the
   output.

## Usage

```sh
cargo build
cargo run -p nphp_cli -- lex tests/fixtures/hello.php
cargo run -p nphp_cli -- lex --all tests/fixtures/hello.php   # include whitespace/comments
cargo test
```

## License

nphp is licensed under the [BSD 3-Clause License](LICENSE). PHP's own license
is BSD-3-Clause plus a few terms specific to the PHP Group, and the
[PHP License Update RFC](https://wiki.php.net/rfc/php_license_update) proposes
moving PHP 9 to plain BSD-3-Clause.
