# Extensions: how one is added to nphp

An extension brings functions, constants and settings of PHP that nphp
doesn't have in itself: `ctype` (story 3 of epic 34, the first), then
`mbstring`, and later all of PHP's. From
epic 34 (#155, story 1) on, every one is added in the same way:

- it is a crate of its own in `crates/extensions`, with no unsafe code
  and no standard library, and it reaches nphp through **one interface**
  only, the crate [`crates/nphp-extension`](../crates/nphp-extension/src/lib.rs);
- it says **what its functions take and give**, and does what they do.
  Everything that is the same for all of PHP's functions (how many values,
  their types and conversions, names, default values, warnings, errors,
  stack traces) nphp does, in one place, for both modes;
- the same code runs in both modes: it is linked into nphp for
  interpreter mode, and built as a piece that compiled programs carry
  when they need it.

What nphp has in itself (`count`, `ini_get`, `rand`, ...) stays as it is.

## Step by step

### 1. Make the crate

`crates/extensions/<name>/Cargo.toml`, copied from
[`test-probe`'s](../crates/extensions/test-probe/Cargo.toml): the only line
below `[dependencies]` is `nphp-extension`, and there is no build script.
Its `src/lib.rs` starts with

```rust
#![no_std]
#![forbid(unsafe_code)]
```

Tables the extension needs (mbstring's of letters) are constant data in
its own files. A compiled program maps them only to be read, apart from the
code: in CI all that is mapped to run counts as memory it holds
(`08-benchmarks.md`). nphp can have 29 extensions: a program's headers, two
for each, are in one page.

The compiler makes the functions of nphp's own runtime that no measured
script runs small and not fast (`used_runtime_functions.txt`). It doesn't do
so in the pieces of extensions: the list is not about them, so all their
code is made to be fast.

### 2. Describe it

```rust
/// What nphp finds here: always this name.
pub struct ExtensionEntry;

impl Extension for ExtensionEntry {
    type RequestState = ();
    const EXTENSION_NAME: &'static str = "ctype";
    const FUNCTION_ITEMS: &'static [FunctionDescription<()>] = &[FunctionDescription {
        function_name: "ctype_digit",
        parameter_items: &[ParameterDescription {
            parameter_name: "text",
            parameter_type: ValueType::MIXED_TYPE,
            default_value: DefaultValue::RequiredArgument,
        }],
        returned_type: ValueType::BOOLEAN_TYPE,
        calls_script: false,
        function_body: check_digits,
    }];
}
```

| What | How |
|---|---|
| A type | `ValueType::TEXT_TYPE`, `INTEGER_TYPE`, `FLOAT_TYPE`, `BOOLEAN_TYPE`, `ARRAY_TYPE`, `CALLABLE_TYPE`, `MIXED_TYPE`...; a union with `join_type`, `?type` with `allow_null` |
| A default value | `null`, a number, a string, `true`, `[]`; `UnknownDefault` for one PHP doesn't tell (its Reflection shows `<default>`); `RequiredArgument` for none |
| `...$values` | the last parameter, with `DefaultValue::RestValues` and the type `mixed` or `array` |
| A function that calls one of the script's | `calls_script: true`, and `CALLABLE_TYPE` for the parameter |

Take each from PHP itself: `php -n --rf ctype_digit` prints it. Up to 12
parameters. A description that can't work (a name with a capital, two
functions of one name, a required parameter after one with a default)
doesn't build.

### 3. Write the functions

```rust
fn check_digits(function_call: FunctionCall<'_, ()>) -> FunctionResult {
    let ArgumentValue::TextBytes(text_bytes) = function_call.read_argument(0) else {
        ...
    };
    let has_digits = !text_bytes.is_empty() && text_bytes.iter().all(u8::is_ascii_digit);
    Ok(has_digits.into())
}
```

When the function runs, its values have the types it asked for, and a
value left out is its default. What a call offers:

| For | |
|---|---|
| Its values | `read_text`, `read_integer`, `read_float`, `read_boolean`, `read_array`, `read_optional_text`..., `read_argument` for a union, `count_rest` and `read_rest`, `count_given`. A string is borrowed: nothing is copied or counted |
| Arrays | `ArrayReader`: `count_items`, `find_item`, `walk_items`, `is_list` |
| New strings and arrays | `create_text`, `create_filled_text` (written in place: the fastest), `append_text`, `create_array`, `append_item`, `set_item`; `share_argument` gives back or keeps a value it was given, with no copy |
| Warnings | `give_message`: `ctype_digit(): ...`, as PHP prints one of the function; `give_bare_message` for one with no name before it |
| Errors | `refuse_argument` (`mb_chr(): Argument #1 ($codepoint) must be ...`) and `throw_error`: they end the script with PHP's uncaught `TypeError`, `ValueError`, `ArgumentCountError` or `Error`. Return what they give: `return Err(...)` |
| A setting | `read_setting`, by its place in the list |
| What it keeps for the request | `open_state` |
| A function of the script | `call_function`; `?` after it ends the function when that one ended the script |

An extension gets memory from the call only, so all of it is counted by
`memory_limit`. When there is no more, the call that asked gives an error,
which `?` hands on.

### 4. Constants and settings

`CONSTANT_ITEMS` and `SETTING_ITEMS`. A setting says who may change it, as
PHP's list does (`SystemOnly`: an ini file; `FolderToo`; `ScriptToo`: also
`ini_set`), which values it takes (`check_value`), and which of the core's
two rules it follows ([way 8](05-compiler-ways.md)):

- `FixedWhenCompiling`: a compiled program has the value it was compiled
  with. Only for one a script can't change: another doesn't build;
- `ReadWhileRunning`: read at each call that needs it.

`-d`, `-c`, `PHPRC`, `ini_get`, `ini_set`, `ini_restore` and the web
servers then know the setting. A setting PHP's core reads too is not an
extension's.

### 5. What it keeps for a request

`type RequestState = MyState;`, a type with `Default`. `open_state` makes
it the first time a request asks for it, and the next request has a new
one: both web servers, both modes. An extension has no other place that
stays: one with a `static` that can change doesn't build. A compiled
program that ends doesn't drop the state (its memory goes with the
process), so a `Drop` must not do anything a script could see.

### 6. Put it in the lists

1. [`crates/nphp/extensions.txt`](../crates/nphp/extensions.txt): the
   library, the folder, `released`, and PHP's name for it.
2. `crates/nphp/Cargo.toml`: a line in `[dependencies]`.
3. `loaded_extensions.txt` needs nothing: it has all of PHP's already, for
   their order in `get_loaded_extensions()`.
4. [`comparison/php_tests/extension_tests.txt`](../comparison/php_tests/extension_tests.txt):
   the extension and the checksum of its tests in php-src, so that
   [PHP's own tests](07-php-tests.md) of it run.
5. The table of [what nphp understands](00-overview.md#what-nphp-understands).

6. The generated files, which a new dependency changes: the build profile
   and the lists of functions (`crates/nphp/write_build_profile.sh`,
   `write_runtime_profile.py`, `write_used_functions.py`,
   `write_hot_functions.py`, each with a release
   build before it, on a machine that does nothing else) and the lists of
   [`nphp check`](09-site-check.md) (`write_site_lists.sh`).

### 7. Test it

- Its scripts in `comparison/same_output` (compared with PHP in both
  modes) and its part of the epic's comparison script (time and memory).
- PHP's own tests:

  ```bash
  sh comparison/php_tests/fetch_php_tests.sh
  PHP_TEST_FOLDER=ext/ctype/tests cargo test --release --test php_tests_test -- --ignored --nocapture run_all_tests
  ```

  Those that newly pass go on the list of passing tests.
- The checks below run for it with nothing to write.

The comparison's PHP is the official image's, run as `php -n`: no ini
file. That PHP has `ctype`, `mbstring`, `json`, `hash` and the others of
`php -n -m` built in, so for these nothing changes. An extension that
image doesn't have built in (`intl`, `gd`, `mysqli`...) has to be added to
`docker/Dockerfile` by its epic and loaded with `-d extension=<name>`, for
the scripts that use it only: PHP's time and memory must not grow for the
others. Every test that runs PHP runs it as `php -n` today.

## What every extension is checked for

Written once, run for each extension of `extensions.txt`:

| Check | When | Where |
|---|---|---|
| It names nothing outside the interface | when nphp is built | the compiler: the crate has no other dependency, `std` and `alloc` aren't there, and all of nphp's own side of the interface is unsafe to call. `extension_checks.rs` refuses other dependencies, a build script, files of others, `extern`, and `cfg` (code only one mode has) |
| No place of its own that can be written | when nphp is built | `extension_checks.rs`: no `.data`, `.bss` or thread's data in the library |
| No system call of its own | when nphp is built | `extension_checks.rs`: no such instruction in its code, and no routine called but the compiler's (`memcpy`...) and the interface's |
| The same output in both modes | in `cargo test` | `extension_test.rs`: each function with no value, each of 16 values of every type, pairs of them, and more, whole and with PHP's errors |
| Nothing it sets is seen by another request | in `cargo test` | `extension_test.rs`: a page with all those calls and a change of each setting, asked for 24 times of both web servers |
| Its memory is counted by `memory_limit` | in `cargo test` | `extension_test.rs`: what the process holds against what the script counts, with strings of 1 MiB and arrays of 20,000 elements, their results kept |

nphp doesn't build with an extension that fails one of the first three.
`extension_interface_test.rs` shows each of them failing on a copy of the
test extension made to break it, and that a copy that names a part of
nphp (`nphp::...`, `std`, an unsafe routine, a field that isn't public)
doesn't build. `extension_test.rs` (`finds_broken_rules`) builds an nphp
whose test extension breaks the other three, and shows each found.

### Two kept lists

- [`crates/nphp/extension_interface.txt`](../crates/nphp/extension_interface.txt):
  everything the interface offers. A test compares it with the sources,
  so the interface doesn't grow unseen.
- [`crates/nphp/extension_exceptions.txt`](../crates/nphp/extension_exceptions.txt):
  what an extension does outside the interface, each line with its reason.
  **The owner approves each.** It is empty.

### The extensions only tests have

[`test-probe`](../crates/extensions/test-probe/src/lib.rs) has one of
each: two functions, a constant, a setting, something kept for the
request. [`test-twins`](../crates/extensions/test-twins/src/lib.rs) has
functions PHP has under another name (`twin_pad` is `str_pad`,
`twin_filter` is `array_filter`), so that PHP's own answers, with that
name in place, are the expected ones:
`comparison/extension_calls/call_cases.txt` has them. nphp has these two
only when it is built with `--features test-extensions`; a test checks
that a normal nphp doesn't.

## How a call works

A function is found once, when the script is read; a call by a name only
known later finds it as it finds the script's functions. Then:

- **the short way**, for a function with up to 4 parameters that doesn't
  call the script and has no `...$values`: the function gets the places of
  its values, one register each, looks at their types and runs. In
  compiled programs it is one call to the extension's routine, with no
  number looked up; types known when compiling aren't checked again on the
  result, and in interpreter mode an `if` on what the function gives is
  the same step as the call;
- **the long way**, for everything else: another number of values, a
  value to convert, a default to make, a warning to print. One routine
  for all functions (`call_slowly` in
  [`extension_calls.rs`](../crates/nphp/src/extension_calls.rs)).

PHP treats its own functions otherwise than a script's: too many values
are an error, `null` for a parameter without `?` is a deprecation and is
converted, the error is at the call and not at the declaration, and a
frame shows the values as they were converted. nphp does as PHP does;
the cases are in `call_cases.txt`.

| Where | What |
|---|---|
| `crates/nphp-extension` | the interface |
| `src/extension_calls.rs` | both modes: a call, from its values to what it gives; the interface's own side |
| `src/extension_registry.rs` | both modes: the extensions nphp has, found by name |
| `src/loaded_extensions.rs`, `crates/extensions/loaded-extensions` | `get_loaded_extensions` and the two others |
| `src/extension_place.rs` | interpreter mode: settings, state, calls of the script |
| `runtime/extension_place.rs`, `runtime/extension_runtime.rs` | the same in a compiled program: built once for each extension, with it |
| `runtime/extension_links.rs` | how the other pieces of a program ask for an extension's settings and constants |
| `src/extension_needs.rs`, `src/extension_pieces.rs` | which extensions a compiled program carries |
| `build_extensions.rs`, `extension_checks.rs`, `library_builds.rs` | building and checking them |

## Which extensions a compiled program carries

`nphp compile` prints them with their size. The rule must give the right
answer first, and a small program second:

| The script has | The program carries |
|---|---|
| a call of the function, or its name written where a function is looked for (`call_user_func('x')`, `call_user_func_array('x', $list)`, `function_exists('x')`, `is_callable('x')`, `set_error_handler('x')`) | that extension |
| `ini_get('name')`, `ini_set('name', ...)`, `defined('NAME')`, `constant('NAME')` | the extension of that setting or constant |
| the constant itself (`NAME`) | nothing: its value is in the program |
| a function in a variable or worked out (`$f(...)`, also among the values of an array: `call_user_func(...$list)`) | every extension: that function may itself look for a setting or a constant |
| a setting or a constant with a name in a variable or worked out (`ini_get($name)`) | every extension that has settings, or constants |
| `eval`, or an `include` of a path worked out while it runs | every extension nphp has |

A program that names none carries none. In those last three rows an
extension is there because it could be named: its code is mapped only to
be read, so it holds no memory, and is made ready to run the first time
the script finds something of it. When Linux refuses that, the program
says so on the error output, after its own output, and ends with 255.
The program's file is larger, by about 110 KB for `Core`'s three
functions, 100 KB for `ctype`, and as much and more for each extension to
come: most of it is
the same in each (arrays, printing of floats, errors). When there are
several, one piece for what they share is the next thing to build.

The functions a program carries are in its table of those found by name,
after the script's own, with a filter of their names: a name of the
script's own that isn't there is looked for among them only when the
filter may have it. So a lookup takes no longer with every extension
(without it, `ctype`'s 11 made `function_exists` 7% slower).

## Names PHP knows and nphp doesn't

- A function in the list of `php -n` that nphp doesn't have is refused
  before the script runs, as always: the file, the line, `not supported`.
  So is one of an extension nphp doesn't have, when `php -n` has it.
  nphp never says "undefined" of a function PHP has.
- A function no `php -n` has (`imagecreate()`) is PHP's
  `Call to undefined function`, when the call runs: that is what PHP
  without the extension says.
- A setting or a constant of an extension nphp doesn't have is not there,
  as in a PHP without it: `ini_get('mbstring.language')` is `false`, though
  `php -n` here has mbstring. (`nphp check` lists them.)
- `function_exists` and `is_callable` are true for all of PHP's list, also
  for what nphp can't call yet (epic 15's rule).

`extension_loaded`, `get_loaded_extensions` and `get_extension_funcs` say
what **nphp** has, since scripts use them to choose what to call. **The
rule, for the owner to check:** nphp says it has an extension

- when it has it through this interface; or
- when PHP can't be built without it and nphp has at least one of its
  functions: today `Core`, `standard` and `random`.

`get_extension_funcs` gives only the functions nphp has, in PHP's order.
`get_loaded_extensions(true)` gives none (PHP's gives `Zend OPcache`, which
nphp isn't). So `extension_loaded('standard')` is true though most of its
functions are missing; the other choice, false, would make scripts believe
something no PHP can be.

## Open

Not in the interface yet, because nphp itself doesn't have them:

- **classes** of an extension (`Collator`, `PDO`), `class_exists`, and
  `ReflectionExtension` (epic 22 and later);
- **exceptions** a script can catch: errors end the script, with PHP's
  text for one nobody caught;
- **waiting** for something with other requests going on;
- parameters by reference (`&$matches`: epic 19, story 3), and an array
  given by reference that is changed in place;
- the values of `...$values` in a function that calls the script: each other
  value has a use of its own while the function runs, these don't. Nothing a
  function of the script does can change its caller's variables yet; with
  references or `global` (epic 19) it can, and `call_slowly` must then keep
  these too;
- `...$values` of another type than `mixed` or `array`;
- resources, streams and files (epic 27): an extension may not call the
  system, so these come through the interface.

Differences from PHP that are left:

- PHP calls some of its own functions (`implode`, `str_replace`,
  `in_array`, ... with a plain call) by a faster way whose errors show the
  values as the script gave them, not as converted. An extension that has
  one of these needs a mark for it in the description;
- a call that gives a name twice and reads a variable that isn't there
  prints the warning first; PHP finds the wrong name first;
- in a compiled program, a function of the script that an extension calls
  from code in `eval`, and that fails, has no line for the `eval` in its
  stack trace; with no memory left, the call of `call_user_func` in `eval`
  isn't the one shown;
- of calls inside each other that `call_user_func` and
  `call_user_func_array` make, found by their names, the trace shows the
  outer one and the function, not those between. So it is for the
  script's own functions.
